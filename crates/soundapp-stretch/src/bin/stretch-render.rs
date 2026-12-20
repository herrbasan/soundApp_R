use std::path::Path;
use std::process::ExitCode;
use std::time::Instant;

use soundapp_stretch::{wav, Config, Params, PushError, StretchEngine, TransientMode};

const PULL_FRAMES: usize = 1024;
const CHUNK_MIN: usize = 64;

const USAGE: &str = "\
stretch-render - offline render through soundapp-stretch (phase-vocoder prototype)

USAGE:
    stretch-render --in <in.wav> --out <out.wav> [OPTIONS]

OPTIONS:
    --in <path>        input WAV: PCM 16/24/32-bit int or IEEE float32, mono or stereo
    --out <path>       output WAV: IEEE float32 stereo at the input sample rate
    --pitch <st>       pitch shift in semitones, default 0, clamped -12..12
    --tempo <ratio>    speed multiplier, default 1.0, clamped 0.5..2.0
    --fft <N>          FFT size: 256..8192 power of two, or \"auto\" (default)
    --chunk <frames>   push chunk size in frames, 64..8192, default 4096
    --transients <m>   transient mode: td (short-grain time-domain segment, default),
                       freeze (spectral-flux phase-reset freeze), off (plain phase vocoder),
                       hps (median-mask harmonic/percussive separation, doc 10),
                       hps-fix (hps + Stage-1 phase-core fixes, doc 12 §6),
                       rtpghi (standalone phase-gradient heap vocoder, doc 14)
    --no-freeze        alias for --transients off
    --beta <f32>       phase-lock beta, default 1.0
    --bypass           unity copy path
    --raw              emit the full stream (no alignment-delay trim, no truncation)
    --exact            drop alignment delay and truncate/pad to round(L/tempo) frames
                       (default when --raw is absent)
    --stats            print one stats line to stdout
    -h, --help         print this help

Neutral parameters (--pitch 0 --tempo 1) use the bit-exact bypass path unless bypass is
disabled; any other parameter set runs the phase vocoder.";

struct Options {
    input: String,
    output: String,
    pitch: f32,
    tempo: f32,
    fft: usize,
    chunk: usize,
    transients: TransientMode,
    beta: f32,
    bypass: bool,
    raw: bool,
    stats: bool,
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err((code, msg)) => {
            eprintln!("stretch-render: {msg}");
            ExitCode::from(code)
        }
    }
}

fn run(args: Vec<String>) -> Result<(), (u8, String)> {
    let opts = match parse_args(args)? {
        Some(o) => o,
        None => return Ok(()),
    };
    let pitch = opts.pitch.clamp(
        soundapp_stretch::MIN_PITCH_SEMITONES,
        soundapp_stretch::MAX_PITCH_SEMITONES,
    );
    let tempo = opts.tempo.clamp(
        soundapp_stretch::MIN_TEMPO_RATIO,
        soundapp_stretch::MAX_TEMPO_RATIO,
    );

    let data = wav::read_wav_file(Path::new(&opts.input)).map_err(|e| (1, e.to_string()))?;
    if !(soundapp_stretch::MIN_SAMPLE_RATE..=soundapp_stretch::MAX_SAMPLE_RATE)
        .contains(&data.sample_rate)
    {
        return Err((
            1,
            format!(
                "input sample rate {} Hz outside supported {}..={} Hz",
                data.sample_rate,
                soundapp_stretch::MIN_SAMPLE_RATE,
                soundapp_stretch::MAX_SAMPLE_RATE
            ),
        ));
    }

    let cfg = Config {
        sample_rate: data.sample_rate,
        fft_size: opts.fft,
        transient_mode: opts.transients,
        phase_lock_beta: opts.beta,
        auto_bypass: true,
    };
    let mut engine = StretchEngine::new(cfg);
    engine.set_params(Params {
        pitch_semitones: pitch,
        tempo_ratio: tempo,
    });
    if opts.bypass {
        engine.set_bypass(true);
    }

    let frames_in = data.frames;
    let started = Instant::now();
    let mut out: Vec<f32> = Vec::with_capacity(2 * frames_in + 2 * PULL_FRAMES);
    let mut pull_buf = vec![0.0f32; 2 * PULL_FRAMES];
    let mut pos = 0usize;
    while pos < frames_in {
        let n = opts.chunk.min(frames_in - pos);
        let chunk = &data.samples[2 * pos..2 * (pos + n)];
        loop {
            match engine.push_interleaved(chunk) {
                Ok(()) => break,
                Err(PushError::Full) => {
                    if drain_available(&mut engine, &mut out, &mut pull_buf) == 0 {
                        return Err((1, format!("input ring cannot accept a {n}-frame chunk")));
                    }
                }
            }
        }
        pos += n;
        drain_available(&mut engine, &mut out, &mut pull_buf);
    }
    engine.finish();
    drain_available(&mut engine, &mut out, &mut pull_buf);
    let elapsed = started.elapsed();
    if !engine.is_finished() {
        return Err((1, "engine did not drain after finish()".into()));
    }
    let stats = engine.stats();

    let expected = (frames_in as f64 / tempo as f64).round() as usize;
    let mut trimmed = 0usize;
    if !opts.raw {
        trimmed = engine.latency_output_frames().min(out.len() / 2);
        if trimmed > 0 {
            out.drain(..2 * trimmed);
        }
        let have = out.len() / 2;
        if have > expected {
            out.truncate(2 * expected);
        } else if have < expected {
            out.resize(2 * expected, 0.0);
        }
    }

    let out_frames = out.len() / 2;
    if opts.stats {
        let peak = out
            .iter()
            .fold(0.0f32, |m, &s| if s.abs() > m { s.abs() } else { m });
        let audio_s = out_frames as f64 / data.sample_rate as f64;
        let rtf = if audio_s > 0.0 {
            elapsed.as_secs_f64() / audio_s
        } else {
            0.0
        };
        let mut line = format!(
            "in={} out={} expected={} trimmed={} frames={} onsets={} wall_ms={} rtf={:.3} peak={:.2} strips={} mode={}",
            frames_in,
            out_frames,
            expected,
            trimmed,
            stats.frames_synthesised,
            stats.onsets_detected,
            elapsed.as_millis(),
            rtf,
            peak,
            stats.td_segments,
            transient_mode_name(opts.transients)
        );
        if matches!(opts.transients, TransientMode::Hps | TransientMode::HpsFix) {
            line.push_str(&format!(" hps_frames={}", stats.hps_frames));
        }
        println!("{line}");
    }

    wav::write_wav_f32_stereo(Path::new(&opts.output), data.sample_rate, &out)
        .map_err(|e| (1, e.to_string()))?;
    Ok(())
}

fn drain_available(engine: &mut StretchEngine, out: &mut Vec<f32>, buf: &mut [f32]) -> usize {
    let mut total = 0;
    loop {
        let got = engine.pull_interleaved(buf);
        if got == 0 {
            break;
        }
        out.extend_from_slice(&buf[..2 * got]);
        total += got;
    }
    total
}

fn parse_args(args: Vec<String>) -> Result<Option<Options>, (u8, String)> {
    let mut it = args.into_iter();
    let mut input: Option<String> = None;
    let mut output: Option<String> = None;
    let mut pitch = 0.0f32;
    let mut tempo = 1.0f32;
    let mut fft = 0usize;
    let mut chunk = 4096usize;
    let mut transients: Option<TransientMode> = None;
    let mut beta = 1.0f32;
    let mut bypass = false;
    let mut raw = false;
    let mut exact = false;
    let mut stats = false;

    while let Some(arg) = it.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                println!("{USAGE}");
                return Ok(None);
            }
            "--in" => input = Some(next_value(&mut it, "--in")?),
            "--out" => output = Some(next_value(&mut it, "--out")?),
            "--pitch" => pitch = parse_f32("--pitch", &next_value(&mut it, "--pitch")?)?,
            "--tempo" => tempo = parse_f32("--tempo", &next_value(&mut it, "--tempo")?)?,
            "--fft" => {
                let v = next_value(&mut it, "--fft")?;
                fft = if v == "auto" {
                    0
                } else {
                    parse_usize("--fft", &v)?
                };
            }
            "--chunk" => chunk = parse_usize("--chunk", &next_value(&mut it, "--chunk")?)?,
            "--transients" => {
                let v = next_value(&mut it, "--transients")?;
                transients = Some(match v.as_str() {
                    "off" => TransientMode::Off,
                    "freeze" => TransientMode::Freeze,
                    "td" => TransientMode::TimeDomain,
                    "hps" => TransientMode::Hps,
                    "hps-fix" => TransientMode::HpsFix,
                    "rtpghi" => TransientMode::Rtpghi,
                    other => {
                        return Err((
                            2,
                            format!(
                            "--transients: expected off|freeze|td|hps|hps-fix|rtpghi, got {other}"
                        ),
                        ))
                    }
                });
            }
            "--no-freeze" => transients = Some(TransientMode::Off),
            "--beta" => beta = parse_f32("--beta", &next_value(&mut it, "--beta")?)?,
            "--bypass" => bypass = true,
            "--raw" => raw = true,
            "--exact" => exact = true,
            "--stats" => stats = true,
            other => return Err((2, format!("unknown argument: {other} (try --help)"))),
        }
    }

    let input = input.ok_or((2, "missing --in <path>".to_string()))?;
    let output = output.ok_or((2, "missing --out <path>".to_string()))?;
    if !(CHUNK_MIN..=soundapp_stretch::MAX_CHUNK_FRAMES).contains(&chunk) {
        return Err((
            2,
            format!(
                "--chunk {chunk} outside {CHUNK_MIN}..={}",
                soundapp_stretch::MAX_CHUNK_FRAMES
            ),
        ));
    }
    if fft != 0 && (!fft.is_power_of_two() || !(256..=8192).contains(&fft)) {
        return Err((
            2,
            format!("--fft {fft} must be a power of two in 256..=8192, or auto"),
        ));
    }
    if raw && exact {
        return Err((2, "--raw and --exact are mutually exclusive".into()));
    }
    Ok(Some(Options {
        input,
        output,
        pitch,
        tempo,
        fft,
        chunk,
        transients: transients.unwrap_or(TransientMode::TimeDomain),
        beta,
        bypass,
        raw,
        stats,
    }))
}

fn transient_mode_name(mode: TransientMode) -> &'static str {
    match mode {
        TransientMode::Off => "off",
        TransientMode::Freeze => "freeze",
        TransientMode::TimeDomain => "td",
        TransientMode::Hps => "hps",
        TransientMode::HpsFix => "hps-fix",
        TransientMode::Rtpghi => "rtpghi",
    }
}

fn next_value(it: &mut impl Iterator<Item = String>, flag: &str) -> Result<String, (u8, String)> {
    it.next().ok_or((2, format!("{flag} requires a value")))
}

fn parse_f32(flag: &str, v: &str) -> Result<f32, (u8, String)> {
    let x: f32 = v
        .parse()
        .map_err(|_| (2, format!("{flag}: not a number: {v}")))?;
    if !x.is_finite() {
        return Err((2, format!("{flag}: must be finite: {v}")));
    }
    Ok(x)
}

fn parse_usize(flag: &str, v: &str) -> Result<usize, (u8, String)> {
    v.parse()
        .map_err(|_| (2, format!("{flag}: not a non-negative integer: {v}")))
}

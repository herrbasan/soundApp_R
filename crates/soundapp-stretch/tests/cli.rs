use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use soundapp_stretch::wav::{read_wav_file, write_wav_f32_stereo};

const BIN: &str = env!("CARGO_BIN_EXE_stretch-render");

fn tmp_dir() -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("stretch-render-cli");
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn pcm16_wav(channels: u16, rate: u32, samples: &[i16]) -> Vec<u8> {
    let data_len = samples.len() * 2;
    let mut out = Vec::new();
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len as u32).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * 2 * channels as u32).to_le_bytes());
    out.extend_from_slice(&(2 * channels).to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data_len as u32).to_le_bytes());
    for s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

fn pcm16_frames() -> Vec<i16> {
    let mut state = 0x1234_5678u32;
    let mut v = Vec::with_capacity(1000);
    for _ in 0..1000 {
        state = state.wrapping_mul(1664525).wrapping_add(1013904223);
        v.push((state >> 16) as i16);
    }
    v
}

fn run(args: &[&str]) -> Output {
    Command::new(BIN)
        .args(args)
        .output()
        .expect("spawn stretch-render")
}

fn write_input(name: &str) -> (PathBuf, Vec<i16>) {
    let frames = pcm16_frames();
    let path = tmp_dir().join(name);
    std::fs::write(&path, pcm16_wav(2, 48_000, &frames)).unwrap();
    (path, frames)
}

fn converted(frames: &[i16]) -> Vec<f32> {
    frames.iter().map(|&v| v as f32 / 32768.0).collect()
}

#[test]
fn bypass_round_trip_is_bit_exact_and_flags_agree() {
    let (input, frames) = write_input("bypass_in.wav");
    let expected = converted(&frames);
    let dir = tmp_dir();

    let out_bypass = dir.join("bypass_out_flag.wav");
    let output = run(&[
        "--in",
        input.to_str().unwrap(),
        "--out",
        out_bypass.to_str().unwrap(),
        "--bypass",
        "--stats",
    ]);
    assert!(
        output.status.success(),
        "exit {:?} stderr {}",
        output.status.code(),
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).unwrap();
    let stats = stdout.trim();
    assert!(
        stats.starts_with("in=500 out=500 expected=500 trimmed=0 frames=0 onsets=0 "),
        "stats line: {stats}"
    );
    assert!(stats.contains("wall_ms=") && stats.contains("rtf=") && stats.contains("peak="));

    let w = read_wav_file(&out_bypass).unwrap();
    assert_eq!(w.sample_rate, 48_000);
    assert_eq!(w.frames, 500);
    assert_eq!(w.samples.len(), expected.len());
    for (a, b) in w.samples.iter().zip(&expected) {
        assert_eq!(a.to_bits(), b.to_bits());
    }
    let reference = std::fs::read(&out_bypass).unwrap();

    let out_neutral = dir.join("bypass_out_neutral.wav");
    let output = run(&[
        "--in",
        input.to_str().unwrap(),
        "--out",
        out_neutral.to_str().unwrap(),
    ]);
    assert!(output.status.success());
    assert_eq!(
        std::fs::read(&out_neutral).unwrap(),
        reference,
        "neutral auto-bypass must match explicit --bypass"
    );

    for extra in [
        &["--raw"][..],
        &["--exact"][..],
        &["--chunk", "64"][..],
        &["--chunk", "8192"][..],
    ] {
        let out = dir.join(format!(
            "bypass_out_{}.wav",
            extra.join("_").replace('-', "")
        ));
        let mut args = vec![
            "--in",
            input.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ];
        args.extend_from_slice(extra);
        let output = run(&args);
        assert!(
            output.status.success(),
            "{extra:?}: exit {:?} stderr {}",
            output.status.code(),
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            std::fs::read(&out).unwrap(),
            reference,
            "{extra:?} output differs"
        );
    }
}

#[test]
fn mono_input_is_duplicated_to_stereo() {
    let samples: Vec<i16> = vec![-32768, -16384, 0, 16384, 32767];
    let input = tmp_dir().join("mono_in.wav");
    std::fs::write(&input, pcm16_wav(1, 44_100, &samples)).unwrap();
    let out = tmp_dir().join("mono_out.wav");
    let output = run(&[
        "--in",
        input.to_str().unwrap(),
        "--out",
        out.to_str().unwrap(),
        "--bypass",
    ]);
    assert!(output.status.success());
    let w = read_wav_file(&out).unwrap();
    assert_eq!(w.sample_rate, 44_100);
    assert_eq!(w.frames, samples.len());
    for (i, &v) in samples.iter().enumerate() {
        let e = v as f32 / 32768.0;
        assert_eq!(w.samples[2 * i], e);
        assert_eq!(w.samples[2 * i + 1], e);
    }
}

#[test]
fn active_render_produces_exact_length_float32_output() {
    let (input, frames) = write_input("active_in.wav");
    let n_in = frames.len() / 2;
    let dir = tmp_dir();
    let out = dir.join("active_out.wav");
    let output = run(&[
        "--in",
        input.to_str().unwrap(),
        "--out",
        out.to_str().unwrap(),
        "--tempo",
        "1.25",
        "--pitch",
        "0",
        "--stats",
    ]);
    assert!(
        output.status.success(),
        "exit {:?} stderr {}",
        output.status.code(),
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).unwrap();
    let stats = stdout.trim();
    let expected = (n_in as f64 / 1.25).round() as usize;
    assert!(
        stats.starts_with(&format!(
            "in={n_in} out={expected} expected={expected} trimmed=1024 "
        )),
        "stats line: {stats}"
    );
    assert!(stats.contains("onsets=") && stats.contains("wall_ms=") && stats.contains("peak="));
    let w = read_wav_file(&out).unwrap();
    assert_eq!(w.sample_rate, 48_000);
    assert_eq!(w.frames, expected);
    assert!(w.samples.iter().all(|s| s.is_finite()));
}

#[test]
fn usage_errors_exit_two() {
    let dir = tmp_dir();
    let missing = run(&["--out", dir.join("x.wav").to_str().unwrap()]);
    assert_eq!(missing.status.code(), Some(2));
    let unknown = run(&["--nope"]);
    assert_eq!(unknown.status.code(), Some(2));
    let (input, _) = write_input("usage_in.wav");
    let out = dir.join("usage_out.wav");
    let bad_chunk = run(&[
        "--in",
        input.to_str().unwrap(),
        "--out",
        out.to_str().unwrap(),
        "--chunk",
        "32",
    ]);
    assert_eq!(bad_chunk.status.code(), Some(2));
    let both = run(&[
        "--in",
        input.to_str().unwrap(),
        "--out",
        out.to_str().unwrap(),
        "--raw",
        "--exact",
    ]);
    assert_eq!(both.status.code(), Some(2));
    let bad_fft = run(&[
        "--in",
        input.to_str().unwrap(),
        "--out",
        out.to_str().unwrap(),
        "--fft",
        "500",
    ]);
    assert_eq!(bad_fft.status.code(), Some(2));
    let help = run(&["--help"]);
    assert!(help.status.success());
    assert!(String::from_utf8_lossy(&help.stdout).contains("--bypass"));
}

#[test]
fn f32_input_round_trips_through_the_cli() {
    let dir = tmp_dir();
    let input = dir.join("f32_in.wav");
    let out = dir.join("f32_out.wav");
    let samples: Vec<f32> = (0..200).map(|i| ((i as f32) * 0.37).sin() * 0.6).collect();
    write_wav_f32_stereo(&input, 96_000, &samples).unwrap();
    let output = run(&[
        "--in",
        input.to_str().unwrap(),
        "--out",
        out.to_str().unwrap(),
        "--bypass",
        "--stats",
    ]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).starts_with("in=100 out=100 expected=100"));
    let w = read_wav_file(&out).unwrap();
    assert_eq!(w.sample_rate, 96_000);
    assert_eq!(w.frames, 100);
    for (a, b) in w.samples.iter().zip(&samples) {
        assert_eq!(a.to_bits(), b.to_bits());
    }
}

#[test]
fn t16_active_render_flags_chunking_and_raw() {
    let (input, frames) = write_input("t16_in.wav");
    let n_in = frames.len() / 2;
    let dir = tmp_dir();
    let base = dir.join("t16_base.wav");
    let output = run(&[
        "--in",
        input.to_str().unwrap(),
        "--out",
        base.to_str().unwrap(),
        "--pitch",
        "3",
        "--tempo",
        "0.8",
        "--stats",
    ]);
    assert!(
        output.status.success(),
        "exit {:?} stderr {}",
        output.status.code(),
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).unwrap();
    let stats = stdout.trim();
    let expected = (n_in as f64 / 0.8).round() as usize;
    assert!(
        stats.starts_with(&format!("in={n_in} out={expected} expected={expected} ")),
        "stats line: {stats}"
    );
    let fields: Vec<&str> = stats.split_whitespace().collect();
    for key in [
        "in=",
        "out=",
        "expected=",
        "trimmed=",
        "frames=",
        "onsets=",
        "wall_ms=",
        "rtf=",
        "peak=",
    ] {
        assert!(
            fields.iter().any(|f| f.starts_with(key)),
            "stats line missing {key}: {stats}"
        );
    }
    let reference = std::fs::read(&base).unwrap();
    let w = read_wav_file(&base).unwrap();
    assert_eq!(w.sample_rate, 48_000);
    assert_eq!(w.frames, expected);
    assert!(w.samples.iter().all(|s| s.is_finite()));

    // --chunk 64 must give byte-identical output to the default chunk size.
    let chunked = dir.join("t16_chunk64.wav");
    let output = run(&[
        "--in",
        input.to_str().unwrap(),
        "--out",
        chunked.to_str().unwrap(),
        "--pitch",
        "3",
        "--tempo",
        "0.8",
        "--chunk",
        "64",
        "--exact",
    ]);
    assert!(output.status.success());
    assert_eq!(
        std::fs::read(&chunked).unwrap(),
        reference,
        "--chunk 64 output differs from default"
    );

    // --raw emits the full stream including ramp and drain tail.
    let raw_out = dir.join("t16_raw.wav");
    let output = run(&[
        "--in",
        input.to_str().unwrap(),
        "--out",
        raw_out.to_str().unwrap(),
        "--pitch",
        "3",
        "--tempo",
        "0.8",
        "--raw",
        "--stats",
    ]);
    assert!(output.status.success());
    let raw_stats = String::from_utf8(output.stdout).unwrap();
    let raw_frames: usize = raw_stats
        .split_whitespace()
        .find_map(|f| f.strip_prefix("out="))
        .unwrap()
        .parse()
        .unwrap();
    let raw_w = read_wav_file(&raw_out).unwrap();
    assert_eq!(raw_w.frames, raw_frames);
    assert!(
        raw_frames > expected,
        "--raw must not truncate: {raw_frames} vs {expected}"
    );
    assert!(raw_w.samples.iter().all(|s| s.is_finite()));

    // --no-freeze, --beta and --fft are accepted and render.
    let opt_out = dir.join("t16_opts.wav");
    let output = run(&[
        "--in",
        input.to_str().unwrap(),
        "--out",
        opt_out.to_str().unwrap(),
        "--tempo",
        "1.25",
        "--no-freeze",
        "--beta",
        "0.8",
        "--fft",
        "1024",
        "--stats",
    ]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let opt_w = read_wav_file(&opt_out).unwrap();
    assert_eq!(opt_w.frames, (n_in as f64 / 1.25).round() as usize);
}

#[test]
fn transient_mode_flags_and_stats_line() {
    let dir = tmp_dir();
    let input = dir.join("transients_in.wav");
    // 1 s with impulse clicks + a 440 Hz bed
    let frames = 48_000usize;
    let mut samples = vec![0i16; 2 * frames];
    for i in 0..frames {
        let v = ((i as f32 * 2.0 * std::f32::consts::PI * 440.0 / 48_000.0).sin() * 2000.0) as i16;
        samples[2 * i] = v;
        samples[2 * i + 1] = v;
    }
    for k in 0..10 {
        let idx = ((0.05 + 0.1 * k as f64) * 48_000.0) as usize;
        samples[2 * idx] = 30_000;
        samples[2 * idx + 1] = 30_000;
    }
    std::fs::write(&input, pcm16_wav(2, 48_000, &samples)).unwrap();
    let expected = (frames as f64 / 0.5).round() as usize;
    for (flag, mode_name, strips_min) in [
        (&["--transients", "td"][..], "td", 1usize),
        (&["--transients", "freeze"][..], "freeze", 0),
        (&["--transients", "off"][..], "off", 0),
        (&["--no-freeze"][..], "off", 0),
        (&["--transients", "hps"][..], "hps", 0),
        (&["--transients", "hps-fix"][..], "hps-fix", 0),
        (&["--transients", "rtpghi"][..], "rtpghi", 0),
    ] {
        let out = dir.join(format!("transients_out_{mode_name}.wav"));
        let mut args = vec![
            "--in",
            input.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
            "--tempo",
            "0.5",
            "--stats",
        ];
        args.extend_from_slice(flag);
        let output = run(&args);
        assert!(
            output.status.success(),
            "{flag:?}: exit {:?} stderr {}",
            output.status.code(),
            String::from_utf8_lossy(&output.stderr)
        );
        let stats = String::from_utf8(output.stdout).unwrap();
        let stats = stats.trim();
        assert!(
            stats.contains(&format!("mode={mode_name}")),
            "{flag:?}: stats line missing mode: {stats}"
        );
        let strips: usize = stats
            .split_whitespace()
            .find_map(|f| f.strip_prefix("strips="))
            .unwrap_or_else(|| panic!("missing strips= in {stats}"))
            .parse()
            .unwrap();
        assert!(
            strips >= strips_min,
            "{flag:?}: strips={strips} expected >= {strips_min}"
        );
        assert!(
            stats.contains(&format!("out={expected} ")),
            "{flag:?}: {stats}"
        );
        if mode_name == "hps" || mode_name == "hps-fix" {
            let frames: u64 = stats
                .split_whitespace()
                .find_map(|f| f.strip_prefix("hps_frames="))
                .unwrap_or_else(|| panic!("missing hps_frames= in {stats}"))
                .parse()
                .unwrap();
            assert!(frames > 0, "hps_frames={frames} in {stats}");
        }
    }
    let bad = run(&[
        "--in",
        input.to_str().unwrap(),
        "--out",
        dir.join("transients_bad.wav").to_str().unwrap(),
        "--transients",
        "nope",
    ]);
    assert_eq!(bad.status.code(), Some(2));
    let help = run(&["--help"]);
    assert!(String::from_utf8_lossy(&help.stdout).contains("--transients"));
    assert!(String::from_utf8_lossy(&help.stdout).contains("hps"));
    assert!(String::from_utf8_lossy(&help.stdout).contains("hps-fix"));
    assert!(String::from_utf8_lossy(&help.stdout).contains("rtpghi"));
    // rtpghi runs the vocoder: its stats line reports frames (frames_synthesised) > 0 and the
    // exact output length, and it must not emit HPS/TD counters (separate path, no grains).
    let out = dir.join("transients_out_rtpghi_check.wav");
    let output = run(&[
        "--in",
        input.to_str().unwrap(),
        "--out",
        out.to_str().unwrap(),
        "--tempo",
        "0.5",
        "--transients",
        "rtpghi",
        "--stats",
    ]);
    assert!(output.status.success());
    let stats = String::from_utf8(output.stdout).unwrap();
    let stats = stats.trim();
    assert!(stats.contains("mode=rtpghi"), "{stats}");
    assert!(stats.contains(&format!("out={expected} ")), "{stats}");
    assert!(
        !stats.contains("hps_frames="),
        "rtpghi reported HPS counters: {stats}"
    );
    let frames: u64 = stats
        .split_whitespace()
        .find_map(|f| f.strip_prefix("frames="))
        .unwrap()
        .parse()
        .unwrap();
    assert!(frames > 0, "frames={frames} in {stats}");
}

#[test]
fn mono_input_renders_active() {
    let samples: Vec<i16> = (0..2000)
        .map(|i| ((i as f32 * 0.09).sin() * 20000.0) as i16)
        .collect();
    let input = tmp_dir().join("mono_active_in.wav");
    std::fs::write(&input, pcm16_wav(1, 48_000, &samples)).unwrap();
    let out = tmp_dir().join("mono_active_out.wav");
    let output = run(&[
        "--in",
        input.to_str().unwrap(),
        "--out",
        out.to_str().unwrap(),
        "--tempo",
        "1.25",
        "--stats",
    ]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let w = read_wav_file(&out).unwrap();
    assert_eq!(w.sample_rate, 48_000);
    assert_eq!(w.frames, (samples.len() as f64 / 1.25).round() as usize);
    // Mono input is duplicated to both channels; the active path keeps them equal.
    for p in w.samples.chunks_exact(2) {
        assert_eq!(p[0].to_bits(), p[1].to_bits());
    }
}

/// α = 0.25 (pitch −12, tempo 2) impulse through the CLI: the TD segment must render the
/// impulse on the mapped output time (previously the segment resumed before its content map
/// reached the transient and the impulse vanished).
#[test]
fn low_alpha_impulse_cli_exact_and_raw() {
    let dir = tmp_dir();
    let frames = 48_000usize;
    let t0 = 24_000usize;
    let mut samples = vec![0i16; 2 * frames];
    samples[2 * t0] = 29_491;
    samples[2 * t0 + 1] = 29_491;
    let input = dir.join("low_alpha_in.wav");
    std::fs::write(&input, pcm16_wav(2, 48_000, &samples)).unwrap();
    let expected = frames / 2; // tempo 2
    for fft in ["512", "2048", "4096"] {
        let out = dir.join(format!("low_alpha_out_{fft}.wav"));
        let stats = run(&[
            "--in",
            input.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
            "--pitch",
            "-12",
            "--tempo",
            "2",
            "--fft",
            fft,
            "--stats",
        ]);
        assert!(
            stats.status.success(),
            "exit {:?} stderr {}",
            stats.status.code(),
            String::from_utf8_lossy(&stats.stderr)
        );
        let line = String::from_utf8(stats.stdout).unwrap();
        let line = line.trim().to_string();
        let strips: usize = line
            .split_whitespace()
            .find_map(|f| f.strip_prefix("strips="))
            .unwrap_or_else(|| panic!("missing strips= in {line}"))
            .parse()
            .unwrap();
        assert!(strips >= 1, "fft {fft}: {line}");
        assert!(line.contains(&format!("out={expected} ")), "{line}");
        let w = read_wav_file(&out).unwrap();
        assert_eq!(w.frames, expected, "fft {fft}");
        let centre = (t0 as f64 / 2.0) as usize;
        let lo = centre - 240;
        let hi = centre + 240;
        let peak = w.samples[2 * lo..2 * hi]
            .iter()
            .fold(0.0f32, |m, v| m.max(v.abs()));
        println!("CLI low-alpha fft={fft}: peak={peak:.3} {line}");
        assert!(peak >= 0.04, "fft {fft}: impulse vanished (peak {peak})");

        let raw_out = dir.join(format!("low_alpha_raw_{fft}.wav"));
        let raw = run(&[
            "--in",
            input.to_str().unwrap(),
            "--out",
            raw_out.to_str().unwrap(),
            "--pitch",
            "-12",
            "--tempo",
            "2",
            "--fft",
            fft,
            "--raw",
            "--stats",
        ]);
        assert!(raw.status.success(), "raw exit {:?}", raw.status.code());
        let rw = read_wav_file(&raw_out).unwrap();
        assert!(
            rw.frames > expected,
            "fft {fft}: raw output {} not longer than exact {expected}",
            rw.frames
        );
    }
}

//! Offline dual-resolution harmonic-core falsification tests (doc 12 §7; slice doc 17).
//!
//! M1 close partials, M2 crossover sweep (the decisive coherence gate), M4 sustained material,
//! plus essential finite/length/alignment coverage and the prior-mode bit-identity guard.
//! No M0/M3/M5–M11 implementation, no streaming gate, no live engine mode.

mod common;

use std::f64::consts::TAU;

use common::*;
use soundapp_stretch::hps_mr_offline::{
    render_hps_mr_offline_exact, render_hps_mr_offline_raw, OfflineHpsMrConfig,
};
use soundapp_stretch::fft::RealFft;
use soundapp_stretch::{Config, Params, StretchEngine, TransientMode};

fn tempo_from_alpha(alpha: f64) -> f32 {
    (1.0 / alpha) as f32
}

fn mode_engine(tempo: f32, mode: TransientMode) -> StretchEngine {
    let mut cfg = Config::new(RATE);
    cfg.fft_size = 0;
    cfg.auto_bypass = false;
    cfg.transient_mode = mode;
    let mut e = StretchEngine::new(cfg);
    e.set_params(Params {
        pitch_semitones: 0.0,
        tempo_ratio: tempo,
    });
    e
}

/// HPS v2 exact render, trimmed as `stretch-render` does: drop `latency_output_frames()` and
/// force `round(L / tempo)` frames.
fn render_v2(input: &[f32], tempo: f32) -> Vec<f32> {
    let mut e = mode_engine(tempo, TransientMode::Hps);
    let raw = run_engine(&mut e, input, 4096, 1024);
    let lag = e.latency_output_frames();
    let expected = ((input.len() / 2) as f64 / tempo as f64).round() as usize;
    exact_trim(&raw, lag, expected)
}

fn render_mr(input: &[f32], tempo: f32) -> Vec<f32> {
    let cfg = OfflineHpsMrConfig::new(RATE);
    render_hps_mr_offline_exact(
        input,
        cfg,
        Params {
            pitch_semitones: 0.0,
            tempo_ratio: tempo,
        },
    )
}

fn finite(x: &[f32], what: &str) {
    assert!(x.iter().all(|v| v.is_finite()), "{what}: non-finite sample");
}

fn db(v: f64) -> f64 {
    20.0 * v.max(1e-30).log10()
}

fn steady_tones(frames: usize, list: &[(f64, f64)]) -> Vec<f32> {
    let mut sig = vec![0.0f32; frames];
    for i in 0..frames {
        let t = i as f64 / RATE as f64;
        let mut v = 0.0f64;
        for &(f, a) in list {
            v += a * (TAU * f * t + 0.3 * f).sin();
        }
        sig[i] = v as f32;
    }
    stereo_from_mono(&sig)
}

fn middle_half(x: &[f64]) -> &[f64] {
    let n = x.len();
    &x[n / 4..3 * n / 4]
}

fn peak_hz(seg: &[f64], expected: f64, half_width_hz: f64) -> f64 {
    dft_peak_hz(seg, RATE, expected - half_width_hz, expected + half_width_hz)
}

/// 4-term Blackman-Harris spectrum (`-92 dB` sidelobes), amplitude-calibrated: a sinusoid of
/// amplitude `A` at an exact bin reads `A` at its peak.
struct BhSpectrum {
    amps: Vec<f64>,
    bin_hz: f64,
}

fn bh_spectrum(x: &[f64], rate: u32) -> BhSpectrum {
    let len = x.len();
    let mut n_fft = 1usize;
    while n_fft < len * 2 {
        n_fft <<= 1;
    }
    let mut fft = RealFft::new(n_fft);
    let mut re = vec![0.0f32; n_fft];
    let mut im = vec![0.0f32; n_fft];
    let (a0, a1, a2, a3) = (0.35875f64, 0.48829, 0.14128, 0.01168);
    let mut wsum = 0.0f64;
    for i in 0..len {
        let ph = TAU * i as f64 / len as f64;
        let w = a0 - a1 * ph.cos() + a2 * (2.0 * ph).cos() - a3 * (3.0 * ph).cos();
        wsum += w;
        re[i] = (x[i] * w) as f32;
    }
    fft.forward(&mut re, &mut im);
    let half = n_fft / 2;
    let mut amps = vec![0.0f64; half + 1];
    for k in 0..=half {
        let m = ((re[k] as f64).powi(2) + (im[k] as f64).powi(2)).sqrt();
        amps[k] = 2.0 * m / wsum;
    }
    BhSpectrum {
        amps,
        bin_hz: rate as f64 / n_fft as f64,
    }
}

fn bh_peak(spec: &BhSpectrum, f_lo: f64, f_hi: f64) -> (f64, f64) {
    let k_lo = ((f_lo / spec.bin_hz).floor().max(1.0)) as usize;
    let k_hi = ((f_hi / spec.bin_hz).ceil() as usize).min(spec.amps.len() - 2);
    let mut best = k_lo;
    let mut best_a = -1.0;
    for k in k_lo..=k_hi {
        if spec.amps[k] > best_a {
            best_a = spec.amps[k];
            best = k;
        }
    }
    let la = spec.amps[best - 1].max(1e-30).ln();
    let lb = spec.amps[best].max(1e-30).ln();
    let lc = spec.amps[best + 1].max(1e-30).ln();
    let denom = la - 2.0 * lb + lc;
    let delta = if denom.abs() > 1e-30 {
        0.5 * (la - lc) / denom
    } else {
        0.0
    };
    ((best as f64 + delta) * spec.bin_hz, best_a)
}

/// Max spurious spectral amplitude outside `±excl_hz` of every driven partial (and away from DC
/// and Nyquist), relative to the strongest driven partial amplitude.
fn max_sideband_dbc(seg: &[f64], rate: u32, partials: &[f64], excl_hz: f64) -> f64 {
    let spec = bh_spectrum(seg, rate);
    let mut ref_amp = 0.0f64;
    for &f in partials {
        let (_, a) = bh_peak(&spec, f - 5.0, f + 5.0);
        ref_amp = ref_amp.max(a);
    }
    let mut max_spur = 0.0f64;
    let hi_hz = rate as f64 / 2.0 - 20.0;
    for (k, &a) in spec.amps.iter().enumerate() {
        let f = k as f64 * spec.bin_hz;
        if f < 20.0 || f > hi_hz {
            continue;
        }
        if partials.iter().any(|&fp| (f - fp).abs() <= excl_hz) {
            continue;
        }
        if a > max_spur {
            max_spur = a;
        }
    }
    20.0 * (max_spur / ref_amp.max(1e-30)).log10()
}

fn biquad(x: &[f64], rate: f64, f0: f64, q: f64, highpass: bool) -> Vec<f64> {
    let w0 = TAU * f0 / rate;
    let alpha = w0.sin() / (2.0 * q);
    let cw = w0.cos();
    let (b0, b1, b2, a0, a1, a2) = if highpass {
        (
            (1.0 + cw) / 2.0,
            -(1.0 + cw),
            (1.0 + cw) / 2.0,
            1.0 + alpha,
            -2.0 * cw,
            1.0 - alpha,
        )
    } else {
        (
            (1.0 - cw) / 2.0,
            1.0 - cw,
            (1.0 - cw) / 2.0,
            1.0 + alpha,
            -2.0 * cw,
            1.0 - alpha,
        )
    };
    let (b0, b1, b2, a1, a2) = (b0 / a0, b1 / a0, b2 / a0, a1 / a0, a2 / a0);
    let mut out = vec![0.0f64; x.len()];
    let (mut x1, mut x2, mut y1, mut y2) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
    for (i, &v) in x.iter().enumerate() {
        let y = b0 * v + b1 * x1 + b2 * x2 - a1 * y1 - a2 * y2;
        out[i] = y;
        x2 = x1;
        x1 = v;
        y2 = y1;
        y1 = y;
    }
    out
}

/// 5–50 Hz envelope modulation depth (dB re mean envelope): 4 ms moving RMS envelope, middle
/// half of the output, zero-mean, 2nd-order Butterworth HP 5 Hz + LP 50 Hz, band RMS / mean.
fn envelope_mod_5_50_db(x: &[f64], rate: u32) -> f64 {
    let n = x.len();
    if n < 2 * (rate as usize) / 100 {
        return -200.0;
    }
    let win = ((rate as f64 * 0.004).round() as usize).max(1);
    let env = moving_rms(x, win);
    let start = n / 4;
    let end = 3 * n / 4;
    let mean = env[start..end].iter().sum::<f64>() / (end - start) as f64;
    if mean <= 1e-12 {
        return -200.0;
    }
    let z: Vec<f64> = env.iter().map(|v| v - mean).collect();
    let hp = biquad(&z, rate as f64, 5.0, std::f64::consts::FRAC_1_SQRT_2, true);
    let bp = biquad(&hp, rate as f64, 50.0, std::f64::consts::FRAC_1_SQRT_2, false);
    let sigma = (bp[start..end].iter().map(|v| v * v).sum::<f64>() / (end - start) as f64).sqrt();
    20.0 * (sigma / mean).log10()
}

/// Brick-wall FFT band-pass around `f0 ± half_bw` (zero-padded to a power of two, first `len`
/// samples returned). Used to isolate one partial before measuring its own envelope modulation.
fn bandpass(x: &[f64], rate: u32, f0: f64, half_bw: f64) -> Vec<f64> {
    let len = x.len();
    let mut n_fft = 1usize;
    while n_fft < len * 2 {
        n_fft <<= 1;
    }
    let mut fft = RealFft::new(n_fft);
    let mut re = vec![0.0f32; n_fft];
    let mut im = vec![0.0f32; n_fft];
    for i in 0..len {
        re[i] = x[i] as f32;
    }
    fft.forward(&mut re, &mut im);
    let half = n_fft / 2;
    let bin_hz = rate as f64 / n_fft as f64;
    for k in 0..=half {
        let f = k as f64 * bin_hz;
        if (f - f0).abs() > half_bw {
            re[k] = 0.0;
            im[k] = 0.0;
            let mk = n_fft - k;
            if mk < n_fft {
                re[mk] = 0.0;
                im[mk] = 0.0;
            }
        }
    }
    fft.inverse(&mut re, &mut im);
    re[..len].iter().map(|&v| v as f64).collect()
}

fn partial_am_db(x: &[f64], rate: u32, f0: f64, half_bw: f64) -> f64 {
    let iso = bandpass(x, rate, f0, half_bw);
    envelope_mod_5_50_db(&iso, rate)
}

/// M1-style close-partial measurement on the middle half of an output: partial amplitudes,
/// mid-spur relative to the weaker partial, cents errors, and 5–50 Hz AM depths. The full
/// two-partial signal carries the intended beat at `f2 - f1`; the artifact-AM gate is measured
/// per isolated partial (±18 Hz) so the input beat itself does not count as distortion.
struct ClosePartialMetrics {
    spur_dbc: f64,
    cents: [f64; 2],
    am_full_db: f64,
    am_partials_db: [f64; 2],
}

fn close_partial_metrics(out: &[f32], f1: f64, f2: f64) -> ClosePartialMetrics {
    let m = mono(out);
    let seg = middle_half(&m);
    let a1 = dft_amp(seg, RATE, f1);
    let a2 = dft_amp(seg, RATE, f2);
    let mid_lo = f1 + 8.0;
    let mid_hi = f2 - 8.0;
    let spec = bh_spectrum(seg, RATE);
    let mut spur = 0.0f64;
    let k_lo = (mid_lo / spec.bin_hz).ceil() as usize;
    let k_hi = (mid_hi / spec.bin_hz).floor() as usize;
    for &a in &spec.amps[k_lo..=k_hi] {
        spur = spur.max(a);
    }
    let ref_amp = a1.min(a2);
    let spur_dbc = db(spur / ref_amp.max(1e-30));
    let c1 = cents_error(peak_hz(seg, f1, 12.0), f1);
    let c2 = cents_error(peak_hz(seg, f2, 12.0), f2);
    ClosePartialMetrics {
        spur_dbc,
        cents: [c1, c2],
        am_full_db: envelope_mod_5_50_db(&m, RATE),
        am_partials_db: [
            partial_am_db(&m, RATE, f1, 18.0),
            partial_am_db(&m, RATE, f2, 18.0),
        ],
    }
}

fn fnv1a(out: &[f32]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for v in out {
        for b in v.to_bits().to_le_bytes() {
            h ^= b as u64;
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    h
}

fn mixed_digest_input(frames: usize, seed: u64) -> Vec<f32> {
    let mut sig = vec![0.0f32; frames];
    for i in 0..frames {
        let t = i as f64 / RATE as f64;
        sig[i] = (0.12 * (TAU * 330.0 * t).sin() + 0.08 * (TAU * 990.0 * t).sin()) as f32;
    }
    let mut st = seed;
    for v in sig.iter_mut() {
        *v += 0.05 * lcg(&mut st);
    }
    for k in 0..8 {
        let idx = ((0.07 + 0.1 * k as f64) * RATE as f64) as usize;
        if idx < frames {
            sig[idx] += 0.6;
        }
    }
    stereo_from_mono(&sig)
}

/// Essential coverage: finite output, exact `round(L/tempo)` length, expected alignment (an
/// impulse-train / sine latency check), empty/short input sanity, chunk independence of the
/// offline render.
#[test]
fn essential_finite_length_alignment() {
    for &tempo in &[2.0f32, 1.25, 0.8, 0.5] {
        let frames = (1.5 * RATE as f64) as usize;
        let input = steady_tones(frames, &[(440.0, 0.25)]);
        let out = render_mr(&input, tempo);
        finite(&out, "essential");
        let expected = (frames as f64 / tempo as f64).round() as usize;
        assert_eq!(out.len() / 2, expected, "tempo {tempo}: exact length");

        let cfg = OfflineHpsMrConfig::new(RATE);
        let params = Params {
            pitch_semitones: 0.0,
            tempo_ratio: tempo,
        };
        let r = render_hps_mr_offline_raw(&input, cfg, params);
        finite(&r.raw, "essential raw");
        assert_eq!(r.expected_frames, expected);
        assert_eq!(r.lag_frames, 1024, "pitch 0 alignment delay is N/2");
        assert!(
            r.raw.len() / 2 >= r.lag_frames + expected,
            "raw stream shorter than lag + expected"
        );
    }

    // Alignment: a 1 kHz tone starts at 0.2 s; after trim the phase at the expected output
    // offset should match the input content (time map u = alpha*x + N/2, D = N/2).
    let frames = (1.0 * RATE as f64) as usize;
    let mut sig = vec![0.0f32; frames];
    let t0 = (0.2 * RATE as f64) as usize;
    for i in t0..frames {
        sig[i] = (0.3 * (TAU * 1000.0 * (i - t0) as f64 / RATE as f64).sin()) as f32;
    }
    let input = stereo_from_mono(&sig);
    for &tempo in &[2.0f32, 1.25, 0.8] {
        let out = render_mr(&input, tempo);
        let m = mono(&out);
        // First sample genuinely above the steady amplitude should be within a few ms of t0/tempo.
        let expected = (t0 as f64 / tempo as f64) as usize;
        let peak = m.iter().map(|v| v.abs()).fold(0.0f64, f64::max);
        let thresh = 0.25 * peak;
        let first = m
            .iter()
            .position(|&v| v.abs() > thresh)
            .expect("tone onset present");
        let err_ms = (first as f64 - expected as f64) * 1000.0 / RATE as f64;
        println!("ESS align tempo={tempo} first={first} expected={expected} err={err_ms:+.2} ms");
        assert!(
            err_ms.abs() <= 25.0,
            "tempo {tempo}: alignment error {err_ms:+.2} ms"
        );
    }

    // Empty and very short inputs: exact length and finite.
    let cfg = OfflineHpsMrConfig::new(RATE);
    let p = Params {
        pitch_semitones: 0.0,
        tempo_ratio: 0.8,
    };
    assert!(render_hps_mr_offline_exact(&[], cfg, p).is_empty());
    for len in [1usize, 17, 100] {
        let input = vec![0.1f32; 2 * len];
        let out = render_hps_mr_offline_exact(&input, cfg, p);
        finite(&out, "short");
        assert_eq!(out.len() / 2, (len as f64 / 0.8).round() as usize);
    }

    // Offline render is a pure function of the whole input (repeat -> bit-identical).
    let input = mixed_digest_input((0.8 * RATE as f64) as usize, 0xfeed_beef);
    assert_eq!(render_mr(&input, 0.8), render_mr(&input, 0.8));
}

/// M1: close partials (180+225 Hz and 300+345 Hz, 45 Hz apart) must be resolved by the 2N low
/// band: inter-partial spur at least 12 dB lower than HPS v2, each partial within ±2 cents,
/// 5–50 Hz AM depth not worse than v2.
#[test]
fn m1_close_partials_resolution() {
    let frames = (4.0 * RATE as f64) as usize;
    let mut failures: Vec<String> = Vec::new();
    for &(f1, f2) in &[(180.0f64, 225.0f64), (300.0f64, 345.0f64)] {
        let input = steady_tones(frames, &[(f1, 0.15), (f2, 0.15)]);
        let in_m = mono(&input);
        let in_am = close_partial_metrics(&input, f1, f2);
        println!(
            "M1 input {f1:.0}+{f2:.0}: full AM {:.2} dB, isolated partial AM {:.2}/{:.2} dB",
            in_am.am_full_db, in_am.am_partials_db[0], in_am.am_partials_db[1]
        );
        let _ = in_m;
        for &alpha in &[0.5f64, 0.8, 1.25] {
            let tempo = tempo_from_alpha(alpha);
            let out_v2 = render_v2(&input, tempo);
            let out_mr = render_mr(&input, tempo);
            finite(&out_v2, "M1 v2");
            finite(&out_mr, "M1 mr");
            let mv2 = close_partial_metrics(&out_v2, f1, f2);
            let mmr = close_partial_metrics(&out_mr, f1, f2);
            let drop = mv2.spur_dbc - mmr.spur_dbc;
            let am_max_v2 = mv2.am_partials_db[0].max(mv2.am_partials_db[1]);
            let am_max_mr = mmr.am_partials_db[0].max(mmr.am_partials_db[1]);
            println!(
                "M1 {f1:.0}+{f2:.0} alpha={alpha:.2} tempo={tempo:.4}: spur v2={:+.2} dBc mr={:+.2} dBc (drop {drop:+.2} dB) | cents v2 {:+.3}/{:+.3} mr {:+.3}/{:+.3} | full AM v2 {:.2} mr {:.2} | partial AM v2 {:.2}/{:.2} mr {:.2}/{:.2}",
                mv2.spur_dbc, mmr.spur_dbc, mv2.cents[0], mv2.cents[1], mmr.cents[0], mmr.cents[1],
                mv2.am_full_db, mmr.am_full_db,
                mv2.am_partials_db[0], mv2.am_partials_db[1],
                mmr.am_partials_db[0], mmr.am_partials_db[1],
            );
            if drop < 12.0 {
                failures.push(format!(
                    "M1 {f1:.0}+{f2:.0} alpha={alpha}: spur drop {drop:+.2} dB < 12 dB"
                ));
            }
            if mmr.cents[0].abs() > 2.0 || mmr.cents[1].abs() > 2.0 {
                failures.push(format!(
                    "M1 {f1:.0}+{f2:.0} alpha={alpha}: partial cents {:+.3}/{:+.3} outside ±2",
                    mmr.cents[0], mmr.cents[1]
                ));
            }
            if am_max_mr > am_max_v2 {
                failures.push(format!(
                    "M1 {f1:.0}+{f2:.0} alpha={alpha}: isolated-partial AM {am_max_mr:.2} dB worse than v2 {am_max_v2:.2} dB"
                ));
            }
        }
    }
    assert!(failures.is_empty(), "M1 failures:\n{}", failures.join("\n"));
}

fn biquad_bp(x: &[f64], rate: f64, f0: f64, q: f64) -> Vec<f64> {
    let w0 = TAU * f0 / rate;
    let alpha = w0.sin() / (2.0 * q);
    let cw = w0.cos();
    let a0 = 1.0 + alpha;
    let (b0, b1, b2) = (alpha / a0, 0.0, -alpha / a0);
    let (a1, a2) = (-2.0 * cw / a0, (1.0 - alpha) / a0);
    let mut out = vec![0.0f64; x.len()];
    let (mut x1, mut x2, mut y1, mut y2) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
    for (i, &v) in x.iter().enumerate() {
        let y = b0 * v + b1 * x1 + b2 * x2 - a1 * y1 - a2 * y2;
        out[i] = y;
        x2 = x1;
        x1 = v;
        y2 = y1;
        y1 = y;
    }
    out
}

fn middle_quarter(x: &[f64]) -> &[f64] {
    let n = x.len();
    &x[3 * n / 8..5 * n / 8]
}

fn thd_for(seg_half: &[f64], seg_quarter: &[f64], partials: &[f64]) -> f64 {
    if partials.len() > 10 {
        thd_n_db(seg_quarter, RATE, partials)
    } else {
        thd_n_db(seg_half, RATE, partials)
    }
}

/// Onset crossing sample: 25 % of the peak of a moving-RMS envelope inside
/// `[expected - half_ms, expected + half_ms]`.
fn onset_cross(
    x: &[f64],
    rate: u32,
    win_samples: usize,
    expected: f64,
    half_ms: f64,
) -> f64 {
    let env = moving_rms(x, win_samples.max(1));
    let half = (half_ms * rate as f64 / 1000.0) as usize;
    let lo = (expected as isize - half as isize).max(0) as usize;
    let hi = ((expected as isize + half as isize).max(0) as usize).min(env.len().saturating_sub(1));
    assert!(hi > lo, "onset search window empty");
    let peak = env[lo..=hi].iter().cloned().fold(0.0f64, f64::max);
    let thresh = 0.25 * peak;
    for (i, &v) in env.iter().enumerate().take(hi + 1).skip(lo) {
        if v >= thresh {
            return i as f64;
        }
    }
    lo as f64
}

/// Onset error in ms: output onset vs input-reference onset mapped to output time.
/// Both envelopes use the same output-domain smoothing width (10 ms): `win_out` output
/// samples, `win_in = round(win_out * tempo)` input samples.
fn onset_error_ms(
    out: &[f64],
    input: &[f64],
    tempo: f32,
    t0_input: f64,
) -> (f64, f64, f64) {
    let win_out = (RATE as f64 * 0.010).round() as usize;
    let win_in = ((win_out as f64) * tempo as f64).round().max(1.0) as usize;
    let j_in = onset_cross(input, RATE, win_in, t0_input * RATE as f64, 150.0);
    let expected_out = j_in / tempo as f64;
    let i_out = onset_cross(out, RATE, win_out, expected_out, 150.0);
    let err = (i_out - expected_out) * 1000.0 / RATE as f64;
    (err, j_in, i_out)
}

/// Decay-envelope correlation: moving-RMS envelopes (5 ms output-domain width) over the decay
/// region after onset, `out` vs `input` sampled at the output time map (`input_time = t*tempo`).
fn decay_corr(
    out: &[f64],
    input: &[f64],
    tempo: f32,
    t0_input: f64,
) -> f64 {
    decay_corr_window(out, input, tempo, t0_input, 0.005)
}

fn decay_corr_window(
    out: &[f64],
    input: &[f64],
    tempo: f32,
    t0_input: f64,
    window_s: f64,
) -> f64 {
    let win_out = (RATE as f64 * window_s).round() as usize;
    let win_in = ((win_out as f64) * tempo as f64).round().max(1.0) as usize;
    let env_out = moving_rms(out, win_out);
    let env_in = moving_rms(input, win_in);
    let n = out.len();
    let onset_out = t0_input * RATE as f64 / tempo as f64;
    let start = (onset_out as usize + (0.05 * RATE as f64) as usize).min(n / 2);
    let end = n.saturating_sub((0.05 * RATE as f64) as usize);
    if end <= start + 10 {
        return 0.0;
    }
    let mut xs = Vec::with_capacity(end - start);
    let mut ys = Vec::with_capacity(end - start);
    for i in start..end {
        let j = ((i as f64 * tempo as f64).round() as usize).min(env_in.len() - 1);
        xs.push(env_out[i]);
        ys.push(env_in[j]);
    }
    pearson(&xs, &ys)
}

fn pearson(a: &[f64], b: &[f64]) -> f64 {
    let n = a.len().min(b.len());
    if n < 2 {
        return 0.0;
    }
    let ma = a[..n].iter().sum::<f64>() / n as f64;
    let mb = b[..n].iter().sum::<f64>() / n as f64;
    let (mut ab, mut aa, mut bb) = (0.0f64, 0.0f64, 0.0f64);
    for i in 0..n {
        let (x, y) = (a[i] - ma, b[i] - mb);
        ab += x * y;
        aa += x * x;
        bb += y * y;
    }
    ab / (aa * bb).sqrt().max(1e-30)
}

fn m4_freq_errors(seg: &[f64], check: &[f64], half_search: f64) -> Vec<f64> {
    check
        .iter()
        .map(|&f| cents_error(peak_hz(seg, f, half_search), f))
        .collect()
}

fn check_m4(
    label: &str,
    out: &[f32],
    out_v2: &[f32],
    input: &[f32],
    tempo: f32,
    t0_input: Option<f64>,
    partials: &[f64],
    check_freqs: &[f64],
    freq_search_hz: f64,
    decay: bool,
    failures: &mut Vec<String>,
) {
    let m = mono(out);
    let m_v2 = mono(out_v2);
    let in_m = mono(input);
    let seg = middle_half(&m);
    let seg_v2 = middle_half(&m_v2);
    let seg_q = middle_quarter(&m);
    let seg_q_v2 = middle_quarter(&m_v2);
    let thd_mr = thd_for(seg, seg_q, partials);
    let thd_v2 = thd_for(seg_v2, seg_q_v2, partials);
    let am_mr = envelope_mod_5_50_db(&m, RATE);
    let am_v2 = envelope_mod_5_50_db(&m_v2, RATE);
    let cents_mr = m4_freq_errors(seg, check_freqs, freq_search_hz);
    let cents_v2 = m4_freq_errors(seg_v2, check_freqs, freq_search_hz);
    let max_cents_mr = cents_mr.iter().fold(0.0f64, |a, c| a.max(c.abs()));
    let max_cents_v2 = cents_v2.iter().fold(0.0f64, |a, c| a.max(c.abs()));
    let mut line = format!(
        "M4 {label}: THD+N v2 {thd_v2:+.2} mr {thd_mr:+.2} dB (lim {:+.2}) | AM v2 {am_v2:+.2} mr {am_mr:+.2} dB (lim {:+.2}) | cents max v2 {max_cents_v2:.3} mr {max_cents_mr:.3}",
        thd_v2 + 3.0,
        am_v2 + 1.0
    );
    if thd_mr > thd_v2 + 3.0 {
        failures.push(format!(
            "M4 {label}: THD+N {thd_mr:+.2} dB > Hps {thd_v2:+.2} + 3 dB"
        ));
    }
    if am_mr > am_v2 + 1.0 {
        failures.push(format!(
            "M4 {label}: 5-50 Hz modulation {am_mr:+.2} dB > Hps {am_v2:+.2} + 1 dB"
        ));
    }
    if max_cents_mr > 2.0 {
        failures.push(format!(
            "M4 {label}: partial frequency {max_cents_mr:.3} cents > 2"
        ));
    }
    if let Some(t0) = t0_input {
        let (err, j_in, i_out) = onset_error_ms(&m, &in_m, tempo, t0);
        let (err_v2, _, i_out_v2) = onset_error_ms(&m_v2, &in_m, tempo, t0);
        line.push_str(&format!(
            " | onset err v2 {err_v2:+.2} mr {err:+.2} ms (delta {:+.2}; in_cross {j_in:.0} v2_out {i_out_v2:.0} mr_out {i_out:.0})",
            err - err_v2
        ));
        if err.abs() > 2.0 {
            failures.push(format!(
                "M4 {label}: onset error {err:+.2} ms outside ±2 ms (v2 {err_v2:+.2}, delta {:+.2})",
                err - err_v2
            ));
        }
    }
    if decay {
        let c_mr = decay_corr(&m, &in_m, tempo, t0_input.unwrap_or(0.0));
        let c_v2 = decay_corr(&m_v2, &in_m, tempo, t0_input.unwrap_or(0.0));
        let c_mr20 = decay_corr_window(&m, &in_m, tempo, t0_input.unwrap_or(0.0), 0.020);
        let c_v220 = decay_corr_window(&m_v2, &in_m, tempo, t0_input.unwrap_or(0.0), 0.020);
        let c_mr50 = decay_corr_window(&m, &in_m, tempo, t0_input.unwrap_or(0.0), 0.050);
        let c_v250 = decay_corr_window(&m_v2, &in_m, tempo, t0_input.unwrap_or(0.0), 0.050);
        line.push_str(&format!(
            " | decay corr 5ms v2 {c_v2:.5} mr {c_mr:.5}; 20ms v2 {c_v220:.5} mr {c_mr20:.5}; 50ms v2 {c_v250:.5} mr {c_mr50:.5}"
        ));
        if c_mr < 0.97 {
            failures.push(format!(
                "M4 {label}: decay-envelope correlation {c_mr:.5} < 0.97 (v2 {c_v2:.5})"
            ));
        }
    }
    println!("{line}");
}

fn harmonic_series_signal(frames: usize, t0: f64) -> (Vec<f32>, Vec<f64>) {
    let mut sig = vec![0.0f32; frames];
    let mut parts = Vec::new();
    for k in 1..=30 {
        let mut f = 110.0 * k as f64;
        if k == 5 || k == 12 {
            f *= 1.015;
        }
        parts.push(f);
    }
    let t0_s = t0;
    for i in 0..frames {
        let t = i as f64 / RATE as f64;
        if t < t0_s {
            continue;
        }
        let e = ((t - t0_s) / 0.010).min(1.0);
        let mut v = 0.0f64;
        for (idx, &f) in parts.iter().enumerate() {
            let k = idx + 1;
            v += (0.08 / k as f64) * (TAU * f * t + 0.37 * k as f64).sin();
        }
        sig[i] = (v * e) as f32;
    }
    (stereo_from_mono(&sig), parts)
}

fn strings_chord_signal(frames: usize, t0: f64) -> (Vec<f32>, Vec<f64>) {
    let parts = vec![220.0, 261.63, 329.63, 440.0, 523.25, 659.25];
    let mut sig = vec![0.0f32; frames];
    let fv = 5.0f64;
    let delta = 0.005;
    for i in 0..frames {
        let t = i as f64 / RATE as f64;
        if t < t0 {
            continue;
        }
        let e = ((t - t0) / 0.030).min(1.0);
        let mut v = 0.0f64;
        for &f in &parts {
            let phase = TAU * f * t + (f * delta / fv) * (TAU * fv * t).sin();
            v += 0.07 * phase.sin();
        }
        sig[i] = (v * e) as f32;
    }
    (stereo_from_mono(&sig), parts)
}

fn vowel_signal(frames: usize, t0: f64) -> (Vec<f32>, Vec<f64>) {
    let t0_i = (t0 * RATE as f64) as usize;
    let mut exc = vec![0.0f64; frames];
    let mut noise = vec![0.0f64; frames];
    let mut k = t0_i;
    while k < frames {
        exc[k] += 1.0;
        k += (RATE / 120) as usize;
    }
    let mut st = 0x5151_1234_9876_abcd_u64;
    for j in t0_i..frames {
        noise[j] = 0.03 * lcg(&mut st) as f64;
    }
    let forms = [(730.0, 8.0), (1090.0, 10.0), (2440.0, 12.0)];
    let mut v = vec![0.0f64; frames];
    for &(f, q) in &forms {
        let a = biquad_bp(&exc, RATE as f64, f, q);
        let b = biquad_bp(&noise, RATE as f64, f, q * 0.6);
        for i in 0..frames {
            v[i] += a[i] + 0.5 * b[i];
        }
    }
    let ramp = (0.025 * RATE as f64) as usize;
    for i in 0..frames {
        let e = if i < t0_i {
            0.0
        } else if i < t0_i + ramp {
            (i - t0_i) as f64 / ramp as f64
        } else {
            1.0
        };
        v[i] *= e;
    }
    let peak = v.iter().fold(0.0f64, |m, x| m.max(x.abs()));
    let scale = if peak > 0.0 { 0.5 / peak } else { 1.0 };
    let sig: Vec<f32> = v.iter().map(|&x| (x * scale) as f32).collect();
    let parts: Vec<f64> = (1..=25).map(|k| 120.0 * k as f64).collect();
    (stereo_from_mono(&sig), parts)
}

fn pluck_signal(frames: usize, t0: f64) -> (Vec<f32>, Vec<f64>) {
    let mut sig = vec![0.0f32; frames];
    let parts: Vec<f64> = (1..=8).map(|k| 110.0 * k as f64).collect();
    for i in 0..frames {
        let t = i as f64 / RATE as f64;
        if t < t0 {
            continue;
        }
        let dt = t - t0;
        let e = (dt / 0.002).min(1.0);
        let mut v = 0.0f64;
        for (idx, &f) in parts.iter().enumerate() {
            let k = idx + 1;
            let tau = 0.8 / (1.0 + 0.5 * k as f64);
            v += (0.12 / k as f64) * (-dt / tau).exp() * (TAU * f * dt + 0.2 * k as f64).sin();
        }
        sig[i] = (v * e) as f32;
    }
    (stereo_from_mono(&sig), parts)
}

fn run_m4_cases(
    name: &str,
    input: &[f32],
    partials: &[f64],
    check_freqs: &[f64],
    freq_search_hz: f64,
    t0: Option<f64>,
    decay: bool,
) {
    let mut failures = Vec::new();
    println!(
        "M4 {name} input reference: 5-50 Hz AM {:.2} dB",
        envelope_mod_5_50_db(&mono(input), RATE)
    );
    for &alpha in &[0.5f64, 0.75, 0.8, 1.25] {
        let tempo = tempo_from_alpha(alpha);
        let out_v2 = render_v2(input, tempo);
        let out_mr = render_mr(input, tempo);
        finite(&out_v2, &format!("M4 {name} v2"));
        finite(&out_mr, &format!("M4 {name} mr"));
        check_m4(
            &format!("{name} alpha={alpha:.2} tempo={tempo:.4}"),
            &out_mr,
            &out_v2,
            input,
            tempo,
            t0,
            partials,
            check_freqs,
            freq_search_hz,
            decay,
            &mut failures,
        );
    }
    assert!(
        failures.is_empty(),
        "M4 {name} failures:\n{}",
        failures.join("\n")
    );
}

/// M4 (i): 110 Hz harmonic series (30 partials), two partials detuned 1.5 %.
#[test]
#[ignore = "documented negative gate (harmonic THD+N); see docs/research/time-stretching/17-offline-hpsmr-results.md"]
fn m4_sustained_harmonic_series() {
    let frames = (2.0 * RATE as f64) as usize;
    let t0 = 0.2;
    let (input, parts) = harmonic_series_signal(frames, t0);
    let check = [110.0, 220.0, 330.0, 110.0 * 5.0 * 1.015, 880.0, 110.0 * 12.0 * 1.015, 2200.0];
    run_m4_cases("harmonic", &input, &parts, &check, 12.0, Some(t0), false);
}

/// M4 (ii): 6-partial strings chord with 5 Hz vibrato and a 30 ms attack.
#[test]
#[ignore = "documented negative gate (strings AM/onset); see docs/research/time-stretching/17-offline-hpsmr-results.md"]
fn m4_sustained_strings_chord() {
    let frames = (2.0 * RATE as f64) as usize;
    let t0 = 0.2;
    let (input, parts) = strings_chord_signal(frames, t0);
    let check = [220.0, 261.63, 329.63, 440.0, 523.25, 659.25];
    run_m4_cases("strings", &input, &parts, &check, 10.0, Some(t0), false);
}

/// M4 (iii): 120 Hz pulse-train through 3 formant filters plus breath noise (vowel).
#[test]
#[ignore = "documented negative gate (vowel onset); see docs/research/time-stretching/17-offline-hpsmr-results.md"]
fn m4_vowel() {
    let frames = (2.0 * RATE as f64) as usize;
    let t0 = 0.2;
    let (input, parts) = vowel_signal(frames, t0);
    let check = [360.0, 720.0, 1080.0, 2400.0];
    run_m4_cases("vowel", &input, &parts, &check, 15.0, Some(t0), false);
}

/// M4 (iv): plucked harmonic decay (8 partials of 110 Hz, higher partials faster).
#[test]
#[ignore = "documented negative gate (decay correlation); see docs/research/time-stretching/17-offline-hpsmr-results.md"]
fn m4_plucked_decay() {
    let frames = (2.0 * RATE as f64) as usize;
    let t0 = 0.2;
    let (input, parts) = pluck_signal(frames, t0);
    let check = [110.0, 220.0, 330.0, 440.0, 550.0];
    run_m4_cases("pluck", &input, &parts, &check, 15.0, Some(t0), true);
}

struct CrossoverMetrics {
    cents: Vec<f64>,
    thd_db: f64,
    sideband_dbc: f64,
    am_db: f64,
}

fn crossover_metrics(out: &[f32], partials: &[f64], search_hz: f64) -> CrossoverMetrics {
    let m = mono(out);
    let seg = middle_half(&m);
    let cents = partials
        .iter()
        .map(|&f| cents_error(peak_hz(seg, f, search_hz), f))
        .collect();
    CrossoverMetrics {
        cents,
        thd_db: thd_n_db(seg, RATE, partials),
        sideband_dbc: max_sideband_dbc(seg, RATE, partials, 4.5),
        am_db: envelope_mod_5_50_db(&m, RATE),
    }
}

fn check_m2(
    label: &str,
    v2: &CrossoverMetrics,
    mr: &CrossoverMetrics,
    failures: &mut Vec<String>,
) {
    let max_cents = mr.cents.iter().fold(0.0f64, |a, c| a.max(c.abs()));
    let thd_lim = v2.thd_db + 3.0;
    let am_lim = v2.am_db + 0.5;
    println!(
        "M2 {label}: cents v2 [{}] mr [{}] | THD+N v2 {:+.2} mr {:+.2} dB (lim {:+.2}) | sideband v2 {:+.2} mr {:+.2} dBc | AM v2 {:+.2} mr {:+.2} dB (lim {:+.2})",
        v2.cents.iter().map(|c| format!("{c:+.2}")).collect::<Vec<_>>().join(", "),
        mr.cents.iter().map(|c| format!("{c:+.2}")).collect::<Vec<_>>().join(", "),
        v2.thd_db, mr.thd_db, thd_lim, v2.sideband_dbc, mr.sideband_dbc, v2.am_db, mr.am_db, am_lim,
    );
    if max_cents > 2.0 {
        failures.push(format!("M2 {label}: dominant/partial frequency {max_cents:.2} cents > 2"));
    }
    if mr.thd_db > thd_lim {
        failures.push(format!(
            "M2 {label}: THD+N {:.2} dB > Hps {:.2} + 3 dB",
            mr.thd_db, v2.thd_db
        ));
    }
    if mr.sideband_dbc > -45.0 {
        failures.push(format!(
            "M2 {label}: sideband {:.2} dBc above -45 dBc",
            mr.sideband_dbc
        ));
    }
    if mr.am_db > am_lim {
        failures.push(format!(
            "M2 {label}: 5-50 Hz modulation {:.2} dB > Hps {:.2} + 0.5 dB",
            mr.am_db, v2.am_db
        ));
    }
}

/// M2 (state/step/steady chords): crossover sweep tones around and across the moving valley.
#[test]
fn m2_crossover_sweep_tones() {
    let frames = (2.5 * RATE as f64) as usize;
    let freqs = [500.0f64, 800.0, 1000.0, 1200.0, 1600.0, 2200.0, 3200.0];
    let mut failures: Vec<String> = Vec::new();
    for &alpha in &[0.8f64, 1.25] {
        let tempo = tempo_from_alpha(alpha);
        for &f0 in &freqs {
            let input = steady_tones(frames, &[(f0, 0.15)]);
            let out_v2 = render_v2(&input, tempo);
            let out_mr = render_mr(&input, tempo);
            finite(&out_v2, "M2 tone v2");
            finite(&out_mr, "M2 tone mr");
            let half_search = (f0 * 0.03).max(8.0);
            let mv2 = crossover_metrics(&out_v2, &[f0], half_search);
            let mmr = crossover_metrics(&out_mr, &[f0], half_search);
            check_m2(
                &format!("tone {f0:.0} Hz alpha={alpha:.2} tempo={tempo:.4}"),
                &mv2,
                &mmr,
                &mut failures,
            );
        }
    }
    assert!(failures.is_empty(), "M2 tone failures:\n{}", failures.join("\n"));
}

/// M2 (chords, including a sustained chord and a slowly crossfading chord whose valley sweeps
/// between the search bounds and crosses both partials).
#[test]
#[ignore = "documented negative gate; see docs/research/time-stretching/17-offline-hpsmr-results.md"]
fn m2_crossover_sweep_chords() {
    let mut failures: Vec<String> = Vec::new();
    let frames = (2.5 * RATE as f64) as usize;
    let chord = steady_tones(
        frames,
        &[(800.0, 0.09), (1200.0, 0.09), (1800.0, 0.09), (2500.0, 0.09)],
    );
    let chord_parts = [800.0f64, 1200.0, 1800.0, 2500.0];
    for &alpha in &[0.8f64, 1.25] {
        let tempo = tempo_from_alpha(alpha);
        let out_v2 = render_v2(&chord, tempo);
        let out_mr = render_mr(&chord, tempo);
        finite(&out_v2, "M2 chord v2");
        finite(&out_mr, "M2 chord mr");
        let mv2 = crossover_metrics(&out_v2, &chord_parts, 12.0);
        let mmr = crossover_metrics(&out_mr, &chord_parts, 12.0);
        check_m2(
            &format!("chord alpha={alpha:.2} tempo={tempo:.4}"),
            &mv2,
            &mmr,
            &mut failures,
        );
    }

    // Moving valley: 900 Hz fades out while 2600 Hz fades in over 3 s; the smoothed harmonic
    // minimum in [720, 2880] shifts between the bounds and sweeps across both partials.
    let frames = (3.0 * RATE as f64) as usize;
    let mut sig = vec![0.0f32; frames];
    for i in 0..frames {
        let t = i as f64 / frames as f64;
        let a1 = 0.15 * 0.5 * (1.0 + (std::f64::consts::PI * t).cos());
        let a2 = 0.15 * 0.5 * (1.0 - (std::f64::consts::PI * t).cos());
        let ts = i as f64 / RATE as f64;
        sig[i] = (a1 * (TAU * 900.0 * ts + 0.3).sin() + a2 * (TAU * 2600.0 * ts + 0.7).sin()) as f32;
    }
    let moving = stereo_from_mono(&sig);
    let moving_parts = [900.0f64, 2600.0];
    for &alpha in &[0.8f64, 1.25] {
        let tempo = tempo_from_alpha(alpha);
        let out_v2 = render_v2(&moving, tempo);
        let out_mr = render_mr(&moving, tempo);
        finite(&out_v2, "M2 moving chord v2");
        finite(&out_mr, "M2 moving chord mr");
        let mv2 = crossover_metrics(&out_v2, &moving_parts, 20.0);
        let mmr = crossover_metrics(&out_mr, &moving_parts, 20.0);
        check_m2(
            &format!("moving-valley chord alpha={alpha:.2} tempo={tempo:.4}"),
            &mv2,
            &mmr,
            &mut failures,
        );
    }
    assert!(failures.is_empty(), "M2 chord failures:\n{}", failures.join("\n"));
}

/// Prior-mode bit-identity guard: golden digests recorded before the offline module was added;
/// `Off`, `Hps` and `HpsFix` on the fixed mixed input must match exactly. `Freeze` and
/// `TimeDomain` are pinned by the existing G0 test. (This is the bit-identity proof required for
/// this slice, not a doc-12 M11 suite.)
#[test]
fn prior_modes_bit_identical() {
    let input = mixed_digest_input((1.2 * RATE as f64) as usize, 0x1234_5678);
    let cases = [
        (TransientMode::Hps, "hps", 0xed24_b26b_ccb7_cfbd_u64),
        (TransientMode::HpsFix, "hpsfix", 0xda86_b23f_03a2_a461_u64),
        (TransientMode::Off, "off", 0x8e47_a2f3_585d_c7c1_u64),
    ];
    for (mode, name, golden) in cases {
        let mut e = mode_engine(0.5, mode);
        let raw = run_engine(&mut e, &input, 4096, 1024);
        let lag = e.latency_output_frames();
        let expected = ((input.len() / 2) as f64 / 0.5).round() as usize;
        let exact = exact_trim(&raw, lag, expected);
        let h = fnv1a(&exact);
        println!("PRIOR {name}: fnv1a={h:#018x}");
        assert_eq!(h, golden, "PRIOR {name}: prior-mode output changed");
    }
}

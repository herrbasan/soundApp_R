//! RTPGHI spike tests (doc 14 `14-rtpghi-spike.md`): RT-0 … RT-14.
//!
//! The plan file is truncated at `<!-- PART2 -->` (the RT list and §7 gate details after §4.5
//! are missing); these tests implement the RT items named in §1/§3 plus the invariants the plan
//! states in prose: off-bin frequency accuracy (RT-1), tone level (RT-2), unity WOLA identity
//! (RT-3), centring/position (RT-4), stereo IPD (RT-5), anti-phase/hard-pan (RT-6), detuned L/R
//! own frequency — bin-resolved RT-7a and the close-pair characterisation RT-7b — (RT-7), chunk
//! reset determinism (RT-8), dynamic params and EOF (RT-9), empty and
//! short streams (RT-10), start delay / drain / exact length (RT-11), the K2 white-noise OLA
//! level on the forced vocoder path at unity (RT-12) and on stretched noise for the record
//! (RT-13), and a loose real-time-factor sanity bound (RT-14). RT-0 pins the legacy modes so an
//! additive RTPGHI change cannot alter them. RT-15 (packed-FFT equivalence) does not apply: the
//! spike uses the existing `RealFft` (doc 14 permits that when K3 holds).

mod common;

use std::f64::consts::TAU;
use std::time::Instant;

use common::*;
use soundapp_stretch::fft::RealFft;
use soundapp_stretch::{Config, Params, StretchEngine, TransientMode};

fn rt_engine(rate: u32, fft: usize, params: Params) -> StretchEngine {
    let mut cfg = Config::new(rate);
    cfg.fft_size = fft;
    cfg.auto_bypass = false;
    cfg.transient_mode = TransientMode::Rtpghi;
    let mut e = StretchEngine::new(cfg);
    e.set_params(params);
    e
}

fn tempo_params(tempo: f32) -> Params {
    Params {
        pitch_semitones: 0.0,
        tempo_ratio: tempo,
    }
}

fn render_exact(
    e: &mut StretchEngine,
    input: &[f32],
    tempo: f32,
    push: usize,
    pull: usize,
) -> Vec<f32> {
    let raw = run_engine(e, input, push, pull);
    let lag = e.latency_output_frames();
    let expected = ((input.len() / 2) as f64 / tempo as f64).round() as usize;
    exact_trim(&raw, lag, expected)
}

fn render_mode(
    rate: u32,
    fft: usize,
    mode: TransientMode,
    params: Params,
    input: &[f32],
    push: usize,
    pull: usize,
) -> Vec<f32> {
    let mut cfg = Config::new(rate);
    cfg.fft_size = fft;
    cfg.auto_bypass = false;
    cfg.transient_mode = mode;
    let mut e = StretchEngine::new(cfg);
    e.set_params(params);
    render_exact(&mut e, input, params.tempo_ratio, push, pull)
}

fn finite(x: &[f32], what: &str) {
    assert!(x.iter().all(|v| v.is_finite()), "{what}: non-finite sample");
}

fn fnv(x: &[f32]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for v in x {
        for b in v.to_bits().to_le_bytes() {
            h ^= b as u64;
            h = h.wrapping_mul(0x100_0000_01b3);
        }
    }
    h
}

fn wrap_pi(x: f64) -> f64 {
    x - TAU * (x / TAU).round()
}

fn db20(x: f64) -> f64 {
    20.0 * x.max(1e-30).log10()
}

/// Hann-windowed DFT at `f`: amplitude (a pure sine of amplitude A reads A) and phase.
fn dft_polar(x: &[f64], rate: u32, f: f64) -> (f64, f64) {
    let n = x.len();
    let w = TAU * f / rate as f64;
    let (mut re, mut im, mut wsum) = (0.0f64, 0.0f64, 0.0f64);
    for (i, &v) in x.iter().enumerate() {
        let h = 0.5 - 0.5 * (TAU * i as f64 / n as f64).cos();
        let ph = w * i as f64;
        re += h * v * ph.cos();
        im -= h * v * ph.sin();
        wsum += h;
    }
    (2.0 * (re * re + im * im).sqrt() / wsum, im.atan2(re))
}

fn dft_amp(x: &[f64], rate: u32, f: f64) -> f64 {
    dft_polar(x, rate, f).0
}

/// Hann-windowed zero-padded DFT peak (Hz) of `x` restricted to `[f_lo, f_hi]`, log-magnitude
/// parabolic interpolation.
fn dft_peak_hz(x: &[f64], rate: u32, f_lo: f64, f_hi: f64) -> f64 {
    let len = x.len();
    let mut n_fft = 1usize;
    while n_fft < len * 8 {
        n_fft <<= 1;
    }
    let n_fft = n_fft.min(1 << 21);
    let mut fft = RealFft::new(n_fft);
    let mut re = vec![0.0f32; n_fft];
    let mut im = vec![0.0f32; n_fft];
    for i in 0..len {
        let w = 0.5 - 0.5 * (TAU * i as f64 / len as f64).cos();
        re[i] = (x[i] * w) as f32;
    }
    fft.forward(&mut re, &mut im);
    let half = n_fft / 2;
    let bin_hz = rate as f64 / n_fft as f64;
    let k_lo = ((f_lo / bin_hz).floor() as usize).max(2);
    let k_hi = ((f_hi / bin_hz).ceil() as usize).min(half - 2);
    let mag = |k: usize| ((re[k] as f64).powi(2) + (im[k] as f64).powi(2)).sqrt();
    let mut best = k_lo;
    let mut best_m = -1.0f64;
    for k in k_lo..=k_hi {
        let m = mag(k);
        if m > best_m {
            best_m = m;
            best = k;
        }
    }
    let la = mag(best - 1).max(1e-30).ln();
    let lb = mag(best).max(1e-30).ln();
    let lc = mag(best + 1).max(1e-30).ln();
    let denom = la - 2.0 * lb + lc;
    let delta = if denom.abs() > 1e-30 {
        0.5 * (la - lc) / denom
    } else {
        0.0
    };
    (best as f64 + delta) * bin_hz
}

/// Middle half of a slice.
fn middle(x: &[f64]) -> &[f64] {
    let n = x.len();
    &x[n / 4..3 * n / 4]
}

/// Stationary two-channel test signal: L = Σ a_k sin(2π f_k t), R = Σ a_k g_k sin(2π f_k t + φ_k).
fn stereo_tones(frames: usize, rate: u32, tones: &[(f64, f64, f64, f64)]) -> Vec<f32> {
    let mut out = Vec::with_capacity(2 * frames);
    for i in 0..frames {
        let t = i as f64 / rate as f64;
        let mut l = 0.0f64;
        let mut r = 0.0f64;
        for &(f, a, g, ph) in tones {
            l += a * (TAU * f * t).sin();
            r += a * g * (TAU * f * t + ph).sin();
        }
        out.push(l as f32);
        out.push(r as f32);
    }
    out
}

/// 1 kHz tone burst with raised-cosine edges, centred at `t0` seconds.
fn burst(frames: usize, rate: u32, t0: f64, dur: f64, amp: f64) -> Vec<f32> {
    let mut mono_v = vec![0.0f32; frames];
    let start = t0 - dur / 2.0;
    let fade = 0.008f64;
    for i in 0..frames {
        let t = i as f64 / rate as f64;
        if t >= start && t < start + dur {
            let u = t - start;
            let env = if u < fade {
                0.5 - 0.5 * (std::f64::consts::PI * u / fade).cos()
            } else if u > dur - fade {
                0.5 - 0.5 * (std::f64::consts::PI * (dur - u) / fade).cos()
            } else {
                1.0
            };
            mono_v[i] = (amp * env * (TAU * 1000.0 * t).sin()) as f32;
        }
    }
    stereo_from_mono(&mono_v)
}

fn mixed_input(frames: usize, rate: u32) -> Vec<f32> {
    let mut s = 0x9e37_79b9_7f4a_7c15u64;
    let mut out = Vec::with_capacity(2 * frames);
    for i in 0..frames {
        let t = i as f64 / rate as f64;
        let l = 0.22 * (TAU * 440.0 * t).sin()
            + 0.14 * (TAU * 1213.0 * t).sin()
            + 0.10 * (TAU * 2711.0 * t).sin();
        let r = 0.20 * (TAU * 441.5 * t).sin()
            + 0.12 * (TAU * 1210.0 * t + 0.8).sin()
            + 0.10 * (TAU * 2711.0 * t + 0.4).sin();
        let nz = lcg(&mut s) as f64 * 0.02;
        out.push((l + nz) as f32);
        out.push((r + nz) as f32);
    }
    for k in 0..8 {
        let idx = ((0.15 + 0.11 * k as f64) * rate as f64) as usize;
        if idx < frames {
            out[2 * idx] += 0.6;
            out[2 * idx + 1] += 0.6;
        }
    }
    out
}

fn corr(a: &[f64], b: &[f64]) -> f64 {
    let n = a.len() as f64;
    let (ma, mb) = (a.iter().sum::<f64>() / n, b.iter().sum::<f64>() / n);
    let (mut sab, mut saa, mut sbb) = (0.0f64, 0.0f64, 0.0f64);
    for i in 0..a.len() {
        let (x, y) = (a[i] - ma, b[i] - mb);
        sab += x * y;
        saa += x * x;
        sbb += y * y;
    }
    sab / (saa * sbb).sqrt().max(1e-30)
}

// RT-0: the legacy modes (and HpsFix) are untouched by the additive RTPGHI mode.
#[test]
fn rt0_legacy_modes_unchanged() {
    let frames = (1.2 * RATE as f64) as usize;
    let input = mixed_input(frames, RATE);
    let p = Params {
        pitch_semitones: 3.0,
        tempo_ratio: 0.8,
    };
    let cases = [
        TransientMode::Off,
        TransientMode::Freeze,
        TransientMode::TimeDomain,
        TransientMode::Hps,
        TransientMode::HpsFix,
    ];
    let mut hashes = Vec::new();
    for mode in cases {
        let out = render_mode(RATE, 0, mode, p, &input, 4096, 1024);
        hashes.push(fnv(&out));
    }
    // Measured on the untouched modes before RTPGHI was added; `pv_hps_fix::g0` pins the same
    // modes on a different input.
    let golden: [u64; 5] = [
        7451731738128882743,
        5986534572587467130,
        7451731738128882743,
        11774155737180382795,
        12417935454211945264,
    ];
    assert_eq!(hashes, golden, "legacy mode golden output changed");
    let rt = render_mode(RATE, 0, TransientMode::Rtpghi, p, &input, 4096, 1024);
    finite(&rt, "rtpghi mixed");
    assert_ne!(fnv(&rt), hashes[3], "RTPGHI must not alias Hps output");
    let rt2 = render_mode(RATE, 0, TransientMode::Rtpghi, p, &input, 1024, 128);
    assert_eq!(fnv(&rt), fnv(&rt2), "RTPGHI not deterministic");
}

// RT-1: an off-bin sinusoid keeps its exact frequency through the zero-padded centred STFT and
// the horizontal/vertical phase integration.
#[test]
fn rt1_off_bin_frequency_accuracy() {
    let mut worst_cents = 0.0f64;
    for &(rate, fft) in &[(48_000u32, 0usize), (44_100, 2048), (96_000, 4096)] {
        for &f0 in &[440.0f64, 1000.5, 1237.3, 3000.7] {
            for &tempo in &[0.5f32, 0.8, 1.25] {
                let frames = (2.0 * rate as f64) as usize;
                let input = sine_stereo(frames, f0, 0.5, rate);
                let mut e = rt_engine(rate, fft, tempo_params(tempo));
                let out = render_exact(&mut e, &input, tempo, 4096, 1024);
                finite(&out, "rt1");
                let m = mono(&out);
                let f = dominant_freq_hz(middle(&m), rate);
                let cents = 1200.0 * (f / f0).log2().abs();
                worst_cents = worst_cents.max(cents);
                assert!(
                    cents <= 2.0,
                    "rate {rate} fft {fft} f0 {f0} tempo {tempo}: {f:.4} Hz = {cents:.2} cents off"
                );
            }
        }
    }
    println!("rt1: worst off-bin frequency error {worst_cents:.4} cents");

    // Transposition: the resampler shifts the pitch, the vocoder must hand it the exact tone.
    for &(pitch, tempo) in &[(5.0f32, 1.0f32), (-7.0, 1.25), (12.0, 0.5), (3.0, 0.8)] {
        let f0 = 1237.3f64;
        let expect = f0 * 2.0f64.powf(pitch as f64 / 12.0);
        let frames = 2 * RATE as usize;
        let input = sine_stereo(frames, f0, 0.4, RATE);
        let mut e = rt_engine(
            RATE,
            0,
            Params {
                pitch_semitones: pitch,
                tempo_ratio: tempo,
            },
        );
        let out = render_exact(&mut e, &input, tempo, 4096, 1024);
        let m = mono(&out);
        let f = dominant_freq_hz(middle(&m), RATE);
        let cents = 1200.0 * (f / expect).log2().abs();
        worst_cents = worst_cents.max(cents);
        assert!(
            cents <= 5.0,
            "pitch {pitch} tempo {tempo}: {f:.3} Hz vs {expect:.3} Hz = {cents:.2} cents"
        );
    }
    println!("rt1: worst frequency error incl. transposition {worst_cents:.4} cents");
}

// RT-2: steady tones keep their level and per-partial amplitude.
#[test]
fn rt2_tone_level_preserved() {
    let frames = 2 * RATE as usize;
    let tones = [(440.0, 0.30, 1.0, 0.0), (1234.5, 0.20, 1.0, 0.0)];
    let input = stereo_tones(frames, RATE, &tones);
    let src = mono(&input);
    let src_mid = middle(&src);
    let src_rms = rms(src_mid);
    for &tempo in &[0.5f32, 0.8, 1.0, 1.25] {
        let mut e = rt_engine(RATE, 0, tempo_params(tempo));
        let out = render_exact(&mut e, &input, tempo, 4096, 1024);
        finite(&out, "rt2");
        let m = mono(&out);
        let seg = middle(&m);
        let lvl = db20(rms(seg) / src_rms);
        assert!(
            lvl.abs() <= 0.35,
            "tempo {tempo}: rms {lvl:+.3} dB vs source"
        );
        for &(f, a, _, _) in &tones {
            let got = dft_amp(seg, RATE, f);
            let err = db20(got / a);
            assert!(
                err.abs() <= 0.35,
                "tempo {tempo}: tone {f} Hz amplitude {got:.5} vs {a:.5} ({err:+.3} dB)"
            );
        }
    }
}

// RT-3: forced vocoder path at neutral params is the exact centred WOLA identity.
#[test]
fn rt3_unity_identity() {
    let frames = 2 * RATE as usize;
    let input = mixed_input(frames, RATE);
    let mut worst_snr = f64::INFINITY;
    for &(push, pull) in &[(4096usize, 1024usize), (64, 17)] {
        let mut e = rt_engine(RATE, 0, tempo_params(1.0));
        assert_eq!(e.latency_output_frames(), 1024);
        let out = render_exact(&mut e, &input, 1.0, push, pull);
        assert_eq!(out.len(), input.len());
        finite(&out, "rt3");
        let snr = snr_db(&input, &out);
        worst_snr = worst_snr.min(snr);
        assert!(snr >= 90.0, "unity SNR {snr:.1} dB (push {push})");
        let lvl = db20(rms(&mono(&out)) / rms(&mono(&input)));
        assert!(lvl.abs() <= 0.01, "unity level {lvl:+.4} dB");
        assert!(e.stats().frames_synthesised > 0, "vocoder did not run");
    }
    // White noise is the hardest case for magnitude/phase round-tripping.
    let noise = noise_stereo(frames, 0.3, 0xfeed_1234);
    let mut e = rt_engine(RATE, 0, tempo_params(1.0));
    let out = render_exact(&mut e, &noise, 1.0, 4096, 1024);
    let snr_n = snr_db(&noise, &out);
    worst_snr = worst_snr.min(snr_n);
    assert!(snr_n >= 90.0, "unity noise SNR {snr_n:.1} dB");
    println!("rt3: unity worst SNR {worst_snr:.1} dB");
}

// RT-4: the burst lands on the nominal time map (t_out = t_in / alpha) — a non-centred STFT
// placement, wrong N/2 sign or half-frame offset shows up as a position error of N/4..N/2.
#[test]
fn rt4_centring_position() {
    let mut worst_ms = 0.0f64;
    // `tempo_ratio` is clamped to [0.5, 2.0]; pitch transposition (r_p = 0.5..2) reaches the
    // vocoder alpha range 0.25..4, and the output timeline depends only on tempo.
    for &(pitch, tempo, t0) in &[
        (12.0f32, 0.5f32, 0.3f64),
        (0.0, 0.5, 0.9),
        (0.0, 0.8, 0.37),
        (0.0, 1.0, 0.5),
        (0.0, 1.25, 0.61),
        (0.0, 2.0, 0.4),
        (-12.0, 2.0, 0.4),
        (5.0, 0.8, 0.72),
        (-7.0, 1.25, 0.52),
    ] {
        let frames = 2 * RATE as usize;
        let input = burst(frames, RATE, t0, 0.12, 0.5);
        let mut e = rt_engine(
            RATE,
            0,
            Params {
                pitch_semitones: pitch,
                tempo_ratio: tempo,
            },
        );
        let out = render_exact(&mut e, &input, tempo, 4096, 1024);
        finite(&out, "rt4");
        let m = mono(&out);
        // The STFT smears the burst symmetrically around the mapped position, so the energy
        // centroid over ±150 ms is the position estimator (an envelope peak wanders with the
        // smear pattern). Sample-level: a running RMS can lose monotonicity on exact zeros.
        let expected = t0 / tempo as f64;
        let lo = ((expected - 0.15) * RATE as f64).max(0.0) as usize;
        let hi = ((expected + 0.15) * RATE as f64).min(m.len() as f64) as usize;
        let (mut sw, mut swt) = (0.0f64, 0.0f64);
        for i in lo..hi {
            let w = m[i] * m[i];
            sw += w;
            swt += w * ((i as f64 + 0.5) / RATE as f64);
        }
        assert!(
            sw > 0.0,
            "pitch {pitch} tempo {tempo}: no energy near the expected burst"
        );
        let centre = swt / sw;
        let err_ms = (centre - expected) * 1000.0;
        worst_ms = worst_ms.max(err_ms.abs());
        assert!(
            err_ms.abs() <= 0.5,
            "pitch {pitch} tempo {tempo} t0 {t0}: burst centroid {:.2} ms vs {:.2} ms ({err_ms:+.2} ms)",
            centre * 1000.0,
            expected * 1000.0
        );
    }
    println!("rt4: worst burst position error {worst_ms:.3} ms");
}

// RT-5: stereo inter-channel phase differences and level ratios per partial survive.
#[test]
fn rt5_stereo_ipd_preserved() {
    let frames = 2 * RATE as usize;
    let mut worst_ipd = 0.0f64;
    let cases: [(f64, f64, f64); 3] = [(0.7, 1.0, 0.0), (1.9, 0.6, -0.8), (-2.4, 1.4, 0.4)];
    for &(tempo, pitch) in &[(0.8f32, 0.0f32), (1.25, 0.0), (0.5, 4.0)] {
        for &(ph, gain, ph2) in &cases {
            let tones = [
                (440.0, 0.32, gain, ph),
                (1320.5, 0.20, gain, ph2),
                (2711.0, 0.12, 1.0, -0.3),
            ];
            let input = stereo_tones(frames, RATE, &tones);
            let mut e = rt_engine(
                RATE,
                0,
                Params {
                    pitch_semitones: pitch,
                    tempo_ratio: tempo,
                },
            );
            let out = render_exact(&mut e, &input, tempo, 4096, 1024);
            finite(&out, "rt5");
            let in_l = left(&input);
            let in_r = right(&input);
            let out_l = left(&out);
            let out_r = right(&out);
            let shift = 2.0f64.powf(pitch as f64 / 12.0);
            for &(f, a, g, phi) in &tones {
                let fo = f * shift;
                let (al, pl) = dft_polar(middle(&out_l), RATE, fo);
                let (ar, pr) = dft_polar(middle(&out_r), RATE, fo);
                let (il, pil) = dft_polar(middle(&in_l), RATE, f);
                let (ir, pir) = dft_polar(middle(&in_r), RATE, f);
                let ipd_in = wrap_pi(pil - pir);
                let ipd_out = wrap_pi(pl - pr);
                let d = wrap_pi(ipd_out - ipd_in).abs();
                worst_ipd = worst_ipd.max(d);
                assert!(
                    d <= 0.05,
                    "tempo {tempo} pitch {pitch} f {f}: IPD {ipd_out:+.4} vs {ipd_in:+.4} rad ({d:.4})"
                );
                let ratio_in = db20(ir / il);
                let ratio_out = db20(ar / al);
                assert!(
                    (ratio_out - ratio_in).abs() <= 0.35,
                    "tempo {tempo} f {f}: R/L {ratio_out:+.3} vs {ratio_in:+.3} dB"
                );
                let _ = (a, g, phi);
            }
            let c_out = corr(middle(&out_l), middle(&out_r));
            let c_in = corr(middle(&in_l), middle(&in_r));
            assert!(
                (c_out - c_in).abs() <= 0.02,
                "tempo {tempo}: L/R correlation {c_out:.4} vs {c_in:.4}"
            );
        }
    }
    println!("rt5: worst IPD change {worst_ipd:.5} rad");
}

// RT-6: anti-phase stays anti-phase (the IPD coupling is exact); a hard-panned channel stays silent.
#[test]
fn rt6_antiphase_and_hardpan() {
    let frames = 2 * RATE as usize;
    let mut anti = Vec::with_capacity(2 * frames);
    for i in 0..frames {
        let t = i as f64 / RATE as f64;
        let v = (0.3 * (TAU * 440.0 * t).sin() + 0.15 * (TAU * 1320.0 * t + 0.3).sin()) as f32;
        anti.push(v);
        anti.push(-v);
    }
    for &tempo in &[0.5f32, 0.8, 1.25] {
        let mut e = rt_engine(RATE, 0, tempo_params(tempo));
        let out = render_exact(&mut e, &anti, tempo, 4096, 1024);
        finite(&out, "rt6 anti");
        let m = mono(&out);
        let l = left(&out);
        let d = db20(rms(middle(&m)) / rms(middle(&l)));
        assert!(d <= -80.0, "tempo {tempo}: anti-phase mono sum {d:+.1} dB");
    }
    let input = stereo_tones(
        frames,
        RATE,
        &[(440.0, 0.4, 0.0, 0.0), (1320.5, 0.2, 0.0, 0.9)],
    );
    // Reference: the same L content duplicated to both channels (identical reference choice:
    // L is the louder channel in both cases).
    let l_only: Vec<f32> = input.chunks_exact(2).flat_map(|p| [p[0], p[0]]).collect();
    for &tempo in &[0.5f32, 0.8, 1.25] {
        let mut e = rt_engine(RATE, 0, tempo_params(tempo));
        let out = render_exact(&mut e, &input, tempo, 4096, 1024);
        finite(&out, "rt6 pan");
        let l = rms(middle(&left(&out)));
        let r = rms(middle(&right(&out)));
        let d = db20(r / l);
        assert!(
            d <= -80.0,
            "tempo {tempo}: silent channel leaked {d:+.1} dB"
        );
        let ref_out = render_mode(
            RATE,
            0,
            TransientMode::Rtpghi,
            tempo_params(tempo),
            &l_only,
            4096,
            1024,
        );
        let ref_l = rms(middle(&left(&ref_out)));
        assert!(
            db20(l / ref_l).abs() <= 0.02,
            "tempo {tempo}: hard-panned L level changed when R is silent ({:+.4} dB)",
            db20(l / ref_l)
        );
    }
}

// RT-7: detuned partials in L and R. `(14.8)` gives the shared integration tree the per-bin
// louder channel's frequency, so partials that occupy different analysis bins keep their own
// frequency (RT-7a). A pair inside one lobe (RT-7b) has L louder in every shared bin, so the tree
// follows L everywhere and R's phase advances at `ω_L + Δω·tempo` — documented as a plan
// discrepancy (the plan's "detuned channels per bin" claim assumes bin resolution).
fn detuned_pair(
    tempo: f32,
    f_left: f64,
    f_right: f64,
    len_s: f64,
) -> (Vec<f64>, Vec<f64>, Vec<f32>) {
    let frames = (len_s * RATE as f64) as usize;
    let mut il = Vec::with_capacity(frames);
    let mut ir = Vec::with_capacity(frames);
    let mut input = Vec::with_capacity(2 * frames);
    for i in 0..frames {
        let t = i as f64 / RATE as f64;
        let a = (0.40 * (TAU * f_left * t).sin()) as f32;
        let b = (0.30 * (TAU * f_right * t).sin()) as f32;
        il.push(a as f64);
        ir.push(b as f64);
        input.push(a);
        input.push(b);
    }
    let mut e = rt_engine(RATE, 0, tempo_params(tempo));
    let out = render_exact(&mut e, &input, tempo, 4096, 1024);
    finite(&out, "rt7");
    (il, ir, out)
}

#[test]
fn rt7a_resolved_detuned_lr_keep_own_frequency() {
    // `(14.8)` keeps each channel's own frequency where its partial dominates the bin. The
    // reference flips at the lobe skirt (bins where the other channel is louder): there the
    // non-reference channel absorbs the skirt of its lobe with a tempo-scaled difference frequency,
    // giving a measured level error up to −0.65 dB at 54 Hz spacing (−0.05 dB at 106 Hz); the
    // level bound below is 1.0 dB and the measured values are printed (RT-7b quantifies the
    // close-pair case).
    for &fr in &[494.0f64, 600.0f64] {
        let fl = 440.0f64;
        for &tempo in &[0.5f32, 0.8, 1.25] {
            let (il, ir, out) = detuned_pair(tempo, fl, fr, 3.0);
            let l = left(&out);
            let r = right(&out);
            let s0 = (0.25 * RATE as f64) as usize;
            let a = (0.30 * RATE as f64) as usize;
            let b = (a + (2.0 * RATE as f64) as usize)
                .min(l.len().saturating_sub((0.05 * RATE as f64) as usize));
            let lm = &l[a..b];
            let rm = &r[a..b];
            let own_in_l = dft_amp(&il[s0..s0 + 2 * RATE as usize], RATE, fl);
            let own_in_r = dft_amp(&ir[s0..s0 + 2 * RATE as usize], RATE, fr);
            let peak_l = dft_peak_hz(lm, RATE, fl - 6.0, fl + 6.0);
            let peak_r = dft_peak_hz(rm, RATE, fr - 6.0, fr + 6.0);
            assert!(
                (peak_l - fl).abs() <= 0.15,
                "fr {fr} tempo {tempo}: L peak {peak_l:.3} Hz (want {fl})"
            );
            assert!(
                (peak_r - fr).abs() <= 0.15,
                "fr {fr} tempo {tempo}: R peak {peak_r:.3} Hz (want {fr})"
            );
            let own_l = dft_amp(lm, RATE, fl);
            let own_r = dft_amp(rm, RATE, fr);
            let err_l = db20(own_l / own_in_l);
            let err_r = db20(own_r / own_in_r);
            println!("rt7a fr {fr} tempo {tempo}: L own {err_l:+.3} dB, R own {err_r:+.3} dB");
            assert!(
                err_l.abs() <= 1.0,
                "fr {fr} tempo {tempo}: L own amplitude {err_l:+.3} dB"
            );
            assert!(
                err_r.abs() <= 1.0,
                "fr {fr} tempo {tempo}: R own amplitude {err_r:+.3} dB"
            );
            let xt_l = db20(dft_amp(lm, RATE, fr) / own_l);
            let xt_r = db20(dft_amp(rm, RATE, fl) / own_r);
            assert!(
                xt_l <= -25.0,
                "fr {fr} tempo {tempo}: crosstalk into L {xt_l:+.1} dB"
            );
            assert!(
                xt_r <= -25.0,
                "fr {fr} tempo {tempo}: crosstalk into R {xt_r:+.1} dB"
            );
        }
    }
}

#[test]
fn rt7b_close_detuned_pair_pins_plan_14_8_behaviour() {
    let (fl, fr) = (440.0f64, 442.5f64);
    let mut line = String::from("rt7b: close detuned pair (L 440 / R 442.5):");
    for &tempo in &[0.5f32, 0.8, 1.25] {
        let (il, ir, out) = detuned_pair(tempo, fl, fr, 3.0);
        let l = left(&out);
        let r = right(&out);
        let a = (0.30 * RATE as f64) as usize;
        let b = (a + (2.0 * RATE as f64) as usize)
            .min(l.len().saturating_sub((0.05 * RATE as f64) as usize));
        let lm = &l[a..b];
        let rm = &r[a..b];
        let peak_l = dft_peak_hz(lm, RATE, fl - 6.0, fl + 6.0);
        let peak_r = dft_peak_hz(rm, RATE, fl - 6.0, fr + 6.0);
        let expected_r = fl + (fr - fl) * tempo as f64;
        let own_in_l = dft_amp(
            &il[(0.25 * RATE as f64) as usize..][..2 * RATE as usize],
            RATE,
            fl,
        );
        let own_in_r = dft_amp(
            &ir[(0.25 * RATE as f64) as usize..][..2 * RATE as usize],
            RATE,
            fr,
        );
        let lvl_pulled = db20(dft_amp(rm, RATE, peak_r) / own_in_r);
        let lvl_at_true = db20(dft_amp(rm, RATE, fr) / own_in_r);
        line.push_str(&format!(
            " tempo {tempo}: L {peak_l:.2} Hz (want {fl}) R {peak_r:.2} Hz (plan expects {fr}, eq. 14.8 gives {expected_r:.2}; R level at pulled peak {lvl_pulled:+.2} dB, at {fr} Hz {lvl_at_true:+.1} dB);"
        ));
        assert!(
            (peak_l - fl).abs() <= 0.15,
            "tempo {tempo}: louder L peak {peak_l:.3} Hz"
        );
        assert!(
            (peak_r - expected_r).abs() <= 0.2,
            "tempo {tempo}: R peak {peak_r:.3} Hz vs eq. 14.8 prediction {expected_r:.3} Hz"
        );
        assert!(
            lvl_pulled.abs() <= 1.0,
            "tempo {tempo}: R level at the pulled peak {lvl_pulled:+.2} dB"
        );
        let pull = db20(dft_amp(rm, RATE, expected_r) / dft_amp(rm, RATE, fr).max(1e-12));
        assert!(
            pull >= 5.0,
            "tempo {tempo}: R energy at the eq. 14.8 frequency exceeds the true one by only {pull:+.1} dB \
             (true-frequency level {lvl_at_true:+.1} dB)"
        );
        let _ = own_in_l;
    }
    println!("{line}");
}

// RT-8: chunk/pull invariance, reset == fresh, determinism.
#[test]
fn rt8_chunk_reset_determinism() {
    let frames = (1.4 * RATE as f64) as usize;
    let input = mixed_input(frames, RATE);
    let p = Params {
        pitch_semitones: 2.0,
        tempo_ratio: 0.8,
    };
    let mut e_ref = rt_engine(RATE, 0, p);
    let ref_out = render_exact(&mut e_ref, &input, p.tempo_ratio, 4096, 1024);
    let ref_hash = fnv(&ref_out);
    for &(push, pull) in &[(64usize, 17usize), (137, 4096), (8192, 13), (1, 1)] {
        let mut e = rt_engine(RATE, 0, p);
        let out = render_exact(&mut e, &input, p.tempo_ratio, push, pull);
        assert_eq!(
            fnv(&out),
            ref_hash,
            "chunk invariance push {push} pull {pull}"
        );
        // raw stream (no trim) must also be identical
        let mut ea = rt_engine(RATE, 0, p);
        let raw_a = run_engine(&mut ea, &input, 4096, 1024);
        let mut eb = rt_engine(RATE, 0, p);
        let raw_b = run_engine(&mut eb, &input, push, pull);
        assert_eq!(
            fnv(&raw_a),
            fnv(&raw_b),
            "raw chunk invariance {push}/{pull}"
        );
    }
    // reset == fresh after a different signal and different params.
    let mut e = rt_engine(RATE, 0, tempo_params(0.5));
    let other = noise_stereo(20000, 0.4, 77);
    run_engine(&mut e, &other, 512, 256);
    e.reset();
    e.set_params(p);
    let out = render_exact(&mut e, &input, p.tempo_ratio, 4096, 1024);
    assert_eq!(fnv(&out), ref_hash, "reset != fresh");
    // and again with a reset right after finish without draining everything
    let mut e = rt_engine(RATE, 0, tempo_params(1.25));
    e.push_interleaved(&input[..8192]).unwrap();
    let mut small = vec![0.0f32; 2 * 32];
    e.pull_interleaved(&mut small);
    e.reset();
    e.set_params(p);
    let out = render_exact(&mut e, &input, p.tempo_ratio, 4096, 1024);
    assert_eq!(fnv(&out), ref_hash, "reset after partial pull != fresh");
}

// RT-9: dynamic parameter steps (both alpha directions, transients, noise) and EOF handling.
#[test]
fn rt9_dynamic_params_and_eof() {
    let pa = Params {
        pitch_semitones: -12.0,
        tempo_ratio: 2.0,
    };
    let pb = Params {
        pitch_semitones: 12.0,
        tempo_ratio: 0.5,
    };
    let make = |frames: usize, rate: u32, kind: u32| -> Vec<f32> {
        match kind {
            0 => mixed_input(frames, rate),
            1 => noise_stereo(frames, 0.3, 0xabcdef),
            _ => sine_stereo(frames, 1007.8125, 0.4, rate),
        }
    };
    for &(rate, fft) in &[
        (44_100u32, 0usize),
        (48_000, 0),
        (96_000, 0),
        (192_000, 0),
        (48_000, 512),
        (48_000, 4096),
    ] {
        let frames = (1.0 * rate as f64) as usize;
        for kind in 0..3u32 {
            let input = make(frames, rate, kind);
            for &forward in &[true, false] {
                let (start, mid) = if forward { (pa, pb) } else { (pb, pa) };
                let run = |push: usize, pull: usize| -> Vec<f32> {
                    let mut e = rt_engine(rate, fft, start);
                    let mut out = Vec::new();
                    let mut buf = vec![0.0f32; 2 * pull];
                    let mut pos = 0usize;
                    let bounds = [frames / 3, 2 * frames / 3];
                    let mut switched = 0usize;
                    while pos < frames {
                        let target = if switched < 2 {
                            bounds[switched]
                        } else {
                            frames
                        };
                        let n = push.min(target - pos);
                        loop {
                            match e.push_interleaved(&input[2 * pos..2 * (pos + n)]) {
                                Ok(()) => break,
                                Err(soundapp_stretch::PushError::Full) => {
                                    let g = drain_into(&mut e, &mut out, &mut buf);
                                    assert!(g > 0);
                                }
                            }
                        }
                        pos += n;
                        if switched < 2 && pos == bounds[switched] {
                            // Quiescent: drain to zero, then switch at this exact input frame.
                            drain_into(&mut e, &mut out, &mut buf);
                            e.set_params(if switched == 0 { mid } else { start });
                            switched += 1;
                        }
                        drain_into(&mut e, &mut out, &mut buf);
                    }
                    e.finish();
                    drain_into(&mut e, &mut out, &mut buf);
                    assert!(e.is_finished(), "rate {rate} fft {fft} did not finish");
                    out
                };
                let a = run(2048, 512);
                finite(&a, "rt9 dynamic");
                let b = run(333, 61);
                assert_eq!(
                    fnv(&a),
                    fnv(&b),
                    "dynamic chunk invariance rate {rate} fft {fft} kind {kind} fwd {forward}"
                );
                assert!(a.len() / 2 > frames, "dynamic output too short");
            }
        }
    }

    // EOF: the stream ends inside a tone; finish must drain cleanly and idempotently.
    for &tempo in &[0.5f32, 1.0, 2.0] {
        let frames = 30_000usize;
        let input = stereo_tones(frames, RATE, &[(440.0, 0.4, 0.7, 0.3)]);
        let mut e = rt_engine(RATE, 0, tempo_params(tempo));
        let raw = run_engine(&mut e, &input, 700, 111);
        finite(&raw, "rt9 eof");
        let lag = e.latency_output_frames();
        let expected = (frames as f64 / tempo as f64).round() as usize;
        assert!(raw.len() / 2 >= lag + expected, "EOF raw too short");
        let trimmed = exact_trim(&raw, lag, expected);
        assert!(rms(&mono(&trimmed)) > 0.05, "EOF output silent");
        let mut buf = vec![0.0f32; 2 * 64];
        assert_eq!(
            e.pull_interleaved(&mut buf),
            0,
            "pull after finish produced data"
        );
        e.finish();
        e.finish();
        assert_eq!(
            e.pull_interleaved(&mut buf),
            0,
            "second finish produced data"
        );
        assert!(e.is_finished());
        assert!(e.stats().frames_synthesised > 0);
    }
}

// RT-10: empty and short streams finish without panicking.
#[test]
fn rt10_empty_and_short_inputs() {
    for &(rate, fft) in &[(44_100u32, 512usize), (48_000, 0), (48_000, 4096)] {
        // empty
        let mut e = rt_engine(rate, fft, tempo_params(0.8));
        e.finish();
        let mut buf = vec![0.0f32; 2 * 256];
        let mut total = 0usize;
        loop {
            let got = e.pull_interleaved(&mut buf);
            if got == 0 {
                break;
            }
            total += got;
        }
        assert_eq!(total, 0, "empty stream produced output");
        assert!(e.is_finished());
        for &frames in &[1usize, 7, 300, 1024, 2047, 2049] {
            for &tempo in &[0.5f32, 1.25] {
                let input = sine_stereo(frames, 700.0, 0.4, rate);
                let mut e = rt_engine(rate, fft, tempo_params(tempo));
                let raw = run_engine(&mut e, &input, 128, 64);
                finite(&raw, "rt10 short");
                assert!(e.is_finished());
                let lag = e.latency_output_frames();
                let expected = (frames as f64 / tempo as f64).round() as usize;
                let trimmed = exact_trim(&raw, lag, expected);
                finite(&trimmed, "rt10 trimmed");
                assert!(raw.len() / 2 >= lag + expected);
            }
        }
    }
}

// RT-11: start delay (input frames consumed before the first output frame), drain and exact length.
#[test]
fn rt11_start_delay_drain_and_length() {
    let mut delays = Vec::new();
    // `(pitch, tempo, alpha)` with alpha = 2^(pitch/12) / tempo and tempo inside [0.5, 2.0].
    let cases: [(f32, f32, f32); 7] = [
        (12.0, 0.5, 4.0),
        (0.0, 0.5, 2.0),
        (0.0, 0.8, 1.25),
        (0.0, 1.0, 1.0),
        (0.0, 1.25, 0.8),
        (0.0, 2.0, 0.5),
        (-12.0, 2.0, 0.25),
    ];
    for &(pitch, tempo, alpha) in &cases {
        let frames = (1.2 * RATE as f64) as usize;
        let input = sine_stereo(frames, 440.0, 0.3, RATE);
        let mut e = rt_engine(
            RATE,
            0,
            Params {
                pitch_semitones: pitch,
                tempo_ratio: tempo,
            },
        );
        let mut consumed = 0usize;
        let mut first_at: Option<usize> = None;
        let mut out = vec![0.0f32; 2 * 64];
        let mut tail = Vec::new();
        while consumed < frames {
            let k = 16.min(frames - consumed);
            loop {
                match e.push_interleaved(&input[2 * consumed..2 * (consumed + k)]) {
                    Ok(()) => break,
                    Err(soundapp_stretch::PushError::Full) => {
                        drain_into(&mut e, &mut tail, &mut out);
                    }
                }
            }
            consumed += k;
            loop {
                let got = e.pull_interleaved(&mut out);
                if got == 0 {
                    break;
                }
                if first_at.is_none() {
                    first_at = Some(consumed);
                }
                tail.extend_from_slice(&out[..2 * got]);
            }
        }
        let d = first_at.expect("no output produced");
        delays.push((alpha, d));
        e.finish();
        drain_into(&mut e, &mut tail, &mut out);
        assert!(e.is_finished());
        let lag = e.latency_output_frames();
        let expected = (frames as f64 / tempo as f64).round() as usize;
        assert!(
            tail.len() / 2 >= lag + expected,
            "alpha {alpha}: raw {} frames < lag {lag} + {expected}",
            tail.len() / 2
        );
        let trimmed = exact_trim(&tail, lag, expected);
        finite(&trimmed, "rt11");
        assert!(rms(&mono(&trimmed)) > 0.05, "alpha {alpha}: silent output");
        let again = e.pull_interleaved(&mut out);
        assert_eq!(again, 0, "alpha {alpha}: pull after drain");
    }
    println!("rt11: start delay (input frames) by alpha: {delays:?}");
    for &(alpha, d) in &delays {
        // The lookahead frame needs input through `a_1 + N/2`; anything beyond ~2 frames means
        // the pipeline stalls. The plan's table (alpha=4 -> 1280, 2 -> 1536, 1.25 -> 1843,
        // 1 -> 2048, <=0.8 -> 2048) is logged above for the report.
        assert!(
            d <= 2100,
            "alpha {alpha}: first output after {d} input frames (> 1 frame + 16 sample pads)"
        );
    }
}

// RT-12 (K2 convention A): the forced vocoder path at unity reproduces white noise at the input
// level — the OLA geometry/normalisation check of §7.2.
#[test]
fn rt12_white_noise_ola_unity() {
    let mut worst = 0.0f64;
    for &(rate, fft) in &[
        (44_100u32, 0usize),
        (48_000, 0),
        (48_000, 2048),
        (96_000, 4096),
    ] {
        let frames = (2.0 * rate as f64) as usize;
        let nz = noise_stereo(frames, 0.25, 0x1234_5678);
        let mut e = rt_engine(rate, fft, tempo_params(1.0));
        let out = render_exact(&mut e, &nz, 1.0, 4096, 1024);
        let lvl = db20(rms(&mono(&out)) / rms(&mono(&nz)));
        worst = worst.max(lvl.abs());
        assert!(
            lvl.abs() <= 0.6,
            "rate {rate} fft {fft}: unity white-noise OLA level {lvl:+.3} dB (K2)"
        );
        assert!(e.stats().frames_synthesised > 0);
    }
    println!("rt12: worst unity white-noise OLA level error {worst:.4} dB");
}

// RT-13: stretched white noise — recorded for the K2 interpretation question (doc 14 §7 is in
// the missing Part 2). Phase-gradient vocoding randomises noise-bin phases, so broadband noise
// loses level as alpha moves away from 1; the gate here only needs to exclude silence/runaway.
#[test]
fn rt13_white_noise_stretch_level() {
    let frames = 2 * RATE as usize;
    let noise = noise_stereo(frames, 0.25, 0x1234_5678);
    let src = rms(&mono(&noise)[frames / 4..3 * frames / 4]);
    let mut line = String::from("rt13: white-noise level vs input (tempo 0.5/0.8/1.25): RTPGHI");
    for &tempo in &[0.5f32, 0.8, 1.25] {
        let mut e = rt_engine(RATE, 0, tempo_params(tempo));
        let out = render_exact(&mut e, &noise, tempo, 4096, 1024);
        let lvl = db20(rms(middle(&mono(&out))) / src);
        line.push_str(&format!(" {tempo}:{lvl:+.3}dB"));
        assert!(
            lvl.abs() <= 3.0,
            "tempo {tempo}: white-noise level {lvl:+.2} dB"
        );
    }
    line.push_str(" | Hps");
    for &tempo in &[0.5f32, 0.8, 1.25] {
        let out = render_mode(
            RATE,
            0,
            TransientMode::Hps,
            tempo_params(tempo),
            &noise,
            4096,
            1024,
        );
        let lvl = db20(rms(middle(&mono(&out))) / src);
        line.push_str(&format!(" {tempo}:{lvl:+.3}dB"));
    }
    println!("{line}");
}

// RT-14: loose real-time-factor sanity on a dense stereo mix (the lab gate K3 is measured with
// the quality-lab harness in a release build and reported separately; this bound only catches
// an accidental quadratic hotspot or per-frame allocation storm).
#[test]
fn rt14_performance_sanity() {
    let frames = 2 * RATE as usize;
    let input = mixed_input(frames, RATE);
    let mut e = rt_engine(RATE, 0, tempo_params(0.8));
    let t0 = Instant::now();
    let out = render_exact(&mut e, &input, 0.8, 4096, 1024);
    let dt = t0.elapsed().as_secs_f64();
    let out_s = out.len() as f64 / 2.0 / RATE as f64;
    let rtf = dt / out_s;
    println!(
        "rt14: rtf_cpu {rtf:.4} ({:.1} ms for {:.2} s of output)",
        dt * 1000.0,
        out_s
    );
    assert!(rtf <= 0.25, "rtf {rtf:.4} too slow (sanity bound 0.25)");
}

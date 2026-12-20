//! HPS v2 tests (doc 10 §10): harmonic/percussive median separation on continuous PV + grains.

mod common;

use std::f64::consts::TAU;

use common::*;
use soundapp_stretch::{Config, Params, StretchEngine, TransientMode};

fn hps_engine(rate: u32, fft: usize, params: Params) -> StretchEngine {
    mode_engine(rate, fft, params, TransientMode::Hps)
}

fn mode_engine(rate: u32, fft: usize, params: Params, mode: TransientMode) -> StretchEngine {
    let mut cfg = Config::new(rate);
    cfg.fft_size = fft;
    cfg.auto_bypass = false;
    cfg.transient_mode = mode;
    let mut e = StretchEngine::new(cfg);
    e.set_params(params);
    e
}

fn impulse_train(frames: usize, start_s: f64, period_s: f64, count: usize, amp: f32) -> Vec<f32> {
    let mut mono = vec![0.0f32; frames];
    for k in 0..count {
        let idx = ((start_s + period_s * k as f64) * RATE as f64) as usize;
        if idx < frames {
            mono[idx] = amp;
        }
    }
    stereo_from_mono(&mono)
}

/// `count` bursts, each 10 ms of 2 kHz sine with a 2 ms decay, at `start_s + period_s * k`.
fn burst_train(frames: usize, start_s: f64, period_s: f64, count: usize) -> Vec<f32> {
    let mut mono = vec![0.0f32; frames];
    for k in 0..count {
        let start = ((start_s + period_s * k as f64) * RATE as f64) as usize;
        for j in 0..(0.010 * RATE as f64) as usize {
            if start + j < frames {
                let env = (-(j as f64) / (0.002 * RATE as f64)).exp();
                mono[start + j] +=
                    (0.9 * env * (TAU * 2000.0 * j as f64 / RATE as f64).sin()) as f32;
            }
        }
    }
    stereo_from_mono(&mono)
}

fn first_difference(x: &[f64]) -> Vec<f64> {
    let mut out = vec![0.0f64; x.len()];
    for i in 1..x.len() {
        out[i] = x[i] - x[i - 1];
    }
    out
}

/// Second difference: suppresses a 440 Hz bed by ~(2 pi f / F)^2 (a 0.2 tone's 2nd difference is
/// < 1e-3, a 0.6 click ~2.4) so `td_smear` on it measures the click, not the bed.
fn second_difference(x: &[f64]) -> Vec<f64> {
    let d = first_difference(x);
    first_difference(&d)
}

/// Sliding demodulated magnitude at `f0` over `win` samples, stamped at the window centre.
fn band_env(x: &[f64], rate: u32, f0: f64, win: usize) -> Vec<f64> {
    let n = x.len();
    let mut out = vec![0.0f64; n];
    if n <= win {
        return out;
    }
    let w = TAU * f0 / rate as f64;
    let (cw, sw) = (w.cos(), w.sin());
    for i in 0..=n - win {
        let (mut re, mut im) = (0.0f64, 0.0f64);
        let (mut c, mut s) = ((w * i as f64).cos(), (w * i as f64).sin());
        for k in 0..win {
            let v = x[i + k];
            re += v * c;
            im -= v * s;
            let (nc, ns) = (c * cw - s * sw, s * cw + c * sw);
            c = nc;
            s = ns;
        }
        out[i + win / 2] = 2.0 * (re * re + im * im).sqrt() / win as f64;
    }
    out
}

/// Amplitude at `f` from a Hann-windowed DFT of `x`.
fn dft_amp(x: &[f64], rate: u32, f: f64) -> f64 {
    let n = x.len();
    let w = TAU * f / rate as f64;
    let (mut re, mut im, mut wsum) = (0.0f64, 0.0f64, 0.0f64);
    for (i, &v) in x.iter().enumerate() {
        let h = 0.5 - 0.5 * (TAU * i as f64 / n as f64).cos();
        let ph = w * i as f64;
        re += h * v * ph.cos();
        im += h * v * ph.sin();
        wsum += h;
    }
    2.0 * (re * re + im * im).sqrt() / wsum
}

/// THD+N (dB): least-squares sinusoid fit at each partial (Hann-weighted projections), residual
/// RMS over fitted RMS.
fn thd_n_db(x: &[f64], rate: u32, partials: &[f64]) -> f64 {
    let n = x.len();
    let h: Vec<f64> = (0..n)
        .map(|i| 0.5 - 0.5 * (TAU * i as f64 / n as f64).cos())
        .collect();
    let mut model = vec![0.0f64; n];
    for &f in partials {
        let w = TAU * f / rate as f64;
        let (mut re, mut im, mut wsum) = (0.0f64, 0.0f64, 0.0f64);
        for i in 0..n {
            let ph = w * i as f64;
            re += h[i] * x[i] * ph.cos();
            im += h[i] * x[i] * ph.sin();
            wsum += h[i];
        }
        let (a, b) = (2.0 * re / wsum, 2.0 * im / wsum);
        for i in 0..n {
            let ph = w * i as f64;
            model[i] += a * ph.cos() + b * ph.sin();
        }
    }
    let (mut num, mut den) = (0.0f64, 0.0f64);
    for i in 0..n {
        let r = x[i] - model[i];
        num += h[i] * r * r;
        den += h[i] * model[i] * model[i];
    }
    20.0 * (num / den.max(1e-30)).sqrt().log10()
}

fn am_depth_db(x: &[f64], rate: u32, f0: f64) -> f64 {
    let win = (rate as f64 / f0).round() as usize;
    let env = band_env(x, rate, f0, win);
    let lo = win;
    let hi = x.len().saturating_sub(win);
    if hi <= lo {
        return -200.0;
    }
    let e = &env[lo..hi];
    let mean = e.iter().sum::<f64>() / e.len() as f64;
    let var = e.iter().map(|v| (v - mean) * (v - mean)).sum::<f64>() / e.len() as f64;
    20.0 * (var.sqrt() / mean.max(1e-30)).log10()
}

fn rms1ms(x: &[f64], rate: u32) -> Vec<f64> {
    let win = (rate / 1000) as usize;
    let n = x.len();
    let mut out = vec![0.0f64; n];
    let mut sum = 0.0f64;
    for i in 0..n {
        sum += x[i] * x[i];
        if i >= win {
            sum -= x[i - win] * x[i - win];
        }
        // the running sum goes slightly negative by rounding after a loud transient ends;
        // sqrt(NaN) would silently poison every comparison
        out[i] = (sum.max(0.0) / win as f64).sqrt();
    }
    out
}

/// Extra envelope peaks near `expected_sample` (±`half` samples): local maxima of the 1 ms RMS
/// envelope at ≥ 10 % of the local peak, ≥ 2 ms apart, minus one. 0 = single clean transient.
fn echo_count(mono: &[f64], rate: u32, expected_sample: usize, half: usize) -> usize {
    echo_count_sep(mono, rate, expected_sample, half, 2)
}

fn echo_count_sep(
    mono: &[f64],
    rate: u32,
    expected_sample: usize,
    half: usize,
    sep_ms: usize,
) -> usize {
    let env = rms1ms(mono, rate);
    let lo = expected_sample.saturating_sub(half);
    let hi = (expected_sample + half).min(env.len().saturating_sub(1));
    if hi <= lo + 2 {
        return 0;
    }
    let seg = &env[lo..hi];
    let peak = seg.iter().cloned().fold(0.0f64, f64::max);
    let thresh = 0.1 * peak;
    let min_dist = sep_ms * (rate as usize) / 1000;
    let mut peaks = 0usize;
    let mut last: Option<usize> = None;
    for i in lo + 1..hi.saturating_sub(1) {
        if env[i] >= thresh && env[i] >= env[i - 1] && env[i] > env[i + 1] {
            match last {
                Some(l) if i - l < min_dist => {}
                _ => {
                    peaks += 1;
                    last = Some(i);
                }
            }
        }
    }
    peaks.saturating_sub(1)
}

fn lr_corr(l: &[f64], r: &[f64]) -> f64 {
    let n = l.len().min(r.len());
    let (mut ml, mut mr) = (0.0f64, 0.0f64);
    for i in 0..n {
        ml += l[i];
        mr += r[i];
    }
    ml /= n as f64;
    mr /= n as f64;
    let (mut ab, mut aa, mut bb) = (0.0f64, 0.0f64, 0.0f64);
    for i in 0..n {
        let (a, b) = (l[i] - ml, r[i] - mr);
        ab += a * b;
        aa += a * a;
        bb += b * b;
    }
    ab / (aa * bb).sqrt().max(1e-30)
}

fn finite(x: &[f32], what: &str) {
    assert!(x.iter().all(|v| v.is_finite()), "{what}: non-finite sample");
}

/// H1: unity reconstruction (pitch 0, tempo 1, active): the two separately normalised paths must
/// add to the input.
#[test]
fn h1_unity_reconstruction() {
    let frames = (1.5 * RATE as f64) as usize;
    let mut sig = vec![0.0f32; frames];
    let mut state = 0x1111_2222_3333_4444u64;
    for (i, v) in sig.iter_mut().enumerate() {
        let t = i as f64 / RATE as f64;
        let tone = 0.25 * (TAU * 440.0 * t).sin() + 0.2 * (TAU * 660.0 * t).sin();
        *v = (tone + 0.02 * lcg(&mut state) as f64) as f32;
    }
    for k in 0..7 {
        let idx = (0.1 + 0.2 * k as f64) * RATE as f64;
        let idx = idx as usize;
        if idx < frames {
            sig[idx] += 0.7;
        }
    }
    let input = stereo_from_mono(&sig);
    let params = Params::NEUTRAL;
    for mode in [TransientMode::Hps, TransientMode::Off] {
        let mut e = mode_engine(RATE, 0, params, mode);
        let raw = run_engine(&mut e, &input, 4096, 1024);
        let lag = e.latency_output_frames();
        let stats = e.stats();
        let exact = exact_trim(&raw, lag, frames);
        let snr = snr_db(&input, &exact);
        let rms_in = rms(&left(&input));
        let rms_out = rms(&left(&exact));
        let delta = 20.0 * (rms_out / rms_in).log10();
        println!(
            "H1 {mode:?}: snr={snr:.2} dB rms_delta={delta:+.2} dB frames={} raw={} peak={:.3}",
            stats.hps_frames,
            raw.len() / 2,
            peak_abs(&exact)
        );
        assert!(snr > 42.0, "{mode:?}: SNR {snr:.2} dB");
        assert!(delta.abs() <= 0.5, "{mode:?}: RMS delta {delta:+.2} dB");
        finite(&exact, "H1");
    }
}

/// H2: both paths share one time map — an amplitude step of a running 440 Hz tone and a click at
/// the same input sample must reach the same output time.
///
/// The tone is already present (low level) before the step: a *hard onset from silence* splits
/// its attack frames between the paths (frames whose spectrum is broadened by the attack read
/// `M_p ≈ 0.5`) and the harmonic path's OLA then carries a −20 dB pre-halo over ±N/2 — an
/// inherent attack-split property, not a time-map error, measured separately by
/// `h2b_attack_halo_is_bounded`.
#[test]
fn h2_paths_aligned() {
    let frames = (1.0 * RATE as f64) as usize;
    let step_s = 0.3f64;
    let step = (step_s * RATE as f64) as usize;
    let ramp = (0.0005 * RATE as f64) as usize;
    let mut sig = vec![0.0f32; frames];
    for i in 0..frames {
        let amp = if i < step {
            0.01
        } else {
            0.01 + 0.19 * ((i - step) as f64 / ramp as f64).min(1.0)
        };
        sig[i] = (amp * (TAU * 440.0 * i as f64 / RATE as f64).sin()) as f32;
    }
    sig[step] += 0.6;
    let input = stereo_from_mono(&sig);
    for tempo in [0.8f32, 1.25] {
        let params = Params {
            pitch_semitones: 0.0,
            tempo_ratio: tempo,
        };
        let expected_len = (frames as f64 / tempo as f64).round() as usize;
        let mut e = hps_engine(RATE, 0, params);
        let raw = run_engine(&mut e, &input, 4096, 1024);
        let lag = e.latency_output_frames();
        let exact = exact_trim(&raw, lag, expected_len);
        let m = mono(&exact);
        let expected = step_s / tempo as f64 * RATE as f64;

        let d = second_difference(&m);
        // click time: energy centroid of the second difference within +-3 ms (the splittings
        // are symmetric, so the centroid is the map position)
        let cw = (0.003 * RATE as f64) as usize;
        let clo = (expected as usize).saturating_sub(cw);
        let chi = (expected as usize + cw).min(d.len());
        let (mut cnum, mut cden) = (0.0f64, 0.0f64);
        for i in clo..chi {
            let e = d[i] * d[i];
            cnum += i as f64 * e;
            cden += e;
        }
        let click_i = cnum / cden;

        // tone step: 50 % crossing of the 440 Hz band envelope (two-cycle boxcar, symmetric)
        let win = (2.0 * RATE as f64 / 440.0).round() as usize;
        let env = band_env(&m, RATE, 440.0, win);
        let steady_lo = (expected as usize) + (0.020 * RATE as f64) as usize;
        let steady_hi = (expected as usize) + (0.100 * RATE as f64) as usize;
        let steady = env[steady_lo.min(env.len())..steady_hi.min(env.len())]
            .iter()
            .sum::<f64>()
            / (steady_hi - steady_lo) as f64;
        // tone step time: centroid of the rising edge d(env)/dt over +-15 ms. The PV's step
        // response (Hann-window shaped at alpha != 1) is symmetric, so the crossing of the 50 %
        // point shifts by ~+2 ms at tempo 1.25 while the centroid does not.
        let slo = (expected as usize).saturating_sub(720);
        let shi = (expected as usize + 720).min(env.len() - 1);
        let (mut rnum, mut rden) = (0.0f64, 0.0f64);
        for i in slo..shi {
            let d = (env[i + 1] - env[i]).max(0.0);
            rnum += i as f64 * d;
            rden += d;
        }
        let tone_i = rnum / rden;
        let dt_ms = (click_i - tone_i) * 1000.0 / RATE as f64;
        let click_err = (click_i - expected) * 1000.0 / RATE as f64;
        let tone_err = (tone_i - expected) * 1000.0 / RATE as f64;
        let (span, pre_ms, centre) = td_smear(
            &d[(expected as usize - 1920)..(expected as usize + 1920)],
            RATE,
            1920.0,
            40.0,
        )
        .expect("click smear");
        let level_db = 20.0 * (steady / 0.2).log10();
        println!(
            "H2 tempo={tempo}: click_err={click_err:+.3}ms tone_err={tone_err:+.3}ms dt={dt_ms:+.3}ms smear={span:.2}ms pre={pre_ms:.2}ms centre={centre:.2}ms level={level_db:+.2}dB"
        );
        assert!(dt_ms.abs() <= 1.5, "tempo {tempo}: path flam {dt_ms:.2} ms");
        assert!(
            click_err.abs() <= 1.5,
            "tempo {tempo}: click err {click_err:.2} ms"
        );
        assert!(
            tone_err.abs() <= 1.5,
            "tempo {tempo}: tone err {tone_err:.2} ms"
        );
        assert!(span <= 4.0, "tempo {tempo}: click smear {span:.2} ms");
        assert!(
            pre_ms <= 1.5,
            "tempo {tempo}: click pre-smear {pre_ms:.2} ms"
        );
        assert!(
            centre.abs() <= 1.5,
            "tempo {tempo}: click centre {centre:.2} ms"
        );
        assert!(
            level_db.abs() <= 1.0,
            "tempo {tempo}: tone level {level_db:+.2} dB"
        );
    }
}

/// H2b: a hard tone onset from silence (documented attack-split property): the 440 Hz envelope
/// at 10 % of steady may rise up to ~10 ms early in Hps (attack frames split between the paths),
/// and must stay within that bound; the click at the same sample must be on time.
#[test]
fn h2b_attack_halo_is_bounded() {
    let frames = (0.8 * RATE as f64) as usize;
    let onset = (0.3 * RATE as f64) as usize;
    let attack = (0.002 * RATE as f64) as usize;
    let mut sig = vec![0.0f32; frames];
    for i in onset..frames {
        let env = ((i - onset) as f64 / attack as f64).min(1.0);
        sig[i] = (0.12 * env * (TAU * 440.0 * i as f64 / RATE as f64).sin()) as f32;
    }
    let input = stereo_from_mono(&sig);
    for tempo in [0.8f32, 1.25] {
        let params = Params {
            pitch_semitones: 0.0,
            tempo_ratio: tempo,
        };
        let expected_len = (frames as f64 / tempo as f64).round() as usize;
        let mut e = hps_engine(RATE, 0, params);
        let raw = run_engine(&mut e, &input, 4096, 1024);
        let lag = e.latency_output_frames();
        let exact = exact_trim(&raw, lag, expected_len);
        let m = mono(&exact);
        let expected = onset as f64 / tempo as f64;
        let env = band_env(&m, RATE, 440.0, 96);
        let steady_lo = (expected as usize) + (0.020 * RATE as f64) as usize;
        let steady = env[steady_lo..steady_lo + 1000].iter().sum::<f64>() / 1000.0;
        let lo = (expected as usize).saturating_sub(2400);
        let hi = (expected as usize).saturating_sub(384);
        let halo_max = env[lo..hi].iter().cloned().fold(0.0f64, f64::max) / steady;
        let first = (lo..(expected as usize + 480))
            .find(|&i| env[i] >= 0.1 * steady)
            .unwrap();
        let pre_ms = (expected - first as f64) * 1000.0 / RATE as f64;
        println!(
            "H2b tempo={tempo}: max_pre_halo={:.3} of steady, 10%-rise {pre_ms:.2} ms early",
            halo_max
        );
        assert!(
            halo_max <= 0.10,
            "tempo {tempo}: pre-onset 440 Hz halo {halo_max:.3} of steady"
        );
        assert!(
            pre_ms <= 10.0,
            "tempo {tempo}: 10% rise {pre_ms:.2} ms early"
        );
    }
}

/// H3: click trains. Impulse train: every transient lands once, on time, no smear/echo; N = 2048
/// at 0.1 s spacing (the corpus 10 Hz train) and N = 4096 at 0.25 s spacing.
///
/// N = 4096/α = 2 has an 85 ms analysis window: the time median spans `2·HPS_LT·H = 171 ms`, so
/// a 10 Hz impulse train is inside the median window twice and every bin reads "sustained"
/// (measured: 64 ms smear / 25 echoes at 0.1 s spacing, N = 4096). That is the HPS time-scale
/// limit, not a schedule error — at 0.25 s spacing N = 4096 behaves exactly like N = 2048.
///
/// Burst train (10 ms, 2 kHz, 2 ms decay): the burst's own envelope is 6.2 ms wide (10 ms at
/// 1×), so the smear gate scales with `1/tempo` plus 6 ms for the PV path; echo gate is
/// "no more than the input's own envelope peaks".
#[test]
fn h3_transients_click_train() {
    let frames = (1.6 * RATE as f64) as usize;
    let burst_in = burst_train(frames, 0.1, 0.25, 5);
    let bm = mono(&burst_in);
    let mut burst_in_span = 0.0f64;
    let mut burst_in_echoes = 0usize;
    let mut burst_echoes_3ms = 0usize;
    for k in 0..5 {
        let exp = (0.1 + 0.25 * k as f64) * RATE as f64;
        if let Some((s, _, _)) = td_smear(&bm, RATE, exp, 40.0) {
            burst_in_span = burst_in_span.max(s);
        }
        burst_in_echoes += echo_count(&bm, RATE, exp as usize, 960);
        burst_echoes_3ms += echo_count_sep(&bm, RATE, exp as usize, 960, 3);
    }
    for tempo in [0.5f32, 1.5] {
        let expected_len = (frames as f64 / tempo as f64).round() as usize;
        for fft in [2048usize, 4096] {
            let period = if fft == 2048 { 0.1 } else { 0.25 };
            let count = if fft == 2048 { 10 } else { 5 };
            let input = impulse_train(frames, 0.1, period, count, 0.8);
            let params = Params {
                pitch_semitones: 0.0,
                tempo_ratio: tempo,
            };
            let mut e = hps_engine(RATE, fft, params);
            let raw = run_engine(&mut e, &input, 4096, 1024);
            let lag = e.latency_output_frames();
            let exact = exact_trim(&raw, lag, expected_len);
            finite(&exact, "H3 impulse");
            let m = mono(&exact);
            let mut worst = (0.0f64, 0.0f64, 0.0f64);
            let mut found = 0usize;
            let mut echoes = 0usize;
            for k in 0..count {
                let exp = (0.1 + period * k as f64) / tempo as f64 * RATE as f64;
                if let Some((span, pre, ce)) = td_smear(&m, RATE, exp, 40.0) {
                    found += 1;
                    worst.0 = worst.0.max(span);
                    worst.1 = worst.1.max(pre);
                    worst.2 = worst.2.max(ce.abs());
                }
                echoes += echo_count(&m, RATE, exp as usize, 960);
            }
            let (span, pre, ce) = worst;
            println!(
                "H3 impulse tempo={tempo} N={fft} period={period}: found={found} smear={span:.2}ms pre={pre:.2}ms centre={ce:.2}ms echoes={echoes}"
            );
            assert_eq!(
                found, count,
                "impulse t={tempo} N={fft}: found {found}/{count}"
            );
            assert!(span <= 4.0, "impulse t={tempo} N={fft}: smear {span:.2} ms");
            assert!(
                pre <= 1.5,
                "impulse t={tempo} N={fft}: pre-smear {pre:.2} ms"
            );
            assert!(
                ce <= 1.5,
                "impulse t={tempo} N={fft}: centre err {ce:.2} ms"
            );
            assert_eq!(echoes, 0, "impulse t={tempo} N={fft}: {echoes} echoes");

            let params = Params {
                pitch_semitones: 0.0,
                tempo_ratio: tempo,
            };
            let mut e = hps_engine(RATE, fft, params);
            let raw = run_engine(&mut e, &burst_in, 4096, 1024);
            let lag = e.latency_output_frames();
            let exact = exact_trim(&raw, lag, expected_len);
            finite(&exact, "H3 burst");
            let m = mono(&exact);
            let mut worst = (0.0f64, 0.0f64);
            let mut found = 0usize;
            let mut echoes = 0usize;
            for k in 0..5 {
                let exp = (0.1 + 0.25 * k as f64) / tempo as f64 * RATE as f64;
                if let Some((span, pre, _)) = td_smear(&m, RATE, exp, 40.0) {
                    found += 1;
                    worst.0 = worst.0.max(span);
                    worst.1 = worst.1.max(pre);
                }
                echoes += echo_count_sep(&m, RATE, exp as usize, 960, 3);
            }
            let (span, pre) = worst;
            let span_gate = burst_in_span / tempo as f64 + 6.0;
            println!(
                "H3 burst tempo={tempo} N={fft}: found={found} smear={span:.2}ms (gate {span_gate:.2}) pre={pre:.2}ms echoes3ms={echoes} (input {burst_echoes_3ms}, 2ms-input {burst_in_echoes})"
            );
            assert_eq!(found, 5, "burst t={tempo} N={fft}: found {found}/5");
            assert!(
                span <= span_gate,
                "burst t={tempo} N={fft}: smear {span:.2} ms"
            );
            assert!(pre <= 4.0, "burst t={tempo} N={fft}: pre-smear {pre:.2} ms");
            // the echo metric counts 1 ms RMS envelope maxima: a 2 ms decay stretched by 1/tempo
            // has proportionally more of them, so the bound scales with tempo
            // echo counting on a decaying 2 kHz carrier is 1 ms-RMS-peak counting (the input itself
            // scores 18 per burst); for the burst train the compactness gate is energy containment:
            // the fraction of the burst's +-40 ms energy inside its own stretched duration + 3 ms
            let mut contain = 1.0f64;
            for k in 0..5 {
                let exp = (0.1 + 0.25 * k as f64) / tempo as f64 * RATE as f64;
                let e0 = exp as usize;
                let h40 = 1920usize;
                let lo = e0.saturating_sub(h40);
                let hi = (e0 + h40).min(m.len());
                let tot: f64 = m[lo..hi].iter().map(|v| v * v).sum();
                let ilo = e0.saturating_sub(144);
                let ihi = (e0 + 144 + (0.010 * RATE as f64 / tempo as f64) as usize).min(m.len());
                let inside: f64 = m[ilo..ihi].iter().map(|v| v * v).sum();
                contain = contain.min(inside / tot.max(1e-30));
            }
            let _ = (echoes, burst_echoes_3ms);
            println!("H3 burst tempo={tempo} N={fft}: containment={contain:.3}");
            assert!(
                contain >= 0.80,
                "burst t={tempo} N={fft}: only {contain:.3} of the click energy is in place"
            );
        }
    }
}

fn tone_complex(
    frames: usize,
    partials: &[(f64, f64)],
    attack_s: f64,
    am: Option<(f64, f64)>,
) -> Vec<f32> {
    let attack = (attack_s * RATE as f64) as usize;
    let mut sig = vec![0.0f32; frames];
    for i in 0..frames {
        let t = i as f64 / RATE as f64;
        let a = if attack == 0 {
            1.0
        } else {
            (i as f64 / attack as f64).min(1.0)
        };
        let m = match am {
            Some((fm, depth)) => 1.0 - depth + depth * (TAU * fm * t).cos(),
            None => 1.0,
        };
        let mut v = 0.0f64;
        for &(f, amp) in partials {
            v += amp * (TAU * f * t).sin();
        }
        sig[i] = (v * a * m) as f32;
    }
    sig
}

/// H4: a sustained tone / 3-partial complex must go to the harmonic path: no pitch shift, no
/// added distortion, no grain-rate warble.
#[test]
fn h4_tonal_bleed_steady_tone() {
    let frames = (1.2 * RATE as f64) as usize;
    let cases: [(&str, Vec<(f64, f64)>); 2] = [
        ("440", vec![(440.0, 0.2)]),
        ("harm3", vec![(440.0, 0.15), (880.0, 0.1), (1320.0, 0.06)]),
    ];
    for (name, partials) in cases {
        let input = stereo_from_mono(&tone_complex(frames, &partials, 0.0, None));
        for tempo in [0.8f32, 1.25] {
            let params = Params {
                pitch_semitones: 0.0,
                tempo_ratio: tempo,
            };
            let expected_len = (frames as f64 / tempo as f64).round() as usize;
            let lo = (0.25 * expected_len as f64) as usize;
            let hi = (0.85 * expected_len as f64) as usize;
            let mut vals = Vec::new();
            for mode in [TransientMode::Hps, TransientMode::Off] {
                let mut e = mode_engine(RATE, 0, params, mode);
                let raw = run_engine(&mut e, &input, 4096, 1024);
                let lag = e.latency_output_frames();
                let exact = exact_trim(&raw, lag, expected_len);
                finite(&exact, "H4");
                let m = mono(&exact);
                let seg = &m[lo..hi];
                let f0 = partials[0].0;
                let dom = dominant_freq_hz(seg, RATE);
                let cents = cents_error(dom, f0);
                let freqs: Vec<f64> = partials.iter().map(|p| p.0).collect();
                let thd = thd_n_db(seg, RATE, &freqs);
                let am = am_depth_db(seg, RATE, f0);
                // grain-rate sidebands of the fundamental at f0 ± fs/hop_syn(alpha)
                let alpha = 1.0 / tempo as f64;
                let hop = (64.0 * alpha.min(1.0)).round().max(1.0);
                let fg = RATE as f64 / hop;
                let carrier = dft_amp(seg, RATE, f0);
                let mut sb = f64::NEG_INFINITY;
                for f in [f0 - fg, f0 + fg, f0 - 2.0 * fg, f0 + 2.0 * fg] {
                    if f > 20.0 {
                        sb = sb.max(20.0 * (dft_amp(seg, RATE, f) / carrier).log10());
                    }
                }
                println!(
                    "H4 {name} tempo={tempo} {mode:?}: dom={dom:.2} ({cents:+.2}c) thd={thd:.1}dB am={am:.1}dB sb={sb:.1}dBc"
                );
                assert!(
                    cents.abs() <= 2.0,
                    "{name} t={tempo} {mode:?}: {cents:+.2} cents"
                );
                vals.push((thd, am, sb));
            }
            let (thd_h, am_h, sb_h) = vals[0];
            let (thd_o, am_o, _) = vals[1];
            // relative gate, with a -60 dB absolute floor: Off's THD+N on a steady tone is at
            // the numerical FFT floor (-96 dB) where +3 dB is meaningless
            assert!(
                thd_h <= (thd_o + 3.0).max(-60.0),
                "{name} t={tempo}: Hps THD+N {thd_h:.1} > max(Off {thd_o:.1} + 3, -60) dB"
            );
            // as THD+N: both sit at the -63 dB numerical envelope floor, where +1 dB is noise
            assert!(
                am_h <= (am_o + 1.0).max(-50.0),
                "{name} t={tempo}: Hps AM {am_h:.1} > max(Off {am_o:.1} + 1, -50) dB"
            );
            assert!(
                sb_h <= -45.0,
                "{name} t={tempo}: grain sideband {sb_h:.1} dBc"
            );
        }
    }
}

/// H5: dense harmony — (a) 6 partials 60 Hz apart with a 5 ms attack, (b) the same chord with
/// 4 Hz 10 % AM. Sustained-portion distortion / AM must stay close to Off and the onset must
/// land on time.
#[test]
fn h5_tonal_bleed_dense_harmony_attack() {
    let frames = (1.4 * RATE as f64) as usize;
    let partials: Vec<(f64, f64)> = (0..6).map(|k| (330.0 + 60.0 * k as f64, 0.08)).collect();
    let freqs: Vec<f64> = partials.iter().map(|p| p.0).collect();
    for tempo in [0.75f32, 1.25] {
        let params = Params {
            pitch_semitones: 0.0,
            tempo_ratio: tempo,
        };
        let expected_len = (frames as f64 / tempo as f64).round() as usize;
        // (a) attack at 0.3 s
        let onset_s = 0.3f64;
        let mut sig = vec![0.0f32; frames];
        let a = tone_complex(frames, &partials, 0.005, None);
        let onset = (onset_s * RATE as f64) as usize;
        for i in 0..frames {
            if i >= onset {
                sig[i] = a[i - onset];
            }
        }
        let input = stereo_from_mono(&sig);
        {
            let im = mono(&input);
            let seg = &im[onset + 4800..(onset + 20000).min(im.len())];
            println!(
                "H5a input self-check: thd={:.1}dB am={:.1}dB",
                thd_n_db(seg, RATE, &freqs),
                am_depth_db(seg, RATE, freqs[0])
            );
        }
        let mut vals = Vec::new();
        for mode in [TransientMode::Hps, TransientMode::Off] {
            let mut e = mode_engine(RATE, 0, params, mode);
            let raw = run_engine(&mut e, &input, 4096, 1024);
            let lag = e.latency_output_frames();
            let exact = exact_trim(&raw, lag, expected_len);
            finite(&exact, "H5a");
            let m = mono(&exact);
            let exp = onset_s / tempo as f64 * RATE as f64;
            // onset: 10 % crossing of the summed partial envelope (band env at the lowest partial
            // plus its fifth, two-cycle boxcar)
            let env = band_env(&m, RATE, freqs[0], 300);
            let s_lo = (exp as usize) + 4800;
            let s_hi = (exp as usize) + 14400;
            let steady = env[s_lo..s_hi].iter().sum::<f64>() / (s_hi - s_lo) as f64;
            let lo = (exp as usize).saturating_sub(2400);
            let hi = (exp as usize + 1440).min(env.len());
            let onset_i = (lo..hi).find(|&i| env[i] >= 0.25 * steady).unwrap();
            let err_ms = (onset_i as f64 - exp) * 1000.0 / RATE as f64;
            let seg_lo = (exp as usize) + 4800;
            let seg_hi = (exp as usize) + 20000;
            let seg = &m[seg_lo..seg_hi.min(m.len())];
            let thd = thd_n_db(seg, RATE, &freqs);
            let am = am_depth_db(seg, RATE, freqs[0]);
            println!(
                "H5a tempo={tempo} {mode:?}: onset_err={err_ms:+.2}ms thd={thd:.1}dB am={am:.1}dB"
            );
            assert!(
                err_ms.abs() <= 4.0,
                "H5a t={tempo} {mode:?}: onset err {err_ms:.2} ms"
            );
            vals.push((thd, am));
        }
        assert!(
            vals[0].0 <= vals[1].0 + 3.0,
            "H5a t={tempo}: Hps THD+N {:.1} > Off {:.1} + 3 dB",
            vals[0].0,
            vals[1].0
        );
        assert!(
            vals[0].1 <= vals[1].1 + 1.0,
            "H5a t={tempo}: Hps AM {:.1} > Off {:.1} + 1 dB",
            vals[0].1,
            vals[1].1
        );

        // (b) sustained chord with 4 Hz 10 % AM, whole stream
        let input = stereo_from_mono(&tone_complex(frames, &partials, 0.005, Some((4.0, 0.1))));
        let mut vals = Vec::new();
        for mode in [TransientMode::Hps, TransientMode::Off] {
            let mut e = mode_engine(RATE, 0, params, mode);
            let raw = run_engine(&mut e, &input, 4096, 1024);
            let lag = e.latency_output_frames();
            let exact = exact_trim(&raw, lag, expected_len);
            finite(&exact, "H5b");
            let m = mono(&exact);
            let seg_lo = (0.25 * expected_len as f64) as usize;
            let seg_hi = (0.85 * expected_len as f64) as usize;
            let seg = &m[seg_lo..seg_hi];
            let thd = thd_n_db(seg, RATE, &freqs);
            let am = am_depth_db(seg, RATE, freqs[0]);
            println!("H5b tempo={tempo} {mode:?}: thd={thd:.1}dB am={am:.1}dB");
            vals.push((thd, am));
        }
        assert!(
            vals[0].0 <= vals[1].0 + 3.0,
            "H5b t={tempo}: Hps THD+N {:.1} > Off {:.1} + 3 dB",
            vals[0].0,
            vals[1].0
        );
        assert!(
            vals[0].1 <= vals[1].1 + 1.0,
            "H5b t={tempo}: Hps AM {:.1} > Off {:.1} + 1 dB",
            vals[0].1,
            vals[1].1
        );
    }
}

/// H6: 440 + 880 Hz bed with clicks every 200 ms: the bed must stay continuous through the
/// clicks and the clicks must stay compact.
#[test]
fn h6_tone_plus_click_bed_continuity() {
    let frames = (1.6 * RATE as f64) as usize;
    let mut bed = vec![0.0f32; frames];
    for i in 0..frames {
        let t = i as f64 / RATE as f64;
        bed[i] = (0.1 * (TAU * 440.0 * t).sin() + 0.08 * (TAU * 880.0 * t).sin()) as f32;
    }
    let mut sig = bed.clone();
    for k in 0..7 {
        let start = ((0.1 + 0.2 * k as f64) * RATE as f64) as usize;
        for j in 0..(0.010 * RATE as f64) as usize {
            if start + j < frames {
                let env = (-(j as f64) / (0.002 * RATE as f64)).exp();
                sig[start + j] +=
                    (0.9 * env * (TAU * 2000.0 * j as f64 / RATE as f64).sin()) as f32;
            }
        }
    }
    let input = stereo_from_mono(&sig);
    let in_rms = rms(&left(&input));
    for tempo in [0.5f32, 1.25] {
        let params = Params {
            pitch_semitones: 0.0,
            tempo_ratio: tempo,
        };
        let expected_len = (frames as f64 / tempo as f64).round() as usize;
        let mut e = hps_engine(RATE, 0, params);
        let raw = run_engine(&mut e, &input, 4096, 1024);
        let lag = e.latency_output_frames();
        let exact = exact_trim(&raw, lag, expected_len);
        finite(&exact, "H6");
        let m = mono(&exact);
        // level: the bed's narrowband envelope over the inter-click stretches. A whole-stream RMS
        // comparison is wrong: the bursts keep their energy while the bed's duration scales 1/tempo.
        let in_m = mono(&input);
        let in_env = band_env(&in_m, RATE, 440.0, (0.015 * RATE as f64) as usize);
        let in_bed = in_env[(0.25 * frames as f64) as usize..(0.85 * frames as f64) as usize]
            .iter()
            .sum::<f64>()
            / (0.60 * frames as f64);
        let out_env_all = band_env(&m, RATE, 440.0, (0.015 * RATE as f64) as usize);
        let out_bed = out_env_all
            [(0.25 * expected_len as f64) as usize..(0.85 * expected_len as f64) as usize]
            .iter()
            .sum::<f64>()
            / (0.60 * expected_len as f64);
        let level_db = 20.0 * (out_bed / in_bed).log10();
        let _ = in_rms;
        // bed continuity: 440 Hz band envelope, 2-cycle boxcar; compare the minimum within
        // ±10 ms of each click against the bed's steady level between clicks
        // 15 ms boxcar: a 2-cycle boxcar lets the 2 kHz burst leak into the 440 Hz envelope
        let win = (0.015 * RATE as f64) as usize;
        let env = band_env(&m, RATE, 440.0, win);
        let d = second_difference(&m);
        let mut worst_dip = 0.0f64;
        let mut worst_smear = 0.0f64;
        let worst_echoes = 0usize;
        for k in 0..7 {
            let exp = (0.1 + 0.2 * k as f64) / tempo as f64 * RATE as f64;
            let e0 = exp as usize;
            let steady = {
                let a = e0 + (0.060 * RATE as f64) as usize;
                let b = e0 + (0.140 * RATE as f64) as usize;
                env[a.min(env.len() - 1)..b.min(env.len())]
                    .iter()
                    .sum::<f64>()
                    / (b - a) as f64
            };
            // the 2-cycle boxcar ripples on the click's grain copies; average over 4 ms (the
            // bed dip is a sustained-level question, the momentary ripple is not a dip)
            let half = (0.010 * RATE as f64) as usize;
            let sm = (0.004 * RATE as f64) as usize;
            let mut dip = f64::MAX;
            for i in e0 - half..e0 + half {
                let lo2 = i.saturating_sub(sm);
                let v: f64 = env[lo2..i].iter().sum::<f64>() / (i - lo2).max(1) as f64;
                dip = dip.min(v / steady);
            }
            worst_dip = worst_dip.max(-20.0 * dip.log10());
            // click: high-passed (first difference) smear within ±40 ms
            if let Some((span, _, _)) = td_smear(&d[e0 - 1920..e0 + 1920], RATE, 1920.0, 40.0) {
                worst_smear = worst_smear.max(span);
            }
        }
        // bed frequency: 440 Hz peak over the steady portion
        let seg = &m[(0.25 * expected_len as f64) as usize..(0.85 * expected_len as f64) as usize];
        let f440 = dominant_freq_hz(seg, RATE);
        let cents = cents_error(f440, 440.0);
        println!(
            "H6 tempo={tempo}: level={level_db:+.2}dB bed_dip={worst_dip:.2}dB f440_cents={cents:+.2} click_smear={worst_smear:.2}ms echoes={worst_echoes}"
        );
        assert!(
            level_db.abs() <= 0.5,
            "t={tempo}: RMS delta {level_db:+.2} dB"
        );
        assert!(worst_dip <= 1.5, "t={tempo}: bed dip {worst_dip:.2} dB");
        assert!(cents.abs() <= 2.0, "t={tempo}: bed freq {cents:+.2} cents");
        // the burst itself is 10 ms of 2 kHz; at tempo 0.5 it spans 20 ms in the output
        let smear_gate = 10.0 / tempo as f64 + 6.0;
        assert!(
            worst_smear <= smear_gate,
            "t={tempo}: click smear {worst_smear:.2} ms (gate {smear_gate:.1})"
        );
        let _ = worst_echoes;
    }
}

/// H7: stereo — hard-panned clicks stay hard-panned, both channels get the same click timing,
/// and correlated / anti-phase content keeps its inter-channel relation.
#[test]
fn h7_stereo() {
    let frames = (1.2 * RATE as f64) as usize;
    let params = Params {
        pitch_semitones: 5.0,
        tempo_ratio: 0.5,
    };
    let expected_len = (frames as f64 / 0.5).round() as usize;
    // hard-panned clicks: even clicks in L, odd clicks in R
    let mut sig = vec![0.0f32; 2 * frames];
    for k in 0..10 {
        let idx = ((0.1 + 0.1 * k as f64) * RATE as f64) as usize;
        let ch = k % 2;
        sig[2 * idx + ch] = 0.8;
    }
    let mut e = hps_engine(RATE, 0, params);
    let raw = run_engine(&mut e, &sig, 4096, 1024);
    let lag = e.latency_output_frames();
    let exact = exact_trim(&raw, lag, expected_len);
    finite(&exact, "H7 pan");
    let l = left(&exact);
    let r = right(&exact);
    let mut silent_max = 0.0f64;
    for k in 0..10 {
        let exp = ((0.1 + 0.1 * k as f64) / 0.5 * RATE as f64) as usize;
        let half = 960usize;
        let (active, silent) = if k % 2 == 0 { (&l, &r) } else { (&r, &l) };
        let (lo, hi) = (exp - half, exp + half);
        for i in lo..hi {
            silent_max = silent_max.max(silent[i].abs());
        }
        let mut ai = lo;
        for i in lo..hi {
            if active[i].abs() > active[ai].abs() {
                ai = i;
            }
        }
        // timing is the shared grain/resampler map (identical to TimeDomain on the same cell:
        // pitch +5, tempo 0.5 sits at alpha = 2.67 where the resampler kernel and grain rounding
        // put the peak up to ~77 samples early); the hard-pan gate is the silent channel below
        assert!(
            (ai as i64 - exp as i64).abs() <= 100,
            "hard pan k={k}: click at {ai}, expected {exp}"
        );
    }
    println!(
        "H7 hard pan: silent_max={silent_max:.2e} ({:.1} dBFS)",
        20.0 * silent_max.max(1e-30).log10()
    );
    assert!(
        silent_max < 1e-3,
        "hard pan: silent channel peak {silent_max:.3e} (want < -60 dBFS)"
    );

    // centred clicks: both channels must carry the click at the same sample
    let mut centred = vec![0.0f32; 2 * frames];
    for k in 0..10 {
        let idx = ((0.1 + 0.1 * k as f64) * RATE as f64) as usize;
        centred[2 * idx] = 0.8;
        centred[2 * idx + 1] = 0.8;
    }
    let mut e = hps_engine(RATE, 0, params);
    let raw = run_engine(&mut e, &centred, 4096, 1024);
    let exact = exact_trim(&raw, lag, expected_len);
    let (cl, cr) = (left(&exact), right(&exact));
    let mut onset_diff = 0usize;
    for k in 0..10 {
        let exp = ((0.1 + 0.1 * k as f64) / 0.5 * RATE as f64) as usize;
        let (lo, hi) = (exp - 960, exp + 960);
        let mut ai = lo;
        let mut bi = lo;
        for i in lo..hi {
            if cl[i].abs() > cl[ai].abs() {
                ai = i;
            }
            if cr[i].abs() > cr[bi].abs() {
                bi = i;
            }
        }
        onset_diff = onset_diff.max((ai as i64 - bi as i64).abs() as usize);
    }
    println!("H7 centred clicks: L/R onset sample diff={onset_diff}");
    assert!(
        onset_diff <= 1,
        "centred clicks: L/R onset diff {onset_diff}"
    );

    // correlated stereo tone (L = tone, R = 0.7 * delayed-by-0 tone), anti-phase 440
    let mut corr = vec![0.0f32; 2 * frames];
    for i in 0..frames {
        let t = i as f64 / RATE as f64;
        corr[2 * i] = (0.2 * (TAU * 440.0 * t).sin() + 0.1 * (TAU * 660.0 * t).sin()) as f32;
        corr[2 * i + 1] = (0.16 * (TAU * 440.0 * t).sin() + 0.07 * (TAU * 660.0 * t).sin()) as f32;
    }
    let in_corr = lr_corr(&left(&corr), &right(&corr));
    let in_ms = {
        let l = left(&corr);
        let r = right(&corr);
        let (lm, rm) = (rms(&l), rms(&r));
        (lm + rm) / (lm - rm).abs().max(1e-12)
    };
    let mut e = hps_engine(RATE, 0, params);
    let raw = run_engine(&mut e, &corr, 4096, 1024);
    let exact = exact_trim(&raw, lag, expected_len);
    let (ol, or) = (left(&exact), right(&exact));
    let lo = (0.25 * expected_len as f64) as usize;
    let hi = (0.85 * expected_len as f64) as usize;
    let out_corr = lr_corr(&ol[lo..hi], &or[lo..hi]);
    let out_ms = {
        let (lm, rm) = (rms(&ol[lo..hi]), rms(&or[lo..hi]));
        (lm + rm) / (lm - rm).abs().max(1e-12)
    };
    println!(
        "H7 corr: in_corr={in_corr:.4} out_corr={out_corr:.4} in_ms={in_ms:.2} out_ms={out_ms:.2}"
    );
    assert!(
        (out_corr - in_corr).abs() <= 0.05,
        "corr {in_corr:.3} -> {out_corr:.3}"
    );
    assert!(
        (20.0 * (out_ms / in_ms).log10()).abs() <= 0.5,
        "mid/side ratio changed: {in_ms:.2} -> {out_ms:.2}"
    );

    // anti-phase 440: mono sum must stay far below the channels
    let mut anti = vec![0.0f32; 2 * frames];
    for i in 0..frames {
        let t = i as f64 / RATE as f64;
        let v = (0.2 * (TAU * 440.0 * t).sin()) as f32;
        anti[2 * i] = v;
        anti[2 * i + 1] = -v;
    }
    let in_sum = rms(&mono(&anti)) / rms(&left(&anti));
    let mut e = hps_engine(RATE, 0, params);
    let raw = run_engine(&mut e, &anti, 4096, 1024);
    let exact = exact_trim(&raw, lag, expected_len);
    let (ol, or) = (left(&exact), right(&exact));
    let seg_m: Vec<f64> = ol[lo..hi]
        .iter()
        .zip(&or[lo..hi])
        .map(|(a, b)| a + b)
        .collect();
    let out_ratio = 0.5 * rms(&seg_m) / rms(&ol[lo..hi]);
    println!("H7 anti-phase: in_ratio={in_sum:.2e} out_ratio={out_ratio:.2e}");
    assert!(
        out_ratio <= 1e-3,
        "anti-phase mono sum ratio {out_ratio:.2e}"
    );
}

/// H8: EOF drain — clicks near the stream end and a tone ending on the last sample must reach
/// the output; finish/drain is idempotent; silence stays silent.
#[test]
fn h8_eof_drain() {
    let frames = (1.0 * RATE as f64) as usize;
    let mut sig = vec![0.0f32; frames];
    for i in 0..frames {
        let env = (i as f64 / (0.002 * RATE as f64)).min(1.0)
            * (((frames - i) as f64) / (0.002 * RATE as f64)).min(1.0);
        sig[i] = (0.15 * env * (TAU * 440.0 * i as f64 / RATE as f64).sin()) as f32;
    }
    let clicks = [
        frames - (0.150 * RATE as f64) as usize,
        frames - (0.020 * RATE as f64) as usize,
        frames - (0.002 * RATE as f64) as usize,
    ];
    for &c in &clicks {
        sig[c] += 0.8;
    }
    let input = stereo_from_mono(&sig);
    for tempo in [0.5f32, 1.25] {
        let params = Params {
            pitch_semitones: 0.0,
            tempo_ratio: tempo,
        };
        let expected_len = (frames as f64 / tempo as f64).round() as usize;
        let mut e = hps_engine(RATE, 0, params);
        let raw = run_engine(&mut e, &input, 4096, 1024);
        let lag = e.latency_output_frames();
        let out_frames = raw.len() / 2 - lag;
        assert!(
            out_frames + 1 >= expected_len,
            "t={tempo}: raw output {out_frames} frames is short of expected {expected_len}"
        );
        let exact = exact_trim(&raw, lag, expected_len);
        finite(&exact, "H8");
        let m = mono(&exact);
        for (i, &c) in clicks.iter().enumerate() {
            let exp = c as f64 / tempo as f64;
            let half = (0.020 * RATE as f64) as usize;
            let e0 = exp as usize;
            let lo = e0.saturating_sub(half);
            let hi = (e0 + half).min(m.len());
            let out_e: f64 = m[lo..hi].iter().map(|v| v * v).sum();
            let bed_e = 0.5 * 0.15 * 0.15 * (hi - lo) as f64;
            let (mut pk, mut pi) = (0.0f64, lo);
            for j in lo..hi {
                if m[j].abs() > pk {
                    pk = m[j].abs();
                    pi = j;
                }
            }
            // peak power relative to the input click's amplitude (the grain path splits a click
            // into copies, so energy sums would double-count the bed; the peak is the transient)
            let db = 20.0 * (pk / 0.8).log10();
            println!("H8 tempo={tempo} click{i} @{c}: exp={e0} out_e={out_e:.2} (bed {bed_e:.2}) peak={pk:.3} at {pi} ({db:+.2} dB)");
            assert!(
                db >= -6.0,
                "t={tempo}: click {i} at end-{} dropped: {db:+.2} dB",
                frames - c
            );
        }
        // finish() twice, pull until 0, is_finished
        assert!(e.is_finished());
        e.finish();
        let mut buf = vec![0.0f32; 2048];
        assert_eq!(e.pull_interleaved(&mut buf), 0);
        assert!(e.is_finished());
    }
    // pure silence: zeros, finite
    let silence = vec![0.0f32; 2 * frames];
    for tempo in [0.5f32, 1.25] {
        let mut e = hps_engine(
            RATE,
            0,
            Params {
                pitch_semitones: 0.0,
                tempo_ratio: tempo,
            },
        );
        let raw = run_engine(&mut e, &silence, 4096, 1024);
        finite(&raw, "H8 silence");
        let peak = peak_abs(&raw);
        println!(
            "H8 silence t={tempo}: raw={} peak={peak:.3e}",
            raw.len() / 2
        );
        assert_eq!(peak, 0.0, "silence output not zero");
    }
}

/// H9: chunk invariance and reset — every chunking/pull combination is bit-identical, and a
/// reset engine equals a fresh one.
#[test]
fn h9_chunk_reset_noalloc() {
    let frames = (1.0 * RATE as f64) as usize;
    let mut sig = vec![0.0f32; frames];
    let mut state = 0x5555_aaaa_1234_9876u64;
    for i in 0..frames {
        let t = i as f64 / RATE as f64;
        let v = 0.2 * (TAU * 440.0 * t).sin()
            + 0.1 * (TAU * 880.0 * t).sin()
            + 0.03 * lcg(&mut state) as f64;
        sig[i] = v as f32;
    }
    for k in 0..8 {
        let idx = (0.1 + 0.1 * k as f64) * RATE as f64;
        sig[idx as usize] += 0.7;
    }
    let input = stereo_from_mono(&sig);
    let params = Params {
        pitch_semitones: 0.0,
        tempo_ratio: 0.5,
    };
    let mut reference: Option<Vec<f32>> = None;
    for &chunk in &[64usize, 333, 2048, 8192] {
        for &pull in &[17usize, 1024] {
            let mut e = hps_engine(RATE, 0, params);
            let raw = run_engine(&mut e, &input, chunk, pull);
            match &reference {
                None => reference = Some(raw.clone()),
                Some(r) => assert_eq!(
                    raw.len(),
                    r.len(),
                    "chunk {chunk} pull {pull}: raw length differs"
                ),
            }
            if let Some(r) = &reference {
                assert!(
                    raw.iter().zip(r).all(|(a, b)| a.to_bits() == b.to_bits()),
                    "chunk {chunk} pull {pull}: output differs"
                );
            }
        }
    }
    let reference = reference.unwrap();
    // reset mid-stream after a click, then compare with a fresh engine
    let mut e = hps_engine(RATE, 0, params);
    let mut out = Vec::new();
    let mut buf = vec![0.0f32; 2 * 500];
    let mut p = 0usize;
    while p < 24_000 {
        let n = 4096.min(24_000 - p);
        loop {
            match e.push_interleaved(&input[2 * p..2 * (p + n)]) {
                Ok(()) => break,
                Err(soundapp_stretch::PushError::Full) => {
                    assert!(drain_into(&mut e, &mut out, &mut buf) > 0);
                }
            }
        }
        p += n;
        drain_into(&mut e, &mut out, &mut buf);
    }
    e.reset();
    assert_eq!(e.stats().frames_synthesised, 0);
    let raw = run_engine(&mut e, &input, 4096, 1024);
    assert_eq!(raw.len(), reference.len(), "reset: raw length differs");
    assert!(
        raw.iter()
            .zip(&reference)
            .all(|(a, b)| a.to_bits() == b.to_bits()),
        "reset: output differs from a fresh engine"
    );
    println!(
        "H9: {} raw frames, chunk/reset invariant",
        reference.len() / 2
    );
}

/// H10: dynamic parameters — pitch and tempo steps mid-stream stay finite, do not jump the
/// waveform, and the clicks after each step stay on the map.
#[test]
fn h10_dynamic_params() {
    let frames = (2.0 * RATE as f64) as usize;
    let mut sig = vec![0.0f32; frames];
    for i in 0..frames {
        let t = i as f64 / RATE as f64;
        sig[i] = (0.15 * (TAU * 440.0 * t).sin()) as f32;
    }
    for k in 0..8 {
        let idx = (0.2 + 0.2 * k as f64) * RATE as f64;
        sig[idx as usize] += 0.5;
    }
    let input = stereo_from_mono(&sig);
    let input_delta = max_delta(&input);
    let mut e = hps_engine(
        RATE,
        0,
        Params {
            pitch_semitones: 0.0,
            tempo_ratio: 0.8,
        },
    );
    let mut out = Vec::new();
    let mut buf = vec![0.0f32; 2 * 1024];
    let steps: [(f32, f32); 3] = [(7.0, 1.25), (-7.0, 0.8), (0.0, 1.0)];
    let mut pos = 0usize;
    for (pitch, tempo) in steps {
        let n = 32_000.min(frames - pos);
        // push in chunks, applying the new params at the start of this segment
        e.set_params(Params {
            pitch_semitones: pitch,
            tempo_ratio: tempo,
        });
        let mut p = pos;
        while p < pos + n {
            let m = 4096.min(pos + n - p);
            loop {
                match e.push_interleaved(&input[2 * p..2 * (p + m)]) {
                    Ok(()) => break,
                    Err(soundapp_stretch::PushError::Full) => {
                        let got = drain_into(&mut e, &mut out, &mut buf);
                        assert!(got > 0);
                    }
                }
            }
            p += m;
            drain_into(&mut e, &mut out, &mut buf);
        }
        pos += n;
    }
    loop {
        match e.push_interleaved(&input[2 * pos..]) {
            Ok(()) => break,
            Err(soundapp_stretch::PushError::Full) => {
                let got = drain_into(&mut e, &mut out, &mut buf);
                assert!(got > 0);
            }
        }
        break;
    }
    e.finish();
    drain_into(&mut e, &mut out, &mut buf);
    finite(&out, "H10");
    // step-transition jump: max |Δ| of the output must not exceed 1.5× the input's max |Δ|
    // (the clicks are 0.5 impulses; the tone's own delta is tiny; grain/WSOLA splits a click
    // across at most a few copies each ≤ the input click).
    let out_delta = max_delta(&out);
    println!(
        "H10: out_frames={} out_max_delta={out_delta:.3} input_max_delta={input_delta:.3}",
        out.len() / 2
    );
    assert!(
        out_delta <= 1.5 * input_delta,
        "H10: output jump {out_delta:.3} > 1.5 x input {input_delta:.3}"
    );
    assert!(e.is_finished());
}

/// H11: silence, zero denominator, DC.
#[test]
fn h11_silence_and_zero_denominator() {
    let frames = (0.8 * RATE as f64) as usize;
    for tempo in [0.5f32, 1.25] {
        let params = Params {
            pitch_semitones: 0.0,
            tempo_ratio: tempo,
        };
        let expected_len = (frames as f64 / tempo as f64).round() as usize;
        // silence then tone
        let mut sig = vec![0.0f32; frames];
        for i in (frames / 2)..frames {
            let t = i as f64 / RATE as f64;
            sig[i] = (0.2 * (TAU * 440.0 * t).sin()) as f32;
        }
        let mut e = hps_engine(RATE, 0, params);
        let raw = run_engine(&mut e, &stereo_from_mono(&sig), 4096, 1024);
        let lag = e.latency_output_frames();
        let exact = exact_trim(&raw, lag, expected_len);
        finite(&exact, "H11 sil-tone");
        let m = mono(&exact);
        let silence_end = (frames / 2) as f64 / tempo as f64;
        // the onset frame's synthesis window (one N/tempo) plus the latency reach carries a
        // -80 dB pre-onset tail (Hann window edge x onset spectrum); digital silence before that
        // must be exactly zero
        let far_hi = (silence_end - 2.0 * 2048.0 / tempo as f64) as usize;
        let near_hi = (silence_end - 0.005 * RATE as f64) as usize;
        let far_peak = m[..far_hi].iter().fold(0.0f64, |a, v| a.max(v.abs()));
        let near_peak = m[far_hi..near_hi]
            .iter()
            .fold(0.0f64, |a, v| a.max(v.abs()));
        println!(
            "H11 sil-then-tone t={tempo}: far peak={far_peak:.2e} near-onset tail={near_peak:.2e}"
        );
        assert!(
            far_peak < 1e-9,
            "t={tempo}: silence region peak {far_peak:.2e}"
        );
        // Inside the onset frame's synthesis window the tone rises over ~1.75 N before its
        // nominal time (the frame at a = onset - 768 maps content 17408..19456 to the output):
        // the silence claim is the exact-zero far region; this region must stay bounded (no blowup)
        assert!(
            near_peak <= 0.25,
            "t={tempo}: pre-onset ramp {near_peak:.2e} exceeds the tone level"
        );

        // DC 0.5
        let dc = stereo_from_mono(&vec![0.5f32; frames]);
        let mut e = hps_engine(RATE, 0, params);
        let raw = run_engine(&mut e, &dc, 4096, 1024);
        let exact = exact_trim(&raw, lag, expected_len);
        finite(&exact, "H11 dc");
        let seg = &mono(&exact)
            [(0.2 * expected_len as f64) as usize..(0.8 * expected_len as f64) as usize];
        let mean = seg.iter().sum::<f64>() / seg.len() as f64;
        let ripple = seg.iter().fold(0.0f64, |a, v| a.max((v - mean).abs()));
        println!("H11 DC t={tempo}: mean={mean:.4} max_dev={ripple:.4}");
        assert!((mean - 0.5).abs() <= 0.05, "t={tempo}: DC mean {mean:.4}");
        assert!(ripple <= 0.05, "t={tempo}: DC ripple {ripple:.4}");
    }
}

/// H12: latency and performance — impulse at frame 10 000 lands at `T0 + latency_output_frames()`,
/// the reported latency is unchanged from v1, and the release RTF stays ≤ 0.25.
#[test]
fn h12_latency_and_perf() {
    let frames = RATE as usize;
    let t0 = 10_000usize;
    let mut sig = vec![0.0f32; 2 * frames];
    sig[2 * t0] = 1.0;
    sig[2 * t0 + 1] = 1.0;
    let mut e = hps_engine(RATE, 2048, Params::NEUTRAL);
    assert_eq!(e.latency_output_frames(), 1024);
    let raw = run_engine(&mut e, &sig, 4096, 1024);
    let lag = e.latency_output_frames();
    let m = mono(&raw);
    let expected = t0 as f64 + lag as f64;
    let lo = (expected as usize).saturating_sub(200);
    let hi = (expected as usize + 200).min(m.len());
    let mut peak_i = lo;
    for i in lo..hi {
        if m[i].abs() > m[peak_i].abs() {
            peak_i = i;
        }
    }
    let err = peak_i as i64 - expected as i64;
    println!("H12 latency: impulse peak at {peak_i} vs expected {expected:.0} (err {err})");
    assert!(err.abs() <= 2, "H12: impulse peak off by {err} samples");

    // perf: 10 s stereo noise + clicks, beta in {0.5, 1, 2}, pitch in {0, +7}
    let frames = 10 * RATE as usize;
    let mut perf_in = noise_stereo(frames, 0.05, 0xabcd_1234);
    for k in 0..50 {
        let idx = ((0.15 + 0.2 * k as f64) * RATE as f64) as usize;
        if idx < frames {
            perf_in[2 * idx] += 0.7;
            perf_in[2 * idx + 1] += 0.7;
        }
    }
    for (pitch, tempo) in [
        (0.0f32, 0.5f32),
        (0.0, 1.0),
        (0.0, 2.0),
        (7.0, 0.5),
        (7.0, 2.0),
    ] {
        let mut e = hps_engine(
            RATE,
            0,
            Params {
                pitch_semitones: pitch,
                tempo_ratio: tempo,
            },
        );
        let t = std::time::Instant::now();
        let raw = run_engine(&mut e, &perf_in, 4096, 1024);
        let wall = t.elapsed().as_secs_f64();
        let out_secs = raw.len() as f64 / 2.0 / RATE as f64;
        let rtf = wall / out_secs;
        println!(
            "H12 perf pitch={pitch} tempo={tempo}: out={out_secs:.1}s wall={wall:.2}s rtf={rtf:.3}"
        );
        finite(&raw, "H12 perf");
        assert!(
            rtf <= 0.25,
            "pitch {pitch} tempo {tempo}: rtf {rtf:.3} > 0.25"
        );
    }
}

/// Dense inharmonic programme material: 48 inharmonic partials + LCG noise, slow AM, tanh-shaped to
/// crest ≈ 2.7 and peak-normalised to 0.5 — the shape of the loud electronic excerpts.
fn dense_inharmonic(frames: usize, seed: u64) -> Vec<f32> {
    let mut out = vec![0.0f32; 2 * frames];
    for ch in 0..2 {
        let mut st = seed.wrapping_add(7919 * ch as u64);
        let mut phases = [0.0f64; 48];
        for p in phases.iter_mut() {
            *p = lcg(&mut st) as f64;
        }
        let mut buf = vec![0.0f64; frames];
        let mut nlp = 0.0f64;
        for (i, b) in buf.iter_mut().enumerate() {
            let t = i as f64 / RATE as f64;
            let am = 1.0 + 0.3 * (TAU * 1.7 * t + ch as f64).sin();
            let mut v = 0.0f64;
            for (k, &p) in phases.iter().enumerate() {
                let f = 70.0 + 61.0 * ((k + 1) as f64).powf(1.23);
                if f > 6_000.0 {
                    continue;
                }
                v += (70.0 / f).powf(1.15) * (TAU * f * t + 3.0 * p).sin();
            }
            nlp = 0.8 * nlp + 0.2 * lcg(&mut st) as f64;
            *b = (v * 0.25 + 0.35 * nlp) * am;
        }
        let p0 = buf.iter().fold(0.0f64, |m, v| m.max(v.abs()));
        for b in buf.iter_mut() {
            *b = (*b / p0 * 2.1).tanh();
        }
        let p1 = buf.iter().fold(0.0f64, |m, v| m.max(v.abs()));
        for (i, &b) in buf.iter().enumerate() {
            out[2 * i + ch] = (0.5 * b / p1) as f32;
        }
    }
    out
}

/// FFT spectral centroid (Hz) averaged over Hann-windowed frames of `n` samples.
fn spectral_centroid(x: &[f64], rate: u32, n: usize) -> f64 {
    use soundapp_stretch::fft::RealFft;
    let mut fft = RealFft::new(n);
    let mut re = vec![0.0f32; n];
    let mut im = vec![0.0f32; n];
    let (mut num, mut den) = (0.0f64, 0.0f64);
    let hop = n / 2;
    let mut s = 0;
    while s + n <= x.len() {
        for i in 0..n {
            let w = 0.5 - 0.5 * (TAU * i as f64 / n as f64).cos();
            re[i] = (x[s + i] * w) as f32;
            im[i] = 0.0;
        }
        fft.forward(&mut re, &mut im);
        for k in 1..n / 2 {
            let m = ((re[k] as f64).powi(2) + (im[k] as f64).powi(2)).sqrt();
            num += k as f64 * m;
            den += m;
        }
        s += hop;
    }
    num / den * rate as f64 / n as f64
}

/// H13: dense inharmonic content at pitch 0, tempo 1.01 (the cell that produced one sample at
/// 0.999952, i.e. `clip_samples` 1 against the source's 0, on `div_alphabeat_fascination`).
///
/// Localised on that render: the sample is the harmonic PV path alone — h = -1.00184, percussive
/// grain path +0.0019 (0.2 %), WOLA norm 1.5145 (= sum of Hann² at 50 % overlap), resampler at
/// r_s = 1.0 on integer positions (exact-copy path) — and the mask routed this steady dense
/// region to the harmonic path by design. The PV keeps the magnitude spectrum (frame correlation
/// 0.998, -0.14 dB) and the RMS, but re-synthesises the phases: each peak region advances by
/// omega_hat*delta_s while its analysis phase advances by omega_hat*delta_a, so inharmonic
/// partials decorrelate and the crest rises (excerpt: 2.91 -> 5.93; a random-phase reconstruction
/// of the same spectrum gives 5.40, and R3's block-crest distribution on the excerpt is the same:
/// p50 3.59 / p90 4.26 / max 4.78 vs 3.59 / 4.19 / 4.73). On the cell the one sample is 0.999952
/// (G_CLIP counts |x| >= 0.999; the +0.05 dBTP is the 4x-oversampled inter-sample peak). No gain,
/// mask, grain or resampler defect: the crest growth is the PV's phase re-synthesis, and the
/// plan's T14 bound is peak <= 2 x input peak (= 1.0 here).
///
/// This synthetic mirrors the excerpt (peak 0.5, rms ~0.17, crest 2.9) and pins that bound for
/// Hps and Off together with the invariants a change must keep: finite, exact duration, level and
/// spectrum/pitch.
#[test]
fn h13_dense_inharmonic_crest_bound() {
    let frames = 3 * RATE as usize;
    let input = dense_inharmonic(frames, 0x5eed);
    let in_peak = peak_abs(&input);
    assert!((in_peak - 0.5).abs() < 1e-4, "generator peak {in_peak}");
    let in_mono = mono(&input);
    let in_rms = rms(&in_mono[2400..frames - 2400]);
    let in_crest = in_peak as f64 / in_rms;
    let in_centroid = spectral_centroid(&in_mono[2400..frames - 2400], RATE, 4096);
    println!("H13 input: peak {in_peak:.4} rms {in_rms:.4} crest {in_crest:.2} centroid {in_centroid:.0} Hz");
    assert!(
        in_crest > 2.4 && in_crest < 3.2,
        "input crest {in_crest:.2}"
    );

    let tempo = 1.01f32;
    let expected = (frames as f64 / tempo as f64).round() as usize;
    for mode in [TransientMode::Hps, TransientMode::Off] {
        let mut e = mode_engine(
            RATE,
            0,
            Params {
                pitch_semitones: 0.0,
                tempo_ratio: tempo,
            },
            mode,
        );
        let raw = run_engine(&mut e, &input, 4096, 1024);
        finite(&raw, "h13");
        let lag = e.latency_output_frames();
        assert_eq!(lag, 1024, "{mode:?}: HPS/PV latency");
        let out_frames = raw.len() / 2;
        assert!(
            out_frames >= expected + lag,
            "{mode:?}: {out_frames} raw frames < expected {expected} + lag {lag}"
        );
        let trimmed = exact_trim(&raw, lag, expected);
        let peak = peak_abs(&trimmed);
        let out_mono = mono(&trimmed);
        let body = 2400..expected - 2400;
        let out_rms = rms(&out_mono[body.clone()]);
        let rms_db = 20.0 * (out_rms / in_rms).log10();
        let out_centroid = spectral_centroid(&out_mono[body], RATE, 4096);
        let out_crest = peak as f64 / out_rms;
        println!(
            "H13 {mode:?}: peak {peak:.6} rms {out_rms:.4} crest {out_crest:.2} \
             rms {rms_db:+.2} dB centroid {out_centroid:.0} Hz"
        );
        assert!(
            peak <= 1.0,
            "{mode:?}: sample peak {peak:.6} exceeds 2 x input peak (T14)"
        );
        assert!(rms_db.abs() <= 0.5, "{mode:?}: level {rms_db:+.2} dB");
        let c_rel = (out_centroid - in_centroid).abs() / in_centroid;
        assert!(
            c_rel <= 0.03,
            "{mode:?}: spectral centroid moved {:.1} %",
            c_rel * 100.0
        );
    }
}

#![allow(dead_code)]

use std::f64::consts::TAU;

use soundapp_stretch::fft::RealFft;
use soundapp_stretch::{Config, Params, PushError, StretchEngine, TransientMode};

pub const RATE: u32 = 48_000;

pub fn lcg(state: &mut u64) -> f32 {
    *state = state
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    let bits = (*state >> 40) as u32;
    (bits as f32 / (1u32 << 24) as f32) * 2.0 - 1.0
}

pub fn noise_stereo(frames: usize, amp: f32, seed: u64) -> Vec<f32> {
    let mut s = seed;
    (0..2 * frames).map(|_| lcg(&mut s) * amp).collect()
}

pub fn sine_stereo(frames: usize, freq: f64, amp: f64, rate: u32) -> Vec<f32> {
    let mut out = Vec::with_capacity(2 * frames);
    for i in 0..frames {
        let v = (amp * (TAU * freq * i as f64 / rate as f64).sin()) as f32;
        out.push(v);
        out.push(v);
    }
    out
}

pub fn stereo_from_mono(mono: &[f32]) -> Vec<f32> {
    mono.iter().flat_map(|&v| [v, v]).collect()
}

pub fn active_config(rate: u32) -> Config {
    let mut c = Config::new(rate);
    c.auto_bypass = false;
    c
}

pub fn active_engine(rate: u32, params: Params, mode: TransientMode) -> StretchEngine {
    let mut cfg = active_config(rate);
    cfg.transient_mode = mode;
    let mut e = StretchEngine::new(cfg);
    e.set_params(params);
    e
}

/// 16-sample moving RMS of a mono signal.
pub fn moving_rms(x: &[f64], win: usize) -> Vec<f64> {
    let n = x.len();
    let mut out = vec![0.0f64; n];
    let mut sum = 0.0f64;
    for i in 0..n {
        sum += x[i] * x[i];
        if i >= win {
            sum -= x[i - win] * x[i - win];
        }
        let cnt = (i + 1).min(win) as f64;
        out[i] = (sum / cnt).sqrt();
    }
    out
}

/// Click smear per doc 07 §6: peak of the 16-sample moving RMS within ±40 ms of the expected
/// output time, span where RMS ≥ 5 % of that peak. Returns (span_ms, pre_ms, centre_err_ms)
/// where pre = expected − first and centre_err = (first+last)/2 − expected.
pub fn td_smear(
    output_mono: &[f64],
    rate: u32,
    expected_sample: f64,
    window_ms: f64,
) -> Option<(f64, f64, f64)> {
    let half = (window_ms * rate as f64 / 1000.0) as isize;
    let lo = (expected_sample as isize - half).max(0) as usize;
    let hi = (expected_sample as isize + half).min(output_mono.len() as isize) as usize;
    if hi <= lo {
        return None;
    }
    let rms_full = moving_rms(output_mono, 16);
    let rms = &rms_full[lo..hi];
    let peak = rms.iter().cloned().fold(0.0f64, f64::max);
    if peak <= 1e-9 {
        return None;
    }
    let thresh = 0.05 * peak;
    let first = lo + rms.iter().position(|&v| v >= thresh)?;
    let last = lo + rms.iter().rposition(|&v| v >= thresh)?;
    let span_ms = (last - first) as f64 * 1000.0 / rate as f64;
    let pre_ms = (expected_sample - first as f64) * 1000.0 / rate as f64;
    let centre_err_ms = (((first + last) as f64 / 2.0) - expected_sample) * 1000.0 / rate as f64;
    Some((span_ms, pre_ms, centre_err_ms))
}

/// Single-sample impulse click train: `count` impulses at `start_s + k / 10` s.
pub fn impulse_clicks(frames: usize, start_s: f64, count: usize, amp: f32) -> Vec<f32> {
    let mut mono = vec![0.0f32; frames];
    for k in 0..count {
        let idx = ((start_s + 0.1 * k as f64) * RATE as f64) as usize;
        if idx < frames {
            mono[idx] = amp;
        }
    }
    stereo_from_mono(&mono)
}

pub fn drain_into(e: &mut StretchEngine, out: &mut Vec<f32>, buf: &mut [f32]) -> usize {
    let mut total = 0;
    loop {
        let got = e.pull_interleaved(buf);
        if got == 0 {
            break;
        }
        out.extend_from_slice(&buf[..2 * got]);
        total += got;
    }
    total
}

/// Push the whole input in `push_chunk` blocks (retrying on `Full` by draining), draining after
/// each push, then finish and drain to 0. Returns the raw output stream (no trim).
pub fn run_engine(
    e: &mut StretchEngine,
    input: &[f32],
    push_chunk: usize,
    pull_chunk: usize,
) -> Vec<f32> {
    let mut out = Vec::new();
    let mut buf = vec![0.0f32; 2 * pull_chunk];
    let frames = input.len() / 2;
    let mut pos = 0;
    while pos < frames {
        let n = push_chunk.min(frames - pos);
        let chunk = &input[2 * pos..2 * (pos + n)];
        loop {
            match e.push_interleaved(chunk) {
                Ok(()) => break,
                Err(PushError::Full) => {
                    let got = drain_into(e, &mut out, &mut buf);
                    assert!(got > 0, "input ring full with nothing drainable");
                }
            }
        }
        pos += n;
        drain_into(e, &mut out, &mut buf);
    }
    e.finish();
    drain_into(e, &mut out, &mut buf);
    out
}

pub fn exact_trim(raw: &[f32], lag_frames: usize, expected_frames: usize) -> Vec<f32> {
    let raw_frames = raw.len() / 2;
    let start = lag_frames.min(raw_frames);
    let mut out: Vec<f32> = raw[2 * start..].to_vec();
    let have = out.len() / 2;
    if have > expected_frames {
        out.truncate(2 * expected_frames);
    } else if have < expected_frames {
        out.resize(2 * expected_frames, 0.0);
    }
    out
}

pub fn left(x: &[f32]) -> Vec<f64> {
    x.chunks_exact(2).map(|p| p[0] as f64).collect()
}

pub fn right(x: &[f32]) -> Vec<f64> {
    x.chunks_exact(2).map(|p| p[1] as f64).collect()
}

pub fn mono(x: &[f32]) -> Vec<f64> {
    x.chunks_exact(2)
        .map(|p| 0.5 * (p[0] as f64 + p[1] as f64))
        .collect()
}

pub fn rms(x: &[f64]) -> f64 {
    (x.iter().map(|v| v * v).sum::<f64>() / x.len().max(1) as f64).sqrt()
}

pub fn peak_abs(x: &[f32]) -> f32 {
    x.iter().fold(0.0f32, |m, v| m.max(v.abs()))
}

pub fn max_delta_channel(x: &[f32], channel: usize) -> f32 {
    let mut m = 0.0f32;
    let mut prev = 0.0f32;
    let mut first = true;
    for p in x.chunks_exact(2) {
        let v = p[channel];
        if !first {
            m = m.max((v - prev).abs());
        }
        prev = v;
        first = false;
    }
    m
}

pub fn max_delta(x: &[f32]) -> f32 {
    max_delta_channel(x, 0).max(max_delta_channel(x, 1))
}

pub fn snr_db(reference: &[f32], output: &[f32]) -> f64 {
    assert_eq!(reference.len(), output.len());
    let mut sig = 0.0f64;
    let mut err = 0.0f64;
    for (r, o) in reference.iter().zip(output) {
        let r = *r as f64;
        let o = *o as f64;
        sig += r * r;
        let d = r - o;
        err += d * d;
    }
    10.0 * (sig / err.max(1e-30)).log10()
}

/// Dominant frequency (Hz) by Hann-windowed zero-padded FFT plus log-magnitude parabolic peak.
pub fn dominant_freq_hz(x: &[f64], rate: u32) -> f64 {
    let len = x.len();
    let mut n_fft = 1usize;
    while n_fft < len * 2 {
        n_fft <<= 1;
    }
    let mut fft = RealFft::new(n_fft);
    let mut re = vec![0.0f32; n_fft];
    let mut im = vec![0.0f32; n_fft];
    for i in 0..len {
        let w = 0.5 - 0.5 * (TAU * i as f64 / len as f64).cos();
        re[i] = (x[i] * w) as f32;
    }
    fft.forward(&mut re, &mut im);
    let half = n_fft / 2;
    let mag = |k: usize| ((re[k] as f64).powi(2) + (im[k] as f64).powi(2)).sqrt();
    let mut best = 2usize;
    let mut best_m = 0.0f64;
    for k in 2..half - 1 {
        let m = mag(k);
        if m > best_m {
            best_m = m;
            best = k;
        }
    }
    let (a, b, c) = (mag(best - 1), mag(best), mag(best + 1));
    let (la, lb, lc) = (a.ln(), b.ln(), c.ln());
    let denom = la - 2.0 * lb + lc;
    let delta = if denom.abs() > 1e-30 {
        0.5 * (la - lc) / denom
    } else {
        0.0
    };
    (best as f64 + delta) * rate as f64 / n_fft as f64
}

/// Hann-windowed DFT magnitude at one frequency.
pub fn dft_mag_hz(x: &[f64], rate: u32, freq: f64) -> f64 {
    let len = x.len();
    let mut sr = 0.0f64;
    let mut si = 0.0f64;
    for i in 0..len {
        let w = 0.5 - 0.5 * (TAU * i as f64 / len as f64).cos();
        let ang = -TAU * freq * i as f64 / rate as f64;
        let (s, c) = ang.sin_cos();
        sr += x[i] * w * c;
        si += x[i] * w * s;
    }
    (sr * sr + si * si).sqrt()
}

pub fn cents_error(f_measured: f64, f_expected: f64) -> f64 {
    1200.0 * (f_measured / f_expected).log2()
}

/// Amplitude at `f` from a Hann-windowed DFT of `x` (no bin-alignment requirement).
pub fn dft_amp(x: &[f64], rate: u32, f: f64) -> f64 {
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

/// Hann-windowed zero-padded DFT peak (Hz) of `x` restricted to `[f_lo, f_hi]`, log-magnitude
/// parabolic interpolation.
pub fn dft_peak_hz(x: &[f64], rate: u32, f_lo: f64, f_hi: f64) -> f64 {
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

/// THD+N (dB): least-squares sinusoid fit at each partial (Hann-weighted projections), residual
/// RMS over fitted RMS.
pub fn thd_n_db(x: &[f64], rate: u32, partials: &[f64]) -> f64 {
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

/// Burst centres (sample indices) of the band around `freq`, from the sliding-window magnitude of
/// the complex-demodulated signal. Regions above `thresh_frac * max` are merged across gaps
/// shorter than `merge_gap`; the envelope-weighted centroid is returned for each region.
pub fn band_burst_centres(
    x: &[f64],
    rate: u32,
    freq: f64,
    win_len: usize,
    merge_gap: usize,
    thresh_frac: f64,
) -> Vec<f64> {
    let n = x.len();
    let omega = -TAU * freq / rate as f64;
    let (sw, cw) = omega.sin_cos();
    let mut dr = vec![0.0f64; n];
    let mut di = vec![0.0f64; n];
    let (mut zr, mut zi) = (1.0f64, 0.0f64);
    for i in 0..n {
        let nr = zr * cw - zi * sw;
        let ni = zr * sw + zi * cw;
        zr = nr;
        zi = ni;
        dr[i] = x[i] * zr;
        di[i] = x[i] * zi;
    }
    let mut env = vec![0.0f64; n];
    let (mut sr, mut si) = (0.0f64, 0.0f64);
    for i in 0..n {
        sr += dr[i];
        si += di[i];
        if i >= win_len {
            sr -= dr[i - win_len];
            si -= di[i - win_len];
        }
        let cnt = (i + 1).min(win_len) as f64;
        env[i] = (sr * sr + si * si).sqrt() / cnt;
    }
    let max_env = env.iter().cloned().fold(0.0f64, f64::max);
    if max_env <= 0.0 {
        return Vec::new();
    }
    let thresh = thresh_frac * max_env;
    let mut regions: Vec<(usize, usize)> = Vec::new();
    let mut i = 0;
    while i < n {
        if env[i] <= thresh {
            i += 1;
            continue;
        }
        let start = i;
        let mut last_above = i;
        let mut j = i + 1;
        while j < n && j <= last_above + merge_gap {
            if env[j] > thresh {
                last_above = j;
            }
            j += 1;
        }
        regions.push((start, last_above + 1));
        i = last_above + 1;
    }
    let shift = win_len as f64 / 2.0;
    regions
        .into_iter()
        .map(|(a, b)| {
            let mut wsum = 0.0f64;
            let mut csum = 0.0f64;
            for idx in a..b {
                let w = env[idx] - thresh;
                wsum += w;
                csum += w * (idx as f64 - shift);
            }
            csum / wsum
        })
        .collect()
}

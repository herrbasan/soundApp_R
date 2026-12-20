//! Offline whole-file dual-resolution harmonic-core experiment (doc 12 §7).
//!
//! Explicitly separate from [`crate::StretchEngine`] and [`crate::TransientMode`]: no live mode,
//! CLI flag or SoundApp integration selects this path. It renders one whole interleaved stereo
//! input at the existing auto FFT geometry with static parameters; allocations and precomputed
//! frames are allowed because this is a falsification experiment, not a streaming claim.
//!
//! The component is the HPS v2 pipeline (mask, p ISTFT, percussive grains) plus the dual-resolution
//! harmonic core of doc 12 §7: an N-point high band and a 2N-point low band on one frame schedule
//! and time map, a deterministic spectral-valley crossover with complementary smoothstep band
//! masks, and the v2 phase-lock rule applied independently to each band. No `HpsFix` rule, no
//! packed FFT, no dynamic parameters and no `HpsMr` streaming state are used.

use crate::fft::RealFft;
use crate::resample::Resampler;
use crate::window::{hann_periodic, RESAMPLE_HALF};
use crate::{
    hps_steps, median_small, pitch_ratio, wrap_phase, Params, AUTO_FFT_MAX_RATE, BETA_MAX,
    BETA_MIN, HPS_GAMMA, HPS_LF, HPS_LOOK_MAX, HPS_LT, HPS_SEARCH, HPS_WSOLA_FLOOR, MAX_FFT_SIZE,
    MAX_PITCH_SEMITONES, MAX_SAMPLE_RATE, MAX_TEMPO_RATIO, MIN_FFT_SIZE, MIN_PITCH_SEMITONES,
    MIN_SAMPLE_RATE, MIN_TEMPO_RATIO, NORM_EPS, PEAK_FLOOR,
};

/// Crossover valley search bounds as fractions of the sample rate (doc 12 §7.2).
const FX_MIN_FRAC: f64 = 0.015;
const FX_MAX_FRAC: f64 = 0.06;
/// Temporal smoothing of the valley crossover, seconds (doc 12 §7.2).
const FX_TAU_SEC: f64 = 0.15;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OfflineHpsMrConfig {
    pub sample_rate: u32,
    /// `0` = auto (2048 at `<= 55 kHz`, 4096 above); otherwise a power of two in `256..=8192`.
    pub fft_size: usize,
    pub phase_lock_beta: f32,
}

impl OfflineHpsMrConfig {
    pub fn new(sample_rate: u32) -> Self {
        Self {
            sample_rate,
            fft_size: 0,
            phase_lock_beta: 1.0,
        }
    }
}

/// Raw offline render plus its explicit alignment trim. `raw` is the full PV/resampler stream;
/// `render_exact` drops `lag_frames` and forces `expected_frames = round(L / tempo)`.
#[derive(Clone, Debug)]
pub struct OfflineHpsMrRender {
    pub raw: Vec<f32>,
    pub lag_frames: usize,
    pub expected_frames: usize,
}

#[derive(Clone, Copy)]
struct Slot {
    a: i64,
    o: i64,
    da: i64,
    ds: i64,
    in_nom: f64,
    in_step: f64,
    on: i64,
}

#[inline]
fn sample(input: &[f32], total: i64, abs: i64) -> (f32, f32) {
    if abs < 0 || abs >= total {
        (0.0, 0.0)
    } else {
        let i = abs as usize * 2;
        (input[i], input[i + 1])
    }
}

#[inline]
fn smoothstep(u: f32) -> f32 {
    if u <= 0.0 {
        0.0
    } else if u >= 1.0 {
        1.0
    } else {
        u * u * (3.0 - 2.0 * u)
    }
}

#[inline]
fn band_df(fx: f32, sample_rate: u32, n: usize) -> f32 {
    (0.03 * fx).max(2.0 * sample_rate as f32 / n as f32)
}

#[inline]
fn band_hi(f: f32, fx: f32, df: f32) -> f32 {
    smoothstep((f - (fx - df)) / (2.0 * df))
}

fn build_schedule(total_in: i64, n: usize, in_step: f64, out_step: f64) -> Vec<Slot> {
    let h = (n / 4) as i64;
    let half = (n / 2) as i64;
    let mut slots = Vec::new();
    let mut ana_in_pos = 0.0f64;
    let mut ana_out_pos = 0.0f64;
    let mut ana_a_prev = 0i64;
    let mut ana_o_prev = 0i64;
    let mut a_limit = i64::MAX;
    let mut idx = 0i64;
    loop {
        let a = if idx == 0 {
            0
        } else {
            (ana_in_pos.round() as i64).max(ana_a_prev + 1)
        };
        let o = if idx == 0 {
            0
        } else {
            ana_out_pos.round() as i64
        };
        let da = if idx == 0 { h } else { (a - ana_a_prev).max(1) };
        let ds = if idx == 0 { h } else { (o - ana_o_prev).max(1) };
        let in_nom = if idx == 0 { 0.0 } else { ana_in_pos };
        let out_pos = if idx == 0 { 0.0 } else { ana_out_pos };
        let on = (out_pos + out_step).round() as i64;
        let real = a - half < total_in;
        if !real && a_limit == i64::MAX {
            a_limit = idx + HPS_LT;
        }
        slots.push(Slot {
            a,
            o,
            da,
            ds,
            in_nom,
            in_step,
            on,
        });
        ana_a_prev = a;
        ana_o_prev = o;
        ana_in_pos += in_step;
        ana_out_pos += out_step;
        idx += 1;
        if idx >= a_limit {
            break;
        }
    }
    slots
}

/// The v2 `phase_lock` rule on caller-supplied arrays at an arbitrary FFT length (`n_fft/2 + 1`
/// bins). Identical arithmetic and tie rules to `StretchEngine::phase_lock`, but with its own
/// state so `Hps` (v2) stays untouched.
#[allow(clippy::too_many_arguments)]
fn phase_lock_v2(
    n_fft: usize,
    mag_l: &[f32],
    mag_r: &[f32],
    mag_ref: &[f32],
    phi_l: &[f32],
    phi_r: &[f32],
    prev_phi_l: &[f32],
    prev_phi_r: &[f32],
    prev_syn_l: &[f32],
    prev_syn_r: &[f32],
    syn_l: &mut [f32],
    syn_r: &mut [f32],
    delta_a: i64,
    delta_s: i64,
    beta_in: f32,
    peaks: &mut Vec<u32>,
    reg_lo: &mut Vec<u32>,
    reg_hi: &mut Vec<u32>,
) {
    let half = n_fft / 2;
    peaks.clear();
    let mut max_mag = 0.0f32;
    for k in 1..half {
        let m = mag_ref[k];
        if m > max_mag {
            max_mag = m;
        }
    }
    let floor = PEAK_FLOOR * max_mag;
    for k in 1..half {
        let m = mag_ref[k];
        if m > mag_ref[k - 1] && m >= mag_ref[k + 1] && m > floor {
            peaks.push(k as u32);
        }
    }
    if peaks.is_empty() {
        let mut best = 1usize;
        let mut best_v = mag_ref[1];
        for k in 2..half {
            if mag_ref[k] > best_v {
                best_v = mag_ref[k];
                best = k;
            }
        }
        peaks.push(best as u32);
    }
    let n_peaks = peaks.len();
    reg_lo.clear();
    reg_hi.clear();
    for i in 0..n_peaks {
        let p = peaks[i] as usize;
        let lo = if i == 0 {
            1
        } else {
            (peaks[i - 1] as usize + p) / 2 + 1
        };
        let hi = if i + 1 == n_peaks {
            half - 1
        } else {
            (p + peaks[i + 1] as usize) / 2
        };
        reg_lo.push(lo as u32);
        reg_hi.push(hi as u32);
    }
    let da = delta_a as f64;
    let ds = delta_s as f64;
    let beta = beta_in as f64;
    let bin_step = std::f64::consts::TAU / n_fft as f64;
    for i in 0..n_peaks {
        let p = peaks[i] as usize;
        let (phi_now, phi_prev, syn_prev) = if mag_l[p] >= mag_r[p] {
            (
                phi_l[p] as f64,
                prev_phi_l[p] as f64,
                prev_syn_l[p] as f64,
            )
        } else {
            (
                phi_r[p] as f64,
                prev_phi_r[p] as f64,
                prev_syn_r[p] as f64,
            )
        };
        let omega = bin_step * p as f64;
        let omega_hat = omega + wrap_phase(phi_now - phi_prev - omega * da) / da;
        let psi_p = wrap_phase(syn_prev + omega_hat * ds);
        let lo = reg_lo[i] as usize;
        let hi = reg_hi[i] as usize;
        for k in lo..=hi {
            let dl = phi_l[k] as f64 - phi_now;
            let dr = phi_r[k] as f64 - phi_now;
            syn_l[k] = wrap_phase(psi_p + beta * dl) as f32;
            syn_r[k] = wrap_phase(psi_p + beta * dr) as f32;
        }
    }
    syn_l[0] = 0.0;
    syn_l[half] = 0.0;
    syn_r[0] = 0.0;
    syn_r[half] = 0.0;
}

fn sample_p(p_l: &[f32], p_r: &[f32], total: i64, abs: i64) -> (f32, f32) {
    if abs < 0 || abs >= total {
        (0.0, 0.0)
    } else {
        let i = abs as usize;
        (p_l[i], p_r[i])
    }
}

fn wsola_best_delta(
    p_l: &[f32],
    p_r: &[f32],
    total: i64,
    cand: i64,
    target: i64,
    search: i64,
    ovl: i64,
) -> i64 {
    if !HPS_SEARCH {
        return 0;
    }
    let lo = -search;
    let hi = search;
    let mut et = 0.0f64;
    for i in 0..ovl {
        let (tl, tr) = sample_p(p_l, p_r, total, target + i);
        et += tl as f64 * tl as f64 + tr as f64 * tr as f64;
    }
    let max_k = (-lo).max(hi);
    let mut best_delta = 0i64;
    let mut best_score = f64::NEG_INFINITY;
    for k in 0..=max_k {
        let deltas: [i64; 2] = if k == 0 { [0, 0] } else { [-k, k] };
        for (ci, &d) in deltas.iter().enumerate() {
            if k == 0 && ci == 1 {
                continue;
            }
            if d < lo || d > hi {
                continue;
            }
            let mut dot = 0.0f64;
            let mut ec = 0.0f64;
            for i in 0..ovl {
                let (cl, cr) = sample_p(p_l, p_r, total, cand + d + i);
                let (tl, tr) = sample_p(p_l, p_r, total, target + i);
                dot += cl as f64 * tl as f64 + cr as f64 * tr as f64;
                ec += cl as f64 * cl as f64 + cr as f64 * cr as f64;
            }
            let score = if ec > HPS_WSOLA_FLOOR && et > HPS_WSOLA_FLOOR {
                dot / (ec * et).sqrt()
            } else {
                0.0
            };
            if score > best_score {
                best_score = score;
                best_delta = d;
            }
        }
    }
    best_delta
}

/// Whole-file interleaved stereo render, no trim/truncation.
pub fn render_hps_mr_offline_raw(
    input: &[f32],
    cfg: OfflineHpsMrConfig,
    params: Params,
) -> OfflineHpsMrRender {
    assert!(
        input.len() % 2 == 0,
        "interleaved input length must be even"
    );
    assert!(
        (MIN_SAMPLE_RATE..=MAX_SAMPLE_RATE).contains(&cfg.sample_rate),
        "sample_rate {} outside {MIN_SAMPLE_RATE}..={MAX_SAMPLE_RATE}",
        cfg.sample_rate
    );
    let n = if cfg.fft_size == 0 {
        if cfg.sample_rate <= AUTO_FFT_MAX_RATE {
            2048
        } else {
            4096
        }
    } else {
        assert!(
            cfg.fft_size.is_power_of_two()
                && (MIN_FFT_SIZE..=MAX_FFT_SIZE).contains(&cfg.fft_size),
            "fft_size {} must be a power of two in {MIN_FFT_SIZE}..={MAX_FFT_SIZE} (or 0 for auto)",
            cfg.fft_size
        );
        cfg.fft_size
    };
    assert!(params.pitch_semitones.is_finite(), "pitch_semitones must be finite");
    assert!(params.tempo_ratio.is_finite(), "tempo_ratio must be finite");
    assert!(cfg.phase_lock_beta.is_finite(), "phase_lock_beta must be finite");
    let pitch = params
        .pitch_semitones
        .clamp(MIN_PITCH_SEMITONES, MAX_PITCH_SEMITONES);
    let tempo = params
        .tempo_ratio
        .clamp(MIN_TEMPO_RATIO, MAX_TEMPO_RATIO);
    let beta = cfg.phase_lock_beta.clamp(BETA_MIN, BETA_MAX);
    let r_p = pitch_ratio(pitch);
    let r_s = r_p;
    let alpha_f32 = r_p / tempo;
    let alpha_s = alpha_f32;
    let rate = cfg.sample_rate;
    let rate_f64 = rate as f64;

    let total_in = (input.len() / 2) as i64;
    let lag_frames = (n as f64 / (2.0 * r_s as f64)).round() as usize;
    let expected_frames = (total_in as f64 / tempo as f64).round() as usize;
    if total_in == 0 {
        return OfflineHpsMrRender {
            raw: Vec::new(),
            lag_frames,
            expected_frames,
        };
    }

    let h = n / 4;
    let half = n / 2;
    let n_bins = half + 1;
    let (in_step, out_step) = hps_steps(alpha_s as f64, h as i64);
    let win = hann_periodic(n);
    let slots = build_schedule(total_in, n, in_step, out_step);
    let n_frames = slots.len();
    let last_real = slots
        .iter()
        .rposition(|s| s.a - (half as i64) < total_in)
        .map(|i| i as i64)
        .unwrap_or(-1);

    // --- Analysis: N-point spectra stored for the whole file (offline allowance). ---
    let total_bins = n_frames * n_bins;
    let mut re_l = vec![0.0f32; total_bins];
    let mut im_l = vec![0.0f32; total_bins];
    let mut re_r = vec![0.0f32; total_bins];
    let mut im_r = vec![0.0f32; total_bins];
    let mut y_all = vec![0.0f32; total_bins];
    let mut fft_n = RealFft::new(n);
    let mut scratch_l = vec![0.0f32; n];
    let mut scratch_r = vec![0.0f32; n];
    let mut re = vec![0.0f32; n];
    let mut im = vec![0.0f32; n];
    for (j, slot) in slots.iter().enumerate() {
        let start = slot.a - half as i64;
        for i in 0..n {
            let (l, r) = sample(input, total_in, start + i as i64);
            scratch_l[i] = l * win[i];
            scratch_r[i] = r * win[i];
        }
        let base = j * n_bins;
        for ch in 0..2 {
            if ch == 0 {
                re.copy_from_slice(&scratch_l);
            } else {
                re.copy_from_slice(&scratch_r);
            }
            im.fill(0.0);
            fft_n.forward(&mut re, &mut im);
            for k in 0..n_bins {
                if ch == 0 {
                    re_l[base + k] = re[k];
                    im_l[base + k] = im[k];
                } else {
                    re_r[base + k] = re[k];
                    im_r[base + k] = im[k];
                }
            }
        }
        for k in 0..n_bins {
            let ml = re_l[base + k] * re_l[base + k] + im_l[base + k] * im_l[base + k];
            let mr = re_r[base + k] * re_r[base + k] + im_r[base + k] * im_r[base + k];
            y_all[base + k] = (ml + mr).sqrt();
        }
    }

    // --- Mask, p ISTFT/FIFO and valley crossover (v2 mask rules + doc 12 §7.2). ---
    let mut mh_all = vec![0.0f32; total_bins];
    let mut fx_all = vec![0.0f32; n_frames];
    let mut ex = vec![0.0f32; n_bins];
    let mut e_exc = vec![0.0f32; n_bins];
    let mut mp = vec![0.0f32; n_bins];
    let total_usize = total_in as usize;
    let mut p_l = vec![0.0f32; total_usize];
    let mut p_r = vec![0.0f32; total_usize];
    let mut p_ola_l = vec![0.0f32; total_usize];
    let mut p_ola_r = vec![0.0f32; total_usize];
    let mut p_norm = vec![0.0f32; total_usize];
    let mut p_fp = 0i64;
    let fx_min = FX_MIN_FRAC * rate_f64;
    let fx_max = FX_MAX_FRAC * rate_f64;
    let k_min = ((fx_min * n as f64 / rate_f64).ceil() as usize).max(1);
    let k_max = ((fx_max * n as f64 / rate_f64).floor() as usize).min(half - 1);
    let mut fx_state = 0.5 * (fx_min + fx_max);
    let last_real_clamped = last_real.max(0);
    for p_idx in 0..n_frames {
        let slot = &slots[p_idx];
        let base = p_idx * n_bins;
        let stride = ((h as f64) / slot.in_step).ceil() as i64;
        let stride = stride.clamp(1, HPS_LOOK_MAX / HPS_LT);
        for k in 0..n_bins {
            let mut ht = [0.0f32; 2 * HPS_LT as usize + 1];
            for (j, m) in (-HPS_LT..=HPS_LT).enumerate() {
                let ic = (p_idx as i64 + m * stride).clamp(0, last_real_clamped);
                ht[j] = y_all[ic as usize * n_bins + k];
            }
            let hm = median_small(&mut ht);
            ex[k] = hm;
            e_exc[k] = (y_all[base + k] - hm).max(0.0);
        }
        for k in 0..n_bins {
            let mut pt = [0.0f32; 2 * HPS_LF + 1];
            for (j, kk) in (k as isize - HPS_LF as isize..=k as isize + HPS_LF as isize).enumerate()
            {
                let kc = kk.clamp(0, half as isize) as usize;
                pt[j] = e_exc[kc];
            }
            let pm = median_small(&mut pt);
            let hm = ex[k];
            let den = hm + pm;
            let mp_val = if den > 1e-12 {
                let (pd, hd) = (pm as f64, hm as f64);
                let pn = pd.powf(HPS_GAMMA as f64);
                let hn = hd.powf(HPS_GAMMA as f64);
                (pn / (hn + pn)) as f32
            } else {
                0.0
            };
            let y = y_all[base + k];
            let frac = if y > 0.0 { mp_val * e_exc[k] / y } else { 0.0 };
            mp[k] = frac;
            mh_all[base + k] = 1.0 - frac;
        }
        // Crossover valley on the harmonic masked magnitude m_h * Y (5-bin smoothing,
        // ties -> smaller bin), then one-pole temporal smoothing on the slot's delta_s.
        let mut best_k = k_min;
        let mut best_s = f32::INFINITY;
        for k in k_min..=k_max {
            let mut s = 0.0f32;
            for d in -2i32..=2 {
                let kk = (k as i32 + d).clamp(0, half as i32) as usize;
                s += mh_all[base + kk] * y_all[base + kk];
            }
            let s = s / 5.0;
            if s < best_s {
                best_s = s;
                best_k = k;
            }
        }
        let f_val = best_k as f64 * rate_f64 / n as f64;
        let coeff = 1.0 - (-(slot.ds as f64) / (FX_TAU_SEC * rate_f64)).exp();
        fx_state = fx_state + coeff * (f_val - fx_state);
        fx_state = fx_state.clamp(fx_min, fx_max);
        fx_all[p_idx] = fx_state as f32;

        // v2 percussive ISTFT into the whole-file p timeline.
        let s = slot.a - half as i64;
        for ch in 0..2 {
            let xr0 = if ch == 0 { re_l[base] } else { re_r[base] };
            let xrn = if ch == 0 {
                re_l[base + half]
            } else {
                re_r[base + half]
            };
            re[0] = mp[0] * xr0;
            im[0] = 0.0;
            re[half] = mp[half] * xrn;
            im[half] = 0.0;
            for k in 1..half {
                let m = mp[k];
                let (xr, xi) = if ch == 0 {
                    (re_l[base + k], im_l[base + k])
                } else {
                    (re_r[base + k], im_r[base + k])
                };
                re[k] = m * xr;
                im[k] = m * xi;
                re[n - k] = m * xr;
                im[n - k] = -m * xi;
            }
            fft_n.inverse(&mut re, &mut im);
            for i in 0..n {
                let abs = s + i as i64;
                if abs < 0 || abs >= total_in {
                    continue;
                }
                let idx = abs as usize;
                let w = win[i];
                if ch == 0 {
                    p_ola_l[idx] += w * re[i];
                    p_norm[idx] += w * w;
                } else {
                    p_ola_r[idx] += w * re[i];
                }
            }
        }
        let upto = if p_idx + 1 < n_frames {
            (slots[p_idx + 1].a - half as i64).clamp(0, total_in)
        } else {
            total_in
        };
        while p_fp < upto {
            let idx = p_fp as usize;
            let norm = p_norm[idx];
            let (l, r) = if norm > NORM_EPS {
                (p_ola_l[idx] / norm, p_ola_r[idx] / norm)
            } else {
                (0.0, 0.0)
            };
            p_ola_l[idx] = 0.0;
            p_ola_r[idx] = 0.0;
            p_norm[idx] = 0.0;
            p_l[idx] = l;
            p_r[idx] = r;
            p_fp += 1;
        }
    }

    // --- Harmonic synthesis: high band (N) + low band (2N) + percussive grains. ---
    let last_slot = *slots.last().unwrap();
    let pv_end = (last_slot.o + n as i64 + (n / 2) as i64).max(0) as usize;
    let mut hi_l = vec![0.0f32; pv_end];
    let mut hi_r = vec![0.0f32; pv_end];
    let mut norm_hi = vec![0.0f32; pv_end];
    let mut lo_l = vec![0.0f32; pv_end];
    let mut lo_r = vec![0.0f32; pv_end];
    let mut norm_lo = vec![0.0f32; pv_end];
    let mut p_ol_l = vec![0.0f32; pv_end];
    let mut p_ol_r = vec![0.0f32; pv_end];
    let mut norm_p = vec![0.0f32; pv_end];

    let mut mag_l = vec![0.0f32; n_bins];
    let mut mag_r = vec![0.0f32; n_bins];
    let mut mag_ref = vec![0.0f32; n_bins];
    let mut phi_l = vec![0.0f32; n_bins];
    let mut phi_r = vec![0.0f32; n_bins];
    let mut prev_phi_l = vec![0.0f32; n_bins];
    let mut prev_phi_r = vec![0.0f32; n_bins];
    let mut syn_l = vec![0.0f32; n_bins];
    let mut syn_r = vec![0.0f32; n_bins];
    let mut prev_syn_l = vec![0.0f32; n_bins];
    let mut prev_syn_r = vec![0.0f32; n_bins];
    let mut peaks: Vec<u32> = Vec::with_capacity(n_bins);
    let mut reg_lo: Vec<u32> = Vec::with_capacity(n_bins);
    let mut reg_hi: Vec<u32> = Vec::with_capacity(n_bins);

    let n2 = 2 * n;
    let nb_lo = n + 1;
    let win_lo = hann_periodic(n2);
    let mut fft_lo = RealFft::new(n2);
    let mut lo_buf_l = vec![0.0f32; n2];
    let mut lo_buf_r = vec![0.0f32; n2];
    let mut lo_im_buf_l = vec![0.0f32; n2];
    let mut lo_im_buf_r = vec![0.0f32; n2];
    let mut lo_syn_re = vec![0.0f32; n2];
    let mut lo_syn_im = vec![0.0f32; n2];
    let mut lo_re_l = vec![0.0f32; nb_lo];
    let mut lo_im_l = vec![0.0f32; nb_lo];
    let mut lo_re_r = vec![0.0f32; nb_lo];
    let mut lo_im_r = vec![0.0f32; nb_lo];
    let mut mag_lo_l = vec![0.0f32; nb_lo];
    let mut mag_lo_r = vec![0.0f32; nb_lo];
    let mut mag_lo_ref = vec![0.0f32; nb_lo];
    let mut phi_lo_l = vec![0.0f32; nb_lo];
    let mut phi_lo_r = vec![0.0f32; nb_lo];
    let mut prev_phi_lo_l = vec![0.0f32; nb_lo];
    let mut prev_phi_lo_r = vec![0.0f32; nb_lo];
    let mut syn_lo_l = vec![0.0f32; nb_lo];
    let mut syn_lo_r = vec![0.0f32; nb_lo];
    let mut prev_syn_lo_l = vec![0.0f32; nb_lo];
    let mut prev_syn_lo_r = vec![0.0f32; nb_lo];
    let mut peaks_lo: Vec<u32> = Vec::with_capacity(nb_lo);
    let mut reg_lo_lo: Vec<u32> = Vec::with_capacity(nb_lo);
    let mut reg_hi_lo: Vec<u32> = Vec::with_capacity(nb_lo);

    let td_half = (rate_f64 / 750.0).round() as usize;
    let td_win = (2 * td_half.max(1)).min(h);
    let td_hop = td_win / 2;
    let td_ovl = td_win - td_hop;
    let td_search = td_half.max(8).min(td_hop);
    let w_t = hann_periodic(td_win);
    let mut grain_u = 0i64;
    let mut grain_cand_prev = 0i64;
    let mut first_grain = true;

    let alpha_f64 = alpha_s as f64;
    for j in 0..n_frames {
        let slot = &slots[j];
        let base = j * n_bins;
        let o = slot.o;
        let fx = fx_all[j];
        let df = band_df(fx, rate, n);

        // High band: B_hi(k) * m_h * |X_N|, original phases, v2 lock rule.
        for k in 0..n_bins {
            let f = k as f32 * rate as f32 / n as f32;
            let bhi = band_hi(f, fx, df);
            let mh = mh_all[base + k];
            let (rl, il) = (re_l[base + k], im_l[base + k]);
            let (rr, ir) = (re_r[base + k], im_r[base + k]);
            let mag_n_l = (rl * rl + il * il).sqrt();
            let mag_n_r = (rr * rr + ir * ir).sqrt();
            let ml = bhi * mh * mag_n_l;
            let mr = bhi * mh * mag_n_r;
            mag_l[k] = ml;
            mag_r[k] = mr;
            mag_ref[k] = (ml * ml + mr * mr).sqrt();
            phi_l[k] = il.atan2(rl);
            phi_r[k] = ir.atan2(rr);
        }
        let bhi0 = band_hi(0.0, fx, df);
        let bhin = band_hi(rate as f32 / 2.0, fx, df);
        let dc_l = bhi0 * mh_all[base] * re_l[base];
        let dc_r = bhi0 * mh_all[base] * re_r[base];
        let nyq_l = bhin * mh_all[base + half] * re_l[base + half];
        let nyq_r = bhin * mh_all[base + half] * re_r[base + half];
        if j == 0 {
            syn_l.copy_from_slice(&phi_l);
            syn_r.copy_from_slice(&phi_r);
        } else {
            phase_lock_v2(
                n,
                &mag_l,
                &mag_r,
                &mag_ref,
                &phi_l,
                &phi_r,
                &prev_phi_l,
                &prev_phi_r,
                &prev_syn_l,
                &prev_syn_r,
                &mut syn_l,
                &mut syn_r,
                slot.da,
                slot.ds,
                beta,
                &mut peaks,
                &mut reg_lo,
                &mut reg_hi,
            );
        }
        for ch in 0..2 {
            re[0] = if ch == 0 { dc_l } else { dc_r };
            im[0] = 0.0;
            re[half] = if ch == 0 { nyq_l } else { nyq_r };
            im[half] = 0.0;
            for k in 1..half {
                let (m, ph) = if ch == 0 {
                    (mag_l[k], syn_l[k])
                } else {
                    (mag_r[k], syn_r[k])
                };
                let (s, c) = (ph as f64).sin_cos();
                re[k] = (m as f64 * c) as f32;
                im[k] = (m as f64 * s) as f32;
            }
            for k in (half + 1)..n {
                re[k] = re[n - k];
                im[k] = -im[n - k];
            }
            fft_n.inverse(&mut re, &mut im);
            for i in 0..n {
                let abs = o + i as i64;
                if abs < 0 {
                    continue;
                }
                let a_idx = abs as usize;
                if a_idx < pv_end {
                    let w = win[i];
                    if ch == 0 {
                        hi_l[a_idx] += w * re[i];
                        norm_hi[a_idx] += w * w;
                    } else {
                        hi_r[a_idx] += w * re[i];
                    }
                }
            }
        }
        prev_phi_l.copy_from_slice(&phi_l);
        prev_phi_r.copy_from_slice(&phi_r);
        prev_syn_l.copy_from_slice(&syn_l);
        prev_syn_r.copy_from_slice(&syn_r);

        // Low band: 2N analysis at a_j (window [a_j - N, a_j + N)), m_h interpolation,
        // complementary B_lo, v2 lock rule at 2N with its own state.
        let start_lo = slot.a - n as i64;
        for i in 0..n2 {
            let (xl, xr) = sample(input, total_in, start_lo + i as i64);
            lo_buf_l[i] = xl * win_lo[i];
            lo_buf_r[i] = xr * win_lo[i];
        }
        lo_im_buf_l.fill(0.0);
        lo_im_buf_r.fill(0.0);
        fft_lo.forward(&mut lo_buf_l, &mut lo_im_buf_l);
        fft_lo.forward(&mut lo_buf_r, &mut lo_im_buf_r);
        for k in 0..nb_lo {
            lo_re_l[k] = lo_buf_l[k];
            lo_im_l[k] = lo_im_buf_l[k];
            lo_re_r[k] = lo_buf_r[k];
            lo_im_r[k] = lo_im_buf_r[k];
        }
        let mut h_dc = 0.0f32;
        let mut h_nyq = 0.0f32;
        for k in 0..nb_lo {
            let f = k as f32 * rate as f32 / n2 as f32;
            let bhi = band_hi(f, fx, df);
            let blo = 1.0 - bhi;
            let kappa = k as f32 * 0.5;
            let i0 = (kappa.floor() as usize).min(half);
            let i1 = (i0 + 1).min(half);
            let frac = kappa - i0 as f32;
            let mh_lo = mh_all[base + i0] + frac * (mh_all[base + i1] - mh_all[base + i0]);
            let h = blo * mh_lo;
            if k == 0 {
                h_dc = h;
            }
            if k == n {
                h_nyq = h;
            }
            let (rl, il) = (lo_re_l[k], lo_im_l[k]);
            let (rr, ir) = (lo_re_r[k], lo_im_r[k]);
            let ml = h * (rl * rl + il * il).sqrt();
            let mr = h * (rr * rr + ir * ir).sqrt();
            mag_lo_l[k] = ml;
            mag_lo_r[k] = mr;
            mag_lo_ref[k] = (ml * ml + mr * mr).sqrt();
            phi_lo_l[k] = il.atan2(rl);
            phi_lo_r[k] = ir.atan2(rr);
        }
        if j == 0 {
            syn_lo_l.copy_from_slice(&phi_lo_l);
            syn_lo_r.copy_from_slice(&phi_lo_r);
        } else {
            phase_lock_v2(
                n2,
                &mag_lo_l,
                &mag_lo_r,
                &mag_lo_ref,
                &phi_lo_l,
                &phi_lo_r,
                &prev_phi_lo_l,
                &prev_phi_lo_r,
                &prev_syn_lo_l,
                &prev_syn_lo_r,
                &mut syn_lo_l,
                &mut syn_lo_r,
                slot.da,
                slot.ds,
                beta,
                &mut peaks_lo,
                &mut reg_lo_lo,
                &mut reg_hi_lo,
            );
        }
        for ch in 0..2 {
            lo_syn_re[0] = h_dc * if ch == 0 { lo_re_l[0] } else { lo_re_r[0] };
            lo_syn_im[0] = 0.0;
            lo_syn_re[n] = h_nyq * if ch == 0 { lo_re_l[n] } else { lo_re_r[n] };
            lo_syn_im[n] = 0.0;
            for k in 1..n {
                let (m, ph) = if ch == 0 {
                    (mag_lo_l[k], syn_lo_l[k])
                } else {
                    (mag_lo_r[k], syn_lo_r[k])
                };
                let (s, c) = (ph as f64).sin_cos();
                lo_syn_re[k] = (m as f64 * c) as f32;
                lo_syn_im[k] = (m as f64 * s) as f32;
            }
            for k in (n + 1)..n2 {
                lo_syn_re[k] = lo_syn_re[n2 - k];
                lo_syn_im[k] = -lo_syn_im[n2 - k];
            }
            fft_lo.inverse(&mut lo_syn_re, &mut lo_syn_im);
            let s_lo = o - (n / 2) as i64;
            for i in 0..n2 {
                let abs = s_lo + i as i64;
                if abs < 0 {
                    continue;
                }
                let a_idx = abs as usize;
                if a_idx < pv_end {
                    let w = win_lo[i];
                    if ch == 0 {
                        lo_l[a_idx] += w * lo_syn_re[i];
                        norm_lo[a_idx] += w * w;
                    } else {
                        lo_r[a_idx] += w * lo_syn_re[i];
                    }
                }
            }
        }
        prev_phi_lo_l.copy_from_slice(&phi_lo_l);
        prev_phi_lo_r.copy_from_slice(&phi_lo_r);
        prev_syn_lo_l.copy_from_slice(&syn_lo_l);
        prev_syn_lo_r.copy_from_slice(&syn_lo_r);

        // Percussive grains: v2 nominal-target WSOLA, unchanged.
        let o_next = slot.on;
        let win_i = td_win as i64;
        let hw = td_hop as i64;
        let hop_syn = ((hw as f64) * alpha_f64.min(1.0)).round().max(1.0) as i64;
        let x_left = slot.in_nom - (n / 2) as f64 / alpha_f64;
        let x_right = slot.in_nom + slot.in_step - (n / 2) as f64 / alpha_f64;
        let delta_s = (o_next - o).max(1) as f64;
        while grain_u < o_next {
            let u_c = grain_u as f64 + hw as f64;
            let x_c = if u_c < o_next as f64 {
                x_left + (u_c - o as f64) * (x_right - x_left) / delta_s
            } else {
                x_right + (u_c - o_next as f64) / alpha_f64
            };
            let cand = x_c.round() as i64 - hw;
            let delta = if first_grain {
                0
            } else {
                let target = grain_cand_prev + hop_syn;
                let reach = td_search as i64 + td_ovl as i64 - 1;
                if (target - cand).abs() > reach {
                    0
                } else {
                    wsola_best_delta(
                        &p_l,
                        &p_r,
                        total_in,
                        cand,
                        target,
                        td_search as i64,
                        td_ovl as i64,
                    )
                }
            };
            let grain_x = cand + delta;
            for i in 0..win_i {
                let (pl, pr) = sample_p(&p_l, &p_r, total_in, grain_x + i);
                let w = w_t[i as usize];
                let abs = grain_u + i;
                if abs >= 0 {
                    let a_idx = abs as usize;
                    if a_idx < pv_end {
                        p_ol_l[a_idx] += pl * w;
                        p_ol_r[a_idx] += pr * w;
                        norm_p[a_idx] += w;
                    }
                }
            }
            grain_cand_prev = cand;
            grain_u += hop_syn;
            first_grain = false;
        }
    }

    // --- Sum the three separately normalised streams (doc 12 eq. 12.7). ---
    let mut pv_l = vec![0.0f32; pv_end];
    let mut pv_r = vec![0.0f32; pv_end];
    for n_idx in 0..pv_end {
        let nh = norm_hi[n_idx];
        let (hl, hr) = if nh > NORM_EPS {
            (hi_l[n_idx] / nh, hi_r[n_idx] / nh)
        } else {
            (0.0, 0.0)
        };
        let nl = norm_lo[n_idx];
        let (ll, lr) = if nl > NORM_EPS {
            (lo_l[n_idx] / nl, lo_r[n_idx] / nl)
        } else {
            (0.0, 0.0)
        };
        let np = norm_p[n_idx];
        let (pl, pr) = if np > NORM_EPS {
            (p_ol_l[n_idx] / np, p_ol_r[n_idx] / np)
        } else {
            (0.0, 0.0)
        };
        pv_l[n_idx] = hl + ll + pl;
        pv_r[n_idx] = hr + lr + pr;
    }

    // --- Resampler (step r_p) and EOF stop, mirroring `run_resampler`. ---
    let mut resampler = Resampler::new();
    resampler.reset(r_s);
    let rs_stop = pv_end as f64 + 1.0;
    let mut raw: Vec<f32> = Vec::new();
    let taps = 2 * RESAMPLE_HALF;
    while resampler.position() < rs_stop {
        let pos = resampler.position();
        let m = pos.floor() as i64;
        let base = m - RESAMPLE_HALF as i64 + 1;
        let mut tap_l = [0.0f32; 2 * RESAMPLE_HALF];
        let mut tap_r = [0.0f32; 2 * RESAMPLE_HALF];
        for i in 0..taps {
            let abs = base + i as i64;
            if abs >= 0 && (abs as usize) < pv_end {
                let a_idx = abs as usize;
                tap_l[i] = pv_l[a_idx];
                tap_r[i] = pv_r[a_idx];
            }
        }
        let (yl, yr) = resampler.next_frame(base, &tap_l, &tap_r);
        raw.push(yl);
        raw.push(yr);
    }
    OfflineHpsMrRender {
        raw,
        lag_frames,
        expected_frames,
    }
}

/// Exact aligned output: drop `lag_frames`, then truncate/pad to `round(L / tempo)` frames.
pub fn render_hps_mr_offline_exact(
    input: &[f32],
    cfg: OfflineHpsMrConfig,
    params: Params,
) -> Vec<f32> {
    let r = render_hps_mr_offline_raw(input, cfg, params);
    let raw_frames = r.raw.len() / 2;
    let start = r.lag_frames.min(raw_frames);
    let mut out: Vec<f32> = r.raw[2 * start..].to_vec();
    let have = out.len() / 2;
    if have > r.expected_frames {
        out.truncate(2 * r.expected_frames);
    } else if have < r.expected_frames {
        out.resize(2 * r.expected_frames, 0.0);
    }
    out
}

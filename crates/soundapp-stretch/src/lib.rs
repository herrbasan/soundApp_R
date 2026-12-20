//! Streaming time-stretch / pitch engine (`soundapp-stretch`, Stage P prototype).
//!
//! Single-resolution phase vocoder with peak-based identity phase locking (shared reference),
//! selectable transient handling ([`TransientMode`]: off, spectral-flux freeze, or short-grain
//! time-domain segments on the nominal time map), and a post-stretch windowed-sinc resampler.
//! See `docs/research/time-stretching/06-prototype-plan.md` and `07-transient-iteration.md`.
//!
//! All buffers are allocated in [`StretchEngine::new`]; `push`/`pull`/`set_params`/`reset`/
//! `finish` never allocate.

#![forbid(unsafe_code)]

pub mod fft;
pub mod hps_mr_offline;
pub mod resample;
pub mod rtpghi;
pub mod wav;
pub mod window;

use std::fmt;

use fft::RealFft;
use resample::Resampler;
use rtpghi::{RtpghiState, RT_SLOTS};
use window::{hann_periodic, RESAMPLE_HALF};

pub const MIN_SAMPLE_RATE: u32 = 8_000;
pub const MAX_SAMPLE_RATE: u32 = 192_000;
/// Largest input chunk one offline [`StretchEngine::push_interleaved`] call is sized to accept.
pub const MAX_CHUNK_FRAMES: usize = 8192;
pub const MIN_PITCH_SEMITONES: f32 = -12.0;
pub const MAX_PITCH_SEMITONES: f32 = 12.0;
pub const MIN_TEMPO_RATIO: f32 = 0.5;
pub const MAX_TEMPO_RATIO: f32 = 2.0;

const MIN_FFT_SIZE: usize = 256;
const MAX_FFT_SIZE: usize = 8192;
pub(crate) const BETA_MIN: f32 = 0.5;
pub(crate) const BETA_MAX: f32 = 2.0;
const NEUTRAL_EPS: f32 = 1e-4;
pub(crate) const AUTO_FFT_MAX_RATE: u32 = 55_000;

const TAU_SMOOTH_SEC: f64 = 0.020;
const TAU_CORR_SEC: f64 = 0.15;
const GAMMA: f32 = 0.05;
const ONSET_REL: f32 = 2.5;
const ONSET_ABS: f32 = 0.5;
pub(crate) const NORM_EPS: f32 = 1e-4;
pub(crate) const PEAK_FLOOR: f32 = 1e-6;
const RESAMPLE_TAPS: usize = 2 * RESAMPLE_HALF;
const DET_ON: f32 = 8.0;
const DET_FLOOR: f32 = 1e-5;

/// HPS time-median half-width in *nominal* frames (doc 10 §5.4: 9-frame window). The median
/// samples frames every `hps_med_stride` frames so the window spans `2·HPS_LT·H` input samples
/// at every α: the analysis frame spacing is `H/α` for α > 1, and an impulse then fills
/// `N/in_step = 4α` consecutive frames — more than half of a 9-consecutive-frame window from
/// α ≥ 1.25 on (M_p falls to 0.5 and the click is split into the harmonic PV path, measured
/// 37.6 ms smear at tempo 0.5). Stride 1 at α ≤ 1 keeps the plan's behaviour exactly.
pub(crate) const HPS_LT: i64 = 4;
/// HPS frequency-median half-width in bins (17-bin window).
pub(crate) const HPS_LF: usize = 8;
/// Mask sharpening exponent `γ` (doc 10 eq. 10.5, its §12 "γ sharpening" lever). With γ = 1 the
/// soft ratio mask leaks ~10 % of an impulse into the harmonic PV path when a tonal bed is
/// present (the bed's own bin level is the time median: a click's flat spectrum is ~10× a
/// 0.12-amplitude tone bin) and 20–60 % of a narrowband 2 kHz decaying burst's edge frames into
/// PV (measured +4 ms smear / 3.3 ms pre at tempo 0.5); γ = 2 pushes those leaks below 1 %.
pub(crate) const HPS_GAMMA: f32 = 4.0;
/// Largest time-median lookahead in frames (`HPS_LT · ceil(HPS_ALPHA_MAX)`), the ring capacity
/// unit: frame P's mask reads frames `P ± HPS_LT·stride`.
pub(crate) const HPS_LOOK_MAX: i64 = HPS_LT * 4;
/// HPS percussive grain WSOLA similarity search (doc 10 §5.6b / §7: the documented cut).
pub(crate) const HPS_SEARCH: bool = true;
/// Lowest overlap energy (sum of L+R squares) at which the NCC is meaningful. `p` is a masked
/// ISTFT and carries a float noise floor (~1e-7) that is never exactly zero; without this floor
/// the cosine score is the cosine of that noise, and the search picks random offsets (±64) in
/// silence — scattering click copies over tens of milliseconds at α = 0.5 and 2.
pub(crate) const HPS_WSOLA_FLOOR: f64 = 1e-9;
/// Lowest/highest `α = r_p / β` reachable from the parameter clamps (pitch ±12 st, tempo 0.5..2).
const HPS_ALPHA_MIN: f64 = 0.25;
const HPS_ALPHA_MAX: f64 = 4.0;
/// `HpsFix` peak gate (doc 12 §6.2): relative floor re frame max in dB, and minimum valley depth
/// `m[k] / max(min(m[k-2], m[k-1]), min(m[k+1], m[k+2]))` (2.0 = 6 dB) for a 5-bin local maximum.
const PEAK_REL_FLOOR_DB: f32 = -80.0;
const PEAK_VALLEY_RATIO: f32 = 2.0;
/// `HpsFix` per-channel split floor: peaks below this frequency always keep the shared L/R
/// reference (bass/mono unchanged from `Hps`). The plan's 1 kHz puts the plan's own F4/G6 probe
/// (L 440 / R 442 Hz) below the split and leaves the capture (measured: L carries 442 at 0 dBc,
/// own 440 absent); 400 Hz puts the 440 Hz peak -- and the split rule of `phase_lock_fix` --
/// above it.
const F_LOCK_HZ: f32 = 400.0;
/// `HpsFix` narrow C4 split rule (`phase_lock_fix`): a peak may evolve per channel only when the
/// two channels' own C3 IF estimates differ by more than `SPLIT_SEP_MIN_HZ +
/// SPLIT_INCOH_K · (inc_ref + inc_oth)` (incoherences `|ω̂⁻ − ω̂⁺|` in Hz). Measured on diverse
/// stereo excerpts, `inc` is 7–10 Hz at the median coincident peak while the median channel
/// disagreement is ~1.5 Hz, so only clean separated partials pass (F4 440/442: separation 2 Hz,
/// incoherence 0); the rule admits 0.5–1.5 % of coincident peaks.
const SPLIT_SEP_MIN_HZ: f64 = 1.0;
const SPLIT_INCOH_K: f64 = 3.0;
/// `HpsFix` split rule: each channel's own gated peak in the reference peak's ±2-bin window must
/// be at least this fraction of `mag_ref[p]` (≈ −9 dB relative to the louder channel at equal
/// levels) so a split needs a significant partial in *both* channels.
const SPLIT_LEVEL_RATIO: f32 = 0.25;
/// `HpsFix` C2/C3 lock radius in bins: only bins within `PEAK_LOCK_RADIUS` of an accepted peak
/// are phase-locked to it (clamped to the midpoint region so locked regions never overlap);
/// every other bin propagates on its own trapezoidal IF and its own `prev_syn_c[k]`. The Hann
/// main lobe is ±2 bins, so ±2 covers the partial's own lobe; a larger radius locks distant bins
/// to the peak's IF, whose per-hop advance mismatch `(Δs − Δa)(ω_p − ω_k)` (≈0.3 rad/bin at
/// α=1.25) makes them add incoherently across the 4× OLA overlap — the midpoint regions lost
/// 0.44 dB (median) up to 1.40 dB of level on the diverse corpus.
const PEAK_LOCK_RADIUS: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransientMode {
    Off,
    Freeze,
    TimeDomain,
    /// Harmonic/percussive separation (doc 10): median-mask HPS-TSM with the harmonic component on
    /// the continuous PV/IPL and the percussive component on a masked ISTFT + continuous grains.
    Hps,
    /// `Hps` plus the Stage-1 phase-core fixes (doc 12 §6): prominence-gated peaks (C2), centred
    /// IF from the queued next frame (C3), and C4 narrowed to peaks above `F_LOCK_HZ` whose bin
    /// carries two clean, different partials (one per channel) -- those evolve per channel, every
    /// other peak keeps the shared reference phase. Same frame schedule, rings, latency and mask
    /// as `Hps`. The aligned WSOLA target (C1) was reverted — see the comment in
    /// `hps_render_grains`.
    HpsFix,
    /// Standalone RTPGHI vocoder (doc 14): no HPS mask/grains/IPL — phase-gradient heap
    /// integration over a zero-phase-centred 2×-zero-padded STFT with a one-frame analysis
    /// lookahead and per-bin louder-channel stereo coupling (`rtpghi.rs`). Same frame schedule,
    /// time map and latency as the other PV modes.
    Rtpghi,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Config {
    pub sample_rate: u32,
    /// `0` = auto (`2048` when `sample_rate <= 55_000`, else `4096`); otherwise a power of two in
    /// `256..=8192`.
    pub fft_size: usize,
    pub transient_mode: TransientMode,
    pub phase_lock_beta: f32,
    pub auto_bypass: bool,
}

impl Config {
    pub fn new(sample_rate: u32) -> Self {
        Self {
            sample_rate,
            fft_size: 0,
            transient_mode: TransientMode::TimeDomain,
            phase_lock_beta: 1.0,
            auto_bypass: true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params {
    pub pitch_semitones: f32,
    /// Speed multiplier (2.0 = twice as fast).
    pub tempo_ratio: f32,
}

impl Params {
    pub const NEUTRAL: Params = Params {
        pitch_semitones: 0.0,
        tempo_ratio: 1.0,
    };

    fn is_neutral(&self) -> bool {
        self.pitch_semitones.abs() < NEUTRAL_EPS && (self.tempo_ratio - 1.0).abs() < NEUTRAL_EPS
    }
}

impl Default for Params {
    fn default() -> Self {
        Self::NEUTRAL
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Stats {
    pub frames_pushed: u64,
    pub output_frames_emitted: u64,
    /// Last analysis centre (input frame index).
    pub input_frames_processed: u64,
    pub frames_synthesised: u64,
    pub onsets_detected: u64,
    pub td_segments: u64,
    pub td_slots: u64,
    /// Frames synthesised by the HPS pipeline (`TransientMode::Hps` / `HpsFix`).
    pub hps_frames: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PushError {
    Full,
}

impl fmt::Display for PushError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("input ring is full")
    }
}

impl std::error::Error for PushError {}

pub(crate) fn pitch_ratio(semitones: f32) -> f32 {
    (2.0f32).powf(semitones / 12.0)
}

pub(crate) fn wrap_phase(x: f64) -> f64 {
    let tau = std::f64::consts::TAU;
    x - tau * (x / tau).round()
}

/// `HpsFix` peak candidates (doc 12 §6.2) on magnitude array `m` (`m[..=half]`): 5-bin local
/// maxima in `cand_lo..=cand_hi` above `10^(PEAK_REL_FLOOR_DB/20) * max(m[1..half])` whose valley
/// `max(min(m[k-2], m[k-1]), min(m[k+1], m[k+2]))` is at least `PEAK_VALLEY_RATIO` deeper
/// (flat tops resolve to the leftmost bin). No survivor -> argmax over `band_lo..=band_hi`.
/// Public so the G5 peak-census test can call the engine's own rule.
pub fn pick_peaks_gated(
    m: &[f32],
    cand_lo: usize,
    cand_hi: usize,
    band_lo: usize,
    band_hi: usize,
    peaks: &mut Vec<u32>,
) {
    peaks.clear();
    let half = m.len() - 1;
    let mut max_mag = 0.0f32;
    for k in 1..half {
        if m[k] > max_mag {
            max_mag = m[k];
        }
    }
    let floor = 10.0f32.powf(PEAK_REL_FLOOR_DB / 20.0) * max_mag;
    for k in cand_lo..=cand_hi {
        if gated_peak_at(m, k, floor) {
            peaks.push(k as u32);
        }
    }
    if peaks.is_empty() {
        let mut best = band_lo;
        let mut best_v = m[band_lo];
        for k in (band_lo + 1)..=band_hi {
            if m[k] > best_v {
                best_v = m[k];
                best = k;
            }
        }
        peaks.push(best as u32);
    }
}

/// C2 gate at one bin `k` (`2 ≤ k ≤ len−3`): 5-bin local maximum above `floor` whose valley
/// `max(min(m[k−2], m[k−1]), min(m[k+1], m[k+2]))` is at least `PEAK_VALLEY_RATIO` deeper.
fn gated_peak_at(m: &[f32], k: usize, floor: f32) -> bool {
    let mk = m[k];
    mk > m[k - 1]
        && mk > m[k - 2]
        && mk >= m[k + 1]
        && mk >= m[k + 2]
        && mk > floor
        && mk > PEAK_VALLEY_RATIO * m[k - 2].min(m[k - 1]).max(m[k + 1].min(m[k + 2]))
}

/// Strongest C2-gated peak of `m` in `lo..=hi` (ties: leftmost), `None` if none passes.
fn strongest_gated_peak(m: &[f32], lo: usize, hi: usize, floor: f32) -> Option<usize> {
    let mut best: Option<usize> = None;
    for k in lo..=hi {
        if gated_peak_at(m, k, floor) {
            match best {
                Some(b) if m[k] <= m[b] => {}
                _ => best = Some(k),
            }
        }
    }
    best
}

/// Midpoint regions of `peaks`, clamped to `[band_lo, band_hi]` (doc 12 §6.2 step 5, §6.4).
fn peak_regions(
    peaks: &[u32],
    band_lo: usize,
    band_hi: usize,
    lo_out: &mut Vec<u32>,
    hi_out: &mut Vec<u32>,
) {
    lo_out.clear();
    hi_out.clear();
    let n_peaks = peaks.len();
    for i in 0..n_peaks {
        let p = peaks[i] as usize;
        let lo = if i == 0 {
            band_lo
        } else {
            ((peaks[i - 1] as usize + p) / 2 + 1).max(band_lo)
        };
        let hi = if i + 1 == n_peaks {
            band_hi
        } else {
            ((p + peaks[i + 1] as usize) / 2).min(band_hi)
        };
        lo_out.push(lo as u32);
        hi_out.push(hi as u32);
    }
}

/// `(in_step, out_step)` of one frame slot for stretch factor `alpha` (doc 10 §5.3).
pub(crate) fn hps_steps(alpha: f64, h: i64) -> (f64, f64) {
    if alpha >= 1.0 {
        (h as f64 / alpha, h as f64)
    } else {
        (h as f64, alpha * h as f64)
    }
}

/// Deterministic median of a small odd array: insertion sort to the middle element, ties by
/// value only (doc 10 §5.4).
pub(crate) fn median_small(v: &mut [f32]) -> f32 {
    let len = v.len();
    for i in 1..len {
        let x = v[i];
        let mut j = i;
        while j > 0 && v[j - 1] > x {
            v[j] = v[j - 1];
            j -= 1;
        }
        v[j] = x;
    }
    v[len / 2]
}

/// Percussive lead `need_k` for one `alpha` (doc 10 §6.2): the smallest `k ≥ 0` with
/// `a_{S+k+1} > x_max(S) + N/2`, evaluated at `in_nom = a`. `x_max`'s `ceil` (+1) and the
/// one-sample rounding slack of the per-frame centre advance are included so the value is an
/// upper bound for every frame grid.
fn hps_need_k(alpha: f64, h: i64, half: f64, td_win: i64, td_hop: i64, td_search: i64) -> i64 {
    let in_step = hps_steps(alpha, h).0;
    let x_max_rel = in_step - half / alpha + td_hop as f64 / alpha - td_hop as f64
        + td_search as f64
        + td_win as f64
        - 1.0
        + 1.0;
    let step_min = (in_step - 1.0).max(1.0);
    (((x_max_rel + half) / step_min).ceil() as i64 - 1).max(0)
}

/// Worst-case `need_k` over the reachable `alpha` range (doc 10 §6.2: 8 at N = 2048).
fn hps_max_need_k(n: usize, h: usize, td_win: usize, td_hop: usize, td_search: usize) -> usize {
    let half = (n / 2) as f64;
    let steps = 400;
    let mut mk = 0i64;
    for i in 0..=steps {
        let alpha = HPS_ALPHA_MIN + (HPS_ALPHA_MAX - HPS_ALPHA_MIN) * i as f64 / steps as f64;
        mk = mk.max(hps_need_k(
            alpha,
            h as i64,
            half,
            td_win as i64,
            td_hop as i64,
            td_search as i64,
        ));
    }
    mk as usize
}

pub struct StretchEngine {
    cfg: Config,
    n: usize,
    h: usize,
    in_hop_max: usize,
    params: Params,
    r_p: f32,
    alpha: f32,
    r_s: f32,
    alpha_s: f32,
    manual_bypass: bool,
    bypassed: bool,

    cap: usize,
    in_l: Vec<f32>,
    in_r: Vec<f32>,
    in_head: usize,
    in_len: usize,
    in_base: i64,
    total_in: u64,

    win: Vec<f32>,
    fft: RealFft,
    scratch_l: Vec<f32>,
    scratch_r: Vec<f32>,
    re: Vec<f32>,
    im: Vec<f32>,
    mag_l: Vec<f32>,
    mag_r: Vec<f32>,
    mag_ref: Vec<f32>,
    prev_mag_ref: Vec<f32>,
    phi_l: Vec<f32>,
    phi_r: Vec<f32>,
    prev_phi_l: Vec<f32>,
    prev_phi_r: Vec<f32>,
    syn_l: Vec<f32>,
    syn_r: Vec<f32>,
    prev_syn_l: Vec<f32>,
    prev_syn_r: Vec<f32>,
    dc_l: f32,
    dc_r: f32,
    nyq_l: f32,
    nyq_r: f32,
    peaks: Vec<u32>,
    reg_lo: Vec<u32>,
    reg_hi: Vec<u32>,
    ola_l: Vec<f32>,
    ola_r: Vec<f32>,
    norm: Vec<f32>,

    td_win: usize,
    td_hop: usize,
    td_ovl: usize,
    td_search: usize,
    td_hold: i64,
    w_t: Vec<f32>,
    /// Linear overlap-add normalizer for TD grains (`Σ w_t`); PV frames use `norm` (`Σ w²`).
    /// With Hann at 50 % overlap `Σ w_t = 1` exactly, whereas `Σ w_t²` ripples 0.5..1.0.
    norm_td: Vec<f32>,
    det_block: usize,
    det_gamma: f32,
    det_scan: i64,
    det_ema: f32,
    det_ema_init: bool,
    det_pending: i64,
    det_armed_after: i64,
    td_active: bool,
    td_t: i64,
    grain_u: i64,
    grain_x_prev: i64,
    td_first_grain: bool,
    return_anchor: bool,

    // HPS pipeline (doc 10): frame-slot ring with schedule snapshots, p reconstruction + FIFO,
    // continuous percussive grains, separate harmonic/percussive output rings.
    hps_q_cap: usize,
    hps_re_l: Vec<f32>,
    hps_im_l: Vec<f32>,
    hps_re_r: Vec<f32>,
    hps_im_r: Vec<f32>,
    hps_y: Vec<f32>,
    hps_mh: Vec<f32>,
    hps_mp: Vec<f32>,
    /// Time median `H̃(k)` and excess `E(k) = (Y − H̃)+` scratch for the current p frame.
    hps_ex: Vec<f32>,
    hps_e: Vec<f32>,
    hps_slot_a: Vec<i64>,
    hps_slot_o: Vec<i64>,
    hps_slot_da: Vec<i64>,
    hps_slot_ds: Vec<i64>,
    hps_slot_in_nom: Vec<f64>,
    hps_slot_in_step: Vec<f64>,
    hps_slot_out_step: Vec<f64>,
    hps_slot_out_pos: Vec<f64>,
    hps_slot_alpha: Vec<f32>,
    hps_slot_r: Vec<f32>,
    hps_slot_on: Vec<i64>,
    hps_rs_slot: i64,
    hps_a: i64,
    hps_p: i64,
    hps_s: i64,
    hps_a_limit: i64,
    hps_last_real: i64,
    hps_fp: i64,
    ana_in_pos: f64,
    ana_out_pos: f64,
    ana_a_prev: i64,
    ana_o_prev: i64,
    p_cap: usize,
    p_l: Vec<f32>,
    p_r: Vec<f32>,
    p_head: usize,
    p_len: usize,
    p_base: i64,
    p_ola_l: Vec<f32>,
    p_ola_r: Vec<f32>,
    p_norm: Vec<f32>,
    ola_p_l: Vec<f32>,
    ola_p_r: Vec<f32>,
    norm_p: Vec<f32>,
    hps_grain_u: i64,
    hps_grain_x_prev: i64,
    hps_grain_cand_prev: i64,
    hps_first_grain: bool,

    /// RTPGHI state (doc 14); `Some` only when the mode is `Rtpghi`, so the other modes' memory
    /// is unchanged.
    rt: Option<Box<RtpghiState>>,

    pv_cap: usize,
    pv_l: Vec<f32>,
    pv_r: Vec<f32>,
    pv_head: usize,
    pv_len: usize,
    pv_base: i64,

    out_cap: usize,
    out_fifo: Vec<f32>,
    out_head: usize,
    out_len: usize,

    resampler: Resampler,

    in_pos: f64,
    out_pos: f64,
    corr: f64,
    a_prev: i64,
    o_prev: i64,
    out_emitted: i64,
    ema_flux: f32,
    flux_last: f32,
    last_freeze_a: i64,

    frame_idx: u64,
    finishing: bool,
    tail_done: bool,
    finished: bool,
    pv_end: i64,
    rs_stop: f64,

    stats: Stats,
}

impl StretchEngine {
    pub fn new(config: Config) -> Self {
        assert!(
            (MIN_SAMPLE_RATE..=MAX_SAMPLE_RATE).contains(&config.sample_rate),
            "sample_rate {} outside {MIN_SAMPLE_RATE}..={MAX_SAMPLE_RATE}",
            config.sample_rate
        );
        let n = if config.fft_size == 0 {
            if config.sample_rate <= AUTO_FFT_MAX_RATE {
                2048
            } else {
                4096
            }
        } else {
            assert!(
                config.fft_size.is_power_of_two()
                    && (MIN_FFT_SIZE..=MAX_FFT_SIZE).contains(&config.fft_size),
                "fft_size {} must be a power of two in {MIN_FFT_SIZE}..={MAX_FFT_SIZE} (or 0 for auto)",
                config.fft_size
            );
            config.fft_size
        };
        assert!(
            config.phase_lock_beta.is_finite(),
            "phase_lock_beta must be finite"
        );
        let mut cfg = config;
        cfg.phase_lock_beta = config.phase_lock_beta.clamp(BETA_MIN, BETA_MAX);
        let h = n / 4;
        let half = n / 2;
        let n_bins = half + 1;
        // `in_step = H` when α < 1 (compression), so repaying a freeze debt (`corr < 0`) needs
        // analysis hops slightly above H; H/2 headroom is ample (natural repayment is
        // |corr| * (1 - exp(-ds / (tau Fs))) per frame) and keeps the unwrap range near the
        // Hann main lobe.
        let in_hop_max = h + h / 2;
        // Time-domain transient segment geometry (§4.1): 2.67 ms Hann grains, 50 % overlap, search
        // bounded by the grain hop. TD content origins sit `N/(2α)` behind the analysis centre;
        // at α = 0.25 the next slot's origin `in_nom + in_step - N/(2α)` is `1.75N + 2·search`
        // behind `a_prev`, plus `|corr| ≤ in_hop_max` and the `in_hop_max + N/2` readiness lead
        // and one offline chunk → ≤ `3N + 131 + MAX_CHUNK_FRAMES` retained. The `4N + 64` term
        // below leaves ≥ `N - 67` frames of margin at the smallest FFT (`N = 256`).
        let td_half = ((config.sample_rate as f64) / 750.0).round() as usize;
        let td_win = (2 * td_half.max(1)).min(h);
        let td_hop = td_win / 2;
        let td_ovl = td_win - td_hop;
        // Search range is bounded by the grain hop: a larger `±δ` would move the overlap window
        // outside the grain it belongs to (only reachable at high rates with small N, where
        // `td_win` is clamped to H).
        let td_search = td_half.max(8).min(td_hop);
        let td_hold = h as i64;
        let det_block = ((config.sample_rate / 3000) as usize).max(8);
        let det_gamma =
            (1.0 - (-(det_block as f64) / (0.020 * config.sample_rate as f64)).exp()) as f32;
        let cap = (2 * n + 2 * h + 64).max(MAX_CHUNK_FRAMES + 4 * n + 64);
        let pv_cap = 2 * h + 2 * RESAMPLE_HALF + 32;
        let out_cap = 2 * h + 2 * RESAMPLE_HALF + 32;
        // HPS pipeline (doc 10 §6.8): `max_need_k` is the largest p-frame lead the percussive
        // grain readiness pulls ahead of synthesis (8 at N = 2048). The slot ring must also keep
        // the `HPS_LOOK_MAX` frames on both sides of `P` alive for the mask's time median while
        // the pipeline is full: frame `P − look` is overwritten only at frame `P − look + q_cap`,
        // and `A − P ≤ A − S − 1 < q_cap`, so `q_cap = 2·HPS_LOOK_MAX + 2 + max_need_k` also
        // makes the past-Y reads exact (the plan's `HPS_LT + 1 + max_need_k` aliases them even
        // at stride 1 and is far too small for the strided window).
        let hps_max_need = hps_max_need_k(n, h, td_win, td_hop, td_search);
        let hps_q_cap = 2 * HPS_LOOK_MAX as usize + 2 + hps_max_need;
        let hps_slots = hps_q_cap * n_bins;
        let p_cap = 4 * n + 2 * h + 4 * (td_win + td_search) + 512;
        let params = Params::NEUTRAL;
        let r_p = pitch_ratio(params.pitch_semitones);
        let alpha = r_p / params.tempo_ratio;
        let mut resampler = Resampler::new();
        resampler.reset(r_p);
        let rt_mode = cfg.transient_mode == TransientMode::Rtpghi;
        let mut engine = Self {
            bypassed: cfg.auto_bypass && params.is_neutral(),
            cfg,
            n,
            h,
            in_hop_max,
            params,
            r_p,
            alpha,
            r_s: r_p,
            alpha_s: alpha,
            manual_bypass: false,
            cap,
            in_l: vec![0.0; cap],
            in_r: vec![0.0; cap],
            in_head: 0,
            in_len: 0,
            in_base: 0,
            total_in: 0,
            win: hann_periodic(n),
            fft: RealFft::new(n),
            scratch_l: vec![0.0; n],
            scratch_r: vec![0.0; n],
            re: vec![0.0; n],
            im: vec![0.0; n],
            mag_l: vec![0.0; n_bins],
            mag_r: vec![0.0; n_bins],
            mag_ref: vec![0.0; n_bins],
            prev_mag_ref: vec![0.0; n_bins],
            phi_l: vec![0.0; n_bins],
            phi_r: vec![0.0; n_bins],
            prev_phi_l: vec![0.0; n_bins],
            prev_phi_r: vec![0.0; n_bins],
            syn_l: vec![0.0; n_bins],
            syn_r: vec![0.0; n_bins],
            prev_syn_l: vec![0.0; n_bins],
            prev_syn_r: vec![0.0; n_bins],
            dc_l: 0.0,
            dc_r: 0.0,
            nyq_l: 0.0,
            nyq_r: 0.0,
            peaks: Vec::with_capacity(n_bins),
            reg_lo: Vec::with_capacity(n_bins),
            reg_hi: Vec::with_capacity(n_bins),
            ola_l: vec![0.0; n],
            ola_r: vec![0.0; n],
            norm: vec![0.0; n],
            td_win,
            td_hop,
            td_ovl,
            td_search,
            td_hold,
            w_t: hann_periodic(td_win),
            norm_td: vec![0.0; n],
            det_block,
            det_gamma,
            det_scan: 0,
            det_ema: 0.0,
            det_ema_init: true,
            det_pending: i64::MIN,
            det_armed_after: 0,
            td_active: false,
            td_t: 0,
            grain_u: 0,
            grain_x_prev: 0,
            td_first_grain: true,
            return_anchor: false,
            hps_q_cap,
            hps_re_l: vec![0.0; hps_slots],
            hps_im_l: vec![0.0; hps_slots],
            hps_re_r: vec![0.0; hps_slots],
            hps_im_r: vec![0.0; hps_slots],
            hps_y: vec![0.0; hps_slots],
            hps_mh: vec![0.0; hps_slots],
            hps_mp: vec![0.0; n_bins],
            hps_ex: vec![0.0; n_bins],
            hps_e: vec![0.0; n_bins],
            hps_slot_a: vec![0; hps_q_cap],
            hps_slot_o: vec![0; hps_q_cap],
            hps_slot_da: vec![0; hps_q_cap],
            hps_slot_ds: vec![0; hps_q_cap],
            hps_slot_in_nom: vec![0.0; hps_q_cap],
            hps_slot_in_step: vec![0.0; hps_q_cap],
            hps_slot_out_step: vec![0.0; hps_q_cap],
            hps_slot_out_pos: vec![0.0; hps_q_cap],
            hps_slot_alpha: vec![0.0; hps_q_cap],
            hps_slot_r: vec![1.0; hps_q_cap],
            hps_slot_on: vec![0; hps_q_cap],
            hps_rs_slot: 0,
            hps_a: 0,
            hps_p: 0,
            hps_s: 0,
            hps_a_limit: i64::MAX,
            hps_last_real: -1,
            hps_fp: 0,
            ana_in_pos: 0.0,
            ana_out_pos: 0.0,
            ana_a_prev: 0,
            ana_o_prev: 0,
            p_cap,
            p_l: vec![0.0; p_cap],
            p_r: vec![0.0; p_cap],
            p_head: 0,
            p_len: 0,
            p_base: 0,
            p_ola_l: vec![0.0; n],
            p_ola_r: vec![0.0; n],
            p_norm: vec![0.0; n],
            ola_p_l: vec![0.0; n],
            ola_p_r: vec![0.0; n],
            norm_p: vec![0.0; n],
            hps_grain_u: 0,
            hps_grain_x_prev: 0,
            hps_grain_cand_prev: 0,
            hps_first_grain: true,
            rt: if rt_mode {
                Some(Box::new(RtpghiState::new(n)))
            } else {
                None
            },
            pv_cap,
            pv_l: vec![0.0; pv_cap],
            pv_r: vec![0.0; pv_cap],
            pv_head: 0,
            pv_len: 0,
            pv_base: 0,
            out_cap,
            out_fifo: vec![0.0; 2 * out_cap],
            out_head: 0,
            out_len: 0,
            resampler,
            in_pos: 0.0,
            out_pos: 0.0,
            corr: 0.0,
            a_prev: 0,
            o_prev: 0,
            out_emitted: 0,
            ema_flux: 0.0,
            flux_last: 0.0,
            last_freeze_a: i64::MIN / 2,
            frame_idx: 0,
            finishing: false,
            tail_done: false,
            finished: false,
            pv_end: 0,
            rs_stop: 0.0,
            stats: Stats::default(),
        };
        engine.clear_data_state();
        engine
    }

    pub fn config(&self) -> Config {
        self.cfg
    }

    pub fn set_params(&mut self, p: Params) {
        assert!(
            p.pitch_semitones.is_finite(),
            "pitch_semitones must be finite"
        );
        assert!(p.tempo_ratio.is_finite(), "tempo_ratio must be finite");
        let clamped = Params {
            pitch_semitones: p
                .pitch_semitones
                .clamp(MIN_PITCH_SEMITONES, MAX_PITCH_SEMITONES),
            tempo_ratio: p.tempo_ratio.clamp(MIN_TEMPO_RATIO, MAX_TEMPO_RATIO),
        };
        if clamped == self.params {
            return;
        }
        self.params = clamped;
        self.r_p = pitch_ratio(clamped.pitch_semitones);
        self.alpha = self.r_p / clamped.tempo_ratio;
        if self.frame_idx == 0 {
            // No frame carries smoothing history yet; start at the targets so a fresh engine
            // matches one that was reset with the same parameters (T10).
            self.r_s = self.r_p;
            self.alpha_s = self.alpha;
        }
        self.update_bypass();
    }

    pub fn params(&self) -> Params {
        self.params
    }

    pub fn set_bypass(&mut self, on: bool) {
        self.manual_bypass = on;
        self.update_bypass();
    }

    pub fn is_bypassed(&self) -> bool {
        self.bypassed
    }

    pub fn reset(&mut self) {
        self.clear_data_state();
    }

    /// Both bypass transitions discard all in-flight state (§5.7): the bypass stream restarts
    /// clean, and leaving bypass starts from a fresh processing state.
    fn update_bypass(&mut self) {
        let want = self.manual_bypass || (self.cfg.auto_bypass && self.params.is_neutral());
        if want != self.bypassed {
            self.bypassed = want;
            self.clear_data_state();
        }
    }

    fn clear_data_state(&mut self) {
        self.in_head = 0;
        self.in_len = 0;
        self.in_base = 0;
        self.total_in = 0;
        self.in_l.fill(0.0);
        self.in_r.fill(0.0);
        self.ola_l.fill(0.0);
        self.ola_r.fill(0.0);
        self.norm.fill(0.0);
        self.norm_td.fill(0.0);
        self.det_scan = 0;
        self.det_ema = 0.0;
        self.det_ema_init = true;
        self.det_pending = i64::MIN;
        self.det_armed_after = 0;
        self.td_active = false;
        self.td_t = 0;
        self.grain_u = 0;
        self.grain_x_prev = 0;
        self.td_first_grain = true;
        self.return_anchor = false;
        self.pv_head = 0;
        self.pv_len = 0;
        self.pv_base = 0;
        self.out_head = 0;
        self.out_len = 0;
        self.prev_mag_ref.fill(0.0);
        self.prev_phi_l.fill(0.0);
        self.prev_phi_r.fill(0.0);
        self.prev_syn_l.fill(0.0);
        self.prev_syn_r.fill(0.0);
        self.syn_l.fill(0.0);
        self.syn_r.fill(0.0);
        self.dc_l = 0.0;
        self.dc_r = 0.0;
        self.nyq_l = 0.0;
        self.nyq_r = 0.0;
        self.in_pos = 0.0;
        self.out_pos = 0.0;
        self.corr = 0.0;
        self.a_prev = 0;
        self.o_prev = 0;
        self.out_emitted = 0;
        self.ema_flux = 0.0;
        self.flux_last = 0.0;
        self.last_freeze_a = i64::MIN / 2;
        self.r_s = self.r_p;
        self.alpha_s = self.alpha;
        self.resampler.reset(self.r_s);
        self.frame_idx = 0;
        self.finishing = false;
        self.tail_done = false;
        self.finished = false;
        self.pv_end = 0;
        self.rs_stop = 0.0;
        self.stats = Stats::default();
        // HPS pipeline state (§6.5): every queue/FIFO/ring cursor returns to the fresh state.
        self.hps_re_l.fill(0.0);
        self.hps_im_l.fill(0.0);
        self.hps_re_r.fill(0.0);
        self.hps_im_r.fill(0.0);
        self.hps_y.fill(0.0);
        self.hps_mh.fill(0.0);
        self.hps_slot_a.fill(0);
        self.hps_slot_o.fill(0);
        self.hps_slot_da.fill(0);
        self.hps_slot_ds.fill(0);
        self.hps_slot_in_nom.fill(0.0);
        self.hps_slot_in_step.fill(0.0);
        self.hps_slot_out_step.fill(0.0);
        self.hps_slot_out_pos.fill(0.0);
        self.hps_slot_alpha.fill(0.0);
        self.hps_slot_r.fill(1.0);
        self.hps_slot_on.fill(0);
        self.hps_rs_slot = 0;
        self.hps_a = 0;
        self.hps_p = 0;
        self.hps_s = 0;
        self.hps_a_limit = i64::MAX;
        self.hps_last_real = -1;
        self.hps_fp = 0;
        self.ana_in_pos = 0.0;
        self.ana_out_pos = 0.0;
        self.ana_a_prev = 0;
        self.ana_o_prev = 0;
        self.p_head = 0;
        self.p_len = 0;
        self.p_base = 0;
        self.p_ola_l.fill(0.0);
        self.p_ola_r.fill(0.0);
        self.p_norm.fill(0.0);
        self.ola_p_l.fill(0.0);
        self.ola_p_r.fill(0.0);
        self.norm_p.fill(0.0);
        self.hps_grain_u = 0;
        self.hps_grain_x_prev = 0;
        self.hps_grain_cand_prev = 0;
        self.hps_first_grain = true;
        if let Some(rt) = self.rt.as_mut() {
            rt.clear();
        }
    }

    /// Append `input.len()/2` interleaved stereo frames. `Err(Full)` copies nothing.
    pub fn push_interleaved(&mut self, input: &[f32]) -> Result<(), PushError> {
        assert!(
            input.len() % 2 == 0,
            "interleaved input length must be even"
        );
        assert!(!self.finishing, "push_interleaved called after finish()");
        let frames = input.len() / 2;
        if frames > self.cap - self.in_len {
            return Err(PushError::Full);
        }
        let mut done = 0;
        while done < frames {
            let slot = (self.in_head + self.in_len + done) % self.cap;
            let run = (self.cap - slot).min(frames - done);
            for j in 0..run {
                self.in_l[slot + j] = input[2 * (done + j)];
                self.in_r[slot + j] = input[2 * (done + j) + 1];
            }
            done += run;
        }
        self.in_len += frames;
        self.total_in += frames as u64;
        self.stats.frames_pushed += frames as u64;
        Ok(())
    }

    /// Fill `out` with up to `out.len()/2` interleaved stereo frames; returns frames written.
    pub fn pull_interleaved(&mut self, out: &mut [f32]) -> usize {
        assert!(out.len() % 2 == 0, "interleaved output length must be even");
        if self.bypassed {
            let k = (out.len() / 2).min(self.in_len);
            let mut done = 0;
            while done < k {
                let slot = (self.in_head + done) % self.cap;
                let run = (self.cap - slot).min(k - done);
                for j in 0..run {
                    out[2 * (done + j)] = self.in_l[slot + j];
                    out[2 * (done + j) + 1] = self.in_r[slot + j];
                }
                done += run;
            }
            self.in_head = (self.in_head + k) % self.cap;
            self.in_len -= k;
            self.in_base += k as i64;
            self.stats.output_frames_emitted += k as u64;
            if self.finishing && self.in_len == 0 {
                self.finished = true;
            }
            return k;
        }

        let want = out.len() / 2;
        let mut produced = 0;
        while produced < want {
            self.pump();
            if self.out_len == 0 {
                break;
            }
            let k = (want - produced).min(self.out_len);
            let mut copied = 0;
            while copied < k {
                let slot = (self.out_head + copied) % self.out_cap;
                let run = (self.out_cap - slot).min(k - copied);
                for j in 0..run {
                    out[2 * (produced + copied + j)] = self.out_fifo[2 * (slot + j)];
                    out[2 * (produced + copied + j) + 1] = self.out_fifo[2 * (slot + j) + 1];
                }
                copied += run;
            }
            self.out_head = (self.out_head + k) % self.out_cap;
            self.out_len -= k;
            self.stats.output_frames_emitted += k as u64;
            produced += k;
        }
        self.check_finished();
        produced
    }

    /// End of stream. Idempotent; push afterwards asserts; pull drains the tail.
    pub fn finish(&mut self) {
        if self.finishing {
            return;
        }
        self.finishing = true;
        if self.bypassed && self.in_len == 0 {
            self.finished = true;
        }
    }

    pub fn is_finished(&self) -> bool {
        self.finished
    }

    /// Algorithmic signal-alignment delay in output frames at current parameters:
    /// `round(N / (2 * r_s))`; `0` when bypassed.
    pub fn latency_output_frames(&self) -> usize {
        if self.bypassed {
            0
        } else {
            (self.n as f64 / (2.0 * self.r_s as f64)).round() as usize
        }
    }

    /// Media frames held but not emitted: `round(N * beta_s / (2 * r_s))`; `0` when bypassed or
    /// before the first processing frame.
    pub fn latency_media_frames(&self) -> usize {
        if self.bypassed || self.frame_idx == 0 {
            0
        } else {
            let beta_s = self.r_s as f64 / self.alpha_s as f64;
            (self.n as f64 * beta_s / (2.0 * self.r_s as f64)).round() as usize
        }
    }

    pub fn stats(&self) -> Stats {
        self.stats
    }

    fn pump(&mut self) {
        if self.bypassed || self.finished {
            return;
        }
        if self.rtpghi() {
            self.pump_rtpghi();
            return;
        }
        if self.hps_pipeline() {
            self.pump_hps();
            return;
        }
        if !self.tail_done {
            while self.frame_ready() {
                if self.pv_len + 2 * self.h + 2 > self.pv_cap {
                    // PV FIFO room exhausted: let the resampler drain it, caller re-enters pump.
                    break;
                }
                if !self.make_frame() {
                    break;
                }
            }
            if self.finishing && !self.frame_ready() {
                self.finish_tail();
            }
        }
        if self.tail_done {
            // Finalize the flush tail interleaved with the resampler so the bounded PV FIFO
            // never needs to hold the whole N-frame tail at once.
            loop {
                if self.out_emitted < self.pv_end && self.pv_len < self.pv_cap {
                    let room = (self.pv_cap - self.pv_len) as i64;
                    let up_to = (self.out_emitted + room).min(self.pv_end);
                    self.finalize_pv_until(up_to);
                }
                self.run_resampler();
                if self.out_emitted >= self.pv_end {
                    break;
                }
                if self.out_len >= self.out_cap || self.pv_len >= self.pv_cap {
                    break;
                }
            }
        } else {
            self.run_resampler();
        }
        self.check_finished();
    }

    // ----------------------------------------------------------------------------------------
    // HPS v2 pipeline (doc 10): median-mask HPS-TSM. Three stages over one frame schedule:
    // analyse (slot ring, run ahead) → mask + percussive ISTFT into `p` → harmonic PV/IPL
    // synthesis + continuous grains → sum of the two separately normalised paths.
    // ----------------------------------------------------------------------------------------

    /// HPS pipeline dispatch (`Hps` v2 and `HpsFix` Stage 1 share the mask, queue and time map).
    fn hps_pipeline(&self) -> bool {
        matches!(
            self.cfg.transient_mode,
            TransientMode::Hps | TransientMode::HpsFix
        )
    }

    /// Stage-1 fixes C2–C4 (doc 12 §6; C1 was reverted). `Hps` (v2) stays bit-identical for A/B.
    fn hps_fix(&self) -> bool {
        self.cfg.transient_mode == TransientMode::HpsFix
    }

    fn pump_hps(&mut self) {
        if !self.tail_done {
            loop {
                let mut did = false;
                while self.hps_can_analyse() {
                    self.hps_analyse_next();
                    did = true;
                }
                while self.hps_can_process_p() {
                    self.hps_process_p_next();
                    did = true;
                }
                while self.pv_len + 2 * self.h + 4 <= self.pv_cap && self.hps_can_synthesise() {
                    self.hps_synthesise_next();
                    did = true;
                }
                if !did {
                    break;
                }
            }
            if self.finishing && self.hps_drained() {
                self.hps_finish_tail();
            }
        }
        if self.tail_done {
            loop {
                if self.out_emitted < self.pv_end && self.pv_len < self.pv_cap {
                    let room = (self.pv_cap - self.pv_len) as i64;
                    let up_to = (self.out_emitted + room).min(self.pv_end);
                    self.hps_finalize_until(up_to);
                }
                self.run_resampler();
                if self.out_emitted >= self.pv_end {
                    break;
                }
                if self.out_len >= self.out_cap || self.pv_len >= self.pv_cap {
                    break;
                }
            }
        } else {
            self.run_resampler();
        }
        self.check_finished();
    }

    // ----------------------------------------------------------------------------------------
    // RTPGHI pipeline (doc 14): standalone phase-gradient vocoder. Frame schedule, time map,
    // ownership lists and finalisation mirror the HPS pipeline; the frame ring and schedule
    // ring live in `RtpghiState` (`rtpghi.rs`).
    // ----------------------------------------------------------------------------------------

    fn rtpghi(&self) -> bool {
        self.cfg.transient_mode == TransientMode::Rtpghi
    }

    /// Centre of the next frame to analyse: frame 0 anchors at 0, later frames follow the nominal
    /// cursor but always advance by at least one sample (same schedule as `hps_next_centre`).
    fn rt_next_centre(&self) -> i64 {
        let rt = self.rt.as_ref().expect("rtpghi state");
        if rt.a == 0 {
            0
        } else {
            (rt.in_pos.round() as i64).max(rt.a_prev + 1)
        }
    }

    /// Analysis readiness (§4.4): frame ring room (`A − S ≤ 2`), and the window end `a + N/2`
    /// inside the stream; when finishing, only frames whose window starts before the stream end
    /// (`real(j) = a_j − N/2 < total_in`).
    fn rt_can_analyse(&self) -> bool {
        let rt = self.rt.as_ref().expect("rtpghi state");
        if rt.a - rt.s > 2 {
            return false;
        }
        if self.total_in == 0 {
            return false;
        }
        let a = self.rt_next_centre();
        let half = (self.n / 2) as i64;
        if self.finishing {
            return a - half < self.total_in as i64;
        }
        self.total_in as i64 >= a + half
    }

    fn rt_analyse_next(&mut self) {
        let n = self.n;
        let half = (n / 2) as i64;
        let h = self.h as i64;
        let (alpha_s, r_s) = (self.alpha_s, self.r_s);
        let (idx, a, o, da, ds, in_step, out_step, slot) = {
            let rt = self.rt.as_ref().expect("rtpghi state");
            let idx = rt.a;
            let first = idx == 0;
            let a = self.rt_next_centre();
            let o = if first { 0 } else { rt.out_pos.round() as i64 };
            let da = if first { h } else { (a - rt.a_prev).max(1) };
            let ds = if first { h } else { (o - rt.o_prev).max(1) };
            let (in_step, out_step) = hps_steps(alpha_s as f64, h);
            (
                idx,
                a,
                o,
                da,
                ds,
                in_step,
                out_step,
                (idx as usize) % RT_SLOTS,
            )
        };
        let start = a - half;
        for i in 0..n {
            let (l, r) = self.sample_abs(start + i as i64);
            let w = self.win[i];
            self.scratch_l[i] = l * w;
            self.scratch_r[i] = r * w;
        }
        {
            let rt = self.rt.as_mut().expect("rtpghi state");
            rt.sch_a[slot] = a;
            rt.sch_o[slot] = o;
            rt.sch_da[slot] = da;
            rt.sch_ds[slot] = ds;
            rt.sch_alpha[slot] = alpha_s;
            rt.sch_r[slot] = r_s;
            rt.analyse(idx, a, &self.scratch_l, &self.scratch_r);
            rt.a_prev = a;
            rt.o_prev = o;
            rt.in_pos += in_step;
            rt.out_pos += out_step;
            rt.a += 1;
        }
        self.frame_idx += 1;
        self.stats.input_frames_processed = a.max(0) as u64;
        self.smooth_params(ds);
        // The next analysis window starts at a_A − N/2; synthesis reads only the frame ring.
        let next_a = self.rt_next_centre();
        self.drop_input_before(next_a - half);
    }

    /// Synthesis readiness (§3.8/§4.4): frame `S` analysed and frame `S+1` analysed (the
    /// lookahead), or `S` is the last real frame while finishing (backward-only T).
    fn rt_can_synthesise(&self) -> bool {
        let rt = self.rt.as_ref().expect("rtpghi state");
        rt.s < rt.a && (rt.s + 1 < rt.a || self.finishing)
    }

    fn rt_synthesise_next(&mut self) {
        let n = self.n;
        let (s, have_next, unity, o, o_next) = {
            let rt = self.rt.as_ref().expect("rtpghi state");
            let s = rt.s;
            let have_next = s + 1 < rt.a;
            let ss = (s as usize) % RT_SLOTS;
            let unity =
                (rt.sch_alpha[ss] as f64 - 1.0).abs() <= 1e-9 && rt.sch_ds[ss] == rt.sch_da[ss];
            let o = rt.sch_o[ss];
            let o_next = if have_next {
                rt.sch_o[((s + 1) as usize) % RT_SLOTS]
            } else {
                o + n as i64
            };
            (s, have_next, unity, o, o_next)
        };
        {
            let rt = self.rt.as_mut().expect("rtpghi state");
            rt.synthesise(s, have_next, unity);
            rt.sch_on[(s as usize) % RT_SLOTS] = o_next;
            rt.s += 1;
        }
        // Centred OLA (14.3): window index k is sample offset k − N/2 from the synthesis centre
        // o + N/2; the state's y_l/y_r are in natural window order.
        let mut idx = o.rem_euclid(n as i64) as usize;
        {
            let rt = self.rt.as_ref().expect("rtpghi state");
            for k in 0..n {
                let w = self.win[k];
                self.ola_l[idx] += w * rt.y_l[k];
                self.ola_r[idx] += w * rt.y_r[k];
                self.norm[idx] += w * w;
                idx += 1;
                if idx == n {
                    idx = 0;
                }
            }
        }
        // Frame `S` finalises up to `o_{S+1}` (≤ one hop past `o_S`, inside the PV FIFO guard);
        // for the last frame only one hop is finalised here — the rest of the N-frame tail is
        // finalised in FIFO-sized chunks by the tail loop, exactly as in `pump_hps`.
        let fin_to = if have_next { o_next } else { o + self.h as i64 };
        self.finalize_pv_until(fin_to);
        self.stats.frames_synthesised += 1;
    }

    fn rt_drained(&self) -> bool {
        let rt = self.rt.as_ref().expect("rtpghi state");
        self.finishing && rt.s == rt.a && !self.rt_can_analyse()
    }

    fn rt_finish_tail(&mut self) {
        self.tail_done = true;
        let (s, o_last) = {
            let rt = self.rt.as_ref().expect("rtpghi state");
            let o_last = if rt.s > 0 {
                rt.sch_o[((rt.s - 1) as usize) % RT_SLOTS]
            } else {
                0
            };
            (rt.s, o_last)
        };
        if s == 0 {
            self.pv_end = 0;
            self.rs_stop = 0.0;
            return;
        }
        let o_final = o_last + self.n as i64;
        self.pv_end = o_final;
        self.rs_stop = o_final as f64 + 1.0;
    }

    fn pump_rtpghi(&mut self) {
        if !self.tail_done {
            loop {
                let mut did = false;
                while self.rt_can_analyse() {
                    self.rt_analyse_next();
                    did = true;
                }
                while self.pv_len + 2 * self.h + 4 <= self.pv_cap && self.rt_can_synthesise() {
                    self.rt_synthesise_next();
                    did = true;
                }
                if !did {
                    break;
                }
            }
            if self.finishing && self.rt_drained() {
                self.rt_finish_tail();
            }
        }
        if self.tail_done {
            loop {
                if self.out_emitted < self.pv_end && self.pv_len < self.pv_cap {
                    let room = (self.pv_cap - self.pv_len) as i64;
                    let up_to = (self.out_emitted + room).min(self.pv_end);
                    self.finalize_pv_until(up_to);
                }
                self.run_resampler();
                if self.out_emitted >= self.pv_end {
                    break;
                }
                if self.out_len >= self.out_cap || self.pv_len >= self.pv_cap {
                    break;
                }
            }
        } else {
            self.run_resampler();
        }
        self.check_finished();
    }

    /// Centre `a` of the next frame to analyse (§5.3): frame 0 anchors at 0, later frames follow
    /// the nominal cursor but always advance by at least one sample.
    fn hps_next_centre(&self) -> i64 {
        if self.hps_a == 0 {
            0
        } else {
            (self.ana_in_pos.round() as i64).max(self.ana_a_prev + 1)
        }
    }

    fn hps_can_analyse(&self) -> bool {
        if self.hps_a >= self.hps_a_limit {
            return false;
        }
        if self.hps_a - self.hps_s >= self.hps_q_cap as i64 {
            return false;
        }
        // The mask's time median reads up to `HPS_LOOK_MAX` past frames (`P − look ..`): keep
        // them in the ring by holding analysis no more than `q_cap − HPS_LOOK_MAX` ahead of `P`.
        if self.hps_a - self.hps_p > (self.hps_q_cap - HPS_LOOK_MAX as usize) as i64 {
            return false;
        }
        if self.finishing {
            // Zero-length stream: nothing to analyse, nothing to emit.
            return self.total_in > 0;
        }
        self.total_in as i64 >= self.hps_next_centre() + (self.n / 2) as i64
    }

    fn hps_analyse_next(&mut self) {
        let idx = self.hps_a;
        let n = self.n;
        let half = (n / 2) as i64;
        let h = self.h as i64;
        let n_bins = n / 2 + 1;
        let first = idx == 0;
        let a = self.hps_next_centre();
        let o = if first {
            0
        } else {
            self.ana_out_pos.round() as i64
        };
        let delta_a = if first {
            h
        } else {
            (a - self.ana_a_prev).max(1)
        };
        let delta_s = if first {
            h
        } else {
            (o - self.ana_o_prev).max(1)
        };
        let in_nom = if first { 0.0 } else { self.ana_in_pos };
        let out_pos_s = if first { 0.0 } else { self.ana_out_pos };
        let (in_step, out_step) = hps_steps(self.alpha_s as f64, h);
        let slot = (idx as usize) % self.hps_q_cap;
        self.hps_slot_a[slot] = a;
        self.hps_slot_o[slot] = o;
        self.hps_slot_da[slot] = delta_a;
        self.hps_slot_ds[slot] = delta_s;
        self.hps_slot_in_nom[slot] = in_nom;
        self.hps_slot_in_step[slot] = in_step;
        self.hps_slot_out_step[slot] = out_step;
        self.hps_slot_out_pos[slot] = out_pos_s;
        self.hps_slot_alpha[slot] = self.alpha_s;
        self.hps_slot_r[slot] = self.r_s;
        let base = slot * n_bins;
        let real = a - half < self.total_in as i64;
        if real {
            let start = a - half;
            for i in 0..n {
                let (l, r) = self.sample_abs(start + i as i64);
                let w = self.win[i];
                self.scratch_l[i] = l * w;
                self.scratch_r[i] = r * w;
            }
            for ch in 0..2 {
                if ch == 0 {
                    self.re.copy_from_slice(&self.scratch_l);
                } else {
                    self.re.copy_from_slice(&self.scratch_r);
                }
                self.im.fill(0.0);
                self.fft.forward(&mut self.re, &mut self.im);
                for k in 0..n_bins {
                    if ch == 0 {
                        self.hps_re_l[base + k] = self.re[k];
                        self.hps_im_l[base + k] = self.im[k];
                    } else {
                        self.hps_re_r[base + k] = self.re[k];
                        self.hps_im_r[base + k] = self.im[k];
                    }
                }
            }
            for k in 0..n_bins {
                let ml = self.hps_re_l[base + k] * self.hps_re_l[base + k]
                    + self.hps_im_l[base + k] * self.hps_im_l[base + k];
                let mr = self.hps_re_r[base + k] * self.hps_re_r[base + k]
                    + self.hps_im_r[base + k] * self.hps_im_r[base + k];
                self.hps_y[base + k] = (ml + mr).sqrt();
            }
            self.hps_last_real = idx;
        } else {
            self.hps_re_l[base..base + n_bins].fill(0.0);
            self.hps_im_l[base..base + n_bins].fill(0.0);
            self.hps_re_r[base..base + n_bins].fill(0.0);
            self.hps_im_r[base..base + n_bins].fill(0.0);
            self.hps_y[base..base + n_bins].fill(0.0);
            if self.finishing && self.hps_a_limit == i64::MAX {
                // First frame whose window starts at/after the stream end (§6.6): the last p
                // frame is `idx − 1`, whose mask needs `HPS_LT` more (zero-spectrum) frames.
                self.hps_a_limit = idx + HPS_LT;
            }
        }
        self.hps_mh[base..base + n_bins].fill(0.0);
        self.ana_a_prev = a;
        self.ana_o_prev = o;
        self.ana_in_pos += in_step;
        self.ana_out_pos += out_step;
        self.hps_a += 1;
        self.frame_idx += 1;
        self.stats.input_frames_processed = a.max(0) as u64;
        self.smooth_params(delta_s);
    }

    /// Frame-index stride of the mask's time median for frame `frame`: `ceil(H / in_step)`
    /// (`= ceil(α)` for α > 1, 1 for α ≤ 1), so the 9 samples always span `2·HPS_LT·H` input
    /// samples. See `HPS_LT`.
    fn hps_med_stride(&self, frame: i64) -> i64 {
        let slot = (frame as usize) % self.hps_q_cap;
        let ratio = self.h as f64 / self.hps_slot_in_step[slot];
        (ratio.ceil() as i64).clamp(1, HPS_LOOK_MAX / HPS_LT)
    }

    /// Finalised-`p` frontier after p-processing frame `p` (§6.6): `a_{p+1} − N/2` (clamped to
    /// the stream end), or `total_in` for the last frame of a finished stream.
    fn hps_upto_after_p(&self, p: i64) -> i64 {
        let raw = if p + 1 < self.hps_a {
            let next_slot = ((p + 1) as usize) % self.hps_q_cap;
            self.hps_slot_a[next_slot] - (self.n / 2) as i64
        } else {
            self.total_in as i64
        };
        raw.clamp(0, self.total_in as i64)
    }

    fn hps_can_process_p(&self) -> bool {
        if self.hps_p >= self.hps_a {
            return false;
        }
        // The frontier after frame `P` is frame `P + 1`'s window start: it must be analysed,
        // except for the last frame of a finished stream (analysis complete). While input is
        // still arriving, `P + 1 == A` means "wait", never "finalise to total_in" — the not yet
        // analysed frames would write the samples pushed past the premature frontier.
        if self.hps_p + 1 >= self.hps_a && self.hps_a != self.hps_a_limit {
            return false;
        }
        // The mask's time median needs frames up to `P + HPS_LT·stride`. `last_real` is only the
        // newest *analysed* real frame: mid-stream it is `A − 1`, so clamping the median's future
        // samples to it silently replicated frame `A − 1` (a click frame) into the window and
        // halved `M_p` on the click's own frames — a click split into the harmonic PV path. The
        // clamp is an EOF edge rule, valid only once a non-real frame has been analysed
        // (`last_real + 1 < A`: frames are real until the stream end, then never again).
        let look = HPS_LT * self.hps_med_stride(self.hps_p);
        let need_max = self.hps_p + look;
        if need_max >= self.hps_a {
            let eof_known = self.hps_last_real + 1 < self.hps_a;
            if !(eof_known && need_max > self.hps_last_real) {
                return false;
            }
        }
        let upto = self.hps_upto_after_p(self.hps_p);
        let need = (upto - self.hps_fp).max(0) as usize;
        self.p_cap - self.p_len >= need
    }

    /// Masks for frame `P` (eq. 10.3–10.5, with the excess correction: see `HPS_GAMMA`), stored
    /// `M_h`, and the masked percussive ISTFT into the input-timeline ring, finalised to `p`
    /// through `a_{P+1} − N/2` (eq. 10.9–10.10).
    ///
    /// The percussive part of a frame is its temporal *excess* `E = (Y − H̃)+` — the magnitude
    /// the time median cannot explain — weighted by how broadband that excess is: `P̃` is the
    /// frequency median of `E` and `M_p = P̃^γ / (H̃^γ + P̃^γ)`, so the per-channel percussive
    /// fraction is `m_p = M_p · E / Y`. With the plan's plain `M_p = P̃(Y)/(H̃+P̃(Y))·Y` a
    /// sustained dense chord reads `P̃ ≈ 0.7·H̃` at every partial (17 bins hold 6 partials) and
    /// the chord's partials land in the grain path (THD+N −5 dB vs Off −20 dB, H5a); a click on
    /// a tonal bed routes the bed's own bins to the grains (a 43 ms bed fragment grain-stretched
    /// around the click: 16 ms smear and a 2.5 dB bed dip, H6); a hard tone onset splits its
    /// attack frames 50/50 between the paths (a −20 dB pre-halo, H2b). All three vanish when the
    /// percussive part is the excess: sustained content has `E = 0` (harmonic), while a click
    /// keeps `m_p → 1` (its excess is broadband) and leaves the bed's bins in the harmonic path.
    fn hps_process_p_next(&mut self) {
        let p = self.hps_p;
        let n = self.n;
        let half = n / 2;
        let n_bins = half + 1;
        let slot = (p as usize) % self.hps_q_cap;
        let base = slot * n_bins;
        let last_real = self.hps_last_real.max(0);
        let stride = self.hps_med_stride(p);
        for k in 0..n_bins {
            let mut ht = [0.0f32; 2 * HPS_LT as usize + 1];
            for (j, m) in (-HPS_LT..=HPS_LT).enumerate() {
                let ic = (p + m * stride).clamp(0, last_real);
                let sb = (ic as usize % self.hps_q_cap) * n_bins;
                ht[j] = self.hps_y[sb + k];
            }
            let hm = median_small(&mut ht);
            self.hps_ex[k] = hm;
            let excess = (self.hps_y[base + k] - hm).max(0.0);
            self.hps_e[k] = excess;
        }
        for k in 0..n_bins {
            let mut pt = [0.0f32; 2 * HPS_LF + 1];
            for (j, kk) in (k as isize - HPS_LF as isize..=k as isize + HPS_LF as isize).enumerate()
            {
                let kc = kk.clamp(0, half as isize) as usize;
                pt[j] = self.hps_e[kc];
            }
            let pm = median_small(&mut pt);
            let hm = self.hps_ex[k];
            let den = hm + pm;
            let mp = if den > 1e-12 {
                let (pd, hd) = (pm as f64, hm as f64);
                let pn = pd.powf(HPS_GAMMA as f64);
                let hn = hd.powf(HPS_GAMMA as f64);
                (pn / (hn + pn)) as f32
            } else {
                0.0
            };
            let y = self.hps_y[base + k];
            let frac = if y > 0.0 { mp * self.hps_e[k] / y } else { 0.0 };
            self.hps_mp[k] = frac;
            self.hps_mh[base + k] = 1.0 - frac;
        }
        let s = self.hps_slot_a[slot] - half as i64;
        for ch in 0..2 {
            let (xr0, xr_n) = if ch == 0 {
                (self.hps_re_l[base], self.hps_re_l[base + half])
            } else {
                (self.hps_re_r[base], self.hps_re_r[base + half])
            };
            self.re[0] = self.hps_mp[0] * xr0;
            self.im[0] = 0.0;
            self.re[half] = self.hps_mp[half] * xr_n;
            self.im[half] = 0.0;
            for k in 1..half {
                let m = self.hps_mp[k];
                let (xr, xi) = if ch == 0 {
                    (self.hps_re_l[base + k], self.hps_im_l[base + k])
                } else {
                    (self.hps_re_r[base + k], self.hps_im_r[base + k])
                };
                self.re[k] = m * xr;
                self.im[k] = m * xi;
                self.re[n - k] = m * xr;
                self.im[n - k] = -m * xi;
            }
            self.fft.inverse(&mut self.re, &mut self.im);
            for i in 0..n {
                let abs = s + i as i64;
                if abs < 0 {
                    continue;
                }
                let idx = abs.rem_euclid(n as i64) as usize;
                let w = self.win[i];
                if ch == 0 {
                    self.p_ola_l[idx] += w * self.re[i];
                    self.p_norm[idx] += w * w;
                } else {
                    self.p_ola_r[idx] += w * self.re[i];
                }
            }
        }
        let upto = self.hps_upto_after_p(p);
        let mut nn = self.hps_fp;
        while nn < upto {
            let idx = nn.rem_euclid(n as i64) as usize;
            let norm = self.p_norm[idx];
            let (l, r) = if norm > NORM_EPS {
                (self.p_ola_l[idx] / norm, self.p_ola_r[idx] / norm)
            } else {
                (0.0, 0.0)
            };
            self.p_ola_l[idx] = 0.0;
            self.p_ola_r[idx] = 0.0;
            self.p_norm[idx] = 0.0;
            assert!(
                self.p_len < self.p_cap,
                "p FIFO overflow (hps_can_process_p guard violated)"
            );
            let ps = (self.p_head + self.p_len) % self.p_cap;
            self.p_l[ps] = l;
            self.p_r[ps] = r;
            self.p_len += 1;
            nn += 1;
        }
        self.hps_fp = upto;
        self.hps_p += 1;
    }

    /// Highest `p` index slot `slot` will read: grain reads reach `x_right + TD_HOP/α` (centre),
    /// `−TD_HOP` (window start), `+TD_SEARCH` (WSOLA shift) and `+TD_WIN − 1` (tail) (eq. 10.13).
    /// The WSOLA *target* reads (`cand_prev + hop_syn`, `TD_OVL` samples) are bounded by this
    /// too: the reach guard in `hps_render_grains` admits them only within `TD_SEARCH + TD_OVL − 1`
    /// of the candidate, and `TD_OVL = TD_HOP = TD_WIN/2`.
    fn hps_x_max(&self, slot: usize) -> i64 {
        let alpha = self.hps_slot_alpha[slot] as f64;
        let x_right =
            self.hps_slot_in_nom[slot] + self.hps_slot_in_step[slot] - (self.n / 2) as f64 / alpha;
        let xc = (x_right + self.td_hop as f64 / alpha).ceil() as i64;
        xc - self.td_hop as i64 + self.td_search as i64 + self.td_win as i64 - 1
    }

    fn hps_can_synthesise(&self) -> bool {
        if self.hps_s >= self.hps_p {
            return false;
        }
        let slot = (self.hps_s as usize) % self.hps_q_cap;
        let x_max = self.hps_x_max(slot);
        // Reads past the stream end are virtual zeros (doc 10 §5.6a) — but only once the stream
        // *is* finished. Mid-stream `total_in` is just the pushed frontier; padding there made
        // synthesis depend on the push size (chunk 64 vs 2048 diverged on the dynamic-alpha
        // pitch switch where `in_step` jumps past N/2 and `x_max > total_in - 1`).
        let need = if self.finishing {
            x_max.min(self.total_in as i64 - 1)
        } else {
            x_max
        };
        self.hps_fp > need
    }

    fn hps_synthesise_next(&mut self) {
        let s = self.hps_s;
        let n = self.n;
        let half = n / 2;
        let n_bins = half + 1;
        let slot = (s as usize) % self.hps_q_cap;
        let base = slot * n_bins;
        let o = self.hps_slot_o[slot];
        let delta_a = self.hps_slot_da[slot];
        let delta_s = self.hps_slot_ds[slot];
        let alpha = self.hps_slot_alpha[slot] as f64;
        let in_nom = self.hps_slot_in_nom[slot];
        let in_step = self.hps_slot_in_step[slot];
        let out_step = self.hps_slot_out_step[slot];
        let o_next = (self.hps_slot_out_pos[slot] + out_step).round() as i64;
        self.hps_slot_on[slot] = o_next;
        for k in 0..n_bins {
            let mh = self.hps_mh[base + k];
            let (rl, il) = (self.hps_re_l[base + k], self.hps_im_l[base + k]);
            let (rr, ir) = (self.hps_re_r[base + k], self.hps_im_r[base + k]);
            let ml = (rl * rl + il * il).sqrt() * mh;
            let mr = (rr * rr + ir * ir).sqrt() * mh;
            self.mag_l[k] = ml;
            self.mag_r[k] = mr;
            self.mag_ref[k] = (ml * ml + mr * mr).sqrt();
            self.phi_l[k] = il.atan2(rl);
            self.phi_r[k] = ir.atan2(rr);
        }
        let mh0 = self.hps_mh[base];
        let mhn = self.hps_mh[base + half];
        self.dc_l = mh0 * self.hps_re_l[base];
        self.dc_r = mh0 * self.hps_re_r[base];
        self.nyq_l = mhn * self.hps_re_l[base + half];
        self.nyq_r = mhn * self.hps_re_r[base + half];
        if s == 0 {
            self.syn_l.copy_from_slice(&self.phi_l);
            self.syn_r.copy_from_slice(&self.phi_r);
        } else if self.hps_fix() {
            self.phase_lock_fix(s, delta_a, delta_s, self.cfg.phase_lock_beta);
        } else {
            self.phase_lock(delta_a, delta_s, self.cfg.phase_lock_beta);
        }
        self.synth_into_ola(o);
        self.hps_render_grains(o, o_next, alpha, in_nom, in_step);
        self.hps_finalize_until(o_next);
        self.prev_phi_l.copy_from_slice(&self.phi_l);
        self.prev_phi_r.copy_from_slice(&self.phi_r);
        self.prev_syn_l.copy_from_slice(&self.syn_l);
        self.prev_syn_r.copy_from_slice(&self.syn_r);
        self.prev_mag_ref.copy_from_slice(&self.mag_ref);
        // Raw input is only read by the next analysis frame; `p` only by the next slot's grains.
        let keep_in = self.hps_next_centre() - half as i64;
        self.drop_input_before(keep_in);
        let next_idx = s + 1;
        if next_idx < self.hps_a {
            // Lowest `p` index any later slot can read: every pending slot's own `x_left`, and
            // the floor for not yet analysed slots — `in_nom` only grows and `(N/2)/α ≤ 2N`
            // (α ≥ HPS_ALPHA_MIN), so `x_left ≥ next_in_nom - 2N` — less the grain + WSOLA +
            // overlap-target reach (see `hps_x_max` and the reach guard in `hps_render_grains`).
            // Trimming to the next slot's `x_left` alone fails when α falls by more than 1.5× in
            // one frame: `x_left` then retreats below what an earlier slot already trimmed away
            // ("p FIFO miss at 6521 (base 7048)" on a pitch -12 tempo 2 -> +12 tempo 0.5 step).
            let reach = self.td_hop as i64 + 2 * self.td_search as i64 + self.td_ovl as i64 + 2;
            let half_f = half as f64;
            let mut low = self.ana_in_pos.round() as i64 - 2 * self.n as i64;
            for f in next_idx..self.hps_a {
                let fs = (f as usize) % self.hps_q_cap;
                let f_low = (self.hps_slot_in_nom[fs] - half_f / self.hps_slot_alpha[fs] as f64)
                    .floor() as i64;
                if f_low < low {
                    low = f_low;
                }
            }
            self.p_trim_before(low - reach);
        }
        self.hps_s += 1;
        self.stats.frames_synthesised += 1;
        self.stats.hps_frames += 1;
    }

    /// Continuous percussive grains over `[o, o_next)` reading `p` on the slot's nominal content
    /// map (§5.6b): shared-stereo WSOLA shift, linear-Hann OLA into `ola_p/ola_p_r/norm_p`.
    fn hps_render_grains(&mut self, o: i64, o_next: i64, alpha: f64, in_nom: f64, in_step: f64) {
        let n = self.n as i64;
        let win = self.td_win as i64;
        let hw = self.td_hop as i64;
        let hop_syn = ((hw as f64) * alpha.min(1.0)).round().max(1.0) as i64;
        let x_left = in_nom - (self.n / 2) as f64 / alpha;
        let x_right = in_nom + in_step - (self.n / 2) as f64 / alpha;
        let delta_s = (o_next - o).max(1) as f64;
        while self.hps_grain_u < o_next {
            let grain_u = self.hps_grain_u;
            let u_c = grain_u as f64 + hw as f64;
            let x_c = if u_c < o_next as f64 {
                x_left + (u_c - o as f64) * (x_right - x_left) / delta_s
            } else {
                x_right + (u_c - o_next as f64) / alpha
            };
            let cand = x_c.round() as i64 - hw;
            // Overlap target: the *nominal* previous candidate continued by one synthesis hop.
            // Accumulating the applied shifts (`grain_x_prev + hop_syn`) lets a quiet periodic
            // residue in `p` (the mask's notched leakage, ~ -45 dB of a click on a bed) walk the
            // alignment chain by ?(content_step - hop) = ?13 per grain until the search saturates
            // and the content jumps by ~107 samples, leaving a click 96 % attenuated at
            // tempo 1.25 (H8). With a nominal target `?` depends only on the local content.
            let delta = if self.hps_first_grain {
                0
            } else {
                // C1 of doc 12 §6.1 (`target = grain_x_prev + hop_syn`) was implemented and
                // measured: it restores grain pitch identity (G1: 0.0 % at f0 >= 500 Hz) but the
                // aligned chain must wrap by ~one period every few grains to follow the nominal
                // map, and with the 128/64 grain geometry a wrap skips content by
                // `hop + p - win` (clicks in the gap are never read: G3 lost 2/10 and 4/10 clicks
                // at alpha 0.8/0.5, -37 dB) or repeats it (G3 doubled 4/10 clicks at alpha 2,
                // equal copies 2.4 ms apart). Only `win >= hop + p` (classic WSOLA's long window)
                // avoids that; reverted per plan §6.1 ("if G3 still fails, C1 is reverted").
                // The nominal target keeps a fixed content advance, so the click stays whole (v2).
                let target = self.hps_grain_cand_prev + hop_syn;
                // The previous candidate belongs to the previous slot's content map. Across an
                // alpha step `in_step = H/α` and the `N/(2α)` offset both move, so this slot's
                // candidate can sit thousands of samples from the old continuation: comparing
                // the overlap against it is meaningless, and reading it would reach outside the
                // finalised `p` frontier (panic: "p FIFO miss"). Out of reach -> re-anchor
                // (δ = 0, the grain loop stores the current candidate as the new anchor). The
                // bound also keeps the target window inside `hps_x_max(slot)`: with
                // `|target - cand| <= search + hw - 1` and `ovl = hw = win/2`,
                // `target + ovl - 1 <= ceil(x_right + hw/α) + search + hw - 2 = x_max - 1`.
                // In steady state `|target - cand| = |hop_syn - hop_syn/α| <= 48 < search + hw - 1`
                // (α ∈ [0.25, 4]), so static output is unchanged.
                let reach = self.td_search as i64 + self.td_ovl as i64 - 1;
                if (target - cand).abs() > reach {
                    0
                } else {
                    self.hps_wsola_best_delta(cand, target)
                }
            };
            let grain_x = cand + delta;
            for i in 0..win {
                let (pl, pr) = self.sample_p(grain_x + i);
                let w = self.w_t[i as usize];
                let idx = (grain_u + i).rem_euclid(n) as usize;
                self.ola_p_l[idx] += pl * w;
                self.ola_p_r[idx] += pr * w;
                self.norm_p[idx] += w;
            }
            self.hps_grain_x_prev = grain_x;
            self.hps_grain_cand_prev = cand;
            self.hps_grain_u += hop_syn;
            self.hps_first_grain = false;
        }
    }

    /// WSOLA similarity search on `p` (§5.6b), normalised (cosine) correlation
    /// `Σ c·t / √(Σ c² · Σ t²)`: at α = 1 the exact continuation (`δ = δ_prev`) is the unique
    /// maximum, whereas the un-normalised dot product drifts to louder windows (a 64-sample
    /// split between the harmonic and percussive paths on the H1 click probes). Ties resolve to
    /// smaller |δ| then smaller δ; `HPS_SEARCH = false` disables the search (plain Hann OLA).
    fn hps_wsola_best_delta(&self, cand: i64, target: i64) -> i64 {
        if !HPS_SEARCH {
            return 0;
        }
        let search = self.td_search as i64;
        let ovl = self.td_ovl as i64;
        // Reads below content 0 are pre-stream zeros (`sample_p`), so nothing is clamped until
        // the p FIFO has been trimmed (`p_base > 0`).
        let lo = if self.p_base == 0 {
            -search
        } else {
            (-search).max(self.p_base - cand)
        };
        let hi = search;
        if lo > hi {
            return 0;
        }
        let mut et = 0.0f64;
        for i in 0..ovl {
            let (tl, tr) = self.sample_p(target + i);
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
                    let (cl, cr) = self.sample_p(cand + d + i);
                    let (tl, tr) = self.sample_p(target + i);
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

    /// Finalised percussive sample `p[abs]`: zeros before the stream and past `total_in` (virtual
    /// zero pad), an asserted FIFO hit otherwise.
    fn sample_p(&self, abs: i64) -> (f32, f32) {
        if abs < 0 || abs >= self.total_in as i64 {
            return (0.0, 0.0);
        }
        assert!(
            abs >= self.p_base && abs < self.hps_fp,
            "p FIFO miss at {abs} (base {}, finalized {})",
            self.p_base,
            self.hps_fp
        );
        let off = (abs - self.p_base) as usize;
        let slot = (self.p_head + off) % self.p_cap;
        (self.p_l[slot], self.p_r[slot])
    }

    fn p_trim_before(&mut self, keep_from: i64) {
        if keep_from <= self.p_base {
            return;
        }
        let mut drop = (keep_from - self.p_base) as usize;
        if drop > self.p_len {
            drop = self.p_len;
        }
        self.p_head = (self.p_head + drop) % self.p_cap;
        self.p_base += drop as i64;
        self.p_len -= drop;
    }

    /// Eq. (10.11): harmonic PV (`ola/norm`) and percussive TD (`ola_p/norm_p`) summed with
    /// their own normalizers; all six ring slots cleared; result pushed to the PV FIFO.
    fn hps_finalize_until(&mut self, up_to: i64) {
        let n = self.n;
        while self.out_emitted < up_to {
            let slot = (self.out_emitted as usize) % n;
            let norm_h = self.norm[slot];
            let norm_p = self.norm_p[slot];
            let (hl, hr) = if norm_h > NORM_EPS {
                (self.ola_l[slot] / norm_h, self.ola_r[slot] / norm_h)
            } else {
                (0.0, 0.0)
            };
            let (pl, pr) = if norm_p > NORM_EPS {
                (self.ola_p_l[slot] / norm_p, self.ola_p_r[slot] / norm_p)
            } else {
                (0.0, 0.0)
            };
            self.ola_l[slot] = 0.0;
            self.ola_r[slot] = 0.0;
            self.norm[slot] = 0.0;
            self.ola_p_l[slot] = 0.0;
            self.ola_p_r[slot] = 0.0;
            self.norm_p[slot] = 0.0;
            assert!(
                self.pv_len < self.pv_cap,
                "PV FIFO overflow (HPS pv_len guard violated)"
            );
            let ps = (self.pv_head + self.pv_len) % self.pv_cap;
            self.pv_l[ps] = hl + pl;
            self.pv_r[ps] = hr + pr;
            self.pv_len += 1;
            self.out_emitted += 1;
        }
    }

    fn hps_drained(&self) -> bool {
        if self.hps_a == self.hps_a_limit && self.hps_p == self.hps_a && self.hps_s == self.hps_a {
            return true;
        }
        self.total_in == 0 && self.hps_a == 0
    }

    fn hps_finish_tail(&mut self) {
        self.tail_done = true;
        if self.hps_s == 0 {
            self.pv_end = 0;
            self.rs_stop = 0.0;
            return;
        }
        let last = ((self.hps_s - 1) as usize) % self.hps_q_cap;
        let o_final = self.hps_slot_o[last] + self.n as i64;
        self.pv_end = o_final;
        self.rs_stop = o_final as f64 + 1.0;
    }

    /// Input-side readiness for the next frame (independent of PV FIFO room).
    fn frame_ready(&self) -> bool {
        let half = (self.n / 2) as i64;
        if self.finishing {
            if self.total_in == 0 {
                return false;
            }
            if self.a_prev - half < self.total_in as i64 {
                return true;
            }
            // A running TD segment renders content `N/(2α)` behind the analysis centre: at α < 1
            // stopping when the analysis centre passes the stream end drops the last
            // `N/(2α) − N/2` content frames (the final click of a pitch-down click train was
            // never reached by the segment's content map). Keep running slots until the content
            // map covers the stream; reads past `total_in` are zero-padded by `sample_abs`.
            return self.td_active && self.next_slot_x_right() < self.total_in as i64;
        }
        self.total_in as i64 >= self.a_prev + self.in_hop_max as i64 + half + 1
    }

    /// Segment content-map position at the end of the next nominal slot.
    fn next_slot_x_right(&self) -> i64 {
        let alpha = self.alpha_s as f64;
        let in_step = if alpha >= 1.0 {
            self.h as f64 / alpha
        } else {
            self.h as f64
        };
        (self.in_pos + in_step - (self.n / 2) as f64 / alpha).round() as i64
    }

    fn finish_tail(&mut self) {
        self.tail_done = true;
        if self.frame_idx == 0 {
            self.pv_end = 0;
            self.rs_stop = 0.0;
            return;
        }
        // Finalize every OLA slot the last window covers; the second half is zero-pad tail.
        // Finalization itself is done by `pump` in FIFO-sized increments.
        let end = self.o_prev + self.n as i64;
        self.pv_end = end;
        self.rs_stop = end as f64 + 1.0;
    }

    fn check_finished(&mut self) {
        if self.finishing
            && self.tail_done
            && self.out_len == 0
            && self.resampler.position() >= self.rs_stop
        {
            self.finished = true;
        }
    }

    /// Returns `false` only when a TD slot is waiting for more input (caller must re-enter).
    fn make_frame(&mut self) -> bool {
        if self.cfg.transient_mode == TransientMode::TimeDomain {
            self.make_frame_td()
        } else {
            self.make_frame_pv();
            true
        }
    }

    fn make_frame_pv(&mut self) {
        let first = self.frame_idx == 0;
        let n = self.n;
        let h = self.h;
        let alpha = self.alpha_s as f64;
        let (in_step, out_step) = if alpha >= 1.0 {
            (h as f64 / alpha, h as f64)
        } else {
            (h as f64, h as f64 * alpha)
        };

        let o = if first {
            0
        } else {
            self.out_pos.round() as i64
        };
        let delta_s = if first {
            h as i64
        } else {
            (o - self.o_prev).max(1)
        };

        let in_nom = self.in_pos;
        let a;
        let frozen;
        if first {
            self.analyse_at(0);
            a = 0;
            frozen = false;
        } else {
            let a_try = (in_nom + self.corr).round() as i64;
            let a_try = a_try.clamp(self.a_prev + 1, self.a_prev + self.in_hop_max as i64);
            self.analyse_at(a_try);
            let flux = self.flux_last;
            // One freeze per transient: a transient entering the Hann window raises the flux
            // across the whole half-window rise (N/2 input frames), so consecutive frames of the
            // same rise must not each freeze.
            let refractory = (n / 2 + n / 8) as i64;
            let allow_onset = a_try - self.last_freeze_a >= refractory;
            if self.cfg.transient_mode == TransientMode::Freeze
                && allow_onset
                && self.is_onset(flux)
            {
                let a2 = self.a_prev + delta_s;
                if a2 != a_try {
                    self.analyse_at(a2);
                }
                a = a2;
                frozen = true;
                self.last_freeze_a = a;
                self.stats.onsets_detected += 1;
            } else {
                a = a_try;
                frozen = false;
            }
        }
        let delta_a = if first {
            h as i64
        } else {
            (a - self.a_prev).max(1)
        };

        if first || frozen {
            self.syn_l.copy_from_slice(&self.phi_l);
            self.syn_r.copy_from_slice(&self.phi_r);
        } else {
            self.phase_lock(delta_a, delta_s, self.cfg.phase_lock_beta);
        }

        self.synth_into_ola(o);

        self.o_prev = o;
        self.a_prev = a;
        self.out_pos += out_step;
        let o_next = self.out_pos.round() as i64;
        self.finalize_pv_until(o_next);
        self.in_pos = in_nom + in_step;
        self.corr = a as f64 - in_nom;
        self.corr *= (-(delta_s as f64) / (TAU_CORR_SEC * self.cfg.sample_rate as f64)).exp();
        self.prev_mag_ref.copy_from_slice(&self.mag_ref);
        self.prev_phi_l.copy_from_slice(&self.phi_l);
        self.prev_phi_r.copy_from_slice(&self.phi_r);
        self.prev_syn_l.copy_from_slice(&self.syn_l);
        self.prev_syn_r.copy_from_slice(&self.syn_r);
        if first {
            self.ema_flux = self.flux_last;
        } else {
            self.ema_flux = (1.0 - GAMMA) * self.ema_flux + GAMMA * self.flux_last;
        }
        self.frame_idx += 1;
        self.stats.frames_synthesised += 1;
        self.smooth_params(delta_s);
        let keep_from = self.a_prev - (n as i64) / 2;
        self.drop_input_before(keep_from);
    }

    /// TimeDomain mode: PV slots with the short-grain TD segment replacing every frame whose
    /// window touches a detected transient (§4.3–§4.7).
    fn make_frame_td(&mut self) -> bool {
        let first = self.frame_idx == 0;
        let n = self.n;
        let h = self.h;
        let half = (n / 2) as i64;
        let alpha = self.alpha_s as f64;
        let (in_step, out_step) = if alpha >= 1.0 {
            (h as f64 / alpha, h as f64)
        } else {
            (h as f64, h as f64 * alpha)
        };
        let o = if first {
            0
        } else {
            self.out_pos.round() as i64
        };
        let delta_s = if first {
            h as i64
        } else {
            (o - self.o_prev).max(1)
        };
        let in_nom = self.in_pos;

        if first {
            self.scan_detector(half);
            self.analyse_at(0);
            self.syn_l.copy_from_slice(&self.phi_l);
            self.syn_r.copy_from_slice(&self.phi_r);
            self.synth_into_ola(o);
            self.o_prev = o;
            self.a_prev = 0;
            self.out_pos += out_step;
            let o_next = self.out_pos.round() as i64;
            self.finalize_pv_until(o_next);
            self.in_pos = in_nom + in_step;
            self.corr = -in_nom;
            self.corr *= (-(delta_s as f64) / (TAU_CORR_SEC * self.cfg.sample_rate as f64)).exp();
            self.prev_mag_ref.copy_from_slice(&self.mag_ref);
            self.prev_phi_l.copy_from_slice(&self.phi_l);
            self.prev_phi_r.copy_from_slice(&self.phi_r);
            self.prev_syn_l.copy_from_slice(&self.syn_l);
            self.prev_syn_r.copy_from_slice(&self.syn_r);
            self.ema_flux = self.flux_last;
            self.frame_idx += 1;
            self.stats.frames_synthesised += 1;
            self.smooth_params(delta_s);
            let keep_from = self
                .td_pv_keep_from(in_nom, in_step, half)
                .min(self.det_scan * self.det_block as i64);
            self.drop_input_before(keep_from);
            return true;
        }

        let a_try = (in_nom + self.corr).round() as i64;
        let a_try = a_try.clamp(self.a_prev + 1, self.a_prev + self.in_hop_max as i64);

        if self.td_active {
            if !self.td_resume(in_nom, in_step, a_try) {
                // Suppressed slot: render the nominal-map segment, no analysis, no scan.
                return self.make_td_slot(o, delta_s, in_nom, a_try, in_step, out_step);
            }
            self.td_active = false;
            self.return_anchor = true;
        }

        // Detector scan up to this slot's window front (also processes the blocks skipped by a
        // just-finished segment: ema only below `det_armed_after`, fire allowed from there).
        self.scan_detector(a_try + half);
        if self.det_pending != i64::MIN && a_try + half > self.det_pending {
            self.td_active = true;
            self.td_t = self.det_pending;
            self.det_pending = i64::MIN;
            self.grain_u = o;
            self.td_first_grain = true;
            self.return_anchor = false;
            self.stats.onsets_detected += 1;
            self.stats.td_segments += 1;
            return self.make_td_slot(o, delta_s, in_nom, a_try, in_step, out_step);
        }

        if self.return_anchor {
            // §4.5: phase anchor from the last suppressed centre as a virtual reset frame.
            self.analyse_at(self.a_prev);
            self.prev_phi_l.copy_from_slice(&self.phi_l);
            self.prev_phi_r.copy_from_slice(&self.phi_r);
            self.prev_syn_l.copy_from_slice(&self.phi_l);
            self.prev_syn_r.copy_from_slice(&self.phi_r);
            self.analyse_at(a_try);
            let delta_a = (a_try - self.a_prev).max(1);
            self.phase_lock(delta_a, delta_s, self.cfg.phase_lock_beta);
            self.return_anchor = false;
        } else {
            self.analyse_at(a_try);
            let delta_a = (a_try - self.a_prev).max(1);
            self.phase_lock(delta_a, delta_s, self.cfg.phase_lock_beta);
        }

        self.synth_into_ola(o);

        self.o_prev = o;
        self.a_prev = a_try;
        self.out_pos += out_step;
        let o_next = self.out_pos.round() as i64;
        self.finalize_pv_until(o_next);
        self.in_pos = in_nom + in_step;
        self.corr = a_try as f64 - in_nom;
        self.corr *= (-(delta_s as f64) / (TAU_CORR_SEC * self.cfg.sample_rate as f64)).exp();
        self.prev_mag_ref.copy_from_slice(&self.mag_ref);
        self.prev_phi_l.copy_from_slice(&self.phi_l);
        self.prev_phi_r.copy_from_slice(&self.phi_r);
        self.prev_syn_l.copy_from_slice(&self.syn_l);
        self.prev_syn_r.copy_from_slice(&self.syn_r);
        self.ema_flux = (1.0 - GAMMA) * self.ema_flux + GAMMA * self.flux_last;
        self.frame_idx += 1;
        self.stats.frames_synthesised += 1;
        self.smooth_params(delta_s);
        let keep_from = self
            .td_pv_keep_from(in_nom, in_step, half)
            .min(self.det_scan * self.det_block as i64);
        self.drop_input_before(keep_from);
        true
    }

    /// Retention floor for a running PV slot in TD mode: the next TD slot's content origin
    /// `in_nom_next − N/(2α)` can sit up to `2N` behind, well before `a_prev − N/2` at α < 1.
    fn td_pv_keep_from(&self, in_nom: f64, in_step: f64, half: i64) -> i64 {
        let x_next = (in_nom + in_step - half as f64 / self.alpha_s as f64).round() as i64;
        let td_keep = x_next - 2 * self.td_search as i64 - 2;
        (self.a_prev - half).min(td_keep)
    }

    /// Whether a suppressed slot at `in_nom` (geometry `in_step`, resume analysis centre `a_try`)
    /// may hand back to PV. Both the window the resuming frame will analyse (`a_try − N/2`) and
    /// the segment's own content map (`x_right`) must be past the transient's hold: at α < 1 the
    /// content map lags `a_try` by `N/(2α)`, so a window-only check resumes while the segment has
    /// not yet rendered the transient at all (α = 0.25 impulses were dropped outright).
    fn td_resume(&self, in_nom: f64, in_step: f64, a_try: i64) -> bool {
        let window_cleared =
            a_try - (self.n as i64) / 2 >= self.td_t + self.td_hold + self.in_hop_max as i64;
        let x_right = in_nom + in_step - (self.n / 2) as f64 / self.alpha_s as f64;
        let content_cleared = x_right >= (self.td_t + self.td_hold) as f64;
        window_cleared && content_cleared
    }

    /// Streaming energy detector (§4.2): blocks `[b·DET_BLOCK, (b+1)·DET_BLOCK)` whose end is at
    /// or before `front` are consumed; a block that jumps ≥ 9 dB over the 20 ms EMA arms a pending
    /// onset at its start. `det_armed_after` gates firing (DET_RANGE / segment hold). The scan
    /// stops at the block that arms a pending onset: the caller takes that pending in this slot,
    /// and any further onset in the same span must still be seen by a later scan (a skipped
    /// resume scan can cover several clicks; scanning past the first buried the third).
    /// `scan_detector` is also a no-op while a pending onset is armed: the frame-0 scan arms a
    /// pending that the next slot consumes, and scanning on before that consumption advanced
    /// `det_scan` past later eligible blocks (impulses at frames 64 and 1500 yielded one onset).
    fn scan_detector(&mut self, front: i64) {
        if self.det_pending != i64::MIN {
            return;
        }
        let block = self.det_block as i64;
        while (self.det_scan + 1) * block <= front {
            let start = self.det_scan * block;
            let mut energy = 0.0f32;
            for j in start..start + block {
                let (l, r) = self.sample_abs(j);
                energy += l * l + r * r;
            }
            let mean = energy / block as f32;
            if self.det_ema_init {
                self.det_ema = mean;
                self.det_ema_init = false;
            } else {
                self.det_ema += self.det_gamma * (mean - self.det_ema);
            }
            self.det_scan += 1;
            if mean > DET_ON * self.det_ema && mean > DET_FLOOR && start >= self.det_armed_after {
                self.det_pending = start;
                self.det_armed_after = start + self.td_hold;
                break;
            }
        }
    }

    /// One suppressed TD slot. Returns `false` when the grain tail needs input not yet pushed.
    #[allow(clippy::too_many_arguments)]
    fn make_td_slot(
        &mut self,
        o: i64,
        delta_s: i64,
        in_nom: f64,
        a_try: i64,
        in_step: f64,
        out_step: f64,
    ) -> bool {
        let half = (self.n / 2) as f64;
        let alpha = self.alpha_s as f64;
        let x_left = in_nom - half / alpha;
        let x_right = in_nom + in_step - half / alpha;
        let out_pos_next = self.out_pos + out_step;
        let o_next = out_pos_next.round() as i64;
        let corr_next = (a_try as f64 - in_nom)
            * (-(delta_s as f64) / (TAU_CORR_SEC * self.cfg.sample_rate as f64)).exp();
        let next_a_try = ((in_nom + in_step + corr_next).round() as i64)
            .clamp(a_try + 1, a_try + self.in_hop_max as i64);
        let next_resumes = self.td_resume(in_nom + in_step, in_step, next_a_try);
        // On a resume the grains must also cover the resuming PV frame's ramp-in: that frame is
        // the first of a new window sequence, so over its first hop it is the only PV coverage
        // (`Σw²` ≤ 0.02) and the OLA output there is `y/w` — any non-windowed part of the
        // synthesised frame (the DC-bin pedestal of a sub-bin-frequency frame under the phase
        // anchor's rotation) is amplified by up to 1/w ≈ 12 (sweep_10s clipping regression).
        // Rendering that hop through the COLA-normalised grain path removes the exposure.
        let grain_until = if next_resumes {
            o_next + (self.td_win as i64).max(delta_s)
        } else {
            o_next
        };
        if !self.render_td_grains(o, o_next, delta_s, x_left, x_right, grain_until) {
            return false;
        }
        self.o_prev = o;
        self.a_prev = a_try;
        self.out_pos = out_pos_next;
        self.finalize_pv_until(o_next);
        self.in_pos = in_nom + in_step;
        self.corr = corr_next;
        self.frame_idx += 1;
        self.stats.td_slots += 1;
        let det_keep = self.det_scan * self.det_block as i64;
        // The next slot's content origin `x_left_next = in_nom + in_step - N/(2α)` must stay
        // retained too: coalesced segments resume with one slot's content start behind the tail
        // grains of this segment.
        let next_x_left = ((in_nom + in_step) - half / self.alpha_s as f64).round() as i64;
        let next_keep = next_x_left - 2 * self.td_search as i64 - 2;
        let keep_from = (self.a_prev - (self.n as i64) / 2)
            .min(self.grain_x_prev - 2 * self.td_search as i64 - 1)
            .min(next_keep)
            .min(det_keep);
        self.drop_input_before(keep_from);
        true
    }

    /// WSOLA grain renderer over the slot's nominal-map content interval `[x_left, x_right)`.
    /// Returns `false` (leaving `grain_u`/`grain_x_prev` intact for a retry) if a grain would
    /// read past the pushed input while not finishing.
    #[allow(clippy::too_many_arguments)]
    fn render_td_grains(
        &mut self,
        o: i64,
        o_next: i64,
        delta_s: i64,
        x_left: f64,
        x_right: f64,
        grain_until: i64,
    ) -> bool {
        let alpha = self.alpha_s as f64;
        let win = self.td_win as i64;
        let half = self.td_hop as i64;
        // The content advance per grain is `hop/alpha`. Keeping it at `TD_HOP` (half the grain)
        // gives every content sample two covering grains with complementary Hann weights; with a
        // fixed synthesis hop `TD_HOP` and alpha < 1 the content advance exceeds the window
        // (>= TD_WIN at alpha <= 0.5), so a transient lands in one grain at weight `w_t[0] = 0`
        // and vanishes (clicks_10s pitch -12 lost every 4th click). Alpha >= 1 keeps `TD_HOP`.
        let hop = ((half as f64) * alpha.min(1.0)).round().max(1.0) as i64;
        let search = self.td_search as i64;
        let n = self.n as i64;
        let total = self.total_in as i64;
        while self.grain_u < grain_until {
            let grain_u = self.grain_u;
            // Centre the grain's content at its synthesis centre `grain_u + half` so the
            // nominal map is unbiased across the grain rather than anchored to its start
            // (start-anchoring biases every transient copy early by up to `(α-1)·TD_WIN`).
            let u_c = grain_u as f64 + half as f64;
            let x_c = if u_c < o_next as f64 {
                x_left + (u_c - o as f64) * (x_right - x_left) / delta_s as f64
            } else {
                x_right + (u_c - o_next as f64) / alpha
            };
            let cand = x_c.round() as i64 - half;
            if !self.finishing && cand + search + win - 1 >= total {
                return false;
            }
            let delta = if self.td_first_grain {
                0
            } else {
                // Overlap coherence target: the previous grain's content at this grain's first
                // output samples (one synthesis hop further into the previous grain).
                let target = self.grain_x_prev + hop;
                self.wsola_best_delta(cand, target)
            };
            let grain_x = cand + delta;
            for i in 0..win {
                let (xl, xr) = self.sample_abs(grain_x + i);
                let w = self.w_t[i as usize];
                let slot = (grain_u + i).rem_euclid(n) as usize;
                self.ola_l[slot] += xl * w;
                self.ola_r[slot] += xr * w;
                self.norm_td[slot] += w;
            }
            self.grain_x_prev = grain_x;
            self.grain_u += hop;
            self.td_first_grain = false;
        }
        true
    }

    /// Best common L/R WSOLA offset `δ` around `cand` aligning the overlap with `target` (§4.4:
    /// maximise `Σ c·t`, ties resolve to smaller |δ| then smaller δ).
    /// The un-normalised dot product is deliberate: a cosine normalisation by the candidate
    /// energy was measured to cost 0.34 dB of level on the T20 bed (440 Hz + clicks, pitch -7,
    /// tempo 0.5) because it penalises the candidate overlap that carries an approaching
    /// transient. The dynamic-range consequence (a louder candidate can outscore a better-aligned
    /// quiet one) is pinned by `t30_td_dynamic_range`.
    fn wsola_best_delta(&self, cand: i64, target: i64) -> i64 {
        let search = self.td_search as i64;
        let ovl = self.td_ovl as i64;
        let ring_lo = self.in_base - cand;
        let lo = (-search).max(ring_lo);
        let avail_hi = self.total_in as i64 - 1 - ovl - cand;
        let hi = search.min(avail_hi);
        if lo > hi {
            return 0;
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
                let mut score = 0.0f64;
                for i in 0..ovl {
                    let (cl, cr) = self.sample_abs(cand + d + i);
                    let (tl, tr) = self.sample_abs(target + i);
                    score += cl as f64 * tl as f64 + cr as f64 * tr as f64;
                }
                if score > best_score {
                    best_score = score;
                    best_delta = d;
                }
            }
        }
        best_delta
    }

    fn is_onset(&self, flux: f32) -> bool {
        flux > ONSET_ABS && flux > ONSET_REL * self.ema_flux
    }

    fn smooth_params(&mut self, delta_s: i64) {
        let k = 1.0 - (-(delta_s as f64) / (TAU_SMOOTH_SEC * self.cfg.sample_rate as f64)).exp();
        let k = k as f32;
        self.r_s += k * (self.r_p - self.r_s);
        self.alpha_s += k * (self.alpha - self.alpha_s);
    }

    fn sample_abs(&self, abs: i64) -> (f32, f32) {
        if abs < 0 || abs >= self.total_in as i64 {
            return (0.0, 0.0);
        }
        let off = abs - self.in_base;
        assert!(
            off >= 0 && (off as usize) < self.in_len,
            "input ring dropped frame {abs} (base {}, len {})",
            self.in_base,
            self.in_len
        );
        let slot = (self.in_head + off as usize) % self.cap;
        (self.in_l[slot], self.in_r[slot])
    }

    fn drop_input_before(&mut self, keep_from: i64) {
        if keep_from <= self.in_base {
            return;
        }
        let mut drop = (keep_from - self.in_base) as usize;
        if drop > self.in_len {
            drop = self.in_len;
        }
        self.in_head = (self.in_head + drop) % self.cap;
        self.in_base += drop as i64;
        self.in_len -= drop;
    }

    fn analyse_at(&mut self, a: i64) {
        let n = self.n;
        let half = n / 2;
        let start = a - half as i64;
        for i in 0..n {
            let (xl, xr) = self.sample_abs(start + i as i64);
            let w = self.win[i];
            self.scratch_l[i] = xl * w;
            self.scratch_r[i] = xr * w;
        }

        self.re.copy_from_slice(&self.scratch_l);
        self.im.fill(0.0);
        self.fft.forward(&mut self.re, &mut self.im);
        self.dc_l = self.re[0];
        self.nyq_l = self.re[half];
        for k in 0..=half {
            let r = self.re[k];
            let i = self.im[k];
            self.mag_l[k] = (r * r + i * i).sqrt();
            self.phi_l[k] = i.atan2(r);
        }

        self.re.copy_from_slice(&self.scratch_r);
        self.im.fill(0.0);
        self.fft.forward(&mut self.re, &mut self.im);
        self.dc_r = self.re[0];
        self.nyq_r = self.re[half];
        for k in 0..=half {
            let r = self.re[k];
            let i = self.im[k];
            self.mag_r[k] = (r * r + i * i).sqrt();
            self.phi_r[k] = i.atan2(r);
        }

        let mut flux = 0.0f32;
        for k in 0..=half {
            let l = self.mag_l[k];
            let r = self.mag_r[k];
            let m = (l * l + r * r).sqrt();
            self.mag_ref[k] = m;
            if k >= 1 && k < half {
                let d = m - self.prev_mag_ref[k];
                if d > 0.0 {
                    flux += d;
                }
            }
        }
        self.flux_last = flux;
        self.stats.input_frames_processed = a.max(0) as u64;
    }

    fn phase_lock(&mut self, delta_a: i64, delta_s: i64, beta: f32) {
        let n = self.n;
        let half = n / 2;

        self.peaks.clear();
        let mut max_mag = 0.0f32;
        for k in 1..half {
            let m = self.mag_ref[k];
            if m > max_mag {
                max_mag = m;
            }
        }
        let floor = PEAK_FLOOR * max_mag;
        for k in 1..half {
            let m = self.mag_ref[k];
            if m > self.mag_ref[k - 1] && m >= self.mag_ref[k + 1] && m > floor {
                self.peaks.push(k as u32);
            }
        }
        if self.peaks.is_empty() {
            let mut best = 1usize;
            let mut best_v = self.mag_ref[1];
            for k in 2..half {
                if self.mag_ref[k] > best_v {
                    best_v = self.mag_ref[k];
                    best = k;
                }
            }
            self.peaks.push(best as u32);
        }
        let n_peaks = self.peaks.len();

        self.reg_lo.clear();
        self.reg_hi.clear();
        for i in 0..n_peaks {
            let p = self.peaks[i] as usize;
            let lo = if i == 0 {
                1
            } else {
                (self.peaks[i - 1] as usize + p) / 2 + 1
            };
            let hi = if i + 1 == n_peaks {
                half - 1
            } else {
                (p + self.peaks[i + 1] as usize) / 2
            };
            self.reg_lo.push(lo as u32);
            self.reg_hi.push(hi as u32);
        }

        let da = delta_a as f64;
        let ds = delta_s as f64;
        let beta = beta as f64;
        let bin_step = std::f64::consts::TAU / n as f64;
        for i in 0..n_peaks {
            let p = self.peaks[i] as usize;
            let (phi_now, phi_prev, syn_prev) = if self.mag_l[p] >= self.mag_r[p] {
                (
                    self.phi_l[p] as f64,
                    self.prev_phi_l[p] as f64,
                    self.prev_syn_l[p] as f64,
                )
            } else {
                (
                    self.phi_r[p] as f64,
                    self.prev_phi_r[p] as f64,
                    self.prev_syn_r[p] as f64,
                )
            };
            let omega = bin_step * p as f64;
            let omega_hat = omega + wrap_phase(phi_now - phi_prev - omega * da) / da;
            let psi_p = wrap_phase(syn_prev + omega_hat * ds);
            let lo = self.reg_lo[i] as usize;
            let hi = self.reg_hi[i] as usize;
            for k in lo..=hi {
                let dl = self.phi_l[k] as f64 - phi_now;
                let dr = self.phi_r[k] as f64 - phi_now;
                self.syn_l[k] = wrap_phase(psi_p + beta * dl) as f32;
                self.syn_r[k] = wrap_phase(psi_p + beta * dr) as f32;
            }
        }
        self.syn_l[0] = 0.0;
        self.syn_l[half] = 0.0;
        self.syn_r[0] = 0.0;
        self.syn_r[half] = 0.0;
    }

    /// C3 (doc 12 §6.3): trapezoidal instantaneous frequency of bin `p` on channel `ch` from the
    /// backward difference over `da` plus the forward difference over `da_next` from the
    /// already-queued frame `s + 1`, divided by `da + da_next`; backward-only when the next frame
    /// is not a real frame (EOF fallback). `next_base` is the next slot's spectrum base. Returns
    /// `(ω̂, |ω̂⁻ − ω̂⁺|)` in rad/sample: the second value is the estimator's own inconsistency
    /// (zero at EOF, where there is no forward interval to disagree with).
    fn hps_if_fix(
        &self,
        ch: usize,
        p: usize,
        phi_now: f64,
        phi_prev: f64,
        da: f64,
        next_real: bool,
        next_base: usize,
        da_next: f64,
    ) -> (f64, f64) {
        let omega = std::f64::consts::TAU / self.n as f64 * p as f64;
        let d_back = wrap_phase(phi_now - phi_prev - omega * da);
        if next_real {
            let (re, im) = if ch == 0 {
                (self.hps_re_l[next_base + p], self.hps_im_l[next_base + p])
            } else {
                (self.hps_re_r[next_base + p], self.hps_im_r[next_base + p])
            };
            let phi_next = (im as f64).atan2(re as f64);
            let d_next = wrap_phase(phi_next - phi_now - omega * da_next);
            let w_back = omega + d_back / da;
            let w_fwd = omega + d_next / da_next;
            (
                omega + (d_back + d_next) / (da + da_next),
                (w_back - w_fwd).abs(),
            )
        } else {
            (omega + d_back / da, 0.0)
        }
    }

    /// `(phi_now, prev_phi, prev_syn)` of channel `ch` at bin `p`.
    fn ch_phase(&self, ch: usize, p: usize) -> (f64, f64, f64) {
        if ch == 0 {
            (
                self.phi_l[p] as f64,
                self.prev_phi_l[p] as f64,
                self.prev_syn_l[p] as f64,
            )
        } else {
            (
                self.phi_r[p] as f64,
                self.prev_phi_r[p] as f64,
                self.prev_syn_r[p] as f64,
            )
        }
    }

    /// `HpsFix` phase locking: two passes over the same spectrum, later passes overwrite earlier
    /// ones.
    ///
    /// 1. **Background — the dense lock** (the structure of `Hps`: every local maximum of
    ///    `mag_ref` owns its midpoint region, shared reference phase `φ_ref(p)` from the louder
    ///    channel, `syn_c(k) = ψ_p + β(φ_c(k) − φ_ref(p))` so `IPD(k) = β(φ_L(k) − φ_R(k))` for
    ///    every bin), with the C3 trapezoidal IF instead of the backward difference. Each bin is
    ///    locked to a reference at most a bin or two away, so its frames add coherently across
    ///    the OLA overlap. Level depends on that: white noise reads −0.55 dB with the dense
    ///    lock (`Hps`, `Off`), −2.25 dB when non-peak bins advance on their own shared-reference
    ///    IF (a noise bin's own IF is a random ±π/Δa increment per frame → incoherent frames),
    ///    and the 18-cell diverse check loses 0.30 dB median / 0.58 dB max from that
    ///    substitution; the midpoint-region lock loses 2.99 dB on white noise.
    /// 2. **Gated peaks — C2/C3 neighbourhoods.** A `pick_peaks_gated` peak locks only its
    ///    mainlobe neighbourhood `[p − PEAK_LOCK_RADIUS, p + PEAK_LOCK_RADIUS]`, clamped to the
    ///    midpoint region of the gated list, with the C3 IF from the louder channel; the narrow
    ///    C4 split and the residual-offset re-slave apply there. Bins beyond the radius keep the
    ///    background lock: locking whole midpoint regions of the gated list to a peak lost
    ///    0.44 dB median / 1.40 dB max of level, because a bin 5–15 bins out is locked to a peak
    ///    IF its content does not share and the per-hop mismatch `(Δs − Δa)(ω_p − ω_k)` adds it
    ///    incoherently.
    ///
    /// C4 narrowed to a split rule: only a peak `p ≥ k_lock` whose bins carry *different*
    /// partials in the two channels evolves per channel — the neighbourhood is then written from
    /// each channel's own gated peak `q_c` (within ±2 bins of `p`, above `SPLIT_LEVEL_RATIO ·
    /// mag_ref[p]`) with its own C3 IF and its own trajectory `ψ_c = prev_syn_c[q_c] + ω̂_c·Δs`.
    /// The gate requires `|ω̂_L − ω̂_R| > SPLIT_SEP_MIN_HZ + SPLIT_INCOH_K·(inc_L + inc_R)` (Hz),
    /// `inc` = each channel's own `|ω̂⁻ − ω̂⁺|` at its own peak. Blanket per-channel locking above
    /// `F_LOCK` (doc 12 §6.4 as written) destroyed real stereo: per-channel peak sets, regions
    /// and IF noise break the shared reference phase (div_annie_lennox_thousand_things p0 t0.8:
    /// lr_corr 0.854 → 0.109, ms_ratio −11.0 → −0.95 dB). F4 (L 440 / R 442 Hz, incoherence 0)
    /// splits every frame; on diverse excerpts `inc` is 7–10 Hz at the median coincident peak, so
    /// only clean separated partials pass. Entering a split starts from `prev_syn`; leaving one
    /// the other channel keeps its trajectory and the residual offset to the slaved value is
    /// halved per shared frame (continuous, self-cancelling) — see the shared branch below.
    fn phase_lock_fix(&mut self, s: i64, delta_a: i64, delta_s: i64, beta: f32) {
        let n = self.n;
        let half = n / 2;
        let n_bins = half + 1;
        let da = delta_a as f64;
        let ds = delta_s as f64;
        let beta = beta as f64;
        let k_lock = ((F_LOCK_HZ * n as f32 / self.cfg.sample_rate as f32).round() as usize)
            .clamp(4, half - 4);
        // Readiness (doc 12 §6.3): at synthesis of slot `s` the mask lookahead has analysed at
        // least frame `s + 1 + look`, and `hps_a − hps_s < q_cap` keeps slot `s + 1` resident. A
        // frame beyond `hps_last_real` is a zero-padded tail frame and is never used forward.
        let next_real = s + 1 <= self.hps_last_real;
        let ns = ((s + 1) as usize) % self.hps_q_cap;
        let next_base = ns * n_bins;
        let da_next = self.hps_slot_da[ns] as f64;
        let to_hz = self.cfg.sample_rate as f64 / std::f64::consts::TAU;
        let gate_floor = 10.0f32.powf(PEAK_REL_FLOOR_DB / 20.0);
        let (mut max_l, mut max_r) = (0.0f32, 0.0f32);
        for k in 1..half {
            max_l = max_l.max(self.mag_l[k]);
            max_r = max_r.max(self.mag_r[k]);
        }
        let (floor_l, floor_r) = (gate_floor * max_l, gate_floor * max_r);

        // 1. Background dense lock.
        self.peaks.clear();
        let mut max_ref = 0.0f32;
        for k in 1..half {
            max_ref = max_ref.max(self.mag_ref[k]);
        }
        let floor_ref = PEAK_FLOOR * max_ref;
        for k in 1..half {
            let m = self.mag_ref[k];
            if m > self.mag_ref[k - 1] && m >= self.mag_ref[k + 1] && m > floor_ref {
                self.peaks.push(k as u32);
            }
        }
        if self.peaks.is_empty() {
            let mut best = 1usize;
            let mut best_v = self.mag_ref[1];
            for k in 2..half {
                if self.mag_ref[k] > best_v {
                    best_v = self.mag_ref[k];
                    best = k;
                }
            }
            self.peaks.push(best as u32);
        }
        peak_regions(&self.peaks, 1, half - 1, &mut self.reg_lo, &mut self.reg_hi);
        let n_dense = self.peaks.len();
        for i in 0..n_dense {
            let p = self.peaks[i] as usize;
            let ch_ref = if self.mag_l[p] >= self.mag_r[p] { 0 } else { 1 };
            let (phi_ref, prev_phi_ref, prev_syn_ref) = self.ch_phase(ch_ref, p);
            let (omega_ref, _) = self.hps_if_fix(
                ch_ref,
                p,
                phi_ref,
                prev_phi_ref,
                da,
                next_real,
                next_base,
                da_next,
            );
            let psi = wrap_phase(prev_syn_ref + omega_ref * ds);
            let lo = self.reg_lo[i] as usize;
            let hi = self.reg_hi[i] as usize;
            for k in lo..=hi {
                let dl = self.phi_l[k] as f64 - phi_ref;
                let dr = self.phi_r[k] as f64 - phi_ref;
                self.syn_l[k] = wrap_phase(psi + beta * dl) as f32;
                self.syn_r[k] = wrap_phase(psi + beta * dr) as f32;
            }
        }

        // 2. Gated peak neighbourhoods.
        pick_peaks_gated(&self.mag_ref, 2, half - 2, 1, half - 1, &mut self.peaks);
        peak_regions(&self.peaks, 1, half - 1, &mut self.reg_lo, &mut self.reg_hi);
        let n_peaks = self.peaks.len();
        for i in 0..n_peaks {
            let p = self.peaks[i] as usize;
            let ch_ref = if self.mag_l[p] >= self.mag_r[p] { 0 } else { 1 };
            let ch_oth = 1 - ch_ref;
            let (phi_ref, prev_phi_ref, prev_syn_ref) = self.ch_phase(ch_ref, p);
            let (_, prev_phi_o, prev_syn_o) = self.ch_phase(ch_oth, p);
            let (omega_ref, _) = self.hps_if_fix(
                ch_ref,
                p,
                phi_ref,
                prev_phi_ref,
                da,
                next_real,
                next_base,
                da_next,
            );
            let psi_ref = wrap_phase(prev_syn_ref + omega_ref * ds);
            let lo = (self.reg_lo[i] as usize).max(p.saturating_sub(PEAK_LOCK_RADIUS));
            let hi = (self.reg_hi[i] as usize).min(p + PEAK_LOCK_RADIUS);
            // Split gate (C4 narrow): each channel's own gated peak within ±2 bins of `p` — the
            // two partials of a coincident reference peak can land in adjacent bins when they
            // straddle a bin boundary (44.1 kHz, 440/442 Hz: reference peak bin 20, R peak bin 21)
            // — both within SPLIT_LEVEL_RATIO of the reference magnitude, both C3 estimates
            // coherent, and the two estimates further apart than the budget.
            let mut split = None;
            if next_real && p >= k_lock && (2..=half - 2).contains(&p) {
                let wlo = lo.max(p - 2).max(2);
                let whi = hi.min(p + 2).min(half - 2);
                if let (Some(ql), Some(qr)) = (
                    strongest_gated_peak(&self.mag_l, wlo, whi, floor_l),
                    strongest_gated_peak(&self.mag_r, wlo, whi, floor_r),
                ) {
                    if self.mag_l[ql] >= SPLIT_LEVEL_RATIO * self.mag_ref[p]
                        && self.mag_r[qr] >= SPLIT_LEVEL_RATIO * self.mag_ref[p]
                    {
                        let (pl, ppl, _) = self.ch_phase(0, ql);
                        let (pr, ppr, _) = self.ch_phase(1, qr);
                        let (wl, incl) =
                            self.hps_if_fix(0, ql, pl, ppl, da, next_real, next_base, da_next);
                        let (wr, incr) =
                            self.hps_if_fix(1, qr, pr, ppr, da, next_real, next_base, da_next);
                        let sep_hz = (wl - wr).abs() * to_hz;
                        let budget_hz = SPLIT_SEP_MIN_HZ + SPLIT_INCOH_K * (incl + incr) * to_hz;
                        if sep_hz > budget_hz {
                            split = Some((ql, qr, wl, wr));
                        }
                    }
                }
            }
            if let Some((ql, qr, wl, wr)) = split {
                let (ql_phi, _, ql_syn) = self.ch_phase(0, ql);
                let (qr_phi, _, qr_syn) = self.ch_phase(1, qr);
                let psi_l = wrap_phase(ql_syn + wl * ds);
                let psi_r = wrap_phase(qr_syn + wr * ds);
                for k in lo..=hi {
                    let dl = self.phi_l[k] as f64 - ql_phi;
                    let dr = self.phi_r[k] as f64 - qr_phi;
                    self.syn_l[k] = wrap_phase(psi_l + beta * dl) as f32;
                    self.syn_r[k] = wrap_phase(psi_r + beta * dr) as f32;
                }
            } else {
                // Shared write; the non-reference channel carries the residual phase offset left
                // by an earlier split episode (`syn_c(p)` differs from the slaved value) and halves
                // it every shared frame, so leaving a split is a glide (two frames to 1/4) and no
                // frame jumps. With no split history the offset is 0 to f32 rounding.
                let delta = 0.5
                    * wrap_phase(prev_syn_o - prev_syn_ref - beta * (prev_phi_o - prev_phi_ref));
                let (d_l, d_r) = if ch_ref == 0 {
                    (0.0, delta)
                } else {
                    (delta, 0.0)
                };
                for k in lo..=hi {
                    let dl = self.phi_l[k] as f64 - phi_ref;
                    let dr = self.phi_r[k] as f64 - phi_ref;
                    self.syn_l[k] = wrap_phase(psi_ref + beta * dl + d_l) as f32;
                    self.syn_r[k] = wrap_phase(psi_ref + beta * dr + d_r) as f32;
                }
            }
        }
        self.syn_l[0] = 0.0;
        self.syn_l[half] = 0.0;
        self.syn_r[0] = 0.0;
        self.syn_r[half] = 0.0;
    }

    fn synth_into_ola(&mut self, o: i64) {
        self.synth_channel(0, o);
        self.synth_channel(1, o);
    }

    fn synth_channel(&mut self, ch: usize, o: i64) {
        let n = self.n;
        let half = n / 2;
        self.re[0] = if ch == 0 { self.dc_l } else { self.dc_r };
        self.im[0] = 0.0;
        self.re[half] = if ch == 0 { self.nyq_l } else { self.nyq_r };
        self.im[half] = 0.0;
        for k in 1..half {
            let (mag, ph) = if ch == 0 {
                (self.mag_l[k], self.syn_l[k])
            } else {
                (self.mag_r[k], self.syn_r[k])
            };
            let (s, c) = (ph as f64).sin_cos();
            self.re[k] = (mag as f64 * c) as f32;
            self.im[k] = (mag as f64 * s) as f32;
        }
        for k in (half + 1)..n {
            self.re[k] = self.re[n - k];
            self.im[k] = -self.im[n - k];
        }
        self.fft.inverse(&mut self.re, &mut self.im);
        let mut idx = o.rem_euclid(n as i64) as usize;
        for i in 0..n {
            let w = self.win[i];
            let y = self.re[i];
            if ch == 0 {
                self.ola_l[idx] += w * y;
                self.norm[idx] += w * w;
            } else {
                self.ola_r[idx] += w * y;
            }
            idx += 1;
            if idx == n {
                idx = 0;
            }
        }
    }

    fn finalize_pv_until(&mut self, up_to: i64) {
        while self.out_emitted < up_to {
            let slot = (self.out_emitted as usize) % self.n;
            // PV frames contribute their squared-window mass; TD grains their linear Hann weight
            // (COLA). Summing both gives a per-path-weighted crossfade in the overlap regions.
            let norm = self.norm[slot] + self.norm_td[slot];
            let (l, r) = if norm > NORM_EPS {
                (self.ola_l[slot] / norm, self.ola_r[slot] / norm)
            } else {
                (0.0, 0.0)
            };
            self.ola_l[slot] = 0.0;
            self.ola_r[slot] = 0.0;
            self.norm[slot] = 0.0;
            self.norm_td[slot] = 0.0;
            assert!(
                self.pv_len < self.pv_cap,
                "PV FIFO overflow (can_make_frame guard violated)"
            );
            let pslot = (self.pv_head + self.pv_len) % self.pv_cap;
            self.pv_l[pslot] = l;
            self.pv_r[pslot] = r;
            self.pv_len += 1;
            self.out_emitted += 1;
        }
    }

    fn pv_get(&self, abs: i64) -> (f32, f32) {
        let off = abs - self.pv_base;
        if off < 0 || off as usize >= self.pv_len {
            return (0.0, 0.0);
        }
        let slot = (self.pv_head + off as usize) % self.pv_cap;
        (self.pv_l[slot], self.pv_r[slot])
    }

    fn trim_pv(&mut self) {
        let keep_from = self.resampler.history_start();
        if keep_from <= self.pv_base {
            return;
        }
        let mut drop = (keep_from - self.pv_base) as usize;
        if drop > self.pv_len {
            drop = self.pv_len;
        }
        self.pv_head = (self.pv_head + drop) % self.pv_cap;
        self.pv_base += drop as i64;
        self.pv_len -= drop;
    }

    fn out_push(&mut self, l: f32, r: f32) {
        let slot = (self.out_head + self.out_len) % self.out_cap;
        self.out_fifo[2 * slot] = l;
        self.out_fifo[2 * slot + 1] = r;
        self.out_len += 1;
    }

    fn run_resampler(&mut self) {
        if self.bypassed || self.finished {
            return;
        }
        let hps = self.hps_pipeline();
        let rt_mode = self.rtpghi();
        if !hps && !rt_mode {
            self.resampler.set_step(self.r_s);
        }
        loop {
            if self.out_len >= self.out_cap {
                break;
            }
            let pos = self.resampler.position();
            let m = pos.floor() as i64;
            if hps {
                // The resampler step belongs to the PV content being read: the `r_s` snapshot of
                // the synthesis slot that produced PV frame `m` (`[o_S, o_S+1)`). Reading the live
                // `r_s` let analysis lead in pump-size batches, so a pitch change's trajectory
                // depended on the push chunk size (chunk 64 vs 2048 lengths differed).
                while self.hps_rs_slot + 1 < self.hps_s
                    && m >= self.hps_slot_on[(self.hps_rs_slot as usize) % self.hps_q_cap]
                {
                    self.hps_rs_slot += 1;
                }
                self.resampler
                    .set_step(self.hps_slot_r[(self.hps_rs_slot as usize) % self.hps_q_cap]);
            } else if rt_mode {
                // Same rationale as HPS: the step is the snapshot of the slot that produced PV
                // frame `m` (RTPGHI's own schedule ring; HPS arrays untouched).
                let r_step = {
                    let rt = self.rt.as_ref().expect("rtpghi state");
                    let mut rs = rt.rs_slot;
                    while rs + 1 < rt.s && m >= rt.sch_on[(rs as usize) % RT_SLOTS] {
                        rs += 1;
                    }
                    (rs, rt.sch_r[(rs as usize) % RT_SLOTS])
                };
                self.rt.as_mut().expect("rtpghi state").rs_slot = r_step.0;
                self.resampler.set_step(r_step.1);
            }
            if self.tail_done {
                if pos >= self.rs_stop {
                    break;
                }
                // Past `pv_end` the PV stream reads as zero; before that every tap must be finalized.
                if self.out_emitted < self.pv_end && self.out_emitted <= m + RESAMPLE_HALF as i64 {
                    break;
                }
            } else if self.out_emitted <= m + RESAMPLE_HALF as i64 {
                break;
            }
            let base = m - RESAMPLE_HALF as i64 + 1;
            let mut tap_l = [0.0f32; RESAMPLE_TAPS];
            let mut tap_r = [0.0f32; RESAMPLE_TAPS];
            for i in 0..RESAMPLE_TAPS {
                let (l, r) = self.pv_get(base + i as i64);
                tap_l[i] = l;
                tap_r[i] = r;
            }
            let (yl, yr) = self.resampler.next_frame(base, &tap_l, &tap_r);
            self.out_push(yl, yr);
            self.trim_pv();
        }
    }
}

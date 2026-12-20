//! Standalone RTPGHI time-stretch vocoder (doc 14 `14-rtpghi-spike.md`, §§2–3).
//!
//! *Phase Vocoder Done Right* (Průša & Holighaus 2017, Alg. 1) with the real-time phase-gradient
//! heap-integration update: a zero-phase-centred, 2×-zero-padded STFT (`M = 2N`: bin spacing
//! `f_s / 2N`, adjacent-bin phase steps `≤ π/2` so the `[·]_{2π}` unwrapping is exact), centred
//! time derivative (one-frame lookahead) and centred frequency derivative, magnitude-priority
//! heap integration of the synthesis phase, and per-bin louder-channel reference with exact
//! preservation of the analysis inter-channel phase difference:
//! `ψ_c(j,m) = wrap(Ψ_j(m) + wrap(φ_c(j,m) − φ_ref(j,m)))`.
//!
//! The state owns the frame ring (`RT_RING` slots: `S−1 … S+2`), the schedule ring
//! (`RT_SLOTS`), the gradients, synthesis phases, the heap and the FFT scratch — all allocated
//! once in [`RtpghiState::new`]; nothing here allocates while streaming.

use crate::fft::RealFft;
use crate::window::hann_periodic;

/// Frame-ring depth: holds `S−1 … S+2` while `A − S ≤ 2`.
pub const RT_RING: usize = 4;
/// Schedule-ring depth (HPS-style per-frame snapshot ring).
pub const RT_SLOTS: usize = 8;
/// Relative magnitude tolerance ([P1] `tol`): bins with `s_ref ≤ tol·max` are zeroed.
const RT_TOL: f32 = 1e-6;

/// Principal argument `[x]_{2π} = x − 2π·round(x/2π)` ([P1] eq. 12).
#[inline]
fn wrap(x: f64) -> f64 {
    let tau = std::f64::consts::TAU;
    x - tau * (x / tau).round()
}

pub struct RtpghiState {
    /// Window length `N` (engine `fft_size`).
    pub n: usize,
    /// FFT length `M = 2N`.
    pub m: usize,
    /// Positive-frequency bins per channel `K = N + 1` (`0..=N`).
    pub k: usize,
    fft: RealFft,
    /// Periodic Hann window of length `N` (analysis and synthesis, OLA normaliser).
    pub win: Vec<f32>,

    // Frame ring (`RT_RING` slots × `K` bins).
    slot_a: [i64; RT_RING],
    sl: Vec<f32>,
    sr: Vec<f32>,
    pl: Vec<f32>,
    pr: Vec<f32>,
    sref: Vec<f32>,
    dc_l: [f32; RT_RING],
    dc_r: [f32; RT_RING],
    nyq_l: [f32; RT_RING],
    nyq_r: [f32; RT_RING],

    // Per-frame schedule snapshot ring.
    pub sch_a: [i64; RT_SLOTS],
    pub sch_o: [i64; RT_SLOTS],
    pub sch_da: [i64; RT_SLOTS],
    pub sch_ds: [i64; RT_SLOTS],
    pub sch_alpha: [f32; RT_SLOTS],
    pub sch_r: [f32; RT_SLOTS],
    /// `o_{j+1}` of the frame in the slot: the end of the PV range it produced.
    pub sch_on: [i64; RT_SLOTS],

    /// Next frame to analyse, next frame to synthesise.
    pub a: i64,
    pub s: i64,
    /// Schedule cursors (same policy as `hps_analyse_next`).
    pub in_pos: f64,
    pub out_pos: f64,
    pub a_prev: i64,
    pub o_prev: i64,
    /// Resampler schedule cursor (index of the slot whose `r_s` the resampler is using).
    pub rs_slot: i64,

    // Gradients and synthesis phases.
    t_prev: Vec<f32>,
    t_cur: Vec<f32>,
    grad: Vec<f32>,
    psi_ref: Vec<f32>,
    psi_prev_l: Vec<f32>,
    psi_prev_r: Vec<f32>,
    psi_l: Vec<f32>,
    psi_r: Vec<f32>,

    // Heap integration scratch.
    in_i: Vec<u8>,
    done: Vec<u8>,
    heap: Vec<u32>,
    heap_len: usize,

    // FFT scratch and the synthesised natural-order frame for the engine's OLA.
    re: Vec<f32>,
    im: Vec<f32>,
    pub y_l: Vec<f32>,
    pub y_r: Vec<f32>,
}

impl RtpghiState {
    pub fn new(n: usize) -> Self {
        let k = n + 1;
        let m = 2 * n;
        let ring = RT_RING * k;
        Self {
            n,
            m,
            k,
            fft: RealFft::new(m),
            win: hann_periodic(n),
            slot_a: [i64::MIN / 2; RT_RING],
            sl: vec![0.0; ring],
            sr: vec![0.0; ring],
            pl: vec![0.0; ring],
            pr: vec![0.0; ring],
            sref: vec![0.0; ring],
            dc_l: [0.0; RT_RING],
            dc_r: [0.0; RT_RING],
            nyq_l: [0.0; RT_RING],
            nyq_r: [0.0; RT_RING],
            sch_a: [0; RT_SLOTS],
            sch_o: [0; RT_SLOTS],
            sch_da: [0; RT_SLOTS],
            sch_ds: [0; RT_SLOTS],
            sch_alpha: [0.0; RT_SLOTS],
            sch_r: [1.0; RT_SLOTS],
            sch_on: [0; RT_SLOTS],
            a: 0,
            s: 0,
            in_pos: 0.0,
            out_pos: 0.0,
            a_prev: 0,
            o_prev: 0,
            rs_slot: 0,
            t_prev: vec![0.0; k],
            t_cur: vec![0.0; k],
            grad: vec![0.0; k],
            psi_ref: vec![0.0; k],
            psi_prev_l: vec![0.0; k],
            psi_prev_r: vec![0.0; k],
            psi_l: vec![0.0; k],
            psi_r: vec![0.0; k],
            in_i: vec![0; k],
            done: vec![0; k],
            heap: vec![0; 2 * k],
            heap_len: 0,
            re: vec![0.0; m],
            im: vec![0.0; m],
            y_l: vec![0.0; n],
            y_r: vec![0.0; n],
        }
    }

    pub fn clear(&mut self) {
        self.slot_a.fill(i64::MIN / 2);
        self.sl.fill(0.0);
        self.sr.fill(0.0);
        self.pl.fill(0.0);
        self.pr.fill(0.0);
        self.sref.fill(0.0);
        self.dc_l.fill(0.0);
        self.dc_r.fill(0.0);
        self.nyq_l.fill(0.0);
        self.nyq_r.fill(0.0);
        self.sch_a.fill(0);
        self.sch_o.fill(0);
        self.sch_da.fill(0);
        self.sch_ds.fill(0);
        self.sch_alpha.fill(0.0);
        self.sch_r.fill(1.0);
        self.sch_on.fill(0);
        self.a = 0;
        self.s = 0;
        self.in_pos = 0.0;
        self.out_pos = 0.0;
        self.a_prev = 0;
        self.o_prev = 0;
        self.rs_slot = 0;
        self.t_prev.fill(0.0);
        self.t_cur.fill(0.0);
        self.grad.fill(0.0);
        self.psi_ref.fill(0.0);
        self.psi_prev_l.fill(0.0);
        self.psi_prev_r.fill(0.0);
        self.psi_l.fill(0.0);
        self.psi_r.fill(0.0);
        self.in_i.fill(0);
        self.done.fill(0);
        self.heap_len = 0;
        self.re.fill(0.0);
        self.im.fill(0.0);
        self.y_l.fill(0.0);
        self.y_r.fill(0.0);
    }

    /// Analyse frame `idx` at input centre `a`. `frame_l/frame_r` are the windowed natural-order
    /// samples `x[a − N/2 + i]·win[i]` (`i = 0..N`; zeros past the stream). The windowed frame is
    /// placed in the length-`M` buffer with the DFT origin at the frame centre (14.1): natural
    /// sample `i` sits at circular index `(i + M − N/2) mod M`, so the phase of a partial at
    /// `ω` is `ω·a + φ` and the frequency derivative is the group delay from the centre.
    pub fn analyse(&mut self, idx: i64, a: i64, frame_l: &[f32], frame_r: &[f32]) {
        let n = self.n;
        let m = self.m;
        let k = self.k;
        let half = n / 2;
        let slot = idx.rem_euclid(RT_RING as i64) as usize;
        let base = slot * k;
        self.slot_a[slot] = a;
        for ch in 0..2 {
            self.re.fill(0.0);
            self.im.fill(0.0);
            let src = if ch == 0 { frame_l } else { frame_r };
            for i in 0..n {
                let j = (i + m - half) % m;
                self.re[j] = src[i];
            }
            self.fft.forward(&mut self.re, &mut self.im);
            if ch == 0 {
                self.dc_l[slot] = self.re[0];
                self.nyq_l[slot] = self.re[n];
            } else {
                self.dc_r[slot] = self.re[0];
                self.nyq_r[slot] = self.re[n];
            }
            for b in 0..k {
                let (r, i) = (self.re[b], self.im[b]);
                let mag = (r * r + i * i).sqrt();
                let ph = i.atan2(r);
                if ch == 0 {
                    self.sl[base + b] = mag;
                    self.pl[base + b] = ph;
                } else {
                    self.sr[base + b] = mag;
                    self.pr[base + b] = ph;
                }
            }
        }
        for b in 0..k {
            self.sref[base + b] = self.sl[base + b].max(self.sr[base + b]);
        }
    }

    #[inline]
    fn phase(&self, base: usize, b: usize, is_l: bool) -> f64 {
        if is_l {
            self.pl[base + b] as f64
        } else {
            self.pr[base + b] as f64
        }
    }

    #[inline]
    fn ref_is_l(&self, base: usize, b: usize) -> bool {
        self.sl[base + b] >= self.sr[base + b]
    }

    #[inline]
    fn heap_key(&self, id: u32, base_p: usize, base_s: usize) -> f32 {
        let i = id as usize;
        if i < self.k {
            self.sref[base_p + i]
        } else {
            self.sref[base_s + i - self.k]
        }
    }

    /// `a` outranks `b`: higher key first, equal key → smaller id first (deterministic).
    #[inline]
    fn heap_gt(&self, a: u32, b: u32, base_p: usize, base_s: usize) -> bool {
        let (ka, kb) = (
            self.heap_key(a, base_p, base_s),
            self.heap_key(b, base_p, base_s),
        );
        if ka > kb {
            true
        } else if ka < kb {
            false
        } else {
            a < b
        }
    }

    fn heap_push(&mut self, id: u32, base_p: usize, base_s: usize) {
        let mut i = self.heap_len;
        assert!(i < self.heap.len(), "RTPGHI heap overflow");
        self.heap_len += 1;
        while i > 0 {
            let parent = (i - 1) / 2;
            let pid = self.heap[parent];
            if self.heap_gt(pid, id, base_p, base_s) {
                break;
            }
            self.heap[i] = pid;
            i = parent;
        }
        self.heap[i] = id;
    }

    fn heap_pop(&mut self, base_p: usize, base_s: usize) -> u32 {
        assert!(self.heap_len > 0, "RTPGHI heap underflow");
        let top = self.heap[0];
        self.heap_len -= 1;
        let len = self.heap_len;
        let last = self.heap[len];
        let mut i = 0;
        loop {
            let l = 2 * i + 1;
            if l >= len {
                break;
            }
            let r = l + 1;
            let mut c = l;
            if r < len && self.heap_gt(self.heap[r], self.heap[l], base_p, base_s) {
                c = r;
            }
            if self.heap_gt(last, self.heap[c], base_p, base_s) {
                break;
            }
            self.heap[i] = self.heap[c];
            i = c;
        }
        self.heap[i] = last;
        top
    }

    /// Synthesise frame `s` into `y_l`/`y_r` (natural window order, length `N`): centred time
    /// derivative `T_s` (lookahead frame `s+1` when `have_next`, backward only without it,
    /// forward only at `s = 0`), frequency derivative `G_s = κ·D_s`, heap integration R1, stereo
    /// IPD coupling, per-channel IFFT. `unity` = the slot's `Δs == Δa` and `α == 1`: synthesis
    /// phases are the analysis phases (exact WOLA identity).
    pub fn synthesise(&mut self, s: i64, have_next: bool, unity: bool) {
        let n = self.n;
        let k = self.k;
        let m = self.m;
        let half = n / 2;
        let tau = std::f64::consts::TAU;
        let slot_s = s.rem_euclid(RT_RING as i64) as usize;
        let slot_p = (s - 1).rem_euclid(RT_RING as i64) as usize;
        let slot_n = (s + 1).rem_euclid(RT_RING as i64) as usize;
        let base_s = slot_s * k;
        let base_p = slot_p * k;
        let base_n = slot_n * k;
        let ss = s.rem_euclid(RT_SLOTS as i64) as usize;
        let da = self.sch_da[ss] as f64;
        let ds = self.sch_ds[ss] as f64;
        let da_next = if have_next {
            (self.slot_a[slot_n] - self.slot_a[slot_s]) as f64
        } else {
            da
        };

        // Centred time derivative (14.5): Ω + ½[wrap(Δφ_prev)/Δa + wrap(Δφ_next)/Δa_next].
        self.t_cur[0] = 0.0;
        for b in 1..n {
            let om = tau * b as f64 / m as f64;
            let is_l = self.ref_is_l(base_s, b);
            let ph = self.phase(base_s, b, is_l);
            let back = if s >= 1 {
                wrap(ph - self.phase(base_p, b, is_l) - om * da) / da
            } else {
                0.0
            };
            let fwd = if have_next {
                wrap(self.phase(base_n, b, is_l) - ph - om * da_next) / da_next
            } else {
                0.0
            };
            let t = if s == 0 {
                om + fwd
            } else if have_next {
                om + 0.5 * (back + fwd)
            } else {
                om + back
            };
            self.t_cur[b] = t as f32;
        }

        // Tolerance and the integration set I = {m ∈ 1..N−1 : s_ref(j,m) > tol·max}.
        let mut mx = 0.0f32;
        let mut mx_p = 0.0f32;
        for b in 0..k {
            mx = mx.max(self.sref[base_s + b]);
            if s >= 1 {
                mx_p = mx_p.max(self.sref[base_p + b]);
            }
        }
        let abstol = RT_TOL * mx.max(mx_p);
        let mut rem = 0i64;
        for b in 0..k {
            let inside = b >= 1 && b < n && self.sref[base_s + b] > abstol;
            self.in_i[b] = inside as u8;
            self.done[b] = 0;
            self.psi_l[b] = 0.0;
            self.psi_r[b] = 0.0;
            if inside {
                rem += 1;
            }
        }

        if s == 0 || unity || rem == 0 {
            // First frame seeding ψ_0 = φ_0 / unity shortcut ψ = φ (each channel its own phase).
            for b in 0..k {
                if self.in_i[b] != 0 {
                    self.psi_l[b] = self.pl[base_s + b];
                    self.psi_r[b] = self.pr[base_s + b];
                }
            }
        } else {
            // Frequency derivative (14.6) in bin units, scaled by κ = Δs/Δa (14.7).
            let kappa = ds / da;
            for b in 1..n {
                let is_l = self.ref_is_l(base_s, b);
                let d = if b == 1 {
                    wrap(self.phase(base_s, 2, is_l) - self.phase(base_s, 1, is_l))
                } else if b == n - 1 {
                    wrap(self.phase(base_s, n - 1, is_l) - self.phase(base_s, n - 2, is_l))
                } else {
                    0.5 * (wrap(self.phase(base_s, b + 1, is_l) - self.phase(base_s, b, is_l))
                        + wrap(self.phase(base_s, b, is_l) - self.phase(base_s, b - 1, is_l)))
                };
                self.grad[b] = (kappa * d) as f32;
            }

            // Algorithm R1: prev-frame entries keyed by s_ref(j−1), current by s_ref(j).
            self.heap_len = 0;
            for b in 1..n {
                if self.in_i[b] != 0 {
                    self.heap_push(b as u32, base_p, base_s);
                }
            }
            while rem > 0 {
                let id = self.heap_pop(base_p, base_s);
                if (id as usize) < k {
                    let b = id as usize;
                    if self.in_i[b] != 0 && self.done[b] == 0 {
                        let psi_prev = if self.ref_is_l(base_s, b) {
                            self.psi_prev_l[b]
                        } else {
                            self.psi_prev_r[b]
                        } as f64;
                        let psi =
                            psi_prev + 0.5 * ds * (self.t_prev[b] as f64 + self.t_cur[b] as f64);
                        self.psi_ref[b] = wrap(psi) as f32;
                        self.done[b] = 1;
                        rem -= 1;
                        self.heap_push((k + b) as u32, base_p, base_s);
                    }
                } else {
                    let b = id as usize - k;
                    let mut nb = b + 1;
                    if nb < n && self.in_i[nb] != 0 && self.done[nb] == 0 {
                        let psi = self.psi_ref[b] as f64
                            + 0.5 * (self.grad[b] as f64 + self.grad[nb] as f64);
                        self.psi_ref[nb] = wrap(psi) as f32;
                        self.done[nb] = 1;
                        rem -= 1;
                        self.heap_push((k + nb) as u32, base_p, base_s);
                    }
                    nb = b.wrapping_sub(1);
                    if nb >= 1 && nb < n && self.in_i[nb] != 0 && self.done[nb] == 0 {
                        let psi = self.psi_ref[b] as f64
                            - 0.5 * (self.grad[b] as f64 + self.grad[nb] as f64);
                        self.psi_ref[nb] = wrap(psi) as f32;
                        self.done[nb] = 1;
                        rem -= 1;
                        self.heap_push((k + nb) as u32, base_p, base_s);
                    }
                }
            }

            // Stereo IPD coupling (14.8): ψ_c = wrap(Ψ + wrap(φ_c − φ_ref)) (⇒ (14.9): the
            // analysis IPD is preserved exactly). Note: for a partial that is *not* the reference
            // in its bins this makes the non-reference channel advance at `ω_ref + (ω_c − ω_ref)·
            // Δa/Δs`, i.e. the difference frequency scaled by 1/α — see doc 14 §3.6 vs RT-7b.
            for b in 1..n {
                if self.in_i[b] != 0 {
                    let is_l = self.ref_is_l(base_s, b);
                    let psi = self.psi_ref[b] as f64;
                    let phl = self.pl[base_s + b] as f64;
                    let phr = self.pr[base_s + b] as f64;
                    let phref = if is_l { phl } else { phr };
                    self.psi_l[b] = wrap(psi + wrap(phl - phref)) as f32;
                    self.psi_r[b] = wrap(psi + wrap(phr - phref)) as f32;
                }
            }
        }

        self.psi_prev_l.copy_from_slice(&self.psi_l);
        self.psi_prev_r.copy_from_slice(&self.psi_r);
        self.t_prev.copy_from_slice(&self.t_cur);
        // Synthesis (14.10): Y_c(m) = s_c e^{iψ_c} for m ∈ I; DC/Nyquist real pass-through;
        // below-tolerance bins zeroed; Hermitian half mirrored; length-M inverse FFT.
        for ch in 0..2 {
            self.re.fill(0.0);
            self.im.fill(0.0);
            self.re[0] = if ch == 0 {
                self.dc_l[slot_s]
            } else {
                self.dc_r[slot_s]
            };
            self.re[n] = if ch == 0 {
                self.nyq_l[slot_s]
            } else {
                self.nyq_r[slot_s]
            };
            for b in 1..n {
                if self.in_i[b] != 0 {
                    let (mag, psi) = if ch == 0 {
                        (self.sl[base_s + b], self.psi_l[b])
                    } else {
                        (self.sr[base_s + b], self.psi_r[b])
                    };
                    let (sn, cs) = (psi as f64).sin_cos();
                    self.re[b] = (mag as f64 * cs) as f32;
                    self.im[b] = (mag as f64 * sn) as f32;
                }
            }
            for b in (k)..m {
                self.re[b] = self.re[m - b];
                self.im[b] = -self.im[m - b];
            }
            self.fft.inverse(&mut self.re, &mut self.im);
            for i in 0..n {
                let j = (i + m - half) % m;
                if ch == 0 {
                    self.y_l[i] = self.re[j];
                } else {
                    self.y_r[i] = self.re[j];
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame_at(x: &[f64], a: i64, n: usize, win: &[f32]) -> Vec<f32> {
        let mut out = vec![0.0f32; n];
        for i in 0..n {
            let p = a - (n / 2) as i64 + i as i64;
            if p >= 0 && (p as usize) < x.len() {
                out[i] = (x[p as usize] * win[i] as f64) as f32;
            }
        }
        out
    }

    /// Drive the state like the engine: analyse frame s+2 after synthesising frame s.
    struct Harness {
        st: RtpghiState,
        l: Vec<f64>,
        r: Vec<f64>,
        da: i64,
        ds: i64,
        next_a: i64,
    }

    impl Harness {
        fn new(l: Vec<f64>, r: Vec<f64>, da: i64, ds: i64) -> Self {
            let mut h = Self {
                st: RtpghiState::new(2048),
                l,
                r,
                da,
                ds,
                next_a: 0,
            };
            for _ in 0..3 {
                h.analyse_next();
            }
            h
        }

        fn analyse_next(&mut self) {
            let idx = self.next_a;
            let a = idx * self.da;
            let win = self.st.win.clone();
            let fl = frame_at(&self.l, a, 2048, &win);
            let fr = frame_at(&self.r, a, 2048, &win);
            let slot = (idx as usize) % RT_SLOTS;
            self.st.sch_da[slot] = self.da;
            self.st.sch_ds[slot] = self.ds;
            self.st.sch_alpha[slot] = (self.ds as f32) / (self.da as f32);
            self.st.analyse(idx, a, &fl, &fr);
            self.next_a += 1;
        }
    }

    /// (14.9): the synthesis IPD equals the analysis IPD at every bin of I, for any stereo
    /// content (same-frequency, detuned, uncorrelated).
    #[test]
    fn synthesis_ipd_equals_analysis_ipd() {
        let n = 2048usize;
        let sr = 48000.0f64;
        let frames = 48000usize;
        let mut l = vec![0.0f64; frames];
        let mut r = vec![0.0f64; frames];
        for i in 0..frames {
            let t = i as f64 / sr;
            l[i] = 0.3 * (std::f64::consts::TAU * 440.0 * t).sin()
                + 0.1 * (std::f64::consts::TAU * 2500.0 * t + 0.7).sin();
            r[i] = 0.25 * (std::f64::consts::TAU * 440.0 * t + 0.9).sin()
                + 0.2 * (std::f64::consts::TAU * 1234.5 * t).sin();
        }
        let mut h = Harness::new(l, r, 256, 512);
        let mut worst = 0.0f64;
        for s in 0..12i64 {
            h.st.synthesise(s, true, false);
            if s >= 4 {
                let base = ((s as usize) % RT_RING) * h.st.k;
                for b in 1..n {
                    if h.st.in_i[b] != 0 {
                        let syn = wrap(h.st.psi_l[b] as f64 - h.st.psi_r[b] as f64);
                        let ana = wrap(h.st.pl[base + b] as f64 - h.st.pr[base + b] as f64);
                        worst = worst.max(wrap(syn - ana).abs());
                    }
                }
            }
            h.analyse_next();
        }
        assert!(
            worst <= 1e-5,
            "synthesis IPD drifted from the analysis IPD by {worst:.3e} rad"
        );
    }

    /// The reference channel's synthesis phase advances at its own frequency (the tree's
    /// vertical step), for the stronger partial in each bin.
    #[test]
    fn reference_channel_advance_matches_its_frequency() {
        let sr = 48000.0f64;
        let frames = 48000usize;
        let f_l = 440.0f64;
        let f_r = 1234.5f64;
        let mut l = vec![0.0f64; frames];
        let mut r = vec![0.0f64; frames];
        for i in 0..frames {
            let t = i as f64 / sr;
            l[i] = 0.3 * (std::f64::consts::TAU * f_l * t).sin();
            r[i] = 0.3 * (std::f64::consts::TAU * f_r * t).sin();
        }
        let (da, ds) = (256i64, 512i64);
        let mut h = Harness::new(l, r, da, ds);
        let mut prev: Option<(f64, f64)> = None;
        let mut worst_l = 0.0f64;
        let mut worst_r = 0.0f64;
        let bl = (f_l * 4096.0 / sr).round() as usize;
        let br = (f_r * 4096.0 / sr).round() as usize;
        for s in 0..12i64 {
            h.st.synthesise(s, true, false);
            if s >= 5 {
                let base = ((s as usize) % RT_RING) * h.st.k;
                let ref_bin_l = h.st.ref_is_l(base, bl);
                let ref_bin_r = h.st.ref_is_l(base, br);
                assert!(ref_bin_l && !ref_bin_r, "reference channels swapped");
                let wl = std::f64::consts::TAU * f_l / sr * ds as f64;
                let wr = std::f64::consts::TAU * f_r / sr * ds as f64;
                let cur = (h.st.psi_l[bl] as f64, h.st.psi_r[br] as f64);
                if let Some(p) = prev {
                    worst_l = worst_l.max(wrap(cur.0 - p.0 - wl).abs());
                    worst_r = worst_r.max(wrap(cur.1 - p.1 - wr).abs());
                }
                prev = Some(cur);
            }
            h.analyse_next();
        }
        assert!(worst_l <= 1e-3, "L ref advance error {worst_l:.4} rad");
        assert!(worst_r <= 1e-3, "R ref advance error {worst_r:.4} rad");
    }
}

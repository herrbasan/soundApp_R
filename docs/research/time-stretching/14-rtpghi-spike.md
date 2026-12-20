# 14 — RTPGHI spike: standalone one-frame-lookahead stereo-coupled phase-gradient vocoder

Status: **implemented and rejected at the pre-declared kill gate**, 2026-12-19. No owner listening was requested. Rubber Band remains the engine; HPS v2 is the closest research fallback. **No SoundApp integration.** Clean room: no Rubber Band source was read; the published
algorithm was verified from its primary sources ([P1]–[P3]) and the authors' own reference
implementation was consulted read-only for verification only — no code copied (that reference is
GPL-3.0; our implementation is written from the papers' equations).

Sources verified for this plan:
- **[P1]** Z. Průša, N. Holighaus, *Phase Vocoder Done Right*, EUSIPCO 2017, pp. 976–980
  (DOI 10.23919/EUSIPCO.2017.8081353; arXiv:2202.07382 — 5 pp., same content). Full text
  downloaded and read: eqs. (1)–(18), Algorithm 1, the geometry (4092-sample Hann window,
  `M = 8192`, synthesis hop `a_s = 1024`, `a_a = round(a_s/α)`, 44.1 kHz, `tol = 10⁻⁶`,
  listening test α ∈ {1.5, 2}).
- **[P2]** Z. Průša, P. L. Søndergaard, *Real-Time Spectrogram Inversion Using Phase Gradient
  Heap Integration*, Proc. DAFx-16 (2016) (LTFAT note 043; PDF read): the RTPGHI Algorithm 1,
  the relative tolerance `tol`, random phase below tolerance, and the one-look-ahead-frame vs
  zero-delay variants.
- **[P3]** Authors' demo/reference implementation `github.com/ltfat/pvdoneright` (GPL-3.0),
  `modules/libltfat/libpv/{pv.c,rtpghi.c}` — read only to verify the geometry, buffer structure
  (three-frame phase buffer, two-frame magnitude buffer, heap capacity `2·K`), and to locate two
  discrepancies from the paper (§2.3). No lines are copied into our code.

Evidence labels: **[PUB]** published, **[DER]** derivation here, **[EST]** estimate to measure,
**[DEC]** design decision, **[MEAS]** measured, **[GATE]** hard kill gate.

---

## 1. Decision summary

- **What this is.** A **standalone** time-stretch phase vocoder: *Phase Vocoder Done Right*
  ([P1]) with the **RTPGHI** integration update ([P1] Alg. 1, [P2]) and a **one-frame analysis
  lookahead** (centred time derivative, [P1] eq. 15). No HPS, no `HpsFix` C1–C4, no mask, no
  grains, no IPL/peak picking: the synthesis phase of every bin comes from the phase gradient
  (time + frequency derivatives) integrated by magnitude-priority heap propagation. New engine
  mode `TransientMode::Rtpghi` (CLI `--transients rtpghi`), additive; **HPS v2 (and `HpsFix`) stay
  bit-identical** as fallback/calibration.
- **Implementable in one worker pass — yes.** The published algorithm is compact: one new module
  `crates/soundapp-stretch/src/rtpghi.rs` (state, analysis, gradients, heap update, synthesis;
  ≈ 400–500 lines), engine plumbing in `lib.rs` (≈ 120–150 lines: mode dispatch, a
  `pump_rtpghi` loop, a per-slot resampler-step ring, `clear_data_state`, `new`), CLI (≈ 20 lines)
  and tests (≈ 500 lines). The hard parts are not algorithm discovery but four correctness
  invariants that this plan pins down exactly: **zero-phase centred DFT** (§3.1), the **centred
  time derivative with the paper's average sign** (§3.4), the **α / κ scaling of the frequency
  direction** (§3.4, §3.6), and the **stereo IPD coupling** (§3.7). If any of these is dropped the
  result is *not* RTPGHI and the spike must say so rather than ship a renamed classical PV.
- **What is not in this plan:** no HPS/HpsFix code is changed or reused; no fallback "heap-free"
  mode under the RTPGHI name; no formant correction; no transient handling (RTPGHI stretches
  transients with everything else — [P1] §V says so explicitly); no HpsMr.
- **[GATE] Kill gates, pre-declared (§7; fail any ⇒ stop and keep R3):**
  - **K1** spectral-centroid error on `div_edward_shearmur_kpax__p+0__t0.50` and
    `div_bruno_mars_24k_magic__p+0__t0.50`: `|formant_centroid_err_st| ≤ 0.35 st` on both.
  - **K2** white-noise OLA level: output RMS within **±0.6 dB** of input (vocoder path forced;
    §7.2).
  - **K3** lab `rtf_cpu ≤ 0.08` on those two cells (defined in §7.3; lab metric `cpu_total/out_s`).
  - **K4** blind round on the 7-cell bundle + randomized null: must **convert at least 2 of the 4
    R3-win cells to tie or win, including speech or acoustic** (absolution or america), with a
    **valid null control**. Fail ⇒ stop, keep R3.
- **Latency model:** alignment delay `D = N/2` output frames — **unchanged**
  (`latency_output_frames() = round(N/(2·r_s))` = 1024 frames = 21.3 ms at 48 kHz, r_s=1). The
  one-frame lookahead is *read-ahead*: start delay (input consumed before the first output frame
  is finalisable) is 27–43 ms at N = 2048 (lower than HPS v2's 64–98 ms), of which one analysis
  hop (5.3–21.3 ms) is the lookahead itself (§4.3).
- **Cost [EST]:** ≈ 310 KB extra memory (only allocated when the mode is `Rtpghi`); CPU near the
  gate — the four 2N real transforms per frame ≈ 1.45× HPS v2's FFT work. The plan therefore
  includes a small **packed real-FFT helper** for this mode's transforms (reuse the equations of
  doc 12 §7.7) as the first performance lever; if the pass runs long, land with the existing
  `RealFft(2N)` first and pack before measuring K3.
- **Stop rule:** if any of K1–K3 fails, or K4 does not reach the conversion criterion, the
  candidate is rejected and **R3 stays**; no threshold tuning and no second architecture.

---

## 2. The published algorithm, verified

### 2.1 Phase Vocoder Done Right ([P1] §II–III)

- STFT analysis `c(m,n) = Σ_l f(l + n·a_a)·g_a(l)·e^{−i2πml/M}` (eq. 1); magnitude `s = |c|`,
  phase `φ_a = arg c`; time-scale factor `α = a_s / a_a` (eq. 5); synthesis frequency step
  `b_s = α·b_a` (eq. 6).
- Classical PV: `φ_s(m,n) = φ_s(m,n−1) + a_s·(Δ_t φ_a)(m,n)` (eq. 7); trapezoidal form with
  `½(a_s)[(Δ_t φ_a)(m,n−1) + (Δ_t φ_a)(m,n)]` (eq. 8); synthesis
  `f̃(l) = Σ_n g_s(l−n·a_s)·Σ_m s(m,n)·e^{iφ_s(m,n)}·e^{i2πm(l−n a_s)/M}` (eqs. 9–10) with
  `g_s(l) = (1/M)·g_a(l)/Σ_n g_a(l − n a_s)²` (eq. 11). Our WOLA normalisation `ola/norm`
  (`norm = Σ w²`) is the same construction with the periodic Hann window as both analysis and
  synthesis window (no extra `1/M`, our inverse FFT already scales by `1/M`).
- Principal argument: `[x]_{2π} = x − 2π·round(x/2π)` (eq. 12).
- Time derivative (backward / forward / centred), eqs. (13)–(15):
  `(Δ_t,back φ_a)(m,n) = (1/a_a)[φ_a(m,n) − φ_a(m,n−1) − 2π m a_a/M]_{2π} + 2πm/M`;
  `(Δ_t,fwd)` likewise with `(n+1) − n`; `(Δ_t,cent) = ½(back + fwd)`.
- Frequency derivative (backward / forward / centred), eqs. (16)–(18):
  `(Δ_f,back φ_a)(m,n) = (1/b_a)[φ_a(m,n) − φ_a(m−1,n)]_{2π}`; `(Δ_f,fwd)` with `(m+1) − m`;
  `(Δ_f,cent) = ½(back + fwd)`.
- Integration: RTPGHI ([P1] Alg. 1), per frame `n`, given `(Δ_t φ_a)` for frames `n−1` and `n`,
  `(Δ_f φ_a)` for frame `n`, magnitudes `s(n−1)`, `s(n)`, previous synthesis phase `φ_s(n−1)` and
  a relative tolerance `tol`:
  `abstol = tol·max(s(m,n) ∪ s(m,n−1))`; `I = {m : s(m,n) > abstol}`; bins outside `I` receive
  random phases; a self-sorting max-heap holds `(m, frame)` coordinates ordered by the
  coefficient magnitude; initially `(m, n−1)` for `m ∈ I`; pop the top:
  - `n_h = n−1` (previous frame): if `(m_h, n) ∈ I`, set
    `φ_s(m_h,n) = φ_s(m_h,n−1) + ½[(Δ_t φ_a)(m_h,n−1) + (Δ_t φ_a)(m_h,n)]`, remove from `I`,
    insert `(m_h,n)`;
  - `n_h = n` (current frame): for `m_h+1 ∈ I`:
    `φ_s(m_h+1,n) = φ_s(m_h,n) + ½[b_s(Δ_f φ_a)(m_h,n) + b_s(Δ_f φ_a)(m_h+1,n)]`, remove, insert;
    and for `m_h−1 ∈ I` with the minus sign.
  The phase of each bin is computed exactly once; the direction (time vs frequency) is decided
  adaptively by the heap (largest magnitude first). This is the "normal" (one-frame-delay)
  variant; [P2] also defines a zero-delay ("causal") variant that we do **not** use.
- Parameters reported in [P1] §IV: 4092-sample Hann window, FFT `M = 8192` (≈ 2× zero padding),
  fixed synthesis hop `a_s = 1024` (= window/4), `a_a = round(a_s/α)`, 44.1 kHz, `tol = 10⁻⁶`,
  listening α ∈ {1.5, 2}; classical PV rated clearly worse; competitive with commercial
  time-stretchers; the authors note transients are stretched like everything else and that the
  method is not optimal for voiced monophonic speech (relative phase between F0 and partials).
- [P2] Algorithm 1 (magnitude-only context) is the same update; note [P2] inserts previous-frame
  entries for `m` with `s(m,n−1) > abstol` while [P1] inserts for `m ∈ I` (current-frame
  magnitude). The two produce the same result because an entry for a bin outside `I` never
  propagates ([P1] Alg. 1 line 10 tests `(·,n) ∈ I`); we follow [P1] (`m ∈ I`).

### 2.2 What the papers do **not** define (our [DEC] items)

1. **Stereo / multichannel coupling.** Neither paper discusses multiple channels. The authors'
   reference [P3] loops channels independently (each channel has its own RTPGHI state and tree).
   Our stereo coupling (§3.7) is a design decision, not a published result: **one shared
   integration tree** on the per-bin louder-channel reference magnitude, with **exact
   preservation of the analysis inter-channel phase difference (IPD)** at every bin.
2. **Varying synthesis hop / dynamic α.** [P1] fixes `a_s` and varies `a_a = round(a_s/α)`; the
   reference computes a centred time derivative from two potentially different analysis hops
   (`a_prev`, `a_next`) for a changing stretch. Our engine keeps both hops ≤ `N/4` by using
   (in_step, out_step) = (H/α, H) for α ≥ 1 and (H, α·H) for α < 1 (the existing engine policy,
   `hps_steps`); the formulas are generalised with the actual per-frame hops `Δa_j`, `Δs_j`
   (§3.4), and the frequency-direction scaling uses `κ_j = Δs_j/Δa_j` (the local hop ratio, equal
   to α in steady state) instead of the constant α. **[DEC]**
3. **DC and Nyquist bins.** Phases are 0 or π and the gradient is undefined. [P3] sets
   `fgrad[0] = phase[0]·stretch` and `fgrad[K−1] = phase[K−1]·stretch`, which we do not copy. We
   exclude bins 0 and `M/2` from the heap and pass the analysis real part through unchanged
   (`Ŷ(0) = Re X(0)`, `Ŷ(M/2) = Re X(M/2)`), which keeps their sign. **[DEC]**
4. **Edge frequency gradients** at bins `1` and `K−2`: one-sided wrapped differences to the inner
   neighbour (the interior formula would read the DC/Nyquist phase). **[DEC]**
5. **Below-tolerance bins:** instead of random phases ([P1]–[P3]) we **zero** the synthesis
   coefficients below `abstol` (energy ≤ `tol·max` = −120 dB at `tol = 10⁻⁶`; deterministic, no
   RNG). If a test shows any audible/energetic effect this can be replaced by a deterministic
   integer-hash phase; default is zero. **[DEC]**
6. **First frame seeding:** there is no frame −1; `ψ_0(m) = φ_0(m)` (analysis phase of frame 0,
   as in the existing PV modes) and `T_0` is forward-difference only. The affected output lies in
   the pre-history ramp trimmed by `D = N/2` plus the first few kept frames; RT-3/RT-11 guard it.
7. **Unity shortcut:** when the slot has `Δs_j == Δa_j` and `α_j == 1` exactly (within 1e-9),
   `ψ_j = φ_j` (this is also what [P3] does for `|stretch − 1| < 1e-4`), which makes the
   non-bypassed unity path an exact WOLA identity. **[DEC]**

### 2.3 Discrepancies found in the reference implementation [P3] (used only as a warning)

- `rtpghitgrad` in [P3] computes
  `a_s·( princarg(φ_{j+1}−φ_j−ΩΔa_next)/(2Δa_next) − princarg(φ_j−φ_{j−1}−ΩΔa_prev)/(2Δa_prev) ) + a_s·Ω`.
  With equal hops this collapses to `a_s·Ω_m` — the **bin-centre** frequency — instead of the
  paper's centred average `a_s·[Ω_m + ½(wrap_back/Δa_prev + wrap_fwd/Δa_next)]` ([P1] eqs 13–15),
  which gives `a_s·ω`. We implement the **paper's** formula (§3.4). Test RT-1 (an off-bin
  sinusoid must keep its exact frequency) would fail immediately if the reference's sign were
  copied. This discrepancy is recorded, not resolved against [P3] (their audio demo may predate
  this rewrite; `modules/libpv` was imported in 2017-07 per the repository history).
- [P3]'s `rtpghifgrad` multiplies the centred frequency difference by `stretch` = α, matching
  [P1] eq. (6) `b_s = α·b_a`; our generalisation is `κ_j = Δs_j/Δa_j` (§3.4).
- [P3] processes channels independently; no stereo coupling.

---

## 3. Algorithm specification

Notation: `N` = engine `fft_size` (window length: 2048 at 48 kHz), `M = 2N` (RTPGHI FFT length,
zero padding 2×), `K = M/2 + 1 = N + 1` positive-frequency bins, `H = N/4` (nominal hop = 512 at
N = 2048), `Ω_m = 2πm/M` rad/sample (`f_m = m·Fs/M` Hz), `Ω_step = 2π/M`. `wrap(·)` = [P1] eq. (12).
At 48 kHz, N = 2048: M = 4096, K = 2049, bin spacing 11.72 Hz, window 42.7 ms.

### 3.1 STFT geometry and zero-phase centring [DEC]

- **Window:** periodic Hann of length `N` (the engine's existing `win`, `win[k] = 0.5 − 0.5cos(2πk/N)`).
  Centred form: for offsets `l ∈ [−N/2, N/2)`, `w(l) = win[l + N/2] = 0.5 + 0.5cos(2πl/N)` — even in `l`.
- **Analysis frame j** at integer centre `a_j` (input sample): build a length-`M` buffer holding the
  windowed frame **with the DFT origin at the frame centre**:

  \[
  B_j[i] = \begin{cases}
  x[a_j + i]\,w(i), & 0 \le i < N/2,\\
  x[a_j + l]\,w(l),\ l = i - M, & M - N/2 \le i < M,\\
  0, & \text{otherwise}
  \end{cases}
  \tag{14.1}
  \]

  i.e. the natural windowed frame `x[a_j − N/2 + k]·win[k]` (`k = 0..N−1`) is placed at circular
  indices `i = (k + M − N/2) mod M`; the middle `N` samples are zero padding. Forward real FFT of
  length `M` → `X_j(m) = Σ_l x[a_j + l]·w(l)·e^{−i2πml/M}`, `m = 0..M/2 = N` (`K = N+1` bins).
  Because `w(l)` is even, its transform is real; for a component `A·cos(ωn + φ)` delayed `τ`
  relative to the frame centre, `arg X_j(m) ≈ ω(a_j + τ) + φ` in the main lobe, and the
  **frequency derivative equals the group delay τ relative to the frame centre**.
- **Why centring is required [DER]:** with the DFT origin at the *frame start* (`a_j − N/2`), the
  phase carries the extra term `−Ω_m·N/2`; the frequency derivative then measures `τ + N/2`
  (delay relative to the frame start), and scaling it by `α` places content at
  `κ(τ + N/2)` from the synthesis frame start instead of `N/2 + κτ` — a per-frame position error
  of `(κ − 1)·N/2` samples (up to 21 ms at α = 2). Zero-phase centring removes it. RT-4 tests it.
- **Zero padding 2×:** adjacent-bin phase differences are bounded by `Ω_step·|τ|` with
  `|τ| ≤ N/2` ⇒ `|Δφ| ≤ π/2 < π` for `M = 2N`, so the `[·]_{2π}` unwrapping in eq. (18) is exact
  for any signal whose energy is within the window. At `M = N` the bound is π (no margin).
- **Synthesis frame j:** synthesis centre `s_j = o_j + N/2` (output frames; `o_j` is the
  synthesis window start, §3.2), time map

  \[
  u = \kappa\text{-integrated map}:\quad s_j = o_j + \frac{N}{2} \approx \alpha\,a_j + \frac{N}{2},
  \qquad D = \frac{N}{2}\ \text{alignment delay (output frames)},
  \tag{14.2}
  \]

  which is the existing engine convention (`u = αx + N/2`, same `D` as HPS/PV, §4.3). Synthesis
  buffer: Hermitian spectrum length `M`, IFFT → real `y[i]`, `i = 0..M−1`; the sample for natural
  window index `k` is `y[(k + M − N/2) mod M]`; OLA

  \[
  \mathrm{ola}[(o_j + k)\bmod R] \mathrel{+}= w(k-\tfrac{N}{2})\,y[(k+M-\tfrac{N}{2})\bmod M],\qquad
  \mathrm{norm}[(o_j + k)\bmod R] \mathrel{+}= w(k-\tfrac{N}{2})^2,\ k = 0\ldots N-1
  \tag{14.3}
  \]

  (`R` = OLA ring length = `N`, the engine's existing ring; the covered output range
  `[o_j, o_j + N)` and the finalisation frontier `o_{j+1}` are **identical** to the existing PV
  modes — only the buffer layout and phase computation differ). Output = `ola/norm` (zero where
  `norm < NORM_EPS`).
- **DC / Nyquist (m = 0, N):** not in the heap; synthesis coefficient = analysis real part
  `Re X_j(0)`, `Re X_j(N)` (sign preserved). **[DEC]**
- **Bins 1..N−1** are the heap domain (`I ⊂ {1..N−1}`).

### 3.2 Frame schedule and time map

Reuse the engine's frame-schedule policy (same as the HPS slot schedule, `hps_steps(α_s, H)`)
so that the time map, latency and `--exact` trimming are identical to the other PV modes:

\[
(\Delta a_{\mathrm{step}}, \Delta o_{\mathrm{step}}) =
\begin{cases}
(H/\alpha_s,\ H), & \alpha_s \ge 1,\\
(H,\ \alpha_s H), & \alpha_s < 1,
\end{cases}
\qquad \alpha_s = r_{p,s}/\beta_s\ \text{(smoothed, per-frame snapshot)}.
\tag{14.4}
\]

Frame 0: `a_0 = 0`, `o_0 = 0`. For frame `j ≥ 1`: `in_pos += in_step`, `out_pos += out_step`;
`a_j = round(in_pos).max(a_{j−1} + 1)`, `o_j = round(out_pos)`; actual hops
`Δa_j = a_j − a_{j−1}`, `Δs_j = o_j − o_{j−1}`; `κ_j = Δs_j / Δa_j` (local stretch ratio; equals
α_j in steady state, absorbs rounding). Per-slot snapshot `(a_j, o_j, Δa_j, Δs_j, α_j, r_s,j)`
stored before `smooth_params(Δs_j)` (same rule as the HPS/make_frame schedules). Hops satisfy
`128 ≤ Δa, Δs ≤ 512` at N = 2048 for α ∈ [0.25, 4]; analysis hop ≤ N/4 and synthesis hop ≤ N/4
(≥ 4× Hann² overlap; exact `norm` division handles non-divisor hops). `α_j`, `r_s,j` otherwise
behave exactly as in the existing modes.

### 3.3 Analysis, reference spectrum, tolerance

When frame `j` is analysed (input available up to `a_j + N/2`):

1. For each channel `c ∈ {L, R}`: fill the length-`M` real buffer (14.1), forward FFT (length
   `M`), store for `m = 0..K−1`: magnitude `s_c(j,m) = |X|`, phase `φ_c(j,m) = atan2(Im, Re)`; store
   `Re X` at DC and Nyquist. Frames held in a ring of `R_f = 4` slots (`frame_idx mod 4`).
2. Per bin: reference channel `r_j(m) = L if s_L(j,m) ≥ s_R(j,m) else R` (tie → L) and reference
   magnitude `s_ref(j,m) = max(s_L(j,m), s_R(j,m))`; reference phase `φ_ref(j,m) = φ_{r_j(m)}(j,m)`.
   Stored per ring slot (both channels' phases/magnitudes, reference magnitude, DC/Nyq).
3. Tolerance: `tol = 1e-6` (paper value), `abstol_j = tol · max_m max(s_ref(j−1,m), s_ref(j,m))`,
   `I_j = { m ∈ 1..N−1 : s_ref(j,m) > abstol_j }`.

### 3.4 Phase derivatives (time and frequency)

Principal argument `wrap(x) = x − 2π·round(x/(2π))` ([P1] eq. 12).

**Time derivative** at frame `j` for bin `m` (reference channel `r_j(m)`; uses frames `j−1, j, j+1`
— the **one-frame lookahead**):

\[
\hat T_j(m) = \Omega_m + \frac{1}{2}\!\left[
\frac{\operatorname{wrap}\big(\varphi_j(m)-\varphi_{j-1}(m)-\Omega_m\,\Delta a_j\big)}{\Delta a_j}
+\frac{\operatorname{wrap}\big(\varphi_{j+1}(m)-\varphi_j(m)-\Omega_m\,\Delta a_{j+1}\big)}{\Delta a_{j+1}}
\right]
\tag{14.5}
\]

= the centred time derivative of [P1] eq. (15) with the actual per-frame hops `Δa_j`, `Δa_{j+1}`
(each term is eq. (13)/(14) with its own hop); units rad per input sample. Boundary forms:
- `j = 0`: forward only, `T_0(m) = Ω_m + wrap(φ_1 − φ_0 − Ω_m Δa_1)/Δa_1`;
- last real frame `j = J_last` (frame `j+1` is past the stream: `a_{j+1} − N/2 ≥ total_in`):
  backward only, `T_j(m) = Ω_m + wrap(φ_j − φ_{j−1} − Ω_m Δa_j)/Δa_j`.
  `real(j)` is defined as `a_j − N/2 < total_in`. Inside the stream `real(j+1)` holds by the
  readiness rule (§4.4).
- `φ_j(m)` in (14.5) is the phase of the *same* channel `r_j(m)` in all three frames.

**Frequency derivative** at frame `j`, per bin `m`, from the reference channel `r_j(m)`:

\[
D_j(m) = \begin{cases}
\tfrac{1}{2}\big[\operatorname{wrap}(\varphi(m{+}1)-\varphi(m)) + \operatorname{wrap}(\varphi(m)-\varphi(m{-}1))\big], & 2 \le m \le N-2,\\
\operatorname{wrap}(\varphi(2)-\varphi(1)), & m = 1,\\
\operatorname{wrap}(\varphi(N-1)-\varphi(N-2)), & m = N-1,
\end{cases}
\tag{14.6}
\]

all `φ` at frame `j` of channel `r_j(m)` (rad per bin; eq. (18) in bin units, one-sided at the
edges). With `b_s = κ_j·b_a` ([P1] eq. 6, generalised), the frequency-direction phase step is

\[
G_j(m) = \kappa_j\,D_j(m),\qquad \kappa_j = \Delta s_j/\Delta a_j .
\tag{14.7}
\]

`G_j(m)` is the synthesis-phase increment per bin (rad) used by the vertical integration step.
At steady state `κ_j = α_j`; `G` realises the intra-frame stretch `τ ↦ κ τ` that matches the
inter-frame time map (14.2) — a component at input offset `τ` from the analysis centre is placed
at output offset `κ·τ` from the synthesis centre, which is exactly `u(a_j + τ) = s_j + κτ`.

### 3.5 RTPGHI update (heap integration) — Algorithm R1

Inputs at frame `j`: `s_ref` of frames `j−1` (`sp[m]`) and `j` (`sc[m]`); `T` of frames `j−1`
(`Tp[m]`, computed when frame `j−1` was the current frame) and `j` (`Tc[m] = T_j(m)` from
(14.5)); `G[m] = G_j(m)` from (14.7); previous synthesis phases `ψ_prev[m]`; `Δs_j`; `tol`.
The heap holds integer ids `0..2K−1`: `id = m` is the **previous-frame** entry for bin `m`
(key `sp[m]`), `id = K + m` is the **current-frame** entry for bin `m` (key `sc[m]`). Max-heap
with deterministic tie-break: higher key first; equal key → smaller id first.

```
Algorithm R1 (frame j):
 1  abstol = tol * max( max_m sp[m], max_m sc[m] )                # s_ref, frames j-1 and j
 2  inI[m] = (m in 1..N-1) and (sc[m] > abstol)
 3  done[m] = false ; rem = |inI|
 4  heap = empty
 5  for m in 1..N-1 where inI[m]: heap.push(m)                   # prev-frame entries, key sp[m]
 6  while rem > 0:
 7      id = heap.pop()                                           # (heap cannot be empty here; assert)
 8      if id < K:                                                # previous-frame entry, m = id
 9          m = id
10          if inI[m] and not done[m]:
11              psi[m] = psi_prev[m] + 0.5 * ds * (Tp[m] + Tc[m])     # time integration, eq. 8
12              done[m] = true ; rem -= 1 ; heap.push(K + m)         # key sc[m]
13      else:                                                     # current-frame entry, m = id - K
14          m = id - K
15          if m+1 <= N-1 and inI[m+1] and not done[m+1]:
16              psi[m+1] = psi[m] + 0.5 * (G[m] + G[m+1])              # frequency, + side
17              done[m+1] = true ; rem -= 1 ; heap.push(K + m + 1)
18          if m-1 >= 1 and inI[m-1] and not done[m-1]:
19              psi[m-1] = psi[m] - 0.5 * (G[m] + G[m-1])              # frequency, - side
20              done[m-1] = true ; rem -= 1 ; heap.push(K + m - 1)
21  # psi[m] for m in I is now the reference synthesis phase Psi_j(m)
```

- `psi_prev[m]` is the previous frame's synthesis phase **of the channel that is the reference at
  bin m now**, i.e. `ψ_prev[m] = syn_prev[r_j(m)][m]` (§3.7 stores per-channel phases; the
  reference channel can flip between frames).
- Every bin in `I` has its previous-frame entry in the heap (line 5), so `rem` reaches 0; a bin
  resolved vertically has its stale prev entry skipped at line 10 when popped.
- Bins `m ∉ I` (and DC/Nyquist) are not computed; their synthesis coefficients are zeroed
  (§2.2 item 5) except DC/Nyquist (real pass-through).
- Tolerance `tol = 1e-6` (§3.3). Heap capacity `2K` (`Vec<u32>` preallocated). Complexity
  `O(K log K)` worst case, fewer operations when `I` is sparse.

### 3.6 Stereo IPD coupling

One shared heap/tree per frame over the **reference** spectrum `s_ref(j,m) = max(s_L, s_R)`
(§3.3, §3.5) gives `Ψ_j(m) = psi[m]`. Per-channel synthesis phases:

\[
\psi_c(j,m) = \operatorname{wrap}\!\Big(\Psi_j(m) + \operatorname{wrap}\big(\varphi_c(j,m) - \varphi_{r_j(m)}(j,m)\big)\Big),
\qquad c \in \{L, R\},\ m \in I_j .
\tag{14.8}
\]

Therefore at every bin in `I_j`:

\[
\operatorname{wrap}\big(\psi_L(j,m) - \psi_R(j,m)\big)
= \operatorname{wrap}\big(\varphi_L(j,m) - \varphi_R(j,m)\big)
= \mathrm{IPD}_{\text{analysis}}(j,m)
\tag{14.9}
\]

— the analysis inter-channel phase difference is preserved exactly (the reference-channel offset
cancels). The reference channel at bin `m` gets `ψ = Ψ` exactly; the other gets `Ψ + IPD`.
Magnitudes stay per-channel `s_c(j,m)`.

Why this coupling (and not the alternatives) [DEC]:
- **Independent per-channel RTPGHI (the published/reference behaviour):** each channel builds its
  own heap tree and time/frequency path; nothing ties `ψ_L − ψ_R` to the measured IPD → the
  stereo image/mono sum can drift and chatter, and phase-gradient errors differ per channel.
- **Mid/sum reference:** `X_mid = (X_L + X_R)/2` cancels on anti-phase content (phase undefined,
  gradient garbage).
- **Per-bin louder-channel reference (chosen):** always well defined where there is energy,
  symmetric for equal magnitudes (tie → L), handles detuned channels per bin (at a bin where L's
  partial dominates, the tree follows L's frequency; at R's partial bin it follows R's — unlike a
  shared peak region), keeps `IPD` exact by construction (14.9), and for same-frequency stereo
  the two channels' gradients coincide so the coupling is transparent. A magnitude flip of the
  reference across bins/frames changes only which channel's gradient seeds the reference `Ψ`;
  the IPD relation (14.9) never depends on it.
- Anti-phase (`IPD = π`) and hard-pan (other channel ≈ 0): handled exactly by (14.8); the silent
  channel's below-tolerance bins are zeroed (magnitude ≤ −120 dB) — RT-6 gates it.

### 3.7 Synthesis

For each channel `c ∈ {L, R}`:

\[
\hat Y_c(m) =
\begin{cases}
s_c(j,m)\,e^{i\,\psi_c(j,m)}, & m \in I_j,\\
\operatorname{Re} X_c(j,m) \in \mathbb{R}, & m = 0\ \text{or}\ m = N,\\
0, & 1 \le m \le N-1,\ m \notin I_j,
\end{cases}
\tag{14.10}
\]

fill the Hermitian half `m = N+1..M−1` as `conj` of `M − m`, inverse FFT of length `M`
(the engine's `RealFft::inverse`, which scales by `1/M`), then the centred OLA (14.3) into the
existing OLA ring (`ola_l/ola_r/norm`, length `N`; `norm` accumulates from channel L only, as
today). Output `ola/norm` is finalised into the existing PV FIFO → resampler exactly as the other
PV modes.

**Unity shortcut:** if the slot has `Δs_j == Δa_j` and `α_j == 1.0` (exact), set
`ψ_c(j,m) = φ_c(j,m)` for all bins in `I_j` (and `ψ` for the next frame's `psi_prev`), skip heap
and `G` — exact WOLA identity at α = 1 with bypass disabled. The state `T_j` is still computed
(needed if the next frame is not unity).

### 3.8 One-frame lookahead and the streaming order

- Frame `j` can be **analysed** when the input ring holds `a_j + N/2` frames (its window end).
- Frame `j` can be **synthesised** (phase + IFFT + OLA) only when frame `j+1` is analysed
  (`real(j+1)`), because `T_j` (14.5) reads `φ_{j+1}`; otherwise, at EOF (`real(j+1)` false),
  `T_j` uses the backward fallback and synthesis is allowed.
- So the analysis frontier leads the synthesis frontier by at least one frame:
  `A` = next frame to analyse, `S` = next frame to synthesise; synthesis of `S` needs
  `A ≥ S + 2` (frames 0..S+1 analysed) or EOF with `S = J_last`.
- Frame ring depth `R_f = 4` (slots hold frames `S−1, S, S+1, S+2`), so analysis may run at most
  2 frames ahead of synthesis (`A − S ≤ 2`) — the analysis of frame `S+2` would overwrite slot
  `(S−1) mod 4`? no: with 4 slots, frames `S−1..S+2` fit; analysis of `S+3` would overwrite
  `S−1`, so the guard is `A − S < 3` (i.e. analyse only while `A − S ≤ 2`).
- Start-up: `ψ_0(m) = φ_0(m)`; `T_0` forward-only; synthesis of frame 0 proceeds as soon as frame
  1 is analysed (needs frames 0, 1).
- EOF: after `finish()`, analyses stop at the last real frame `J_last = max{j : a_j − N/2 < total_in}`
  (frames are generated only while their window overlaps the stream; reads past `total_in` are
  zeros); the synthesis loop drains `S = 0..J_last` with the backward fallback for `j = J_last`;
  finalisation end `pv_end = o_{J_last} + N` (window end), `rs_stop = pv_end + 1.0` — identical
  to the engine's existing `finish_tail` convention.

---

## 4. Engine integration and exact semantics

### 4.1 Mode, CLI, lab entry

- `TransientMode::Rtpghi` (new variant; the enum gains one value; `Off/Freeze/TimeDomain/Hps/HpsFix`
  unchanged). `Config` unchanged (`fft_size` = `N`; RTPGHI FFT length `M = 2N`; `phase_lock_beta`
  unused by this mode).
- `stretch-render --transients rtpghi`; `transient_mode_name` → `"rtpghi"`; `--stats` prints
  `mode=rtpghi` (existing `frames=` field is `stats.frames_synthesised`; no new Stats field).
  Existing CLI flags unchanged.
- Lab: config-only entry `cand_pv_rtpghi`:
  `["{cand_exe}", "--in", "{in}", "--out", "{out}", "--pitch", "{pitch}", "--tempo", "{tempo}", "--transients", "rtpghi"]`.
- The neutral auto-bypass (`auto_bypass: true`, pitch 0, tempo 1, not manually bypassed) applies
  exactly as today (bit-exact copy). To exercise the vocoder at α = 1, tests construct the engine
  with `Config { auto_bypass: false, .. }` or set `set_bypass(false)`; no CLI flag is added.

### 4.2 State, buffers, memory [DER]

Allocated in `RtpghiState::new(n, rate)` **only when `config.transient_mode == Rtpghi`**
(`Option<Box<RtpghiState>>` in the engine; HPS v2 memory unchanged). At N = 2048 (M = 4096,
K = 2049):

| Buffer | Shape | Bytes |
|---|---|---:|
| `RealFft` for `M = 2N` (bitrev + twiddles) | M | ≈ 48 KB |
| centred window `w[l+N/2]` | N f32 | 8 KB |
| phases `φ_c` ring | 4 frames × 2 ch × K f32 | 65.6 KB |
| magnitudes `s_c` ring | 4 × 2 × K f32 | 65.6 KB |
| reference magnitude ring (`s_ref`) | 4 × K f32 | 32.8 KB |
| DC/Nyq real values | 4 × 2 ch × 2 f32 | 64 B |
| time gradients `T` (prev, cur) | 2 × K f32 | 16.4 KB |
| frequency gradient `G` (cur) | K f32 | 8.2 KB |
| synthesis phases (prev per ch, cur per ch) | 2 × 2 × K f32 | 32.8 KB |
| heap ids (capacity 2K) + `inI/done` flags | 2K u32 + 2×K u8 | 20.5 KB |
| FFT scratch `re/im` (M) + real buffer (M) | 3 × M f32 | 49.2 KB |
| schedule ring (8 slots: a,o,Δa,Δs,α,r_s,on) + counters | — | < 1 KB |
| **Total (N = 2048)** | | **≈ 350 KB** |

Chunk-invariance and no-allocation require these to be fixed-capacity `Vec`s allocated in `new`
(no `push`/`resize` during streaming). `R = N` OLA ring/`norm`, PV FIFO, resampler, output FIFO
are the engine's existing buffers (unchanged).

### 4.3 Latency, lookahead, start delay

- **Alignment delay (trim)**: `D = N/2` output frames — same time map as the other PV modes:
  `latency_output_frames() = round(N/(2·r_s))` (1024 frames = 21.3 ms at 48 kHz, r_s = 1; HPS and
  other modes use the same formula, `--exact` trims this many frames from the output), and
  `latency_media_frames()` unchanged. **No API change.**
- **One-frame lookahead** is read-ahead, not extra alignment delay: to synthesise frame `j` the
  engine must have analysed frame `j+1` (input up to `a_{j+1} + N/2`).
- **Start delay** (input frames that must be pushed before the first non-empty output frame can
  be finalised): the first finalisable output block follows synthesis of frame 1 (which needs
  frames 0, 1, 2 analysed ⇒ input `≥ a_2 + N/2`; after frame 1, finalise up to `o_2`).
  [DER] with `N = 2048`, `H = 512`, `half = 1024`:

| α | in_step | a_2 | start delay = a_2 + N/2 (frames / ms) | lookahead share (one hop, ms) | HPS v2 start (ms) |
|---:|---:|---:|---:|---:|---:|
| 4.00 | 128 | 256 | 1280 / 26.7 | 5.3 | 85.3 |
| 2.00 | 256 | 512 | 1536 / 32.0 | 10.7 | 64.0 |
| 1.25 | 410 | 819 | 1843 / 38.4 | 17.1 | 98.1 |
| 1.00 | 512 | 1024 | 2048 / 42.7 | 21.3 | 74.7 |
| 0.80 | 512 | 1024 | 2048 / 42.7 | 21.3 | 64.0 |
| 0.50 | 512 | 1024 | 2048 / 42.7 | 21.3 | 64.0 |
| 0.25 | 512 | 1024 | 2048 / 42.7 | 21.3 | 85.3 |

  (at N = 4096 double these; the alignment delay itself stays `N/(2 r_s)`). Measured in RT-11.
- Parameter-change read-ahead: the slot snapshot (`α_j, r_s,j, Δa, Δs, κ_j`) is fixed per frame;
  the analysis/synthesis pipeline is ≤ 2 frames deep (≈ 2·Δa ≈ 1–21 ms) plus the existing 20 ms
  smoothing, i.e. comparable to or below HPS v2's 400 ms worst-case note.

### 4.4 Queue, readiness, retention

- `A` (next frame to analyse), `S` (next frame to synthesise), `J_last` as in §3.8. Frame ring
  `R_f = 4` slots (`idx mod 4`).
- `rt_can_analyse`: `A` within the ring (`A − S ≤ 2`), not past `J_last` (when finishing), and
  `total_in ≥ a_next + N/2` (`a_next` from the schedule); mid-stream, no other gate.
- `rt_can_synthesise`: `S < A − 1` (frame `S+1` analysed) **or** (`finishing` and `S == J_last`);
  and PV FIFO room as in the existing PV loop (`pv_len + 2H + 2 ≤ pv_cap`); after synthesising
  `S`: `finalize_pv_until(o_{S+1})` (or `o_{J_last} + N` after the last frame, via `finish_tail`).
- Input retention: after analysing frame `A−1`, the next analysis frame is `A` at centre `a_A`;
  its window starts at `a_A − N/2`; drop input before `a_A − N/2` (`drop_input_before`). Because
  synthesis lags analysis by ≤ 2 frames but reads only the frame ring (never raw input), no input
  older than the next analysis window is needed. Existing input ring capacity
  `max(2N+2H+64, MAX_CHUNK+4N+64)` = 16 448 frames @ N=2048 is sufficient (retention ≤ `N/2` +
  one chunk); no capacity change.
- `pump()` dispatch: `if mode == Rtpghi { self.pump_rtpghi(); return; }` before the existing
  non-HPS path; `pump_rtpghi` runs the analyse/synthesise loops and then the same tail/resampler
  tail loop as `pump_hps` (finalise/finalize→resampler→`check_finished`).
  HPS v2's `pump_hps` and the existing PV path are untouched.
- `run_resampler`: the existing HPS branch selects the resampler step from the slot snapshot
  (`hps_slot_r`/`hps_slot_on`). `Rtpghi` must do the same with its own schedule ring
  (`rt_slot_r`, `rt_slot_on`): add an `else if` branch covering `Rtpghi` (`resampler.set_step` from
  the slot that produced PV frame `m`); the non-HPS branch (live `r_s`) stays for
  Off/Freeze/TimeDomain. This keeps chunk-invariance with dynamic pitch (same rationale as the
  documented HPS fix). HPS arrays are not touched.

### 4.5 Unity, bypass, reset, drain, dynamic, chunk, allocation

- **Bypass:** unchanged (`auto_bypass && neutral` → bit-exact copy; `set_bypass(true)` likewise).
  Non-bypassed α = 1 uses the unity shortcut (§3.7) → exact WOLA identity (RT-3).
- **Reset / seek:** `reset()` → existing `clear_data_state` plus clearing the RTPGHI state
  (ring valid flags, counters `A = S = 0`, frame ring, heap, `psi_prev`, `T`, `G`, schedule ring,
  `J_last`); a seek is `reset()` + feed. Output after reset is bit-identical to a fresh engine
  (RT-8).
- **`finish()` / drain:** idempotent; `finish_tail` sets `pv_end = o_{J_last} + N`,
  `rs_stop = pv_end + 1.0`; the tail is finalised interleaved with the resampler exactly as the
  existing modes; `finish()` twice + pull → 0; `is_finished()` once `out_len == 0` and the
  resampler passed `rs_stop`. Exact length `round(L/tempo)` is the CLI's existing trim/pad.
- **Dynamic parameters:** `set_params` → targets → `smooth_params(Δs_j)` per frame (same 20 ms
  time constant); the frame schedule snapshots `α_j, r_s,j, Δa_j, Δs_j, κ_j`; all formulas use
  the snapshot. A step/ramp keeps the time map consistent (`Δout = κ·Δin` per frame);
  the resampler uses the slot's `r_s` (§4.4). No re-initialisation on parameter change.
- **Chunk invariance:** every decision depends only on frame index, schedule snapshot, input and
  parameters; analysis frames are produced in index order as soon as input allows; the
  lookahead rule is frame-index based (`A ≥ S+2`); ⇒ bit-identical output for any push/pull
  chunking (RT-8).
- **Determinism:** no RNG (below-tol zeroing), no time, fixed heap tie-break (key desc, id asc),
  fixed sums ⇒ bit-identical across runs.
- **No allocation:** `push_interleaved`, `pull_interleaved`, `set_params`, `reset`, `finish`
  allocate nothing (RT-8 + `no_alloc.rs` with `rtpghi` inputs).
- **CPU [EST]:** per frame: 2 forward + 2 inverse length-`M = 2N` real transforms. With the
  existing unpacked `RealFft(2N)` that is 4 complex-4096 FFTs ≈ 1.45× HPS v2's FFT work
  (6 complex-2048 FFTs) without HPS's 2D medians/WSOLA; plus `2K` atan2, heap ≤ `2K` entries ×
  `log2(2K) = 12`, `2K` sin/cos. [EST] lab `rtf_cpu` ≈ 0.06–0.10 on a p0 t0.5 cell (output 2×
  input duration halves the per-output-second cost); the 0.08 gate is tight without FFT packing.
  **Therefore the pass includes a packed real-FFT helper** for the mode's two forward/two inverse
  `2N` transforms (pack `2N` real samples into one `N`-point complex FFT: doc 12 eqs. 12.8–12.9;
  ≈ 50 lines + RT-15 equivalence test) → `rtf_cpu` [EST] ≈ 0.04–0.07. If the pass is at risk, land
  with `RealFft(2N)` first and add the packed helper before measuring K3 (cut line §8).
- **HPS v2 / HpsFix bit-identity:** no change to `pump_hps`, `phase_lock`, `phase_lock_fix`,
  `pick_peaks_gated`, `hps_*`, `make_frame_pv`, `analyse_at`, `synth_channel`,
  `finalize_pv_until`, `RealFft`, or any `Hps`/`HpsFix` constant; the only shared-code edits are
  the additive `pump()` dispatch, the `run_resampler` `else if` branch, `clear_data_state`, `new`
  and the `TransientMode` enum. RT-0 proves `Hps`/`HpsFix` outputs bit-identical (the existing
  g0 + a new golden hash) and the pre-existing suite stays at 111 passed / 0 failed / 1 ignored
  (plus the new RT tests).

---

## Final result and stop decision

Reproducible comparison run: **`20261219-171446_diverse_85982b`** — 272 renders, 0 hard failures. The two K1 cells measure 0.39 st (kpax) and −0.25 st (bruno), with `rtf_cpu` 0.0755/0.0749.

RTPGHI was implemented as a real heap-integrated phase-gradient vocoder, not a heap-free substitute. Independent verification: **129 Rust tests passed, 0 failed, 1 known F3 experiment ignored**. The existing HPS/HpsFix/legacy modes remained bit-identical.

Kill-gate results on the final binary:

- **K1 failed.** `kpax p+0 t0.50` produced `formant_centroid_err_st = 0.39 st` against the required `≤ 0.35 st`; `bruno p+0 t0.50` passed at `−0.25 st`. Both cells were required to pass.
- **K2 failed for stretched noise.** Unity forced-vocoder white-noise reconstruction was exact (0.000 dB), but stretched white-noise level errors were −1.13, −0.98, and −1.42 dB at tempos 0.5, 0.8, and 1.25, outside the ±0.6 dB limit.
- **K3 passed.** `rtf_cpu` measured 0.0742 and 0.0749 against the 0.08 limit, using the existing `RealFft(2N)`; packed FFT work was unnecessary.
- **K4 was not run.** No listening bundle or owner-listening request was made after the objective failure.

Per the pre-declared rule, the candidate is rejected and replacement work stops. No threshold was retuned and no additional architecture was stacked onto the failure. Rubber Band R3 remains in SoundApp.

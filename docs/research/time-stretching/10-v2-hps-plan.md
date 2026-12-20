# HPS v2 Plan (10): harmonic/percussive median separation on continuous PV + continuous short-grain TD

Status: design proposal, 2026-12-19. **No implementation and no code/doc changes in this pass.**
Clean room: no Rubber Band source was read for this plan. Evidence labels follow `01`: **[PUB]**
published, **[DER]** derivation here, **[EST]** estimate (to measure), **[DEC]** design decision.

---

## 1. Decision summary

- **v1 is rejected.** The owner's synchronized blind verdict across the two diverse rounds: the
  native candidate (`cand_pv_v0`, phase vocoder + onset-triggered WSOLA TD segments) is **worse
  in every non-tie real pair; pair 6 was `same`** . No threshold tuning of v1 is proposed.
- **v2 = published HPS-TSM** (Driedger, Müller & Ewert 2014, `01` S15/S17; review `01` S16 §4.3–4.4):
  median-filter harmonic/percussive separation of the STFT magnitude, **harmonic component through
  the continuous long-window PV/IPL** (the existing PV, never suppressed, never restarted) and
  **only the percussive component through the existing short-grain TD path** (same grain
  geometry/time map/hop logic, now reading the masked percussive time-domain signal `p[n]`). The
  two path outputs are **summed** — each with its own OLA normalizer.
- **[DEC] In `Hps` mode the onset-triggered TD segments are removed entirely**: no energy detector,
  no PV slot suppression, no `return_anchor`, no PV↔TD state machine, no `corr` deviation. The mask
  decides *how much* of each time-frequency bin goes to each path, continuously; the percussive
  path runs for the whole stream. Legacy modes `Off`, `Freeze`, `TimeDomain` stay unchanged for
  diagnostics/A/B (§5.8).
- **[DEC] First diagnostic: render `TransientMode::Off`.** Yes — zero code, isolates the damage
  done by the v1 onset-TD/WSOLA insertion from the core single-resolution PV+IPL. This was done on
  the full diverse matrix in this session (§3): it removes 12 of 18 `DISC` flags and brings
  extra-onset/onset-recall back to R3 level, but leaves 35 flagged cells (20 `FORMANT_CENTROID`,
  12 `EXTRA_ONSET`). So WSOLA-as-inserted is a large part of the measured damage, and the residual
  core-PV differences remain a known risk for HPS (§12).
- **Smallest vertical slice**: one worker pass, bounded (§8): masks + two continuous paths +
  separate output normalizers + exact lookahead/drain + tests. Cut line if the pass runs long:
  disable the WSOLA similarity search on the percussive path (plain Hann OLA, δ = 0).
- **Expected audible delay** at N = 2048, 48 kHz, `ℓ_h = 4`: start delay (input lead before first
  output) **53–75 ms**, time-map alignment delay unchanged at **21.3 ms**; parameter-change
  latency in the output stream up to ~128 ms + smoothing + output ring (still < 400 ms gate) at
  N = 2048 (§6.2). CPU estimate ≈ 0.04–0.09 of one core (v1 measured 0.025; R3 0.092) **[EST]** .

---

## 2. Evidence: diverse run `20261219-090559_diverse_dc7b48` and the owner verdict

Metrics were recomputed from the existing renders with
`python scripts\quality_lab\lab.py analyze --run 20261219-090559_diverse_dc7b48`
(no rendering; 272 renders, 0 failures, 0 skipped, **40 flagged cells**, 32 `ALIGN_LOW`).

- `flags_by_code`: `FORMANT_CENTROID=22, DISC=18, EXTRA_ONSET=13, EDGE=3, DRIFT=2, FORMANT_SHAPE=1`.
  **Every flag is on `cand_pv_v0`; none on `base_r3`.**
- All 7 owner-listened cells are in this run (`09-diverse-listening-round.md`): orchestral 0.5×,
  electronic/polyphonic 0.5×, audiobook 1.25×, vocal +5 st 1.25×, electronic/vocal 0.8×,
  acoustic/vocal 0.8×, ambience 0.8×. Owner verdict (reported): candidate **worse in every
  non-tie real pair**, pair 6 (`div_america_last_unicorn__p+0__t0.80`) `same`.
- Aggregate over the non-unity cells (same code path, `cand_pv_v0` vs `base_r3`; means):

| Metric | R3 mean (median) | v1 `TimeDomain` mean (median) | Off diag mean (median) | cells cand worse / better |
|---|---:|---:|---:|---:|
| `extra_onset_rate` (59 cells) | 0.176 (0.128) | 0.201 (0.120) | 0.172 (0.111) | 33 / 19 (td vs r3) |
| `onset_recall` (59) | 0.825 (0.827) | 0.782 (0.782) | 0.791 (0.792) | 42 / 9 (higher better) |
| `disc_events` (119) | 1618.9 (3) | 1680.2 (2) | 1475.4 (1) | 51 cells off better than td, 6 worse |
| `formant_centroid_err_st` (59) | 0.473 (0.100) | 0.546 (0.330) | 0.477 (0.335) | 39 / 14 (td vs r3) |
| `formant_dist_db` (59) | 1.458 (1.55) | 1.484 (1.63) | 1.496 (1.66) | 26 / 27 |
| `rms_vs_src_db` (119) | −0.356 | −0.242 | −0.267 | level not a defect (R3 is quieter) |
| `rtf_cpu` (119) | 0.092 | 0.025 | ~0.019 | CPU not a v1 problem |
| `peak_rss_mb` (119) | 34.5 | 18.9 | 17.5 | memory not a v1 problem |

The v1 failure profile is **broad, not one threshold**: extra onsets (spurious attacks), lowered
onset recall (softened true attacks), more discontinuities, and a spectral-envelope centroid
difference appear across orchestral, electronic, polyphonic, vocal, acoustic and speech material —
and the ambience cell has no transients at all yet was still preferred to the candidate. The
different metrics implicate two different mechanisms: (a) the onset-triggered WSOLA insertion into
50–110 ms of music around every detected onset (§3 proves this by removing it), and (b) residual
properties of the single-resolution PV/IPL harmonic path and resampler (present even with `Off`).

### 2.1 The seven owner-listened cells, three systems

Rows are `extra_onset_rate / onset_recall / disc_events / formant_centroid_err_st`; `—` = metric
not produced by the quality lab for that item/class.

| Cell | R3 | v1 td | `--transients off` (diag) |
|---|---|---|---|
| `div_edward_shearmur_kpax p+0 t0.50` orchestral | 0.131 / 0.952 / 10 / 0.14 | 0.316 / 0.913 / 35 / 2.36 | **0.020 / 0.952 / 0 / 1.07** |
| `div_bruno_mars_24k_magic p+0 t0.50` polyphonic | 0.377 / 0.875 / 22 / −0.63 | 0.324 / 0.841 / 34 / 0.95 | **0.153 / 0.818 / 9 / 0.95** |
| `div_absolution_gap p+0 t1.25` speech | — / — / 3640 / — | — / — / 3905 / — | — / — / **3481** / — |
| `div_annie_lennox_thousand_things p+5 t1.25` vocal | 0.018 / 0.679 / 0 / 0.50 | 0.12 / 0.617 / 0 / 0.55 | **0.06 / 0.617 / 0 / 0.52** |
| `div_frou_frou_flicks p+0 t0.80` electronic | 0.128 / 0.904 / 2 / −0.17 | 0.116 / 0.827 / 7 / 0.33 | **0.054 / 0.885 / 4 / 0.33** |
| `div_america_last_unicorn p+0 t0.80` acoustic | 0.532 / 0.702 / 0 / −0.04 | 0.457 / 0.687 / 0 / −0.08 | **0.49 / 0.761 / 0 / −0.07** |
| `div_atmo_marienplatz p+0 t0.80` ambience | — / — / 244 / — | — / — / 237 / — | — / — / 260 / — |

`--transients off` is never worse than v1 td on these cells by the lab's flag rules, and is better
on most of the measured failure metrics. Note what it does **not** fix: `FORMANT_CENTROID` still
fires on orchestral/bruno/frou (1.07 / 0.95 / 0.33 semitone error vs R3's 0.14 / −0.63 / −0.17),
`EXTRA_ONSET` still fires on the vocal cell (0.06 vs 0.018), onset recall on bruno/lennox is still
below R3. Those residuals live in the harmonic PV/IPL path + resampler, not in the TD insertion.

---

## 3. First diagnostic: render `TransientMode::Off` — recommendation

**[DEC] Yes, do it first — and it is already done.** It is a zero-code diagnostic
(`--transients off` exists), needs no listening round, and separates two hypotheses that decide
how much HPS can win.

How it was run (generated artefacts only, under `target/quality-lab/`):

- For all 17 items × 8 cells, render
  `target\release\stretch-render.exe --in <corpus item wav> --out <cell>.wav --pitch <p> --tempo <t> --transients off`
  into `target/quality-lab/runs/20261219-diag-off/renders/cand_pv_v0/`; hardlink the original
  `base_r3` renders; copy `run.json`; then
  `python scripts\quality_lab\lab.py analyze --run 20261219-diag-off`.
- Result: 272 renders, 0 fails, **35 flagged cells** (td: 40), `align_low=33` (td: 32);
  `FORMANT_CENTROID=20, EXTRA_ONSET=12, DISC=6, DRIFT=2, EDGE=2, FORMANT_SHAPE=2`
  (td had `DISC=18`). No blind listening was done; this is a metric baseline, not a candidate.

Reading table:

| Observation | Interpretation | Action |
|---|---|---|
| Off removes most `DISC` flags (18 → 6) and improves extra-onset/onset-recall/level on the 7 cells | The onset-triggered WSOLA segment insertion is a major share of v1's measured and likely audible damage | Justifies removing the segments in v2 (§5.8) and routing only masked percussive content through grains |
| Off still leaves 35 flagged cells, mostly `FORMANT_CENTROID` (20) and `EXTRA_ONSET` (12); speech `EDGE`, vocal recall still below R3 | The single-resolution PV/IPL core + resampler differ from R3 on broad material, independent of TD | HPS is the next candidate, but it is **not** expected to fix these residuals by itself; budget a follow-up lever (formant/envelope handling or multi-resolution/harmonic phase quality) or keep R3 |
| Off has **not** been owner-listened | No perceptual verdict exists for the diagnostic | Proceed to HPS as a measured experiment; do not claim an audible improvement until the owner compares it |

Do **not** spend a full blind listening round on `Off` alone: it has no transient handling (clicks
smear at `N/β`, `07` §2.1), so it is a diagnostic, not a candidate.

---

## 4. Why threshold tuning is not the next step

- v1's onset detector only decides *when* a 50–110 ms WSOLA segment replaces the PV. Its
  thresholds (`DET_ON`, `DET_FLOOR`, `DET_RANGE`, `TD_HOLD`) cannot remove the structural faults:
  the segment is a hard switch between two renderings of *full-band* music (waveform crossfade at
  both edges, WSOLA warble on the tonal context, phase-anchor discontinuity on resume), and the
  PV around it is still a single 2048-sample resolution.
- The measured flags span material with no percussion at all (ambience, audiobook) and material
  where detection is dense (orchestral, polyphonic). Changing a detector threshold moves which
  cells get the WSOLA insertion; it does not give the percussive content its own path or make the
  harmonic path continuous.
- HPS replaces the binary *when* decision with a continuous per-time-frequency *how much* mask,
  which is the published answer to this class of artifacts (`01` S16 §4.3–4.4, S17):
  transients are removed from the phase-vocoder spectrum (so the PV never has to smear them and
  never needs to be suppressed) and are rendered by short time-domain grains instead.

---

## 5. v2 architecture: streaming HPS-TSM

### 5.1 Published method and the streaming adaptation

Published basis **[PUB]**:

- Harmonic/percussive separation by median filtering of the STFT magnitude (Fitzgerald 2010,
  `01` S15); HPS-TSM hybrid (Driedger, Müller & Ewert 2014, S17; review S16 §4.3–4.4):
  harmonic component → phase vocoder with identity phase locking; percussive component →
  short-frame time-domain overlap-add; outputs summed.
- Mask equations: `01` Eq. (10) magnitude medians; soft ratio masks `R_s = Ỹ_h/(Ỹ_h+Ỹ_p)`,
  `R_t = 1 − R_s` (`01` Eq. (11), S24/S25 family). We use the **soft ratio mask** (γ = 1) rather
  than the 2014 paper's binary mask because hard 0/1 switching on noise creates musical noise and
  a hard switch of the percussive path on/off would re-introduce the v1 click-at-boundary problem.

Engineering adaptations **[DEC]** (not from any GPL source):

1. **One analysis STFT grid** serves the PV and the masks: frames at the same centres `a_m` and hop
   schedule as the existing engine. No second STFT.
2. **Time median needs `ℓ_h` future frames** → the frame pipeline is a small lookahead queue:
   analysis runs ahead, masks and percussive reconstruction are computed for frame `j` once frame
   `j+ℓ_h` has been analysed, harmonic synthesis + grains consume the queue in order.
3. **Percussive component returned to the input timeline** by a masked ISTFT (WOLA with `w²`
   normalizer) to a time-domain signal `p[n]`, then the existing grain renderer stretches `p[n]` on
   the nominal output time map. (This is the published "time-domain method on the percussive
   component"; the grain kernel is the one already in `crates/soundapp-stretch/src/lib.rs`.)
4. **Two output OLA accumulators with separate normalizers**, summed at finalization. (v1's single
   merged OLA + combined normalizer is a crossfade normalizer for alternative renderings and is
   *wrong* for complementary components — see §5.7.)
5. Pitch stays on the post-stretch resampler; stereo uses one shared mask and one shared grain
   shift.

### 5.2 Block diagram

```
raw input x[n] (interleaved, device rate)
  │
  ├─► analyse frame j (centre a_j): Hann window, real FFT (L,R), Y = sqrt(|X_L|²+|X_R|²)
  │        store slot j: X_L, X_R (complex), Y, schedule (a_j, Δa, o_j, Δs, in_nom, in_step, out_step)
  │
  │   frame ring, q_cap slots (analysis runs ahead of synthesis by ℓ_h + need_k frames)
  │
  ├─► for frame j when frame j+ℓ_h is analysed  ──► HPS masks (time median × freq median)
  │        M_p(j,k) = P̃/(H̃+P̃);  M_h = 1 − M_p        (one mask for both channels)
  │        │
  │        ├─ percussive spectrum P_c = M_p·X_c ──► IFFT ─► ×Hann ─► p-OLA ring (input timeline)
  │        │                                   ──► finalize p[n] into p-FIFO (abs input index)
  │        └─ store masked harmonic magnitudes  A^h_c = M_h·|X_c|, A^h_ref = M_h·Y  in slot j
  │
  └─► harmonic synthesis for frame j (head of queue, in order)
           peaks/regions on A^h_ref; IF from original phases φ (unchanged), peak lock β=1,
           synthesis spectrum A^h_c·e^{jψ} ──► IFFT ─► ×Hann ─► ola_h/norm_h ring at o_j
           ──► percussive grains for slot [o_j, o_{j+1}): read p[n] via WSOLA (shared δ),
               write ×w_t into ola_p/norm_p ring at grain_u
           ──► finalize [out_emitted, o_{j+1}):  y = ola_h/norm_h + ola_p/norm_p  ──► PV FIFO
  │
  └─► existing resampler (r_s) ──► output FIFO ──► pull_interleaved()
```

### 5.3 Analysis frame and combined magnitude (same grid as v1)

For frame `j` at integer centre `a_j` (input-domain), window start `a_j − N/2`:

\[
X_c(j,k)=\sum_{n=0}^{N-1} x_c[a_j-N/2+n]\,w[n]\,e^{-j2\pi kn/N},\qquad k=0\ldots N/2,\quad c\in\{L,R\}
\tag{10.1}
\]
\[
Y(j,k)=\sqrt{|X_L(j,k)|^2+|X_R(j,k)|^2}
\tag{10.2}
\]

`w[n]` is the same periodic Hann, `N` auto (2048 ≤ 55 kHz else 4096), `H = N/4`. Analysis cursor:
`a_j = round(in_pos)` (frame 0 → 0), `in_pos += in_step`, `out_pos += out_step`,
`in_step = H/α_s` if `α_s ≥ 1` else `H`; `out_step = H` if `α_s ≥ 1` else `α_s·H`, where `α_s` is
the existing one-pole-smoothed `α = r_p/β` (τ = 20 ms, updated once per frame at analysis time).
`corr` is unused in HPS mode (always 0). `a_j`-spacing `Δa_j = a_j − a_{j−1} ∈ [1, H]`.
`o_j = round(out_pos)` (frame 0 → 0), `Δs_j = o_j − o_{j−1}` (frame 0 → `H` placeholder).

### 5.4 Median filters and masks (exact)

Let `ℓ_h = HPS_LT` (time half-width in frames, default **4** → 9-frame window = 96 ms of output
at any α because each frame spans `H` output samples) and `ℓ_p = HPS_LF` (frequency half-width in
bins, default **8** → 17 bins = 398 Hz span at N=2048/48k). Both are compile-time constants in
`lib.rs` for the first pass (no `Config` fields, no struct-literal churn).

\[
\tilde H(j,k)=\operatorname{median}\big\{Y(i,k): i=j-\ell_h\ldots j+\ell_h,\ i\leftarrow\operatorname{clamp}(i,\,0,\,r)\big\}
\tag{10.3}
\]
\[
\tilde P(j,k)=\operatorname{median}\big\{Y(j,\kappa): \kappa=k-\ell_p\ldots k+\ell_p,\ \kappa\leftarrow\operatorname{clamp}(\kappa,\,0,\,N/2)\big\}
\tag{10.4}
\]
\[
M_p(j,k)=\begin{cases}\dfrac{\tilde P^{\gamma}}{\tilde H^{\gamma}+\tilde P^{\gamma}} & \tilde H^{\gamma}+\tilde P^{\gamma}>10^{-12}\\[4pt] 0 & \text{otherwise}\end{cases},\qquad
M_h(j,k)=1-M_p(j,k),\qquad \gamma=1
\tag{10.5}
\]

- **Time clamps**: clamp to `[0, last_real]` where `last_real` is the newest frame whose window
  still touches real input; before frame 0 clamp to frame 0 (edge replication); after EOF clamp
  to the last real frame (no zero-blowout of the harmonic median at the tail). Frames in the
  queue with index > `last_real` are zero-padded tail frames (their spectra are zero; they only
  exist to flush p and the output ring).
- **Frequency clamps**: replicate DC at `k < ℓ_p` and Nyquist at `k > N/2 − ℓ_p`.
- **Denominator guard**: silence and zero spectra give `M_p = 0`, `M_h = 1` (no NaN).
- **Medians**: fixed small odd arrays (`[f32; 2*ℓ_h+1]`, `[f32; 2*ℓ_p+1]`), deterministic
  selection/insertion sort to the middle element, ties by value only. No allocation.
- **Complementary masked spectra** (per channel):
  `X^h_c = M_h·X_c`, `X^p_c = M_p·X_c` → `X^h_c + X^p_c = X_c` exactly (in float rounding).
- **One mask for both channels** (from `Y`): both channels are scaled by the same real scalar per
  bin → inter-channel magnitude and phase relations of each component are preserved and the sum
  is exact (stereo semantics §6.4).

### 5.5 Harmonic path: continuous PV/IPL on masked magnitudes

For frame `j` (synthesised in order, no suppression, no resets after frame 0):

- **Magnitudes**: `A^h_c = M_h(j,k)·|X_c|`; reference `A^h_ref = M_h(j,k)·Y(j,k)`. DC/Nyquist:
  `M_h(j,0)·Re X_c(j,0)`, `M_h(j,N/2)·Re X_c(j,N/2)`.
- **Peak picking and regions**: existing `phase_lock` algorithm, run on `A^h_ref`:
  local maxima `k∈[1,N/2−1]` with `A^h_ref(k) > A^h_ref(k−1)`, `≥ A^h_ref(k+1)`, and
  `> 10⁻⁶·max A^h_ref`; midpoint regions; reference channel `c*(p) = L` if `A^h_L(p) ≥ A^h_R(p)`
  else `R`; peaks whose masked magnitude is zero disappear from the lock set.
- **Instantaneous frequency** uses the **original (unmasked) phases** of the current and previous
  frame, so a bin that was zeroed by the mask in the previous frame does not inject a garbage
  phase difference when it becomes harmonic:
  \[
  \hat\omega_p=\Omega_p+\frac{\operatorname{wrap}\big(\varphi_{c^*}(j,p)-\varphi_{c^*}(j-1,p)-\Omega_p\Delta a_j\big)}{\Delta a_j},\qquad
  \psi_p=\operatorname{wrap}\big(\psi_{c^*}(j-1,p)+\hat\omega_p\Delta s_j\big)
  \tag{10.6}
  \]
  \[
  \psi_c(j,k)=\operatorname{wrap}\Big(\psi_p+\beta\big(\varphi_c(j,k)-\varphi_{c^*}(j,p)\big)\Big),\qquad k\in R_p,\ \beta=1
  \tag{10.7}
  \]
  First frame (`j=0`, or after reset): `ψ_c = φ_c` (phase reset on the harmonic spectrum).
  `φ_{c^*}(j−1,·)` / `ψ_{c^*}(j−1,·)` are from the previous *synthesised* frame (unchanged
  storage `prev_phi_*`, `prev_syn_*`).
- **Synthesis**: `Ŷ_c(j,k) = A^h_c(j,k)·e^{jψ_c(j,k)}` (`k=1..N/2−1`; DC/Nyquist real), inverse
  FFT, ×`w[n]`, added at `o_j` into the harmonic ring:
  `ola_l/ola_r[(o_j+n) mod N] += w[n]·y_c(j,n)`, `norm[(o_j+n) mod N] += w[n]²`. This is the v1
  `synth_channel` with `mag_l/mag_r` replaced by the masked magnitudes; its normalizer is
  `Σ w²` (= 1.5 for Hann at hop N/4; varies with smaller hops, scaled out at finalization).
- No frame is skipped, so phase propagation and the time map are continuous across every transient.

### 5.6 Percussive path: masked ISTFT → `p[n]` → continuous short-grain TD

**(a) Input-domain reconstruction `p[n]`** (done for frame `j` when its mask is available):

\[
\hat P_c(j,k)=M_p(j,k)\,X_c(j,k),\quad k=0\ldots N
\tag{10.8}
\]
(conjugate-symmetric full spectrum; bins 0 and N/2 are the real masked DC/Nyquist). Inverse FFT
gives `p̃_c(j,n)` (real, n = 0..N−1). Write with the **same** Hann window at input-timeline start
`s_j = a_j − N/2`:

\[
\mathrm{p\_ola}_c[(s_j+n)\bmod N]\mathrel{+}=w[n]\,\tilde p_c(j,n),\qquad
\mathrm{p\_norm}[(s_j+n)\bmod N]\mathrel{+}=w[n]^2
\tag{10.9}
\]
for `s_j + n ≥ 0` only (discard the negative pre-stream half of frame 0's window; `p_norm` is
updated once, in the channel-L loop). After frame `j`, every sample
`n < a_{j+1} − N/2` has received all frames that cover it (`Δa ≤ H ≤ N/4`, Hann² normalizer), so
it is finalized:
\[
p_c[n]=\begin{cases}\mathrm{p\_ola}_c[n\bmod N]/\mathrm{p\_norm}[n\bmod N] & \mathrm{p\_norm}\ge 10^{-4}\\0&\text{otherwise}\end{cases}
\tag{10.10}
\]
and appended to the **p FIFO** at absolute input index `n`; slots are cleared. Frames are processed
in order as their masks become ready, so after frame `j` every `n < p_finalized_upto = a_{j+1} − N/2`
is valid (exclusive bound). Reads beyond `total_in` during finishing return 0 (virtual zero pad);
reads before `p_base` are an invariant violation (assert). At α = 1, `p` is the exact complement of the
harmonic input reconstruction: `p = x − harmonic`.

**(b) Continuous grain rendering on the nominal output map** (existing grain geometry, source
`p` instead of `x`):

Constants from existing code: `TD_WIN = min(2·round(Fs/750), H)` (128 at 48 kHz, N ≥ 512),
`TD_HOP = TD_WIN/2` (64), `TD_OVL = TD_HOP`, `TD_SEARCH = TD_HOP` (64), `w_t = hann_periodic(TD_WIN)`.
Per slot `[o_j, o_{j+1})` (`o_next = o_j + out_step`, `Δs = Δs_j`, `x_left = in_nom − N/(2α_s)`,
`x_right = in_nom + in_step − N/(2α_s)` — the same content map as v1, **[DER]** from
`u = αx + N/2`):

```
hop_syn = max(1, round(TD_HOP · min(1, α_s)))          // same rule as existing render_td_grains
while grain_u < o_next:
    u_c   = grain_u + TD_HOP                            // grain synthesis centre
    x_c   = if u_c < o_next { x_left + (u_c − o_j)·(x_right − x_left)/Δs }
            else            { x_right + (u_c − o_next)/α_s }      // (only when a grain straddles)
    cand  = round(x_c) − TD_HOP
    δ     = 0 if first_grain else argmax_{|δ|≤TD_SEARCH} Σ_c Σ_{i<TD_OVL} p_c[cand+δ+i]·p_c[grain_x_prev + hop_syn + i]
            // ties → smaller |δ|, then smaller δ (existing rule)
    grain_x = cand + δ
    for i in 0..TD_WIN:
        (pl, pr) = sample_p(grain_x + i)
        ola_p_l[(grain_u+i) mod N] += pl·w_t[i]
        ola_p_r[(grain_u+i) mod N] += pr·w_t[i]
        norm_p[(grain_u+i) mod N] += w_t[i]             // channel L once
    grain_x_prev = grain_x; grain_u += hop_syn; first_grain = false
```

- `grain_u` is **continuous across slots and the whole stream** (starts at 0, no per-segment
  reset); `grain_x_prev` continuous too. Content follows the same per-slot linear map as v1,
  which is exact at slot boundaries to the sample and uses the same smoothed `α_s` snapshot as the
  harmonic frame of that slot → **both paths share one time map**.
- At α = 1 the WSOLA similarity search has its exact maximum at δ = 0 (identical samples), so the
  grains reproduce `p` at 1:1 (`u = x + N/2`); unity reconstruction is preserved.
- Similarity search is the existing `wsola_best_delta` reading `p`; it can be disabled with a
  constant `HPS_SEARCH = true/false` (plain short-frame OLA, δ = 0 — the published percussive
  path) if CPU is the binding constraint (§7).

**(c) Separate percussive output normalizer.** The grain weights `w_t` are linear Hann
(Σ = 1 at 50 % overlap; more when `hop_syn < TD_HOP` at α < 1), so `norm_p` is the COLA
normalizer of the percussive output, independent of the harmonic ring's `Σw²`.

### 5.7 Output combination: sum of two independently normalized paths

At finalization of output sample `n` (as soon as all harmonic frames and all grains covering `n`
are written — after slot `j`, `n < o_{j+1}` is final):

\[
y_c[n]=\underbrace{\frac{\mathrm{ola}_c[n]}{\max(\mathrm{norm}[n],10^{-4})}}_{\text{harmonic PV}}\ +\ \underbrace{\frac{\mathrm{ola\_p}_c[n]}{\max(\mathrm{norm\_p}[n],10^{-4})}}_{\text{percussive TD}},\qquad c\in\{L,R\}
\tag{10.11}
\]

(each term is 0 when its own norm is below 10⁻⁴), then all six ring slots (`ola_l, ola_r, norm,
ola_p_l, ola_p_r, norm_p`) are cleared. The result is pushed into the existing PV FIFO and goes
through the unchanged resampler.

**[DER] Why not the v1 merged normalizer.** v1 wrote PV frames and TD grains into one
`ola/norm` pair and divided by `norm + norm_td`; that is a crossfade normalizer valid only when the
two writers render the *same* signal. For complementary components `h + p = x`, dividing by
`norm + norm_td` would produce `(1.5·h + 1·p)/2.5 = 0.6h + 0.4p` at α = 1 — wrong level and
wrong timbre. Two separate normalized sums are required; at α = 1 they add to `x` exactly.

### 5.8 Remove the onset-triggered TD segments in `Hps` mode — evaluation and decision

**[DEC] Yes — removed entirely in `Hps` mode.** In `Hps`:
- no energy detector (`scan_detector` state is not used), no `td_active` / `td_pending` /
  `td_armed_after` / `td_t` / `td_hold`, no slot suppression, no `return_anchor`, no
  `in_hop_max` clamp, no `corr` deviation, no `smooth_params` hold;
- the harmonic PV synthesises **every** frame in order (`make_frame_pv`-like, no branch);
- the percussive grain renderer runs **continuously** (every slot).

Reasons:
1. v1's measured damage — `DISC` (18 flags; `35 vs 10`, `34 vs 22`, `7 vs 2` cells), extra onsets,
   onset recall — is dominated by the full-band WSOLA insertion and its resume anchor; the `Off`
   diagnostic isolates it (§3). Keeping the segment machinery in HPS would preserve the very
   mechanism it removes.
2. HPS has no "when": the mask allocates percussive energy per bin continuously, so a transient is
   already routed to the grain path without a detector deciding a 50–110 ms window. Detector
   thresholds would only re-create binary boundaries (clicks) between two renderings.
3. The harmonic path must be continuous so its phases propagate across transients with only the
   percussive bins absent; suppression + phase anchor is exactly what interrupted that.
4. Much simpler state: the v1 segment state machine (~12 fields, resume predicate, skipped-scan
   logic) disappears from the HPS path; legacy modes keep it untouched.

Legacy modes `Off`, `Freeze`, `TimeDomain` remain selectable (diagnostic A/B; existing tests
T17–T26 rely on them). They can be deleted only after a positive HPS listening verdict.

---

## 6. Exact semantics

### 6.1 Time map

Both paths emit content on the same map (input content `x`, pre-resampler output `u`, final output
`n`):

\[
u=\alpha x+\frac{N}{2},\qquad \alpha=\frac{r_p}{\beta},\qquad x=\frac{n\,r_p-N/2}{\alpha}=n\beta-\frac{N}{2\alpha}
\tag{10.12}
\]

- Harmonic frame at `a_j` is placed with window start `o_j`, synthesis centre `o_j + N/2`; with
  `o_j ≈ α·a_j` its content centroid maps to `α·a_j + N/2` ✔.
- Percussive grain centre `u_c` reads content `x_c` with `u_c = α·x_c + N/2` by construction of
  `x_left/x_right` (`x(u) = in_nom − N/(2α) + (u − o)/α`) ✔; both use the same slot snapshot.
- **Signal alignment delay** in output frames: `D_out = round(N / (2·r_s))` — unchanged from v1
  (`latency_output_frames()`). Media frames: `round(N·β/(2·r_s))` — unchanged
  (`latency_media_frames()`); existing tests pin these formulas.
- Mask lookahead does **not** move the time map; it only delays *when* frames can be computed.
- Optional new reporting helper for app position display: `position_latency_media_frames()` =
  `max(0, round(total_in − (out_emitted − N/2)/α_s))` — media frames pushed into the stage but not
  yet emitted; includes lookahead + alignment. Do not change the pinned `latency_*` methods.

### 6.2 Latency and lookahead (exact)

Definitions (all input/media frames unless noted):
- Harmonic path readiness for frame `j`: mask needs frame `j+ℓ_h` analysed → input available
  `≥ a_{j+ℓ_h} + N/2`; mask lookahead in input frames = `ℓ_h·Δa` beyond the window front
  (`N/2`); in output time `ℓ_h·H` (α ≥ 1) or `ℓ_h·α·H` (α < 1).
- Percussive path readiness for slot `j`: the grains read `p` up to
  \[
  x_{\max}(j)=x_{\text{right}}(j)+\frac{TD\_HOP}{\alpha_s}-TD\_HOP+TD\_SEARCH+TD\_WIN-1
  \tag{10.13}
  \]
  (grain centre `u_c ≤ o_next + TD_HOP`, read range `cand+δ+TD_WIN−1`). `p` is finalized through
  `a_{k+1} − N/2` after p-frame `k`; p-frame `k` needs mask ⇒ frame `k+ℓ_h` analysed. Synthesis
  of frame `j` therefore runs only when `p_finalized_upto > x_max(j)`, which pulls analysis
  `need_k(j) = max(0, ceil((x_max(j) + N/2)/Δa_j) − 1)` frames ahead of `j` (beyond `j` itself).
- `pump` stages and predicates:

```
state: frames_analysed A, frames_p_done P, frames_synthed S (A ≥ P ≥ S);
       p_finalized_upto Fp (exclusive input index: p valid for n < Fp);
       slot ring capacity Q = q_cap ≥ ℓ_h + 1 + max need_k;
       finishing limit a_limit = k_p + ℓ_h + 1 (§6.6 step 2)

analyse_next()  when  A − S < Q   AND  ( input available total_in ≥ a_A + N/2
                                        OR (finishing AND a_A − N/2 ≥ total_in
                                            AND A < a_limit) )
     → compute X/Y (or zeros for tail frames), schedule snapshot, store slot A, A += 1,
       smooth_params(Δs_A), advance ana_in_pos / ana_out_pos / a_prev / o_prev

process_p_next() when  P < A  AND  P + ℓ_h < A   AND  p FIFO room for (a_{P+1} − N/2 − front)
     → masks for frame P (median over slots/clamped indices), store M_h·|X| in slot P,
       IFFT(M_p·X) → p-OLA ring, finalize p through a_{P+1} − N/2 into FIFO, Fp = max(Fp, a_{P+1} − N/2),
       P += 1

synthesise_next() when  S < P  AND  Fp > x_max(S)   // slot S's own schedule snapshot
     → harmonic phase lock + IFFT + harmonic OLA ring at o_S;
       percussive grains for slot [o_S, o_{S+1}) reading p-FIFO;
       finalize output [out_emitted, o_{S+1}) with eq. (10.11) → PV FIFO; S += 1;
       prev_phi/prev_syn ← slot S; drop raw input before a_S − N/2; trim p FIFO to the
       earliest future grain read; trim output/p FIFOs as existing
```

- **Start delay** (input frames before the first output frame is emitted) = the smallest `X`
  such that frame 0 can be synthesised:
  `max(a_{ℓ_h} + N/2, a_{need_k(0) + ℓ_h} + N/2) = (ℓ_h + max(0, need_k(0)))·Δa + N/2`
  on the nominal frame grid `a_j ≈ j·Δa`. Table for **N = 2048, 48 kHz, ℓ_h = 4**
  (also showing ℓ_h = 2 and the synthesis-lag in output time `lead_frames × H`):

| α (r_p/β) | Δa | need_k | lead frames (ℓ_h+need_k) | start delay input (ℓ_h=4) | start ms | lead out ms | ℓ_h=2 start ms |
|---|---:|---:|---:|---:|---:|---:|---:|
| 0.50 (tempo 2.0, faster) | 512 | 0 | 4 | 3072 | 64.0 | 42.7 | 42.7 |
| 0.80 | 512 | 0 | 4 | 3072 | 64.0 | 42.7 | 42.7 |
| 1.00 | 512 | 1 | 5 | 3584 | 74.7 | 53.3 | 53.3 |
| 1.25 | 410 | 1 | 5 | 3072 | 64.0 | 53.3 | 46.9 |
| 2.00 (tempo 0.5, slower) | 256 | 3 | 7 | 2816 | 58.7 | 74.7 | 48.0 |
| 4.00 (pitch +12, tempo 0.5) | 128 | 8 | 12 | 2560 | 53.3 | 128.0 | 48.0 |

  N = 4096, ℓ_h = 4: start 101–149 ms, lead out up to 234.7 ms (α = 4) → parameter-change latency
  with the app's 85 ms ring approaches the 400 ms gate; keep auto N = 2048 (UI default) and treat
  N = 4096 as a quality option with a latency note (§12). Compare v1: start ≈ 32 ms, no mask
  lookahead.
- `max need_k` = 8 at N = 2048 (worst α ≈ 3.95); 7 at N = 4096; 13 at N = 256. Compute at `new()`
  and set `q_cap = HPS_LT + 1 + max_need_k` (15 at N = 2048 with a small margin, see §6.9).

### 6.3 Stereo

- Mask computed once from `Y = sqrt(|X_L|² + |X_R|²)`, applied identically to L and R.
  `H_L/H_R = P_L/P_R = X_L/X_R` per bin → inter-channel phase/level ratio preserved in both
  components, sum exact. No mid/side transform.
- Harmonic PV: existing shared-reference peak lock (`A^h_ref` peaks, reference channel by larger
  masked magnitude, `ψ_c = ψ_p + (φ_c − φ_{c*}(p))`) preserves L−R phase difference at every bin.
- Percussive grains: **one shared δ** for both channels (existing WSOLA score sums `L·L + R·R`);
  both channels read `p` at the same `grain_x` and write at the same `grain_u` → no L/R offset.
- Both paths use the same slot schedule → no harmonic/percussive timing offset.

### 6.4 Dynamic pitch / tempo

- `set_params` → targets; `r_s`, `α_s` one-pole smoothed (τ = 20 ms) once per analysed frame. The
  slot's schedule snapshot `(a, Δa, o, Δs, in_nom, in_step, out_step, α_s)` is recorded at analysis
  time and used for both paths of that slot (harmonic hop/phase math and grain content map), so a
  parameter step or ramp never separates the paths; the queued frames keep their own snapshot.
- Pitch step changes only the resampler step/anti-alias cutoff (continuous fractional read);
  tempo/pitch both change `α_s` for future slots. No mode switch at pitch ratio 1.0.
- Change latency = queued lead (`≤ 12` frames × H ≈ 128 ms at N = 2048, α = 4) + 20 ms smoothing +
  app output ring (~85 ms) < 400 ms gate ✓. Report in `--stats`/tests; flag the N = 4096 case.
- Re-applying identical params is a no-op.

### 6.5 Reset / seek / bypass

- Seek = caller-side `reset()` + feed from new position. No timestamps in the engine.
- `reset()` / `clear_data_state()` (HPS additions): `frames_analysed = frames_p_done = frames_synthed
  = 0`, clear all q-slot flags, `ana_in_pos = ana_out_pos = 0`, `a_prev = o_prev = 0`, clear
  `p_ola/p_norm`, `p_base/p_len/p_head`, `p_finalized_upto = 0`, `ola_p_*/norm_p`, `grain_u = 0`,
  `grain_x_prev = 0`, `first_grain = true`, mask scratch, `prev_phi/prev_syn`, `r_s/α_s = targets`,
  existing PV/resampler/FIFO state. **Bit-identical to a fresh engine** with same config/params
  (H9).
- Bypass unchanged: neutral params + `auto_bypass` (or manual `--bypass`) copy input bit-exactly
  with zero latency; transition discards in-flight state (documented, as v1). With `auto_bypass`
  off at unity, HPS reconstructs input (H1).

### 6.6 Drain / EOF (exact algorithm)

`finish()` sets `finishing = true` (idempotent; push afterwards asserts). Then in `pump_hps`:

1. **Real frames**: continue `analyse_next()` while the next frame's window start
   `a_A − N/2 < total_in`. The first frame with `a_A − N/2 ≥ total_in` is `last_real + 1`.
2. **Tail frames (bounded)**: let `k_p` be the smallest frame index with
   `a_{k_p+1} − N/2 ≥ total_in` (the last p frame needed so `p` is complete through the last real
   sample), and set `a_limit = k_p + ℓ_h + 1` (its mask needs `ℓ_h` future neighbours). In
   finishing, `analyse_next()` runs until `frames_analysed == a_limit`, generating zero-spectrum
   schedule frames (no FFT; X = 0, Y = 0) for indices past `last_real`; then analysis stops and
   `process_p_next` / `synthesise_next` drain until `frames_p_done == frames_synthed == a_limit`.
   (Tail frames are at most ~`ℓ_h + 2` frames; the `A − S < q_cap` bound also holds.)
3. **Mask edge rule at EOF**: indices `> last_real` in the time median clamp to `last_real`
   (eq. 10.3) — the tail frames' zero spectra are not used for real frames' masks.
4. **Tail grains / output tail**: every slot, including the last, renders grains for
   `grain_u < o_next`; `sample_p` returns zeros for abs ≥ `total_in`. After the last frame
   `j_end` is synthesised, finalize output through `o_final = o_{j_end} + N` (harmonic OLA tail
   and grain tails); no new grains after `o_{j_end+1}` are started. Set `pv_end = o_final`,
   `rs_stop = o_final + 1.0`; existing finalize/resampler drain loop flushes PV FIFO and resampler
   as in v1; `finished` when `out_len == 0` and resampler position ≥ `rs_stop`.
5. Edge cases: zero-length input → zero output, `finished` immediately; input shorter than `N/2`
   → frame 0 exists, tail frames flush normally; a click in the last 5 ms is in frame(s) covering
   it; its percussive energy is reconstructed (p finalized through `total_in`) and rendered by the
   tail grains (H8).

### 6.7 Chunk invariance, determinism, no allocation

- Every decision is a function of frame index, schedule cursor, input samples (or zero tail), and
  parameter targets; `push`/`pull` only decide when `pump` runs. Chunk sizes do not affect frame
  boundaries, mask windows, grain positions, or wait conditions (`frame_ready` uses `total_in`
  thresholds that only delay work). → bit-identical output for any push/pull chunking (H9).
- Determinism: fixed arithmetic order, deterministic tie-breaks in median/WSOLA/peak selection, no
  time, randomness or capacity-dependent behaviour.
- No allocation after `new`: all HPS buffers allocated once with fixed capacities; `push`, `pull`,
  `set_params`, `reset`, `finish` do not allocate, lock, block, or print. Contract asserts only
  (odd buffer length, push after finish, ring invariants).

### 6.8 State and buffers (HPS additions; all in `StretchEngine::new`)

| Buffer | Size | Purpose |
|---|---|---|
| frame slots ring `q_cap` | `q_cap` slots × [L re/im, R re/im, Y] of `n_bins` f32 | pending complex spectra + combined magnitude; smallest `q_cap = ℓ_h + 1 + max_need_k` (15 at N=2048, ℓ_h=4) |
| slot metadata | `q_cap` × {a, o, Δa, Δs, in_nom, in_step, out_step, α_s, flags} | schedule snapshot captured at analysis time |
| mask scratch | `m_p`, `mag_h_l`, `mag_h_r`, `mag_h_ref` × `n_bins` f32 (+ DC/Nyq scalars) | masks and harmonic magnitudes for the frame being synthesised |
| `p_ola_l`, `p_ola_r`, `p_norm` | `[f32; N]` each | input-timeline percussive WOLA ring (eq. 10.9) |
| p FIFO `p_l`, `p_r` + `p_head/p_base/p_len/p_finalized_upto` | `p_cap` frames; `p_cap = 4·N + 2·H + 4·(TD_WIN+TD_SEARCH) + 512` (≈ 10 112 at N=2048, 19 328 at 4096) | finalized `p[n]` at absolute input indices |
| output percussive ring `ola_p_l`, `ola_p_r`, `norm_p` | `[f32; N]` each | linear-Hann grain OLA + COLA normalizer |
| grain state | `grain_u`, `grain_x_prev`, `first_grain` | continuous grain cursor across slots |
| counters | `frames_analysed`, `frames_p_done`, `frames_synthed`, `stats.hps_frames` | pipeline indices / stats |

Existing buffers reused: FFT, Hann `win`, `w_t`, `scratch_l/r`, `re/im`, harmonic `ola_l/ola_r/norm`,
resampler, PV FIFO, output FIFO.

**Capacities and bounds** (proof sketch, valid for N = 256…8192, rate 8–192 kHz, α ∈ [0.25, 4],
`TD_WIN = min(2·round(rate/750), H)`, `TD_SEARCH = TD_HOP`):
- `max_need_k = max over α of max(0, ceil((x_max + N/2)/Δa) − 1)`: computed in `new()` by scanning
  α ∈ [0.25, 4] on formula (10.13); values 8 (N=2048), 7 (4096), 13 (256); add 2 safety slots →
  `q_cap = ℓ_h + 3 + max_need_k` (15 at N=2048, 14 at 4096).
- **Raw input ring**: needed retention = oldest pending frame window start `a_S − N/2` to
  `total_in` (push chunk ≤ `MAX_CHUNK_FRAMES`), so
  `in_cap = max(old_cap, MAX_CHUNK_FRAMES + q_cap·H + N + 64)` (16 960 at N=2048 vs v1 16 448);
  `sample_abs` unchanged.
- **p FIFO**: retention = `a_{P+1} − N/2` (finalized front) minus earliest future grain read
  `x_left_next − TD_HOP − TD_SEARCH`: bounded by
  `(q_cap − ℓ_h)·H + N/2 − in_step + N/(2α) + TD_HOP + TD_SEARCH ≤ 9·512 + 1024 − 512 + 4096 + 192 = 9 408`
  at N=2048, α=0.25 < `p_cap` 10 112 ✔; N=256 worst ≈ 1 888 < 1 920 ✔.
- **Output ring** `ola_p` length N: writers reach at most `grain_u + TD_WIN ≤ o_next + TD_WIN`;
  finalizer frontier is `o_next`; lag `< TD_WIN ≤ H ≤ N/4` ✔ (same invariant as v1).
- **p OLA ring** length N: writes span `[s_j, s_j+N)` with `s_j = a_j − N/2`; finalizer frontier
  `s_{j+1}`; lag `N − Δa < N` ✔.
- **PV FIFO / output FIFO**: per-slot finalized count `o_{j+1} − o_j ≤ H`, same as v1.

### 6.9 Pseudocode (complete HPS flow for the implementing agent)

```
fn pump_hps(&mut self) {
    if self.bypassed || self.finished { return; }
    loop {
        let mut did = false;
        while self.hps_can_analyse() { self.hps_analyse_next(); did = true; }
        while self.hps_can_process_p() { self.hps_process_p_next(); did = true; }
        while self.hps_can_synthesise() { self.hps_synthesise_next(); did = true; }
        if !did { break; }
    }
    if self.finishing { self.hps_finish_tail(); }   // steps 1-4 of §6.6, then finalize/resampler drain
    self.run_resampler();
    self.check_finished();
}

hps_can_analyse:  A − S < q_cap && (total_in >= a_next + N/2 || (finishing && a_next − N/2 >= total_in))
hps_analyse_next:
    compute schedule for idx A (first: a=0,o=0; else a = max(a_prev+1, round(ana_in_pos)),
      o = round(ana_out_pos), Δa = a − a_prev, Δs = max(1, o − o_prev));
    if !finishing || a − N/2 < total_in { windowed forward FFT L,R; phi=atan2; Y } else { zeros }
    store slot A: X re/im, Y, schedule; A += 1; advance cursors, prev a/o; smooth_params(Δs);

hps_can_process_p: P < A && P + ℓ_h < A && p_fifo_room >= need(a_{P+1} − N/2 − front)
hps_process_p_next:
    masks for frame P (eq. 10.3–10.5; time index clamped to [0, last_real], freq clamped)
    store mag_h_l/r/ref = M_h·|X| (and masked DC/Nyq) in slot P
    build full conjugate-symmetric spectrum M_p·X per channel; inverse FFT;
    for i in 0..N where s+i >= 0: p_ola[(s+i)%N] += w[i]*frame[i]; p_norm += w[i]^2 (L only)
    finalize p samples [Fp, a_{next} − N/2) via eq. (10.10) into p FIFO; Fp = a_{next} − N/2
    P += 1

hps_can_synthesise: S < P && Fp > x_max(slot S)   // x_max from eq. (10.13) and slot S's α_s/schedule
hps_synthesise_next:
    (load slot S: X original phases, mag_h*, schedule)
    if S == 0: syn = phi else phase_lock(Δa_S, Δs_S, β=1) using mag_h_ref peaks and original phi
    synth harmonic frame (masked magnitudes) → ola_l/ola_r/norm at o_S
    render percussive grains for [o_S, o_{S+1}) from sample_p into ola_p_*/norm_p (§5.6b)
    for n in out_emitted .. o_{S+1}: out = ola_h/norm_h + ola_p/norm_p (eq. 10.11) → PV FIFO; clear rings
    prev_phi ← slot phi; prev_syn ← syn; drop_input_before(a_S − N/2);
    trim p FIFO to earliest next grain read; S += 1; stats.hps_frames += 1
```

---

## 7. CPU and memory impact

Measured reference (diverse run): v1 `rtf_cpu` mean **0.025** (max 0.033), R3 **0.092**; peak RSS
v1 18.9 MB, R3 34.5 MB.

| Change | Estimated cost **[EST]** | Basis |
|---|---|---|
| FFTs per frame | 4 → 6 (2 forward + 2 harmonic inverse + 2 percussive inverse) | +50 % of the FFT share (~50–60 % of v1) → +25–30 % total |
| Median masks (time 9 + freq 17 per bin, naive selection) | ~100 k comparisons/frame | ~10–20 % of per-frame cost |
| Continuous percussive OLA writes | 750 grains/s × 128 × 2 samples = 0.19 M writes/s | negligible |
| Continuous WSOLA search on `p` (if `HPS_SEARCH=true`) | 750 grains/s × 129 × 64 × 2 ch ≈ 12.4 M MAC/s with ring reads | 0.02–0.06 rtf; the dominant uncertainty |
| **Total expected** | **rtf ≈ 0.04–0.06 (search off)**, **0.07–0.10 (search on)** | to be measured (H12); R3 = 0.092 |

Recommendation: first slice reuses the existing WSOLA search (`HPS_SEARCH = true`) because it is
the existing grain kernel and helps align leaked tonal residue; expose the constant and measure in
H12. If `rtf_wall > 0.25` at any tested cell or the CPU flag fires, set `HPS_SEARCH = false`
(plain short-frame OLA, the published percussive method). Worst-case CPU is at α < 1 (more frames
per output second: 3× at α = 0.33) — include that cell in H12.

Memory (added, resident; computed at N = 2048, ℓ_h = 4, q_cap = 15): frame slots ring ≈ 308 KB
(15 × [4×1025 f32 complex + 1×1025 Y]), mask scratch ≈ 16 KB, p OLA ring 24 KB, p FIFO ≈ 81 KB,
percussive output ring 24 KB → **≈ 453 KB** (+ ~920 KB at N = 4096). Peak RSS impact < 2 MB.
`peak_rss_mb` should stay ≈ 19–20 MB (v1 18.9; R3 34.5).

---

## 8. Smallest vertical slice (one worker pass)

**Must land** (in order, all in `crates/soundapp-stretch`; no other crate/script edits in the
implementation pass unless the task says so):

1. `TransientMode::Hps` variant + CLI `--transients hps` (+ `--stats` prints `mode=hps`).
2. Frame pipeline: analysis queue slots with schedule snapshot (analyse cursor run ahead), mask
   stage, synthesis stage; `hps_can_*` predicates; `q_cap`/capacity computation in `new`.
3. Masks: eq. (10.3)–(10.5), `HPS_LT = 4`, `HPS_LF = 8`, γ = 1, edge-clamp rules, denominator
   guard, deterministic small-array medians.
4. Harmonic path: existing `phase_lock`/`synth_channel` generalised to masked magnitudes + original
   phases; every frame synthesised in order; no detector/freeze/suppression in Hps.
5. Percussive path: masked ISTFT into `p_ola/p_norm` → p FIFO (skip negative indices); continuous
   grain renderer (existing geometry/hop/content map/WSOLA, source `sample_p`) into `ola_p/norm_p`.
6. Finalize: `y = ola_h/norm_h + ola_p/norm_p` into PV FIFO; resampler untouched.
7. `finish_tail` / EOF per §6.6; `clear_data_state` additions; raw-input retention and p-FIFO
   trims; buffer bounds asserts.
8. Tests: new `tests/pv_hps.rs` (H1–H12 below, at least H1–H9, H11); extend `tests/no_alloc.rs`
   and chunk-invariance input with HPS + transients; existing suite must pass unchanged.
9. `--stats`: append `hps_frames=<n>` (existing fields/format kept).

**Acceptable cut if the pass runs long** (in this order):
- `HPS_SEARCH = false` (plain Hann OLA on `p`) — one constant, published baseline; H3/H5/H6 still
  must pass.
- Naive median selection (no sliding median optimisation).
- `position_latency_media_frames()` optional helper deferred; do not change `latency_*`.
**Never cut**: complementary masks, separate harmonic/percussive normalizers, continuous harmonic
PV (no segment switching), p-FIFO/eof flush, chunk/reset/no-alloc tests.

**Explicitly not in this pass**: multi-resolution STFT, formant preservation, resampler-order
change, adaptive β, pruning legacy modes, SoundApp integration, `scripts/quality_lab/**` edits.

---

## 9. CLI variant and quality-lab integration

- CLI (`stretch-render`): `--transients <off|freeze|td|hps>` (invalid → exit 2); `hps` selects
  `TransientMode::Hps`. Everything else unchanged (`--pitch`, `--tempo`, `--fft`, `--chunk`,
  `--raw`, `--exact`, `--stats`). `--stats` prints `mode=hps` and adds `hps_frames=<n>`.
- Default mode stays `TimeDomain` until a positive listening verdict, so v1 stays reproducible for
  A/B. (After HPS wins, consider making `Hps` the default and pruning legacy modes.)
- Lab (config-only, no lab code edits): add a `cand_pv_hps` entry to
  `scripts/quality_lab/systems.json` identical to `cand_pv_v0` with
  `"command": ["{cand_exe}", "--in", "{in}", "--out", "{out}", "--pitch", "{pitch}", "--tempo", "{tempo}", "--transients", "hps"]`.
  Run:
  ```
  python scripts\quality_lab\lab.py run --profile diverse --systems base_r3,cand_pv_hps
  ```
  Compare against `20261219-090559_diverse_dc7b48` (R3/td) and `20261219-diag-off` (Off) using
  `lab.py analyze`; build a blind bundle with the synchronized switching format and a null control.

---

## 10. Tests (new `tests/pv_hps.rs`, continuing the project helper style)

All tests use `Config::new(48_000)` with `auto_bypass = false` where reconstruction is measured;
`mode_engine(rate, fft, params, TransientMode::Hps)` helper as in `pv_transients.rs`. Thresholds
are project conventions for this prototype, not standards.

| ID | Test | Stimulus / params | Measurement and gate | Exposes |
|---|---|---|---|---|
| H1 | `h1_unity_reconstruction` | 1.5 s: 440 Hz + 660 Hz + click train (5 Hz) + low noise; pitch 0, tempo 1; Hps vs Off | `exact_trim(raw, latency_output_frames(), L)`: SNR vs input **> 42 dB**; RMS within ±0.5 dB; finite; Off also > 42 dB | complementary masks; separate normalizers (merged normalizer loses ~4 dB and tilts timbre); grain identity δ=0 at α=1 |
| H2 | `h2_paths_aligned` | 440 Hz tone starting at 0.3 s with 2 ms attack + single click at the same sample; β ∈ {0.8, 1.25}, pitch 0 | onset time of bandpassed 400–480 Hz energy vs broadband click onset in output: `|Δt| ≤ 1.5 ms`, both within ±1.5 ms of `t/β + lag`; click smear ≤ 4 ms; tone level 20–80 ms after onset ±1 dB | harmonic-grain time-map misalignment (flam between PV and TD); slot snapshot errors |
| H3 | `h3_transients_click_train` | existing 10-click impulse train and 2 ms-decay click train; Hps; β ∈ {0.5, 1.5}, pitch 0; N ∈ {2048, 4096} | `td_smear`: span ≤ 4.0 ms, pre ≤ 1.5 ms, centre err ≤ 1.5 ms, count == 10, echoes == 0; exact length | transient routing into percussive path; mask all-or-nothing failures; N independence |
| H4 | `h4_tonal_bleed_steady_tone` | pure 440 Hz and 3-partial harmonic complex (no transient), β ∈ {0.8, 1.25}; Hps vs Off | dominant freq ±2 cents; THD+N(Hps) ≤ THD+N(Off) + 3 dB; envelope AM (20–200 Hz modulation) RMS Hps ≤ Off + 1.0 dB; no sidebands > −45 dBc at grain rate | WSOLA tonal bleed / warble from mask leakage on sustained tones |
| H5 | `h5_tonal_bleed_dense_harmony_attack` | (a) dense harmonic chord (6–8 partials 40–80 Hz apart) with 5 ms attack; (b) sustained chord with 4 Hz 10 % AM; β ∈ {0.75, 1.25}; Hps vs Off | sustained portion spurs THD+N ≤ Off + 3 dB; AM depth ≤ Off + 1.0 dB; note onset at expected time ±2 ms; onset-flux peaks in 100 ms after attack ≤ input peaks + 1 | dense harmonics leaking into percussive path (frequency median picks neighbouring partials); attack handling |
| H6 | `h6_tone_plus_click_bed_continuity` | 440 + 880 Hz bed, clicks every 200 ms, β ∈ {0.5, 1.25}; Hps | bed narrowband amplitude dip within ±10 ms of click ≤ 1.5 dB; bed frequency ±2 cents; click smear/echo gates as H3; RMS ±0.5 dB | mask routing/compensation; transient removal from harmonic path; alignment |
| H7 | `h7_stereo` | hard-panned L clicks / R clicks; correlated stereo tone; anti-phase 440 Hz; Hps β = 0.5, pitch +5 | hard pan: L/R click onset sample difference ≤ 1, silent channel peak < −60 dBFS; anti-phase mono sum < −30 dBFS relative; `lr_corr`/`ms_ratio` within 0.5 dB of input; `lr_lag` = 0 | per-channel mask divergence; separate grain offsets; stereo image shift |
| H8 | `h8_eof_drain` | clicks at end−150 ms, end−20 ms, end−2 ms; tone ending at last sample; pure silence; β ∈ {0.5, 1.25}; Hps | after finish/drain: energy near each expected click output position within 6 dB of input click energy (final click present); exact length ±1; `finish()` twice / `pull()` until 0 idempotent; `is_finished()`; silence → zeros; finite | pending queue / p-FIFO tail flush; mask edge clamp at EOF; `finish_tail`; p zero-pad reads |
| H9 | `h9_chunk_reset_noalloc` | Hps mixed tone+clicks+noise; chunks {64, 333, 2048, 8192} × pulls {17, 1024}; reset mid-stream after a click; allocator counter test | bit-identical outputs across all chunkings; reset output equals fresh instance; **0 allocations** across push/pull/set_params/reset/finish | chunk-dependent lookahead/queue logic; state leaks; allocations in new buffers |
| H10 | `h10_dynamic_params` | tone+clicks; pitch step 0→+7→−7 st and tempo step 0.8→1.25→0.8 mid-stream; Hps | finite; no sample jump > 1.5× input max delta at steps; click after each step within ±2 ms of expected; tone frequency within ±3 cents after 100 ms; no drift | schedule snapshot across queued frames; path alignment during smoothing |
| H11 | `h11_silence_and_zero_denominator` | 500 ms digital silence then tone; all-silence stream; DC 0.5; Hps | finite; silence region output = 0; no NaN/Inf; mask `0/0` guard; norm guards | median/mask edge cases; normalizer guards |
| H12 | `h12_latency_and_perf` | impulse at frame 10 000, β=1 pitch 0 N=2048 (latency); 10 s stereo noise+clicks at β ∈ {0.5, 1, 2}, pitch {0, +7} (perf, release) | impulse peak at `T0 + latency_output_frames()` ±2; `latency_output_frames() == 1024`, `latency_media_frames()` unchanged; report `rtf_wall`/`rtf_cpu` (gate `rtf_wall ≤ 0.25`, record; compare Off/R3) | time-map/latency reporting; CPU regression from continuous grains/medians |

Existing tests to update: `t7_click_train_transient_modes` loop includes `Hps` (asserts smear gates);
`no_alloc.rs` and chunk-invariance inputs include clicks so `hps` runs real grains; `cli.rs` covers
`--transients hps` and `mode=hps`.

---

## 11. Metrics and listening gate for v2

1. Build + `cargo test -p soundapp-stretch --release` (all old + new tests).
2. Render `diverse` with `cand_pv_hps`; `lab.py analyze`; compare with the R3/v1 run and the Off
   diagnostic run. **Directional expectations (not hard gates):**
   - `DISC` flags ≤ Off's 6 (far below td's 18); `DRIFT` ≤ 2; `EDGE` ≤ 2 (td 3); no `LEN`/level
     regressions;
   - `EXTRA_ONSET` flags ≤ Off's 12 / td's 13; `onset_recall` mean ≥ Off 0.791 (target ≈ R3 0.825);
   - `FORMANT_CENTROID` flags should not exceed Off's 20; if it increases beyond ~20, the extra
     short-grain path is adding spectral-envelope damage → inspect H4/H5 and mask γ;
   - `ALIGN_LOW` ≤ ~33; `lr_corr`/`mono_loss` within 0.02 / 0.5 dB of R3; CPU/RSS recorded.
3. If metrics show no regression and the slice is intact, build a synchronized blind bundle
   (HPS vs R3, 7+ cells, null control, loudness-matched) and let the owner listen. The listening
   verdict is the acceptance gate; metrics only localise faults.
4. If the listening verdict still rejects HPS, do not tune thresholds; decide between the next
   bounded lever (formant/envelope handling; multi-resolution harmonic PV) and keeping R3.

---

## 12. Risks and mitigations

| Risk | Why | Exposure / mitigation |
|---|---|---|
| **HPS does not cure the residual core-PV artifacts** | Off (pure PV) still has 35 flagged cells: `FORMANT_CENTROID` 20, `EXTRA_ONSET` 12, speech edge; the harmonic path in HPS is the same single-resolution PV+IPL | Set expectation in the plan and in §3; HPS is one bounded candidate, not a guaranteed replacement; follow-up levers are formant/envelope handling or multi-resolution/phase-lock quality, or keep R3 |
| **WSOLA tonal bleed / warble** | Soft masks leak harmonic energy (dense partials where the frequency median picks up neighbours; attacks; vibrato) into the percussive path, where 2.7 ms grains modulate it | H4/H5/H6; soft ratio mask, ℓ_p/ℓ_h tuning or γ sharpening; reuse WSOLA search (`HPS_SEARCH`); plain-Ola fallback |
| **Ambience / noise material** | Stationary noise splits roughly randomly between the paths; short grains on noise may sound grainy vs PV; the ambience cell was already rejected in v1 | Test on `div_atmo_marienplatz`; compare HPS vs Off metrics and spot-listen; if worse than Off, consider gating the percussive path by mask confidence or falling back to PV on sustained noise |
| **Path misalignment / flam** | Harmonic PV maps `a_m → o_m + N/2`, grains map `u_c → x_c`; if the slot snapshot or `x_left/x_right` formulas drift, a click lands twice | H2/H6; both paths read one schedule snapshot; exact formulas §6.1; assert p readiness |
| **Lookahead / change latency** | Start delay 53–75 ms (v1 32 ms); synthesis lag ≤ 128 ms output at α = 4; N = 4096 up to 235 ms output | Table §6.2; default N = 2048; gate remains < 400 ms; `position_latency_media_frames` for display; H12 |
| **CPU** | 6 FFTs/frame + medians + continuous grains/WSOLA (rtf ≈ 0.04–0.10 **[EST]** vs v1 0.025, R3 0.092) | H12; `HPS_SEARCH=false` cut; coarse quantisation of model if needed; worst case α < 1 |
| **EOF / tail bugs** | Pending queue + p-FIFO + tail grains flush is new and state-heavy | H8; explicit §6.6 algorithm; H11 zero-denominator; assert invariants |
| **Complexity / time** | New pipeline ≈ 450–550 lines + tests; two paths + queue | Bounded slice §8; legacy modes untouched; cut line; one worker pass with explicit prohibitions |
| **Mask parameters** | `ℓ_h = 4`, `ℓ_p = 8`, γ = 1 are initial engineering values, not copied constants | Tune only against H4/H5/H6 and listening; document final values |

---

## 13. Out of scope for this pass

- Multi-resolution STFT, adaptive/scaled phase locking, kick/low-band handling, formant
  preservation, resampler-order optimisation, noise-model resynthesis, neural methods.
- Removing or changing legacy modes (`Off`, `Freeze`, `TimeDomain`), the lab scripts
  (`scripts/quality_lab/**`), `systems.json` (config-only follow-up), SoundApp `PitchStage`
  adapter/integration, and threshold tuning of the old detector.
- Any edit outside this new plan file.

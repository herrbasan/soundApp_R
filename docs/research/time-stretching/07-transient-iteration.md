# Transient Iteration (07): replace the long-window transient footprint with a short-grain time-domain segment

Status: design proposal, 2026-12-19. No code changed. Clean room: no Rubber Band source was read.
Evidence labels: **[PUB]** published, **[DER]** derivation here, **[EST]** estimate (to measure),
**[DEC]** design decision. Numbers are from the measured run
`target/quality-lab/runs/20261219-062800_iter_307f2c` (candidate `cand_pv_v0` = current
`stretch-render.exe`, freeze on, auto FFT 2048 @ 48 kHz) unless labelled otherwise, plus the
FFT/freeze sweep supplied with the brief.

---

## 1. Decision

**[DEC] Pick (a): a short-grain time-domain OLA segment (WSOLA-aligned) that replaces the phase
vocoder over the exact input interval the PV cannot render without contamination.**

- The segment is **not** a 1:1 insert and **not** a freeze. It renders the *same nominal time map*
  `u = α·x + N/2` as the PV, at the nominal stretch ratio `α = r_p / β`, using Hann grains of
  `N_t = 128` samples (2.67 ms @ 48 kHz) at 50 % overlap with a waveform-similarity search.
- The PV suppresses every frame whose analysis window touches the transient, and resumes on the
  nominal grid with a phase anchor taken from the last suppressed centre (one extra analysis FFT,
  no reset frame). `in_pos`/`out_pos` never deviate, `corr` stays ~0, duration and latency are
  unchanged.
- Two-axis A/B switch: `TransientMode { Off, Freeze, TimeDomain }`, CLI
  `--transients off|freeze|td` (default `td`), `--no-freeze` kept as an alias for `off`.
- One implementation pass is credible (≈ 300 lines in `lib.rs` + a small detector + tests). If the
  pass has to be cut, the only acceptable split is *inside* it (grain similarity search behind
  `td_similarity` so the click tests can go green with `S = 0` first); the vertical slice is
  audible on music with or without the search.

Rejected for this pass: (b) HPS hybrid and (c) dual/multi-resolution STFT (§3).

---

## 2. What the measurements say (root cause, not a threshold problem)

### 2.1 Impulse smear is set by `N / β`, not by the transient freeze

Model **[DER]**: a frame centred at `a` emits its windowed copy of an impulse at input `T` at
output position

```
u = o + n = α·a + (T − a + N/2) = (α − 1)·a + T + N/2          (o = α·a, n = T − a + N/2)
```

Contaminated frames are those with `a ∈ (T − N/2, T + N/2)`; their copies land at
`u_T ± (α − 1)·N/2` (`u_T = α·T + N/2`) and each copy is Hann-supported over `±N/2`. Total support
width `≈ α·N` u-samples `= N/β` output frames. The freeze touches exactly **one** frame's phases
and cannot remove the other `≈ 4α − 1` contaminated frames.

| N (48 kHz) | model `N/β` @ β=0.5 | measured freeze ON | ratio | measured freeze OFF | ratio |
|---|---:|---:|---:|---:|---:|
| 512  | 21.3 ms | 17.0 ms | 0.80 | 9.2 ms   | 0.43 |
| 1024 | 42.7 ms | 32.6 ms | 0.76 | 34.7 ms  | 0.81 |
| 2048 | 85.3 ms | 62.9 ms | 0.74 | 77.3 ms  | 0.91 |
| 4096 | 170.7 ms| 117.8 ms| 0.69 | 145.4 ms | 0.85 |
| R3   | —       | 1–4 ms   | —    | —        | —    |

The measured −26 dB envelope span sits at `0.7–0.9 × N/β` — the model fits with one free constant.
Consequences:

- No FFT size reaches the R3 band: `N = 256` (not in the sweep) predicts `≈ 8 ms`; `N = 512`
  measures 9.2–17.0 ms; and small `N` costs the only metrics where the candidate is clearly
  better than R3 (sine THD −91 dB vs R3 −29…−55 dB; zero length error; 0 ms lag).
- The freeze is not neutral: at N ≤ 512 it is *worse* than no freeze (17.0 vs 9.2 ms), and its
  phase-reset frame (`ψ = φ`, a raw 1:1 slice of `N` input samples emitted over `N` output samples
  inside a 1/α-rate stream) creates splices. Measured in the same run:

| cell | metric | cand | R3 |
|---|---|---:|---:|
| `syn_clicks_250 p−7 t1.00` | `disc_events` | 7783 | 588 |
| `syn_clicks_250 p+0 t1.25` | `disc_events` | 3833 | 1628 |
| `syn_clicks_250 p+5 t1.00` | `disc_events` | 3318 | 1101 |
| `syn_clicks_250 p+0 t0.80` | `disc_events` | 5133 | 2577 |
| `syn_clicks_250 p−7 t1.00` | `rms_vs_src_db` / `lufs_delta` | −4.02 / −4.19 | −1.25 / −1.18 |
| `syn_clicks_250 p+5 t1.00` | `click_smear_ms` | 6 | 2 |
| `syn_hardpan p+0 t1.25` | `lr_lag_samples` | 245 | 25 |
| `mus_local_again p+0 t0.50` | `extra_onset_rate` | 0.509 | 0.352 |
| `mus_local_again p+5 t1.00` | `drift_ms_per_s` | −0.78 | 0 (flag) |

  The −4 dB level loss at `p−7 t1.00` (`α = 0.667 < 1`) is the freeze's `corr < 0` stall: the
  clamp `a_try ≥ a_prev + 1` lets the analysis cursor advance 1 sample per frame while `in_pos`
  advances `H`, so windows stop covering the input.

### 2.2 What a fix must and must not touch

- **Must**: shrink the transient's output footprint from `N/β` to the grain-scale band (`≤ 4 ms`
  at every N), without moving transients off the time map and without inserting phase-reset /
  hop-jump discontinuities.
- **Must not**: touch steady-state behaviour (sine THD/spur, length, lag, stereo IPD at β=1).
- **Must preserve**: chunk invariance (T12), zero allocation (T13), reset determinism (T10),
  drain idempotence (T11), latency formulas (T9).

---

## 3. Options evaluated

### (a) Short time-domain OLA transient segment crossfaded with the existing PV — **chosen**

Two variants were worked out to the equations before choosing:

- **(a1) TD segment over the nominal time map (chosen).** PV frames whose window touches `T` are
  suppressed; the u-interval they would have covered is rendered by a short-grain (128-sample
  Hann, 50 % overlap) WSOLA stretch of the raw input at the nominal `α`. The segment and the PV
  agree on the time map at both ends by construction (content at `u = o` is
  `x = (o − N/2)/α = in_pos(o) − N/(2α)`), so `in_pos`/`out_pos`/`corr`/latency/duration are
  untouched. Cost: the segment is long — the contaminated footprint is `≈ N + 2H` input samples
  stretched to `α·(N + 2H)` u-samples (≈ 75–110 ms at N=2048, β=0.5; ≈ 150–215 ms at N=4096)
  because it must also cover the pre/post context where PV frames still overlapped `T`. Those
  context stretches are rendered by WSOLA, whose own artifacts (slight doubling/warble on
  sustained content) are bounded by the similarity search and by fading into the PV tail.
- **(a2) 1:1 raw strip spliced at the mapped position (rejected).** This is the "cut out and
  reinsert" pattern. Derivation: the last clean PV frame (`a + N/2 ≤ T`) ends its synthesis window
  at `u_clean = u_T − N(α−1)/2`; its content front has already reached input
  `x = T − N(α−1)/(2α)`. A 1:1 strip starting at the next frame boundary `o_first` therefore
  either (i) keeps content continuity — the transient lands early by
  `ε = N(α−1)²/(2α)` (N/4 = 10.7 ms at N=2048,α=2; 21 ms at N=4096; 22 ms at N=2048,α=2.67),
  or (ii) keeps timing — raw content starts `ε` behind the PV's content and the crossfade blends
  two copies of the pre-transient audio offset by `ε` (a flam/echo). Either way the 1:1 segment
  consumes `L` input for `L` u-frames instead of `L/α`, injecting a `corr = L(1−1/α)` debt that
  warps the following `τ = 0.15 s` of music and leaves the transient misaligned relative to the
  bed by 10–27 ms. Rejected on timing/alignment grounds.
- **(a3) overlay after the resampler (rejected).** Would need its own pitch resampler to stay
  pitch-consistent, duplicates the resampler state, and cannot remove the PV's own smeared
  content without ducking it — the same suppression problem plus duplicated pitch handling.
- **(a4) post-finalisation duck + add (rejected).** Multiplies PV output by a window and adds raw
  transient; leaves the PV's pre-echo outside the window and still needs a content splice at both
  edges.

### (b) Harmonic/percussive median separation with a separate time-domain percussive path — **rejected for this pass**

- Median filters need `ℓ_h` future magnitude frames (`01` Eq. 10). At N=2048, H=512, `ℓ_h = 4`
  adds `4·H = 2048` frames = 42.7 ms of lookahead on top of the 21.3 ms alignment delay — the
  42.7 ms total budget is already consumed before synthesis.
- Needs a second STFT, two masks, two synthesis paths and latency equalisation between them; the
  percussive path is itself a short-frame time-domain stretcher (the same kernel as (a1)) so (b)
  is strictly (a1) plus a full separation stage.
- Binary/soft masks leak transient energy into the harmonic mask (`01` §4.4, §6: "separation
  bleed"), so the PV smear is reduced, not removed, and the residual is set by the mask, not the
  grain.
- Estimate: 4–8× the code and 2× the state of (a1). Fails "audible music candidate quickly".
- (a1)'s grain renderer is the reusable kernel if HPS is ever built.

### (c) Dual / multi-resolution STFT — **rejected for this pass**

- Ceiling from the sweep: even a *dedicated short-window PV* at N=512 with freeze measures 17.0 ms
  (9.2 ms without); it cannot reach the 1–4 ms band. The low band would keep the long window, so
  kick/bass smear (`N_low/β`) is untouched.
- Two chains mean two OLA rings, two phase states, a magnitude band split that must be consistent
  at the crossover, and latency equalisation `N_low/2 − N_high/2` between the bands; the
  "adaptive magnitude-only correction" family (`01` §5, S19) needs the long-window PV anyway and
  leaves its transient smear in the magnitude.
- Highest state and CPU growth of the three, for a transient gain still bounded below ~10 ms.

---

## 4. Specification of (a1): TD segment path

All symbols follow `crates/soundapp-stretch/src/lib.rs`: `n = N`, `h = H = N/4`, `alpha_s`
(smoothed `α = r_p/β`), `in_pos`, `out_pos`, `corr`, `a_prev`, `o_prev`, `out_emitted`,
`in_hop_max = 1.5·H`, and the same `finalize_pv_until` / `pv_*` FIFO / `Resampler` chain.
The segment is written into the **u-stream** (PV output), before the resampler, so pitch shifting
(`r_s`), stereo and the output FIFO are untouched.

### 4.1 Constants (all derived in `new`, stored in the struct)

| Name | Value | Purpose |
|---|---|---|
| `TD_WIN` | `2·round(rate / 750)` samples (48 kHz → 128, 2.67 ms; 44.1 kHz → 118) | Hann grain length |
| `TD_HOP` | `TD_WIN / 2` (48 kHz → 64) | synthesis hop, 50 % overlap |
| `TD_OVL` | `TD_WIN − TD_HOP` = `TD_HOP` | WSOLA overlap length |
| `TD_SEARCH` | `max(8, round(rate / 750))` = `TD_HOP` (1.3 ms; config `td_search` may widen to `2·TD_HOP`) | ± search range in input samples |
| `TD_HOLD` | `H` (10.7 ms @ N=2048) | how far past `T*` the transient body is kept out of the PV |
| `DET_BLOCK` | `max(8, rate / 3000)` (48 kHz → 16, 0.33 ms) | energy block |
| `DET_TAU` | 20 ms EMA time constant → `γ_s = 1 − exp(−DET_BLOCK/(0.020·rate))` | slow envelope |
| `DET_ON` | `8.0` (9 dB over `ema_slow`) | onset ratio |
| `DET_FLOOR` | mean-square `1e-5` per block (≈ −50 dBFS RMS) | silence guard |
| `DET_RANGE` | `H` | ignore new detections for `H` input samples after `T*` |

`TD_WIN` also needs `TD_WIN ≤ H` for every allowed `N` at 192 kHz: `rate/750 = 256`, `TD_WIN =
512` > `H = 64` at N=256. Clamp in `new`: `TD_WIN = min(2·round(rate/750), h)`, `TD_HOP =
TD_WIN/2` (at 192 kHz/N=256 → 64/32). No other configuration constraint.

### 4.2 Streaming transient detector (input-domain, bounded, chunk-invariant)

State: `det_scan: i64` (next unprocessed block index), `det_ema: f32`, `det_pending: i64`
(`i64::MIN` = none), `det_armed_after: i64`.

- Blocks are absolute input indices `[b·DET_BLOCK, (b+1)·DET_BLOCK)`. For each block whose **end**
  `≤ a_try + N/2` (the frame's window front — already guaranteed available by `frame_ready`),
  compute `e_b = Σ (L² + R²)`; `mean = e_b / DET_BLOCK`.
- Always update `det_ema += γ_s·(mean − det_ema)` (on the first block `det_ema = mean`).
- Fire if `mean > DET_ON·det_ema` **and** `mean > DET_FLOOR` **and** block start `≥ det_armed_after`
  **and** `det_pending == i64::MIN`. On fire: `det_pending = block_start`; `det_armed_after =
  block_start + DET_RANGE`.
- Scan happens only when the frame loop reaches a slot decision (never in `push`/`pull` directly),
  so scanning positions depend only on `a_try` and the parameters — identical for any push/pull
  chunking. No extra lookahead, no extra latency: the window front is already inside the
  `frame_ready` guarantee (`total_in ≥ a_prev + in_hop_max + N/2 + 1 ≥ a_try + N/2`).

The thresholds are coarse and not the mechanism; they decide *when*, the segment decides *what*.

### 4.3 Trigger

At the top of `make_frame`, after `a_try` is computed (for `frame_idx > 0`, `!first`), and only
when `cfg.transient_mode == TimeDomain`:

```
if det_pending != MIN and a_try + N/2 > det_pending:      // this window contains the onset
    td_active = true; td_t = det_pending;                 // strip starts at THIS slot
    det_pending = MIN;
    stats.onsets_detected += 1; stats.td_segments += 1;
```

While `td_active`, every slot is suppressed while its window still touches the held region:

```
td_last_slot  ⇔  a_try − N/2 >= td_t + TD_HOLD + in_hop_max      // resume condition
```

(Suppressing until the window start clears `td_t + TD_HOLD + in_hop_max` guarantees the resume
frame's window is clean even if the nominal step is at its clamp maximum.) `a_last` is the last
suppressed centre. If the detector fired again during the skipped-region scan (§4.6) with
`T2 ≥ td_t + TD_HOLD` and `T2 ≤ a_try + N/2`, the pending is re-armed and the *resume* frame
triggers a new segment (§4.6).

### 4.4 Segment rendering (per suppressed slot)

Let the slot's normal schedule be computed exactly as `make_frame` does:
`o = round(out_pos)`, `delta_s = max(1, o − o_prev)`, `in_nom = in_pos`,
`a_try = clamp(round(in_nom + corr), a_prev + 1, a_prev + in_hop_max)`,
`(in_step, out_step)` from `alpha_s`. Then:

- **Time map of this slot** (content positions, **[DER]** from `u = α·x + N/2`):
  `x_left  = in_nom − N/(2·alpha_s)`, `x_right = in_nom + in_step − N/(2·alpha_s)`.
  `u ∈ [o, o + delta_s)` maps linearly to `x ∈ [x_left, x_right)` (slope `1/alpha_s`).
- **Grain cursor**: `grain_u` (initialised to `o_first` when the segment starts) advances by
  `TD_HOP` per grain. For each grain while `grain_u < grain_until` (where `grain_until = o_next`
  for non-final suppressed slots and `o_next + TD_WIN` for the final one, `o_next =
  round(out_pos + out_step)`):
  - `x_nom = round(x_left + (grain_u − o)·(x_right − x_left)/delta_s)` for `grain_u < o_next`, or
    `round(x_right + (grain_u − o_next)/alpha_s)` for the overlapping tail grain. (Using the
    slot's own `(x_left, x_right, delta_s)` linear interpolation instead of `/alpha_s` makes the
    slot boundary exact to the sample even when `delta_s/alpha_s` and `in_step` round apart.)
  - **WSOLA search** (both channels, one common offset — this is what keeps L/R aligned):
    for the first grain `g = 0` take `δ = 0`. For later grains choose
    `δ* = argmax_{|δ| ≤ TD_SEARCH} Σ_ch Σ_{i<TD_OVL} x_ch[cand+δ+i]·x_ch[target+i]` where
    `target = grain_x_prev + TD_HOP` is the natural continuation of the previous grain and
    `cand = x_nom`; `x_ch[j]` read through the input ring (`sample_abs`). Clamp the δ range so
    every read stays in `[in_base, total_in − 1]`; ties break to the smaller `|δ|`, then smaller
    `δ` (determinism). If `x_nom + TD_SEARCH + TD_WIN − 1 ≥ total_in`, **stop here and return
    without finalising** — the next `pump` retries when the input has arrived (this is the only
    "wait" condition; it depends only on `total_in`).
  - Write the grain into the **same OLA ring** as PV frames:
    `ola_ch[(grain_u + i) mod N] += x_ch[grain_x + i]·w_t[i]` for `i < TD_WIN`, and (channel L
    only) `norm[(grain_u + i) mod N] += w_t[i]²`. `w_t` is `hann_periodic(TD_WIN)` built in `new`.
  - `grain_x_prev = grain_x`, `grain_u += TD_HOP`.
- **Finalize** as normal: `finalize_pv_until(o_next)` (the normalised OLA → `pv_*` FIFO → later
  resampler). Because grain weights and PV window weights are summed in the same `ola`/`norm`
  pair and divided by the sum, the overlap regions blend by `w²` weight automatically:
  - *start*: the PV's clean frames' Hann tails extend `N − delta_s` past `o_first`; the segment's
    first grain rises from 0 at `o_first`; the blend moves from PV to segment over the first
    `TD_WIN` samples while the PV tail decays over `N − delta_s`.
  - *end*: the extra grain past `o_new` (written at the final suppressed slot) fades the segment
    out as the resuming PV frame's Hann rises over `N/2`.
- **Bookkeeping** (identical to `make_frame` except as noted): `o_prev = o`;
  `out_pos += out_step`; `in_pos = in_nom + in_step`; `a_prev = a_try`;
  `corr = (a_try − in_nom) as f64; corr *= exp(−delta_s/(τ_corr·Fs))`; `frame_idx += 1`;
  `stats.td_slots += 1`; `frames_synthesised` is **not** incremented (no PV frame was made).
  `smooth_params(delta_s)` is **skipped** during the segment (`alpha_s`, `r_s` held; see §4.8).
  `ema_flux` and `prev_mag_ref` are left unchanged (they are re-based at return, §4.5).
- **Ring retention** at end of slot:
  `keep_from = min(a_prev − N/2, grain_x_prev + TD_HOP − 1)` (the second term is needed when
  `α < 1`, where the segment's content position `in_pos − N/(2α)` sits behind `a_prev − N/2`).
  `drop_input_before(keep_from)`.

### 4.5 Return / phase anchor (the resume slot)

The resuming frame must not be a `ψ = φ` reset frame: that is a raw 1:1 slice of `N` input
samples emitted over `N` output samples — the freeze splice (§2.1). Instead, anchor the phase
propagation to the last suppressed analysis centre, treated as a *virtual reset frame that is
never synthesised*:

1. `analyse_at(a_prev)` (here `a_prev = a_last`, the last suppressed centre). Copy
   `phi_l/phi_r → prev_phi_l/prev_phi_r` and `phi_l/phi_r → prev_syn_l/prev_syn_r`. (This is the
   "bridge": its content centre `a_last` coincides with the segment's content at
   `u = o_new + N/2 − delta_s`, so the phase reference is the same waveform region the segment
   just rendered.)
2. `analyse_at(a_try)` (normal analysis: sets `mag_*`, `phi_*`, `mag_ref`, `flux_last`).
3. `phase_lock(delta_a = a_try − a_last, delta_s = the slot's delta_s, β)` — both in the normal
   unwrap range (`delta_a = in_step ≤ H`, `delta_s` = the grid hop). This computes
   `ω̂ = Ω + wrap(φ(a_try) − φ(a_last) − Ω·Δa)/Δa` and `ψ = φ(a_last) + ω̂·Δs`, i.e. the returning
   frame is the phase-continued version of the bridge, not a raw slice.
4. `synth_into_ola(o)`, then the normal bookkeeping. No freeze is allowed on this frame
   (`last_onset_a = a_try`, and flux-based onset is skipped for it).
5. Re-base the detectors: `prev_mag_ref ← mag_ref` (normal at end of frame);
   `ema_flux` unchanged; `det_armed_after = td_t + TD_HOLD`;
   `det_scan` advanced (§4.6) over the blocks the suppression skipped, updating `det_ema` only.

If the resuming `a_try` also satisfies the trigger condition for a *new* pending onset (§4.3),
the slot is the first suppressed slot of a new segment instead (no PV frame).

### 4.6 Detector state across the segment

`det_scan` is driven by `a_try + N/2`, which stops advancing while suppressed slots run on the
nominal grid: on resume, `a_try + N/2` has jumped forward by the suppressed span. Process the
skipped blocks for `det_ema` only; allow firing for block starts `≥ td_t + TD_HOLD`. A pending
`T2` found there is taken by §4.3 at the resume slot (`a_try + N/2 > T2`), producing a new segment
whose first suppressed window contains `T2` (possibly at its very start — covered by §4.4).

### 4.7 State machine

| State | Entered from | Per-slot action | Exit |
|---|---|---|---|
| `PV` | init / reset / bypass exit / segment end | existing `make_frame`; run detector scan; **if `TimeDomain`**: trigger check §4.3 | trigger → `TD` |
| `TD` | `PV` trigger | schedule slot, render grains for `[o, o_next)` (last slot: `o_next + TD_WIN`), finalize, bookkeeping; skip `smooth_params`, no analysis | resume predicate (§4.3) → `PV` with `return_anchor = true` |
| `PV` with `return_anchor` | `TD` resume | §4.5 steps 1–5 then normal frame | cleared after the frame |

`reset()` / bypass transitions (`clear_data_state`): `det_scan = 0`, `det_ema = 0`,
`det_pending = MIN`, `det_armed_after = 0`, `td_active = false`, `grain_u = 0`,
`grain_x_prev = 0`, `return_anchor = false`, `td_t = 0`. Nothing else changes → T10 holds.

`Freeze` mode leaves the existing branch byte-for-byte untouched; `Off` skips both.

### 4.8 Dynamic parameters

- During a segment `alpha_s` and `r_s` are held (no `smooth_params`). Each suppressed slot still
  consumes the held `(in_step, out_step)`, so `in_pos` advances exactly `delta_s/alpha_s` and the
  segment's slope `1/alpha_s` matches `x_right − x_left` exactly.
- `set_params` during a segment updates targets only; glides resume on the resume slot. Worst-case
  parameter-change latency increases by the segment length (≈ 75 ms at N=2048, ≈ 150 ms at 4096
  at β=0.5) — still far inside the 400 ms gate.
- Pitch changes continue to apply through the resampler (`set_step(r_s)` per `run_resampler`) and
  are held for the segment only through `r_s`.
- `set_bypass`/`reset` mid-segment: `clear_data_state` discards everything (existing semantics).

### 4.9 Latency, duration, alignment

- **Start delay**: unchanged — `frame_ready` unchanged, the detector uses only the window front.
- `latency_output_frames() = round(N/(2·r_s))`, `latency_media_frames()` unchanged. A transient at
  input `T` maps to `u = α·T + N/2` → output `T/β + N/(2·r_p)` → measured impulse peak at
  `T + latency_output_frames()` for pitch 0 (T9). Because the segment renders the nominal map
  exactly, there is no `corr` debt, no early/late landing, no input repeat or skip, and duration is
  `L/β` exactly as before.
- **Steady-state map invariant**: for every slot, the content at `u = o` is
  `x(o) = in_pos(o) − N/(2α)`, both in `PV` (by the frame geometry) and in `TD` (by the segment's
  linear map); at the slot boundary `o_next` the PV's own `x(o_next) = in_nom + in_step − N/(2α)`
  equals the segment's `x_right`; the resume frame's nominal analysis centre `in_nom` is placed at
  its synthesis centre `u = o_new + N/2 = α·in_nom + N/2`, which is the nominal map image of
  content `in_nom` ✔.
- **Latency/CPU**: extra cost per segment = `≈ α(N + 2H + TD_HOLD)` u-samples / `TD_HOP` grains ×
  `(2·TD_SEARCH + 1)·TD_OVL` MACs. At N=2048, α=2: ≈ 90 grains × 129 × 64 ≈ 0.74 M MACs per
  transient (two channels ≈ 1.5 M) plus one extra `analyse_at` (2 FFTs). At 10 transients/s:
  < 0.5 % of a core **[EST]**.

### 4.10 Chunk invariance, allocation, determinism

- Every decision is a function of `(a_try, window content, input up to a_try + N/2, params,
  detector state)`; `total_in` only gates the wait condition §4.4 and `frame_ready`. Chunking
  changes only *when* `pump` runs. → T12 holds with segments; add clicks to the T12 input.
- No allocation: all new state is fixed-size fields; `w_t` is a `Vec<f32>` built in `new`
  (`TD_WIN` elements); no scratch buffers needed (correlation reads the ring directly, grains are
  written straight into `ola`/`norm`). → T13 holds; extend the test input to include transients.
- Determinism: pure f32/f64 arithmetic in a fixed order; ties broken by fixed rule; no time,
  randomness, or capacity-dependent paths.

### 4.11 Finite buffers

- Input ring `cap = max(2N + 2H + 64, MAX_CHUNK_FRAMES + N + in_hop_max + 64)` — unchanged. The
  largest retention span inside a segment is from `grain_x_prev + TD_HOP` to `a_try + N/2`:
  `≈ N/(2α) + N/2 + TD_WIN + TD_SEARCH ≤ 1.5N + 2·TD_WIN` (since `α ≥ 0.25`, and `TD_WIN ≤ H`).
  Check against `cap = max(2N + 2H + 64, …)`:
  N=256 → `TD_WIN = min(128, H=64) = 64`, span ≤ 1.5·256 + 128 = 512 ≤ cap 704 ✔;
  N=2048 → span ≤ 1.5·2048 + 256 = 3328 ≤ cap 5184 ✔ (192 kHz/N=256 has the same clamped
  `TD_WIN = 64` ✔).
- OLA ring `N` slots: the segment never writes beyond the current finalize frontier more than
  `TD_WIN` samples ahead (the tail grain at `o_next + TD_WIN`; `TD_WIN ≤ H ≤ out_step` at every
  config), and finalisation runs per slot exactly as in `PV` → the "all slots final when added"
  invariant of `finalize_pv_until` holds.
- PV FIFO (`pv_cap = 2H + 2K + 32`) and output FIFO are untouched; per-slot finalised count is the
  same `o_next − o_prev ≤ H`.
- `finish()`/drain: a segment near EOF renders its grains with `sample_abs` returning zeros past
  `total_in` (same virtual-pad rule as `analyse_at`); `frame_ready` in finishing
  (`a_prev − N/2 < total_in`) and `finish_tail` (`pv_end = o_prev + N`) are unchanged, because
  `a_prev`/`o_prev` advance on the same nominal grid. T11 holds.

---

## 5. Config, CLI and lab A/B

- `Config`: replace `freeze_transients: bool` with `pub transient_mode: TransientMode`
  (`#[derive(Clone, Copy, Debug, PartialEq, Eq)] pub enum TransientMode { Off, Freeze, TimeDomain }`),
  default `TimeDomain`. `Config::new` sets it. (Only `src/lib.rs`, `src/bin/stretch-render.rs`,
  `tests/common/mod.rs` and the tests that name the field construct it.)
- `Stats`: add `pub td_segments: u64`, `pub td_slots: u64`; `onsets_detected` counts segments
  started in `TimeDomain` (flux freezes in `Freeze`).
- CLI (`stretch-render`):
  - `--transients <off|freeze|td>` (default `td`); invalid value → exit 2.
  - `--no-freeze` remains, now an alias for `--transients off` (T7 A/B, existing scripts).
  - `--stats` line: append `strips=<td_segments> mode=<off|freeze|td>` (existing fields in place;
    `cli.rs` only checks substrings).
- Lab A/B without touching `scripts/quality_lab/systems.json` now: run the existing `cand_pv_v0`
  (default `td`) against the previous run's `results.json`; for the `Freeze` A/B add a second
  candidate entry whose command appends `--transients freeze` (config-only change, M2 rule).
- Suggested first lab matrix after the change: the `iter` profile (existing 5 items × 4 cells)
  plus `syn_clicks_250` at β ∈ {0.5, 1.25} and N ∈ {512, 2048, 4096} to confirm smear is
  N-independent.

---

## 6. Tests (what would fail before the change)

New tests in `tests/pv_quality.rs` / `tests/pv_core.rs` using a shared helper `td_smear_ms`:
16-sample moving RMS of the mono output; for each click find the peak within ±40 ms of the
expected output time `e_k = t_k/β + latency_output_frames()`, take the span where RMS ≥ 0.05·peak;
report span, pre-span (`e_k − first`) and centre error. Thresholds are gross-fault gates.

| ID | Test | Assertion | Fails on current code? |
|---|---|---|---|
| T17 | `t17_td_click_smear_independent_of_fft`: 10 Hz click train (2 ms decay), β = 0.5, N ∈ {512, 2048, 4096}, `TimeDomain` | every click: smear ≤ 4.0 ms; pre-smear ≤ 1.5 ms; centre error ≤ 1.5 ms; 10 clicks out | **yes** — 17 / 63 / 118 ms (freeze on) |
| T18 | `t18_td_impulse_timing_and_smear`: single impulse at 10 000, β = 0.5, pitch 0, N = 2048 and 4096 | output peak within ±2 frames of `T/β + latency_output_frames()`; −26 dB width ≤ 4 ms; raw length unchanged | **yes** on width (63 / 118 ms); timing guards the 1:1-splice variant |
| T19 | `t19_td_disc_on_click_train_pitch_only`: click train, tempo 1.0, pitch −7 st, `TimeDomain` vs `Freeze` | max `|x[n] − x[n−1]|` outside ±4 ms of click times ≤ 2× the input's own max delta; `Freeze` mode expected to fail (documents the defect) | **yes** — the lab's 7783 `disc_events` cell |
| T20 | `t20_td_level_and_extra_onsets`: click train + 440 Hz bed, β = 0.5, pitch 0 and −7 st | output RMS within ±0.5 dB of input RMS; detected output burst count == input count (no doubling) | **yes** at pitch −7 (cand −4.0 dB, level flag) |
| T21 | `t21_td_hardpan_alignment`: hard-panned L and R click trains (separate cells), β = 0.5, pitch +5 st | L/R onset sample equal (|Δ| ≤ 1) where both channels carry the click; silent channel peak < −60 dBFS | guard; targets the `lr_lag_samples` 245 vs 25 flag |
| T22 | `t22_td_drift_matches_no_transient`: the T4 marker-burst drift test with `TimeDomain` on the click train at β = 0.5 | burst positions within ±1.5 ms of `t/β`; raw length minus lag = `round(L/β)` ± 1 | **yes** for variant (a2) (early-landing splice); current code's drift on clicks is −0.78 ms/s (flag) |
| T23 | `t23_td_chunk_invariance_and_reset`: click train + noise at β = 0.5, pitch +5 st; chunks 64/333/2048/8192, pulls 17/1024, and `reset()` mid-stream after a segment | bit-identical output; reset equals fresh engine | guard (T12/T10 extended so segments are exercised) |
| T24 | `t24_td_no_alloc_with_transients`: T13 loop over a signal with clicks (so `td_segments > 0` in the measured region) | 0 allocations | guard |
| T25 | `t25_td_return_is_continuous`: after the click, a 440 Hz + 660 Hz chord tail (200 ms); measure the frame-to-frame residual at the return slot | no sample-to-sample jump > 1.5× the chord's own max delta; dominant frequencies within ±2 cents | **yes** for a reset-frame return; guards §4.5 |
| T26 | `t26_td_sustain_unaffected`: T5 sine pitch cells and T2 unity SNR with `TimeDomain` | unchanged gates (THD, cents, SNR > 60 dB) | guard — the detection must not fire on steady tones/noise |

Existing tests to adjust (expected, not optional): `common::active_engine(rate, params, freeze)`
→ `transient_mode`; `t7_click_train_freeze_vs_no_freeze` parameterised over
`{Off, Freeze, TimeDomain}` and asserts `onsets_detected == 10` for both `Freeze` and `TimeDomain`;
`cli.rs` help/usage covers `--transients`. The quality-lab render of the click train at β=0.5
should drop `click_smear_ms` from 63 ms to ≤ 4 ms and `disc_events` by an order of magnitude.

---

## 7. Risks and mitigations

| Risk | Why | Mitigation / what to measure |
|---|---|---|
| WSOLA doubling/warble on sustained content inside the pre/post context (the segment is ≈ N + 2H input samples, 50–100 ms) | short grains at ratio α overlap tonal content at different phases | similarity search on both channels with one shared δ (coherent L/R); `TD_SEARCH = TD_HOP` (±1.3 ms) covers pitch periods down to ~375 Hz for alignment; if listening flags roughness, lower `TD_HOLD` to `H/2` or shrink suppression with `in_hop_max` padding only on the resume side; measure `thdn_db`/`spectral_flux` inside ±60 ms of clicks |
| Start-boundary blend: the PV's clean tail (up to `3H`) and the segment's first grains are two renderings of nearby-but-offset content (offset ≈ `N/2 − H` at worst, ≤ a few ms after normalisation) | the frame geometry has no boundary where both agree exactly | fade is by `w²` weight (segment reaches full weight in `TD_WIN` = 2.7 ms while the PV tail decays over 32 ms); if audible, align the first grain by similarity against the provisional ring output (`ola/norm` over the overlap) — a small extension, not a redesign |
| Detector misses weak transients in dense mixes (the segment never runs; PV smear as before) | 9 dB over a 20 ms EMA is a coarse detector | acceptable for this pass (the measured failures are clicks/drum strokes); the segment is the mechanism — a better detector is a later, isolated change; log `td_segments` in `--stats` |
| Detector false positives on ramped note attacks / noise | energy ratio | `DET_FLOOR`, `DET_ON`, `DET_RANGE`; on a false positive the segment is still a valid nominal-map stretch — worst case a 75 ms WSOLA region, not a glitch; verify T26 |
| Dense percussion: segments coalesce (a new onset inside the held region is rendered by WSOLA; a second onset in the skipped scan is re-armed at resume) | fixed suppression footprint ~ N + 2H | document that transients closer than ≈ N are merged; at β=0.5 N=2048 the footprint is 69 ms so ≤ 14 strips/s; WSOLA handles percussive content well |
| `N = 4096`: segment length ≈ 150 ms u-samples at β=0.5, and `TD_HOLD`/`in_hop_max` padding grows | footprint ∝ N | the smear is grain-bound, not N-bound (T17 at 4096); listen at 4096 with β=0.5 |
| Return-slot phase anchor uses a contaminated window (`a_last` contains the transient tail) | IF estimate over one hop from a transient tail | it is a phase *reference* only (ψ starts at `φ(a_last)` and advances one hop), not a synthesis of that window; T25 checks continuity; fall back to `ψ = φ(a_try)` if T25 fails (still no 1:1 slice) |
| Timing of the strip's content vs. PV clean tail during the 3H overlap | see above | T18/T22 constrain landing within ±1.5 ms; the nominal map is exact at every slot boundary |
| Level/true-peak | TD is unity-gain (periodic Hann at 50 % sums to 1) | T20; expected to remove the −4 dB loss and the +3.5 dB true-peak info flags |
| Lab `ALIGN_LOW` cells (clicks at β=0.5/0.8/1.25 and hardpan at β=0.8/1.25 show `lag_corr` 0.12–0.50) | smeared transients decorrelate the lag estimate itself | expected to improve as smear drops below the 1.5 ms lag search resolution; re-run and check |

---

## 8. Out of scope for this pass

- Harmonic/percussive separation (b) and multi-resolution bands (c): revisit only if the owner's
  listening still fails after (a1) — (a1) supplies the grain renderer both would need.
- Onset-detector upgrade (complex-domain / HFC / kick detector) and kick-specific hold extension
  (`01` §5): separate change; the hold is a constant here.
- Formant preservation, resampler-order optimisation, adaptive locking `β`.
- `scripts/quality_lab/**`, `systems.json`, and any SoundApp wiring: config-only follow-ups.

## 9. Major risks (summary for the decision)

1. **WSOLA context quality** is the main listening unknown: the segment is 50–100 ms of music per
   transient rendered without phase locking; the similarity search and a small `TD_HOLD` keep it
   bounded, but it is the thing the owner's ear must judge first.
2. **Start-boundary blend** between the PV tail and the segment is a waveform crossfade of two
   renderings that differ by a few milliseconds of content; smooth by construction, not exact.
3. **Detector coverage** determines how many transients benefit at all; the detector is
   deliberately simple in this pass.
4. Everything else — timing, latency, duration, stereo, allocation, determinism — is preserved by
   construction (nominal time map, shared OLA ring, single shared grain offset for L/R).

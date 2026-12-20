# v3 plan: falsification evidence, rejected Stage 1 (`HpsFix`), dual-resolution branch on HPS v2

Status: design proposal, 2026-12-19 (**rev 3** — records the negative Gate 1 outcome: `HpsFix`
was rejected in a valid listening round; the conditional `HpsMr` branch is rebased onto **HPS v2**,
no C1–C4 carryover). **No DSP implementation; no edits outside this plan.**
Clean room: no Rubber Band source was read. Evidence labels follow `01`: **[PUB]** published,
**[DER]** derivation here, **[EST]** estimate (to measure), **[DEC]** design decision,
**[MEAS]** measured in this session / this program.

---

## 1. Decision summary

- **Valid HPS v2 listening round** (run `20261219-111038_full_ad9c02`, null control agreed):
  R3 wins pair 1 (orchestral 0.5×), pair 2 (dense electronic/polyphonic 0.5×), pair 5 (speech
  1.25×), pair 6 (acoustic 0.8×); **HPS wins pair 3** (electronic/vocal 0.8×); pairs 4 (vocal
  +5 st/1.25×) and 7 (atmosphere 0.8×) are `same`. HPS v2 is the closer candidate.
- **Gate 1 (Stage 1, `HpsFix`) — valid, NEGATIVE [MEAS]:** full run
  `20261219-160341_full_7f1e59` (900 renders, 0 fails, 0 skipped; `cand_pv_hps_fix` with
  `--transients hps-fix`), diverse screen `20261219-155945_diverse_889a39` (272 renders, 0 fails,
  31 flagged cells). Bundle: same 7 cells + randomized null control; `ab/scored.json` valid
  (null agree 1/1). Verdicts: **R3 wins 5, HpsFix wins 0, ties 2** (Gate 1 bundle order: §6.1).
  HpsFix **loses HPS v2's pair-3 win** (electronic/vocal 0.8×) and **improves none of the
  four R3-win cells**. **`HpsFix` is rejected**; it is not a candidate for integration and stays
  in the tree only as a rejected diagnostic mode (`TransientMode::HpsFix`, tests `pv_hps_fix.rs`).
- **`HpsFix` implemented four things** (§6.2): C1 was reverted before the round (it doubled or
  dropped clicks in G3; the F3 grain transposition is still open as an **ignored** test); C2 was
  landed as a *narrow* ±2-bin neighbourhood lock on top of v2's dense background lock (the plan's
  region-wide gate lost 0.44–1.40 dB of level); C3 was landed as planned; C4 was landed as a
  *narrow split rule* only for genuinely separated partials (blanket per-channel locking above
  1 kHz destroyed real stereo: `lr_corr` 0.854 → 0.109 on lennox p0 t0.8). 111 tests pass,
  1 ignored (F3); `lab.py selftest` 27/27.
- **Carryover decision [DEC]: none.** No C1/C2/C3/C4 piece has isolated *listening* support; the
  bundle was rejected, full-run diagnostics moved the wrong way (`FORMANT_CENTROID` 28→38,
  `EXTRA_ONSET` 18→22, flagged cells 122→130), and the only piece with isolated feature-level
  evidence (C4's narrow stereo split: fixes the F4 synthetic capture while same-frequency stereo
  and mono tests match v2) has never been listened to alone. Preferring no carryover:
  **`HpsMr` is rebased onto HPS v2 bit-for-bit** — the same `phase_lock` rule, the same grain
  path, the same mask. The stereo split may only be revisited later as a *separate, single-change
  candidate*, never bundled into the `HpsMr` round (§6.4).
- **The only active design = Branch A `HpsMr` (dual-resolution harmonic core) on HPS v2** (§7–§9):
  long 2N low band + N high band split by a deterministic spectral-valley crossover, one
  unchanged frame schedule and time map, separate OLA rings/normalizers summed at finalization.
  Justified by **F2** (180+225 Hz at α=2: N=2048 collapses both partials 13–17 dB with the
  inter-partial spur above them; N=4096 is exact) and **F1** (fixed-window diverse sweep: no
  window wins globally — 78/41/35/38 flagged cells for 512/1024/2048/4096 — but long resolution
  cuts `DISC`/formant distance on dense sustained material while a global 4096 loses onset recall
  and adds 13 `DRIFT` + 5 `ONSET_RECALL` flags). `HpsMr` differs from HPS v2 in **one dimension
  only**; `Hps` (v2) and `HpsFix` outputs stay bit-identical (G0/M11).
- **HPS v2 bit-identity is a hard constraint:** no packed real FFT on v2 call sites; the packed
  real FFT is used only for the new long-band transforms (§7.7, §9.2). CPU estimate rises to
  ≈ 0.11–0.14 typical [EST] (measured in M10) — accepted against the `rtf_wall ≤ 0.25` gate; a
  faster v2 path would need a separate bit-identity decision.
- **Falsification evidence retained (historical, §3):** F1 diverse fixed-window sweep; F2
  close-partial probe; F3 percussive tone-burst transposition (grain path, 1/α — measured, root
  cause identified, fix reverted, still open); F4 stereo-detune capture (WTA reference — measured;
  fixed only inside the rejected HpsFix); F5 peak-picking census (260–276 "peaks"/frame, 57–85 %
  below −40 dB). None of the v2 defects these reveal is fixed by `HpsMr`; they remain known risks.
- **Mask is not the cause of the four losses:** `off` (2048) and `hps` (2048) metrics are
  near-identical on the four R3-win cells (§3.6). HPS-only mask/grain flags (`clicks_40`, etc.)
  are separate and deferred (§12).
- **Owner granular note (§12):** the TD path is deterministic granular synthesis; grain geometry
  is v2's (128/64/64), C1's aligned target is not carried (click regression), the F3 transposition
  stays open (ignored test), and the content-adaptive long-grain slice is deferred and motivated
  by the measured reach limit (f < 375 Hz cannot be aligned with `TD_SEARCH = 64`).
- **Gemini Neon review** reconciled in §16, amended for the Gate 1 result.
- **Owner-listening gate** (§11): **Gate 2 only** — `cand_pv_hps_mr` vs R3 on the same 7 cells +
  null: must tie/win the four original R3 cells, must not lose the v2 win (pair 3, frou frou
  0.8×) or the ties (pairs 4, 7); null agrees. If `HpsMr` fails to improve any R3 cell, stop:
  keep R3 (or a new decision).

---

## 2. What the valid round and the full run establish

### 2.1 Listening (HPS v2 round)

`target/quality-lab/runs/20261219-111038_full_ad9c02/ab/scored.json` (`valid: true`,
null control agree 1/1; answer field = *which sounds worse*):

| Pair | Cell | Class | α = r_p/tempo | Verdict |
|---:|---|---|---:|---|
| 1 | `div_edward_shearmur_kpax__p+0__t0.50` | music.orchestral | 2.00 | R3 |
| 2 | `div_bruno_mars_24k_magic__p+0__t0.50` | music.polyphonic ("dense electronic") | 2.00 | R3 |
| 3 | `div_frou_frou_flicks__p+0__t0.80` | music.electronic | 1.25 | **HPS** |
| 4 | `div_annie_lennox_thousand_things__p+5__t1.25` | music.vocal | 1.07 | same |
| 5 | `div_absolution_gap__p+0__t1.25` | speech.audiobook | 0.80 | R3 |
| 6 | `div_america_last_unicorn__p+0__t0.80` | music.acoustic | 1.25 | R3 |
| 7 | `div_atmo_marienplatz__p+0__t0.80` | noise.ambience | 1.25 | same |

Every hps loss is **sustained harmonic material** (orchestra, dense tonal/polyphonic mix, voiced
speech, acoustic/vocal); the win is electronic/vocal; the ties are a near-unity-α pitch-shifted
vocal and an atmosphere recording. All four losses are pitch 0 (time scaling only); the HPS win is
also pitch 0.

### 2.2 Full matrix metrics, HPS v2 (`20261219-111038_full_ad9c02`, recomputed)

25 items × 18 cells × 2 systems = 900 renders, 0 failures, 0 skipped, 89 `ALIGN_LOW`,
122 flagged cells, all flags on `cand_pv_hps`:
`FORMANT_CENTROID=28, CPU=24, DISC=18, EXTRA_ONSET=18, DRIFT=16, LOUDNESS=16, LEVEL=14, SMEAR=11,
ECHO=9, FORMANT_SHAPE=7, ONSET_SPREAD=6, EDGE=1, ONSET_RECALL=1, PRE_SMEAR=1`.

Non-unity aggregate (R3 vs HPS v2; diagnostics, not a verdict):

| Metric | R3 | HPS v2 | Comment |
|---|---:|---:|---|
| `extra_onset_rate` | mean 0.138, med 0.097 | mean 0.137, med 0.083 | equal |
| `onset_recall` | mean 0.837, med 0.859 | mean 0.797, med 0.795 | HPS lower on sustained mixes |
| `disc_events` | mean 1131.7 | mean 826.9 | HPS lower overall |
| `formant_centroid_err_st` | mean 0.235, med 0.000 | mean −0.180, med −0.065 | relative difference, §5(c) |
| `formant_dist_db` | mean 1.431 | mean 1.588 | +0.16 dB relative |
| `lr_corr` / `mono_loss_db` | 0.718 / 8.16 | 0.722 / 6.47 | stereo matches |
| `rms_vs_src_db` / `lufs_delta_src_db` | −0.504 / −0.486 | −0.511 / −0.559 | level within 0.07 dB |
| `rtf_wall` | 0.093 | 0.077 (max ~0.13 @ pitch +12) | CPU flags 24 cells at high upward pitch |
| `peak_rss_mb` | 32.9 | 18.1 | memory far below R3 |
| `thdn_db` (synthetic sine) | −46.6 | −79.6 | HPS cleaner on steady tones |

Flag clusters: `FORMANT_CENTROID`/`FORMANT_SHAPE` are deviations from the *shifted-formant policy
target* relative to R3 (not defect proof); `CPU` only at high upward pitch; `SMEAR`/`ECHO`/
`ONSET_SPREAD`/`LEVEL`/`LOUDNESS` almost all on `syn_clicks_40` (1-sample impulses every 40 ms,
inside the mask's time-median span) plus `DISC` on `syn_hardpan`; `DRIFT` on dense music cells
where the lab's lag estimator is decorrelated (no time-map error exists by construction).

### 2.3 Hypotheses carried into the falsification stage

1. **Resolution**: close partials (< ~2–3 bins, 50–70 Hz at N=2048) share one peak/region and one
   IF, causing beating/roughness at low/mid frequencies; a long window would resolve them.
2. **Phase model**: loose peak picking (ripples become regions with their own ω̂), backward-only
   IF, and one winner-take-all L/R reference per peak produce phase incoherence, frequency bias
   and stereo capture.
3. **Percussive path**: the grain geometry / WSOLA alignment is defective for tonal percussive
   content at non-unity α.
4. **Mask**: the HPS excess mask / median span leaks or misclassifies attacks, kicks, 40 ms
   impulse trains, 750 Hz percussive bursts.
5. **Not** formants (both engines shifted), **not** level, **not** CPU, **not** the removed
   onset-TD path.

### 2.4 Code-verified facts (HPS v2 constants and mechanisms)

Numbers as of the v2 implementation (line numbers in the pre-`HpsFix` tree; the current tree adds
the rejected `HpsFix` mode, which does not change the v2 path):

| Item | Verified value / behaviour |
|---|---|
| HPS mask constants | `HPS_LT = 4`, `HPS_LF = 8`, **`HPS_GAMMA = 4.0`** — not γ=1; `HPS_LOOK_MAX = 16`, `HPS_SEARCH = true`, `HPS_WSOLA_FLOOR = 1e-9`, `HPS_ALPHA_MIN/MAX = 0.25/4.0` |
| HPS mask formula | `E = (Y − H̃)⁺`; `H̃` = time median over 9 samples at `stride = ceil(H/in_step)` clamped 1..4 → window spans `2·HPS_LT·H = 8H = 8192` input samples = **170.7 ms** @ 48 kHz; `P̃` = frequency median over 17 bins (398 Hz @ N=2048); `M_p = P̃^γ/(H̃^γ+P̃^γ)`; `m_p = M_p·E/Y`; `m_h = 1 − m_p` |
| Mid-size ring | `hps_q_cap = 2·HPS_LOOK_MAX + 2 + max_need_k = 42` at N=2048; `p_cap = 4N + 2H + 4(td_win+td_search) + 512`; input cap `max(2N+2H+64, MAX_CHUNK+4N+64)` = 16 448 |
| Grain geometry | `td_half = round(Fs/750) = 64`; `td_win = min(2·td_half, H) = 128` (2.67 ms); `td_hop = 64`; `td_ovl = 64`; `td_search = 64` |
| Grain rate / content step | `hop_syn = round(td_hop·min(1, α))`; steady-state nominal content step = `hop_syn/α` (α=2: 64 → 750 grains/s output, 32 samples content step; α=1.25: 64/51.2; α=0.8: 51/63.75) |
| WSOLA target (v2) | `target = hps_grain_cand_prev + hop_syn` (nominal previous candidate); `hps_grain_x_prev` stored but unused as target; cosine NCC over `ovl = 64` samples, ±64 search, reach guard 127, ties → smaller \|δ\| then −δ. **Still the v2 behaviour in the current tree (C1 reverted)** |
| Peak picking (v2) | `mag_ref[k] = hypot(mag_l, mag_r)`; peaks = `m[k] > m[k−1] ∧ m[k] ≥ m[k+1] ∧ m[k] > PEAK_FLOOR·max` with `PEAK_FLOOR = 1e-6` — **no prominence/relative floor**; regions split at midpoints; fallback argmax if empty |
| Phase lock (v2) | backward IF at peak bin: `ω̂ = Ω_p + wrap(φ_j − φ_{j−1} − Ω_p·Δa)/Δa`; reference channel per peak `c* = L if mag_l[p] ≥ mag_r[p] else R`; `ψ_p = wrap(prev_syn_c*[p] + ω̂·Δs)`; `syn_c(k) = wrap(ψ_p + β(φ_c(k) − φ_c*(p)))` for the whole region, β=1 default; **one reference channel for all frequencies**; forward frame never read |
| Modes / CLI (v2) | `TransientMode { Off, Freeze, TimeDomain, Hps }`; `--transients off\|freeze\|td\|hps` default td; `--fft` 256..8192 pow2 or auto (2048 ≤55 kHz else 4096); `--stats` appends `hps_frames=<n>` |
| Current tree (after Gate 1) | adds `TransientMode::HpsFix`, `hps_pipeline()` (`Hps\|HpsFix`), `hps_fix()`, `pick_peaks_gated`, `phase_lock_fix`, constants `PEAK_REL_FLOOR_DB=-80`, `PEAK_VALLEY_RATIO=2.0`, `F_LOCK_HZ=400`, `SPLIT_SEP_MIN_HZ=1.0`, `SPLIT_INCOH_K=3.0`, `SPLIT_LEVEL_RATIO=0.25`, `PEAK_LOCK_RADIUS=2` (lib.rs:79–108); `pv_hps_fix.rs` has g0–g18 incl. `#[ignore] g1_grain_pitch_identity_f3`. `phase_lock` (v2) and `hps_render_grains` (v2 target) untouched |

---

## 3. Falsification stage (zero-code probes; pre-declared decision rules and their outcome)

All probes ran the existing binaries (`target/release/stretch-render.exe`,
`target/release/soundapp_r.exe`) and `scripts/quality_lab` — no DSP code was changed.

### 3.1 F1 — fixed-window sweep on the diverse profile (existing `--fft` flag)

Runs (272 renders each = 17 items × 136 cells × 2 systems; 0 fails):

| Run | System | Flagged cells | Flags by code |
|---|---|---:|---|
| `20261219-142525_diverse_14dacc` | `cand_pv_off_f512` | 78 | LEVEL 57, LOUDNESS 25, FORMANT_CENTROID 18, EXTRA_ONSET 15, DISC 14, FORMANT_SHAPE 11, EDGE 6, IMAGE_SHIFT 1 |
| `20261219-142728_diverse_f41b04` | `cand_pv_off_f1024` | 41 | FORMANT_CENTROID 21, LEVEL 9, EXTRA_ONSET 6, DISC 5, EDGE 3, FORMANT_SHAPE 2, LOUDNESS 2 |
| `20261219-095956_diverse_b25517` | `cand_pv_off` (2048) | 35 | FORMANT_CENTROID 20, EXTRA_ONSET 12, DISC 6, DRIFT 2, EDGE 2, FORMANT_SHAPE 2 |
| `20261219-142932_diverse_0c7bee` | `cand_pv_off_f4096` | 38 | FORMANT_CENTROID 15, DRIFT 13, EXTRA_ONSET 7, EDGE 5, ONSET_RECALL 5, DISC 1 |
| `20261219-111038_full_ad9c02` (reference) | `cand_pv_hps` (2048) | 122 (full: 450 cells) | see §2.2 |

Per-cell metrics on the seven owner cells (pure PV; flags relative to R3). Columns:
`onset_recall` / `extra_onset_rate` / `formant_centroid_err_st` / `formant_dist_db` /
`disc_events` / `rms_vs_src_db`; `hps 2048` repeated from the full run for comparison.

**Pair 1 — orchestral 0/0.5, α=2 (v2 round: R3)**

| System | onrec | extra | fc_err | fdist | disc | rms | flags |
|---|---:|---:|---:|---:|---:|---:|---|
| off 512 | 0.942 | 0.184 | 0.40 | 1.03 | 19 | −1.91 | DISC, EXTRA_ONSET, FC, LEVEL, LOUDNESS |
| off 1024 | **0.971** | 0.079 | **0.38** | 0.42 | 15 | −0.56 | DISC, FC |
| off 2048 | 0.952 | **0.020** | 1.07 | 0.34 | 0 | FC |
| off 4096 | 0.817 | 0.024 | 0.82 | **0.30** | 0 | FC, **DRIFT −0.83 ms/s** |
| hps 2048 | 0.962 | 0.050 | 0.95 | 0.44 | 7 | −0.41 | FC |

**Pair 2 — dense electronic/polyphonic 0/0.5, α=2 (R3)**

| System | onrec | extra | fc_err | fdist | disc | rms | flags |
|---|---:|---:|---:|---:|---:|---:|---|
| off 512 | 0.920 | 0.444 | 0.52 | 1.39 | 32 | −1.47 | DISC, FC, LEVEL, LOUDNESS |
| off 1024 | **0.920** | 0.321 | 1.59 | 0.81 | 14 | −0.51 | FC, TRUE_PEAK |
| off 2048 | 0.818 | 0.153 | 0.95 | 0.53 | 9 | −0.42 | FC |
| off 4096 | 0.716 | **0.127** | **−0.47** | **0.23** | **3** | −0.51 | FC |
| hps 2048 | 0.795 | 0.271 | 0.25 | 0.56 | 10 | −0.50 | FC |

**Pair 3 — electronic/vocal 0/0.8, α=1.25 (v2 round: HPS win)**

| System | onrec | extra | fc_err | fdist | disc | flags |
|---|---:|---:|---:|---:|---:|---|
| off 512 | 0.904 | 0.096 | 0.30 | 0.83 | 1 | FC |
| off 1024 | **0.913** | 0.126 | 0.09 | 0.46 | 3 | FC |
| off 2048 | 0.885 | 0.054 | 0.33 | 0.28 | 4 | DISC, FC, TRUE_PEAK |
| off 4096 | 0.779 | **0.025** | **−0.07** | **0.13** | 3 | **none** |
| hps 2048 | 0.875 | 0.088 | 0.15 | 0.34 | 0 | FC |

**Pair 4 — vocal +5 st / 1.25, α≈1.07 (same)**

| System | onrec | extra | fc_err | fdist | flags |
|---|---:|---:|---:|---:|---|
| off 512 | 0.667 | 0.130 | 0.39 | 3.45 | EXTRA_ONSET |
| off 1024 | **0.691** | 0.143 | 0.59 | 2.59 | EXTRA_ONSET |
| off 2048 | 0.617 | 0.060 | 0.52 | 2.57 | EXTRA_ONSET |
| off 4096 | 0.617 | **0.040** | 0.41 | 2.61 | EXTRA_ONSET, **DRIFT −1.04 ms/s** |
| hps 2048 | 0.617 | 0.060 | 0.46 | 2.62 | EXTRA_ONSET |

**Pair 5 — speech 0/1.25, α=0.8 (R3)**

| System | disc | rms | flags |
|---|---:|---:|---|
| off 512 | 4109 | −1.07 | EDGE (225 ms vs 140), LEVEL |
| off 1024 | 3764 | −0.82 | EDGE (305 ms) |
| off 2048 | 3481 | −0.45 | EDGE (305 ms) |
| off 4096 | **3096** | −0.41 | EDGE (195 ms) |
| hps 2048 | 3306 | −0.54 | none |

**Pair 6 — acoustic 0/0.8, α=1.25 (R3)**

| System | onrec | extra | fc_err | fdist | flags |
|---|---:|---:|---:|---:|---|
| off 512 | 0.746 | **0.360** | −0.10 | 1.98 | FORMANT_SHAPE |
| off 1024 | 0.702 | 0.489 | −0.03 | 0.56 | none |
| off 2048 | **0.761** | 0.490 | −0.07 | 0.17 | none |
| off 4096 | 0.612 | 0.537 | −0.12 | **0.12** | none |
| hps 2048 | 0.761 | 0.451 | −0.09 | 0.19 | none |

**Pair 7 — ambience 0/0.8, α=1.25 (same)**

| System | disc | lr_corr | mono_loss | flags |
|---|---:|---:|---:|---|
| off 512 / 1024 / 2048 / 4096 | 295 / 227 / 260 / 258 | 0.432 / 0.435 / 0.434 / 0.435 | 1.49 / 1.48 / 1.49 / 1.48 | none |
| hps 2048 | 134 | 0.432 | 1.49 | none |

**F1 conclusions**

- **No fixed window wins.** 2048 has the fewest flags on the diverse matrix; 4096 cuts `DISC`
  (pair 1: 15→0; pair 2: 9→3), `fdist` (pair 2: 0.53→0.23) and speech discontinuities (4109→3096)
  but costs `onset_recall` (pair 1 0.952→0.817; pair 2 0.818→0.716; pair 6 0.761→0.612) and adds
  13 `DRIFT` + 5 `ONSET_RECALL` flags across the diverse matrix. 512 breaks level/loudness
  (LEVEL 57, LOUDNESS 25) and formant shape; 1024 is the best single compromise on onset recall
  but worst on dense-mix formant centroid (pair 2 fc 1.59).
- **Where long resolution helps:** sustained, dense harmonic material (pair 2 disc/fdist/fc,
  pair 1 disc/fdist, speech discontinuity count) — the same regime as F2.
- **Where short resolution helps:** attack/onset timing and transient localization (onset recall
  drops monotonically with window length on pairs 1, 2, 6) and level accuracy at 512.
- **Where resolution is not the variable:** pairs 5, 6, 7 vary in no metric of the owner's
  complaint across 512–4096 (same flag envelope) → phase propagation or mask/grain effects.
- **`off2048` vs `hps2048`:** on the four R3-win cells the pure-PV and HPS numbers are essentially
  identical (pair 1: onrec 0.952/0.962, extra 0.020/0.050, fc 1.07/0.95, fdist 0.34/0.44, disc
  0/7; pair 2: 0.818/0.795, 0.153/0.271, 0.95/0.25, 0.53/0.56, 9/10; pair 6 identical to 2–3
  decimals; pair 5/7 essentially identical). **The HPS mask is not the cause of the four
  losses**; the harmonic PV/IPL core shared by both is.

### 3.2 F2 — close-partial probe (180 Hz + 225 Hz, 45 Hz apart, α=2, `--transients hps`)

Stimulus: 4 s stereo (identical channels), 0.15 amplitude each partial; 2.4 s Hann-windowed DFT
(0.42 Hz bins) of the output; ideal partial level −16.48 dB; "mid-spur" = max level in 188–217 Hz
relative to the weaker partial; cents = measured frequency error.

| FFT N | partial 180 Hz (dB) | partial 225 Hz (dB) | mid-spur (dBc) | cents 180 / 225 | verdict |
|---:|---:|---:|---:|---:|---|
| 512 | −26.12 | −30.29 | **+11.45** | +13.69 / +10.96 | partials 10–14 dB down; spur above partials |
| 1024 | **−80.90** | **−78.67** | +60.90 | −13.79 / −11.03 | catastrophic cancellation (−64 dB) |
| 2048 | −29.38 | −33.40 | **+11.30** | +13.69 / +10.96 | partials 13–17 dB down; spur 11 dB above the weaker partial |
| 4096 | **−16.48** | **−16.48** | **−33.96** | 0.00 / 0.00 | exact reconstruction |

`--transients off` gives identical numbers at 2048/4096 (the mask sends sustained tones to the
harmonic path). **Conclusion:** frequency resolution is a first-order effect for low/mid partials
45 Hz apart at α=2 — the strongest positive evidence for a long low-band window, and the reason
Branch A is the surviving architecture.

### 3.3 F3 — percussive tone-burst probe (grain path transposition; OPEN)

Stimulus: 10 ms Hann-windowed sine bursts at 8 centre frequencies, one per 0.5 s, α ∈ {0.5, 0.8,
1.25, 2}; `--transients hps` vs `--transients off`; spectral peaks of each output burst.

| f0 (Hz) | α=2 (tempo 0.5) | α=1.25 (tempo 0.8) | α=0.8 (tempo 1.25) | α=0.5 (tempo 2.0) | off (all α) |
|---:|---|---|---|---|---|
| 200 | 100.0 | 161 | 250 | 379 | centre 94 % |
| 375 | 185 | 300 (+1074 img) | 466 | 692 | centre 96 % |
| 500 | 246 | 400 (+1166) | 621 | 479/918 | centre 91 % |
| 750 | 369 + 1131 | 597 (+1361) | 934 | 161/392/861/1332 | centre 94 % |
| 1000 | 489 + 1254 | 797 (+1561) | 1242 | 579/1132/1908 | centre 96 % |
| 1500 | 1500 | 1197 (+1958) | 1450–1863 mixed | 1500 | centre 93 % |
| 3000 | 3000 | 2387 (+3150) | 2808/3132 | 3000 | centre 96 % |
| 6000 | 6000 | mixed | mixed | 6003 | centre 95 % |

The dominant output ≈ `f0/α` plus grain-rate sidebands — the signature of a time-domain overlap-add
with content advanced `hop_syn/α` per synthesis hop and no phase alignment; the switch around
1.2–1.5 kHz matches the HPS mask's 17-bin frequency median sending low/mid bursts to the
percussive path and high bursts to the harmonic path.

**Root cause (simulated with the exact `hps_render_grains` / `hps_wsola_best_delta` logic):**

| WSOLA target | α=2, 750 Hz | α=2, 200 Hz | α=1.25, 750 Hz | α=0.8, 750 Hz | α=2, 1000 Hz |
|---|---:|---:|---:|---:|---:|
| `hps_grain_cand_prev + hop_syn` (v2, current tree) | 367.7 (0.490) | 99.6 (0.498) | 601.2 (0.802) | 939.2 (1.252) | 1254 (1.254) |
| `hps_grain_x_prev + hop_syn` (simulated "C1") | **750.0 (1.000)** | 171.0 (0.855) | **750.0 (1.000)** | **750.0 (1.000)** | **1000.0 (1.000)** |

The current target is the previous *nominal* candidate advanced by `hop_syn`; the NCC search
returns a constant offset (32 at α=2, 12–13 at α=1.25, −13..−12 at α=0.8) which shifts content but
does not accumulate per grain, so the content still advances `hop_syn/α` per hop. With the
*aligned* previous position as target the waveform continues coherently and pitch is preserved for
periods within the ±64-sample search reach (f ≥ 375 Hz); at 200 Hz (period 240) the offset
saturates at ±64 and alignment degrades to 0.855.

**But C1 as implemented was reverted** (§6.2): in the HPS pipeline the aligned target doubled or
dropped clicks (G3 regression), so the transposition defect remains **open** — the suite carries
`#[ignore = "C1 reverted after its G3 regression (clicks doubled/lost); F3 transposition remains"]
g1_grain_pitch_identity_f3`, and `g1_f3_open_state_without_c1` documents the measured state. The
transposition factor 1/α is still active in v2 and in HpsFix in pairs 1, 2, 5, 6, 7 (α=2, 2, 0.8,
1.25, 1.25) and pair 3 (α=1.25).

### 3.4 F4 — stereo detune probe (winner-take-all reference capture)

Stimulus: 4 s, L = 0.3·sin(2π·440t), R = 0.3·sin(2π·442t); 2 s Hann DFT of output channels.

| System / α | L: 440 Hz | L: 442 Hz | R: 442 Hz | R: 440 Hz | reading |
|---|---:|---:|---:|---:|---|
| HPS v2 2048, α=2 | −16.48 | **−10.46** | −10.46 | −127.9 | L captured by R's 442 (full level) |
| HPS v2 4096, α=2 | −16.50 | −10.48 | −10.46 | −127.8 | same at 4096 → not a resolution issue |
| HPS v2 2048, α=1.25 | −10.68 | −19.47 | −10.46 | −128.4 | L crosstalk −8.8 dBc |
| HPS v2 2048, α=0.8 | −10.46 | −128.5 | −10.46 | −127.9 | clean |
| R3, α=2 | −10.48 | −15.74 | −10.49 | −47.94 | keeps L 440 at full, −5.3 dBc crosstalk |
| R3, α=1.25 | −11.43 | −28.12 | −11.30 | −45.43 | −16.7 dBc crosstalk |
| R3, α=0.8 | −11.71 | −42.96 | −11.83 | −52.30 | clean |
| v2 control: L=R=440 Hz, L 0.3 / R 0.15, α=2 | −10.46 | (−128) | −10.46→−16.48 | — | exact; no crosstalk |

**Conclusion:** with a shared reference channel per peak and both channels' bins locked to the
reference channel's ψ_p, the non-reference channel is frequency-captured whenever the two channels
carry different frequencies inside one peak region (wide/chorused/detuned stereo). Same-frequency
content (including level-panned) is exact. Real-content stereo metrics match R3 (lr_corr 0.722 vs
0.718) because most musical partials share frequency and a constant inter-channel phase — so this
defect is intermittent and not visible in the aggregate metrics. It remains present in Hps v2 and
is **not** fixed in HpsMr (§6.4).

### 3.5 F5 — peak-picking census on the seven owner excerpts

3 s excerpts from 2 s in, mono mix, N=2048 Hann, H=512, 278 frames each; the v2 rule
(`m[k] > m[k−1] ∧ m[k] ≥ m[k+1] ∧ m[k] > 1e-6·max`) vs candidate gates:

| Excerpt | peaks/frame (v2) | < −40 dB re max | bins owned by these | −60 dB floor only | 5-bin + −80 dB floor + valley ≥ 6 dB |
|---|---:|---:|---:|---:|---:|
| orchestral | 260.6 | 73.1 % | 72.1 % | 167.5 | **60.8** |
| polyphonic | 264.6 | 60.9 % | 60.1 % | 187.2 | **57.7** |
| electronic | 268.2 | 56.7 % | 55.9 % | — | — |
| vocal | 263.6 | 69.7 % | 68.1 % | — | — |
| speech | 263.7 | 85.3 % | 83.0 % | 85.7 | **39.1** |
| acoustic | 260.2 | 77.7 % | 76.0 % | — | — |
| ambience | 276.3 | 51.7 % | 50.7 % | — | — |

**Conclusion:** the v2 peak rule segments the spectrum at noise ripples (a quarter of all bins are
"peaks"; 51–83 % of bins sit in regions anchored by peaks below −40 dB). That is quantitatively
confirmed — but the HpsFix attempt to change it (C2) did not improve the listening result (§6).

### 3.6 What the evidence says per owner cell

| Pair (v2 verdict) | Fixed-window evidence | Reading |
|---|---|---|
| 1 orchestral α=2 (R3) | 4096: disc 15→0, fdist 0.34→0.30 but onrec 0.952→0.817 + DRIFT; 1024: onrec 0.971, worst disc 15 | resolution helps sustained dense texture; attacks prefer short → dual-resolution shape |
| 2 dense electronic α=2 (R3) | 4096 best on fc/fdist/disc (3, 0.23, −0.47), onrec 0.716 vs 0.920 at 1024 | clearest long-resolution benefit; onset loss prohibits global 4096 |
| 3 electronic/vocal α=1.25 (HPS win) | 4096 clean flags, 1024 best fc; 2048 flags DISC/FC | v2 wins here; Gate 1 lost it when the phase core was changed → do not change the phase core |
| 4 vocal +5/1.25 (same) | all EXTRA_ONSET; 4096 DRIFT; no window separates | α≈1.07 near unity |
| 5 speech α=0.8 (R3) | EDGE only; disc 4109→3096 monotonic; no onrec/f0 metrics | not explained by window size → phase core / grain |
| 6 acoustic α=1.25 (R3) | every window inside 2–3 decimals | resolution not implicated |
| 7 ambience α=1.25 (same) | no flags/metric differences at all | nothing to fix here |

### 3.7 Pre-declared decision matrix and its outcome

| Question | Evidence | Pre-declared decision | Outcome |
|---|---|---|---|
| Does a single longer fixed window solve the owner's losses? | F1: no window wins; 4096 → onset recall loss, 13 DRIFT, 5 ONSET_RECALL flags | **Reject** any global window change | unchanged |
| Does long resolution help sustained dense harmonic material? | F1 (pair 1/2 disc/fdist), F2 (exact at 4096, broken at ≤2048) | **Yes** for the low/mid band only → Branch A | **Branch A is the surviving design (§7)** |
| Is there a concrete defect in the percussive grain path? | F3 (1/α transposition, simulation-confirmed) | Yes → C1 | **C1 implemented, reverted (G3 click regression); F3 open (ignored test); not carried** |
| Is there a concrete defect in the harmonic phase core? | F4 (WTA capture), F5 (261–265 peaks/frame, 57–85 % tiny), F1 (pairs 5/6/7 unmoved by window) | Yes → C2, C3, C4 | **implemented as `HpsFix`; Gate 1 negative (R3 5, HpsFix 0, ties 2; lost pair 3); none carried (§6)** |
| Is the HPS mask the cause of the four losses? | F1: off2048 ≈ hps2048 on all four cells | No → no mask tuning; deferred §12 | unchanged |
| Is the resampler or formant policy implicated? | all four losses pitch 0; both engines shifted | No → formant stage deferred §5(c) | unchanged |

**Outcome of the pre-declared Stage-1 path.** The Stage-1 acceptance criteria were: tests G0–G9
pass; `Hps` v2 bit-identical; diverse/full metrics no worse; **Gate 1 listening must tie/win the
four R3 cells without losing pair 3 or the ties**. Result: tests passed (111/0/1 ignored) and
`Hps` stayed bit-identical, the diverse screen had 31 flagged cells with no level/stereo cluster,
but the full-run diagnostics did not improve (flagged cells 122→130; `FORMANT_CENTROID` 28→38,
`EXTRA_ONSET` 18→22, `LEVEL` 14→16, `LOUDNESS` 16→17, `EDGE` 1→3, `CPU` 24→25; `ECHO` 9→7,
`SMEAR` 11→9, `DISC` 18→17) and **Gate 1 was negative** — see §6. Per the pre-declared rule the
branch proceeds to **Branch A, rebased on HPS v2** (§7), with no carryover.

---

## 4. Requirements carried from v2 that Branch A must not break

- Interleaved stereo `f32` push/pull; arbitrary chunks; `finish()`/drain idempotent; `reset()`
  bit-identical to a fresh engine; auto-unity bypass unchanged.
- **One global frame schedule** (`a_j, o_j, Δa_j, Δs_j, in_nom, in_step, out_step, α_s, r_s`
  snapshotted at analysis time) → time map `u = α·x + N/2`, zero length error.
- HPS mask/pipeline (`HPS_LT = 4`, `HPS_LF = 8`, `HPS_GAMMA = 4.0`, `HPS_LOOK_MAX = 16`,
  `hps_med_stride`, excess mask, `m_p`/`m_h`, `p` ISTFT + FIFO, continuous grains, `HPS_SEARCH`)
  **unchanged**.
- **The v2 harmonic phase rule is used unchanged in both bands of `HpsMr`:** `phase_lock` as it
  stands in HPS v2 (3-bin local maxima with `PEAK_FLOOR·max`, midpoint regions, backward
  difference IF, one winner-take-all reference channel per peak at all frequencies). No C2/C3/C4
  rule enters `HpsMr`.
- No onset-triggered TD segments, no freeze in `Hps`/`HpsFix`/`HpsMr`.
- Zero allocations, no locks/blocking/printing in `push`/`pull`/`set_params`/`reset`/`finish`.
- `latency_output_frames()` / `latency_media_frames()` formulas unchanged (existing tests pin
  them); no new lookahead.
- Legacy modes `Off`, `Freeze`, `TimeDomain` untouched; **`Hps` (v2) and `HpsFix` unchanged and
  bit-identical** (G0/M11); `HpsFix` remains a rejected diagnostic mode, not a building block.
- **Open defects not addressed by `HpsMr`** (known, measured, carried as risks only):
  - F3 grain transposition (1/α for tonal percussive content; ignored test `g1_…_f3`; C1 reverted).
  - F4 stereo capture by the shared reference channel when channels differ in frequency in a peak
    region (v2 rule retained in both bands).
  - F5 noise-ripple peak segmentation (v2 rule retained in both bands).
  - Mask/grain flags on 25 Hz impulse trains (`syn_clicks_40`) — mask time-median span 170.7 ms.
- Stage-1 (`HpsFix`) invariants (prominence gate, centred IF, stereo split) are **not**
  requirements of `HpsMr`; they live only in the rejected `HpsFix` mode and its tests.

---

## 5. Alternatives evaluated

### (a) Dual / triple-resolution STFT PV with fixed or spectral-valley bands, shared hop/time map

Structure: STFT analysed at several window sizes at aligned centres; different frequency bands
synthesised from the resolution that fits them; one frame schedule / time map. Published basis:
frequency-vs-time resolution trade-off and multi-resolution PV (`01` S16 §5, S19, S20, S30).

- **Dual resolution, `N_lo = 2N` low + `N` high, one hop grid** (the chosen Branch A): with the
  short band at the existing `N = 2048` and hop `H = 512`, `Δa ≤ N/4`; the long window has 12.5 %
  hop. No new grid, no new queue: one analysis centre, one synthesis start, one `(Δa, Δs)`. The
  long band's synthesis window is centred on the same output time (`s_lo = o_j − N/2`), so
  `D = N/2` is unchanged. F2 shows the payoff; F1 shows why the long window must be band-limited.
  Cost: +2 transforms of size `2N` per frame per channel (packed real FFT on the *new* transforms
  only; v2 transforms untouched for bit-identity).
- **Triple resolution** (`2N / N / N/2`): needs a second hop grid/queue (or halved global hop,
  doubling HPS frames) — 2–3× the code/CPU for HF time localization the losses do not implicate.
  **Rejected; revisit if a verdict points at cymbals/highs.**
- **Crossover fixed vs spectral-valley:** fixed `f_x` risks splitting a sustained partial 50/50
  between two phase accumulators (beating); **valley-adaptive** chosen (minimum of smoothed
  harmonic magnitude in `[F_MIN, F_MAX]`, τ = 0.15 s, deterministic, ~30 lines). Fixed kept as
  fallback/initial value and for tests.
- **Time-domain FIR band splitting before separate STFTs:** extra filter stage, ringing near
  transients, adaptive-coefficient switching; **rejected**.
- **A single global longer window (4096):** measured in F1 — **rejected**.

### (b) Phase-vocoder-done-right / phase-gradient (Průša & Holighaus 2017) or NSGF (Ottosen & Dörfler 2017)

- PV-done-right / phase-gradient: new phase engine (derivative integration, hierarchical heap
  propagation, one future frame); heavier than peak locking; listening evidence at α=1.5/2
  (`01` S21); does not address the frequency-resolution trade-off; integration with the HPS mask
  + `p` path is a research project. `HpsFix`'s bounded phase-core change made the listening worse
  (Gate 1) — a new phase model is not the next lever. **Rejected; retained only if phasiness
  persists after Branch A.**
- NSGF: adaptive non-uniform frames, redundancy 3–7 (`01` S20), bespoke transform and state; the
  paper notes instability at large ratios in bass and missed weak transients. **Rejected.**

### (c) Simple formant / envelope correction

- **Both engines currently use shifted formants** (`base_r3` = default R3 PitchTime,
  `OptionFormantShifted`; `cand_pv_hps` shifts by construction). The verdict cannot be explained
  by "R3 preserves formants and we don't". `FORMANT_CENTROID`/`FORMANT_SHAPE` flags measure
  deviation from the policy target relative to R3 (R3 itself deviates: bruno −0.63 st, matt lange
  +4.58 st). F1 shows the flag moves with window length in dense material (pair 2 fc 1.59 at 1024
  → −0.47 at 4096), i.e. it is partly a resolution artifact, not a missing envelope stage; the
  HpsFix run moved the same flag the wrong way (28→38) without any listening gain. **Rejected for
  Branch A; defer** (Gemini agrees).

### (d) Stereo phase refinement: shared reference vs selective linking

- Current (HPS v2): per peak, the louder channel `c*` gives ω̂ and ψ_p; both channels use
  `ψ_c(k) = ψ_p + (φ_c(k) − φ_c*(p))`. For equal-frequency content this preserves inter-channel
  phase exactly; **F4 proves the failure mode**: when the channels carry different frequencies in
  one region, the non-reference channel is captured (L 440 → 442 at α=2 and α=1.25; crosstalk
  −8.8 dBc vs R3 −16.7 dBc at α=1.25).
- The narrow split rule built inside `HpsFix` (peak `p ≥ 400 Hz`, own C3 IFs differ by more than
  `SPLIT_SEP_MIN_HZ + SPLIT_INCOH_K·(inc_L + inc_R)`, own gated peaks within ±2 bins above
  `SPLIT_LEVEL_RATIO·mag_ref[p]`, continuous enter/leave) **does** fix F4 in the synthetic probe
  and keeps same-frequency stereo/mono tests matching v2 (g6, g7, g12–g15), admitting 0.5–1.5 %
  of coincident peaks. But it was listened only as part of the rejected bundle (no R3 cell
  improved, pair 3 lost). A blanket per-channel lock above 1 kHz (the rev-1 C4) destroyed real
  stereo (`lr_corr` 0.854 → 0.109).
- **Decision: not carried into `HpsMr`.** It is the only piece with a defensible isolated
  *feature-level* case; if the F4 capture is ever to be addressed it must be a separate
  single-change candidate (`Hps` v2 + narrow split only), with its own tests and its own listening
  round — never bundled into `HpsMr` (§6.4).

### (e) Grain/WSOLA alignment (raised by F3)

- The TD path is WSOLA with Hann grains: shared-stereo cosine-NCC search of ±`TD_SEARCH` samples
  per grain against a target window. The v2 target is the *nominal* continuation of the previous
  grain. Alternatives: (i) leave as is — 1/α transposition (F3), open; (ii) make the target the
  previous *aligned* position (`hps_grain_x_prev + hop_syn`) — implemented as C1 inside `HpsFix`
  and **reverted**: in the HPS pipeline it doubled or dropped clicks (G3 regression) despite the
  simulation showing pitch identity; (iii) phase-lock the grain path — rejected, more state;
  (iv) plain Hann OLA (`HPS_SEARCH = false`) — rejected, transposition persists and transients
  smear.
- **Decision: not carried.** F3 remains an open, measured defect with an ignored test; any future
  grain fix must first pass the click/echo gates (`g3_wsola_click_on_bed`) and the whole suite,
  then be listened alone. The only remaining bounded path for it is the deferred long-grain slice
  (§12) — and it is not part of Branch A.

### Rejected summary

| Alternative | Why rejected |
|---|---|
| `HpsFix` (C2 + C3 + narrow C4 as a bundle) | Gate 1 negative: R3 5, HpsFix 0, ties 2; lost v2 win pair 3; no R3 cell improved; no carryover (§6) |
| C1 aligned WSOLA target | G3 regression: clicks doubled/lost in the HPS pipeline; reverted before listening; F3 open |
| C2 whole-region gated peak locking | lost 0.44 dB median / 1.40 dB max level (bins 5–15 out of a peak locked to the wrong IF); the landed ±2-bin variant is part of the rejected HpsFix |
| C4 blanket per-channel locking above 1 kHz | destroyed real stereo (`lr_corr` 0.854 → 0.109) |
| Single global longer window (4096) | F1: no fixed window wins; onset recall loss, 13 DRIFT, 5 ONSET_RECALL flags |
| RTPGHI / phase-gradient / NSGF | new phase engine, heavier, unproven; HpsFix's bounded phase change already hurt listening |
| Triple resolution | separate hop grid/queue or halved global hop (2–3× code/CPU); not targeting measured losses |
| Fixed crossover / FIR band split | split-partial beating; Gibbs ringing + adaptive coefficients |
| Formant/envelope correction | both engines shifted; flags relative to R3; partly a resolution artifact |
| Mask parameter tuning | F1: off2048 ≈ hps2048 on the four losses; not the locus |
| Granular-engine expansion | out of scope; bounded deferred slice only (§12) |
| Packed FFT on v2 call sites | breaks HPS v2 bit-identity; long-band-only packing is used instead |

---

## 6. Stage 1 (`HpsFix`): landed implementation, Gate 1 outcome, carryover decision

`TransientMode::HpsFix` was implemented (one worker pass) from the rev-1 §6 spec, verified, and
listened. This section is the record: what landed, what the round said, and why nothing is carried
into `HpsMr`. **`HpsFix` is rejected; the rev-1 C1–C4 specification is withdrawn and superseded by
this section.**

### 6.1 Gate 1 outcome (valid, NEGATIVE)

- **Runs:** full `20261219-160341_full_7f1e59` — 25 items × 18 cells × 2 systems (`base_r3`,
  `cand_pv_hps_fix` with `--transients hps-fix`) = 900 renders, 0 fails, 0 skipped, 91 `ALIGN_LOW`;
  diverse screen `20261219-155945_diverse_889a39` — 272 renders, 0 fails, 31 flagged cells.
- **Bundle:** the same 7 diverse cells as the HPS v2 round + one randomized null control;
  answers `ab/hpsfix-votes/`, `ab/scored.json` → `valid: true`, null control agree 1/1.
- **Verdicts** (`decoded`):

| Pair | Cell | Class | α | HPS v2 round | **Gate 1 (HpsFix)** |
|---:|---|---|---:|---|---|
| 1 | `div_bruno_mars_24k_magic__p+0__t0.50` | polyphonic / dense electronic | 2.00 | R3 | **R3** |
| 2 | `div_edward_shearmur_kpax__p+0__t0.50` | orchestral | 2.00 | R3 | **R3** |
| 3 | `div_frou_frou_flicks__p+0__t0.80` | electronic/vocal | 1.25 | **HPS** | **R3** (v2's win lost) |
| 4 | `div_annie_lennox_thousand_things__p+5__t1.25` | vocal +5 st | 1.07 | same | **same** |
| 5 | `div_absolution_gap__p+0__t1.25` | speech | 0.80 | R3 | **R3** |
| 6 | `div_america_last_unicorn__p+0__t0.80` | acoustic | 1.25 | R3 | **R3** |
| 7 | `div_atmo_marienplatz__p+0__t0.80` | ambience | 1.25 | same | **same** |
| 8 | null control | — | — | agree | **agree** |

**Tally: R3 wins 5, HpsFix wins 0, ties 2, null agreed.** (Pair numbers in the table are the
Gate 1 bundle order; the HPS v2 round of §2.1 used a different order — cells and verdicts are what
matter. In the v2 numbering the lost win is v2 pair 3, frou frou; the four R3 cells are v2 pairs
1, 2, 5, 6.) HpsFix loses the v2 pair-3 win and improves none of the four R3-win cells.
**Decision: `HpsFix` is rejected** — not a replacement, not a building block. It stays in the tree only as a rejected diagnostic mode so its probes/tests
(`pv_hps_fix.rs`, g0–g18) remain reproducible.

### 6.2 What actually landed (implementation record; rev-1 spec deviations)

- **C1 — reverted.** The aligned WSOLA target (`hps_grain_x_prev + hop_syn`) doubled or dropped
  clicks in the HPS pipeline (G3) and was reverted before listening; `hps_render_grains` is v2's.
  `g1_grain_pitch_identity_f3` remains `#[ignore = "C1 reverted after its G3 regression (clicks
  doubled/lost); F3 transposition remains"]`; `g1_f3_open_state_without_c1` prints the open state.
  The F3 transposition is **not fixed** anywhere in the tree.
- **C2 — landed narrower than planned.** The rev-1 rule (gated peaks own their whole midpoint
  regions) lost **0.44 dB median / 1.40 dB max** of level on the diverse corpus: bins 5–15 out of
  a peak were locked to the peak's IF, and the per-hop mismatch `(Δs − Δa)(ω_p − ω_k)` (≈ 0.3
  rad/bin at α=1.25) made them add incoherently across the 4× OLA overlap. Landed instead: the
  **v2 dense background lock is kept** (every local maximum of `mag_ref` owns its midpoint region,
  shared reference, but with the C3 trapezoidal IF) and `pick_peaks_gated` peaks only lock a
  **±2-bin neighbourhood** (`PEAK_LOCK_RADIUS = 2`, clamped to the midpoint region). Dense-lock
  level parity: white noise −0.55 dB with dense lock vs −2.25 dB with per-bin own IF; median
  level difference vs HPS ≈ −0.05 dB after the correction.
- **C3 — landed as planned.** Trapezoidal IF (backward + forward phase difference over
  `Δa_j + Δa_{j+1}`, forward frame read from the already-queued slot `(s+1) mod q_cap`, backward
  fallback when `s + 1 > hps_last_real`), applied both to the dense background and to the gated
  neighbourhoods.
- **C4 — landed as a narrow split rule.** Blanket per-channel locking above `F_LOCK = 1 kHz`
  (rev-1 C4) destroyed real stereo (lennox p0 t0.8: `lr_corr` 0.854 → 0.109, `ms_ratio` −11.0 →
  −0.95 dB). Landed: `F_LOCK_HZ = 400`; a peak `p ≥ k_lock` splits per channel only when the two
  channels' own C3 IF estimates differ by more than
  `SPLIT_SEP_MIN_HZ + SPLIT_INCOH_K·(inc_L + inc_R)` (1.0 Hz + 3.0·incoherence; `inc = |ω̂⁻ − ω̂⁺|`
  Hz at each channel's own gated peak within ±2 bins above `SPLIT_LEVEL_RATIO·mag_ref[p]` = 0.25);
  on diverse stereo excerpts `inc` is 7–10 Hz at the median coincident peak, so only 0.5–1.5 % of
  coincident peaks pass; F4 (440/442) splits; entering a split starts from `prev_syn`; leaving it
  halves the residual offset per shared frame.
- **Added, not in the rev-1 plan:** crossover candidate coverage without dead bands (tests
  g10/g11).
- **Verification:** `cargo test -p soundapp-stretch --release` → **111 passed, 0 failed, 1
  ignored**; `lab.py selftest` → 27 passed; an independent read-only DSP review found no remaining
  correctness bug in HpsFix. Unchanged: frame schedule, mask, latency, queue, preallocated
  streaming model.

### 6.3 Metrics (screen only — listening decides)

Full run `20261219-160341_full_7f1e59` vs v2 `20261219-111038_full_ad9c02` (both 900 renders):

| Flag | HPS v2 | HpsFix | | Flag | HPS v2 | HpsFix |
|---|---:|---:|---|---|---:|---:|
| flagged cells | 122 | **130** | | ECHO | 9 | 7 |
| FORMANT_CENTROID | 28 | **38** | | SMEAR | 11 | 9 |
| EXTRA_ONSET | 18 | **22** | | DISC | 18 | 17 |
| CPU | 24 | 25 | | DRIFT | 16 | 16 |
| LEVEL / LOUDNESS | 14 / 16 | 16 / 17 | | EDGE | 1 | 3 |
| FORMANT_SHAPE | 7 | 9 | | ONSET_LATE (new) | 0 | 1 |

Non-unity aggregates: `onset_recall` mean 0.797→0.802; `extra_onset_rate` 0.137→0.143;
`formant_centroid_err_st` mean −0.180→−0.081; `formant_dist_db` 1.588→1.606; `lr_corr` 0.722→0.722;
`mono_loss_db` 6.47→6.41; `rms_vs_src_db` −0.511→−0.547; `lufs_delta_src_db` −0.559→−0.600;
`disc_events` 826.9→832.2; `rtf_cpu` 0.076→0.080. Diverse screen: 31 flagged cells
(`DISC 1, DRIFT 4, EXTRA_ONSET 8, FORMANT_CENTROID 15, FORMANT_SHAPE 4, LOUDNESS 2`), no
level/stereo cluster.

Owner cells (v2 → HpsFix): bruno fc 0.25→1.27, fdist 0.56→1.10, onrec 0.795→0.773; edward fc
0.95→1.05, disc 7→9; **frou (the lost win)**: onrec 0.875→0.885, extra 0.088→0.043, fc 0.15→0.12,
fdist 0.34→0.33 — the metrics slightly *improved* while the owner preferred v2, i.e. the
regression was not visible to the lab metrics; lennox extra 0.060→0.167; america onrec 0.761→0.702,
extra 0.451→0.596; atmo lr_corr 0.432→0.427, mono 1.49→1.51.

### 6.4 Isolated evidence per piece vs the listening regression — carryover decision

| Piece | Isolated evidence (non-listening) | Listening evidence | Carry into `HpsMr`? |
|---|---|---|---|
| C1 aligned WSOLA target | simulation: pitch identity within reach; gate G3 regression: clicks doubled/dropped in the HPS pipeline | none (reverted before the round) | **No.** F3 transposition stays open (`#[ignore]` test); any future grain fix must pass G3 and the click tests, then be listened alone |
| C2 prominence-gated peaks (±2-bin neighbourhood; dense background kept) | g5 peak census, g16 level parity (median −0.05 dB vs HPS), g17 noise/background, g18 vertical coherence; the rev-1 whole-region variant lost 0.44–1.40 dB | inside the rejected bundle only: no R3 cell improved, pair 3 lost; full-run FORMANT_CENTROID 28→38, EXTRA_ONSET 18→22 | **No** — no isolated listening support; aggregate diagnostics moved the wrong way |
| C3 trapezoidal IF (all bins in the dense lock) | g4 IF accuracy tests; second-order estimate by construction | same bundle only | **No** — touches every bin; largest unquantified confounder, no listening support |
| C4 narrow stereo split | F4 capture fixed (g6); same-frequency stereo, anti-phase, mono, level parity vs v2 (g7, g12–g15); admits 0.5–1.5 % of coincident peaks | same bundle only | **No by default.** The only piece with a defensible isolated *feature* case; at most a separate single-change candidate (`Hps` v2 + narrow split only) after the `HpsMr` verdict, with its own tests and listening round — never bundled |
| Crossover dead-band coverage (g10/g11) | HpsFix-specific (shared crossover logic) | — | **No** — Branch A has its own valley crossover and M2 |
| `HpsMr` inherited from HpsFix | — | — | **None.** `HpsMr` uses `phase_lock` (v2) only; it must not call `phase_lock_fix`, `pick_peaks_gated`, or any HPS_FIX constant |

**Rule applied.** The round rejected the bundle; no piece has isolated *listening* support; the
strongest isolated evidence (C4) is feature-level only. Therefore **`HpsMr` carries none of C1–C4
and is HPS v2 plus the dual-resolution harmonic core — a one-dimension change.**

### 6.5 State left in the repository (for the next worker)

- `TransientMode` now has `Hps`, `HpsFix` (lib.rs:110–125); `hps_pipeline()` matches
  `Hps | HpsFix` (1071–1077); `hps_fix()` is `mode == HpsFix` (1080–1082); `pick_peaks_gated`
  (≈215); `phase_lock_fix` (≈2503–…); constants `PEAK_REL_FLOOR_DB=-80`, `PEAK_VALLEY_RATIO=2.0`,
  `F_LOCK_HZ=400`, `SPLIT_SEP_MIN_HZ=1.0`, `SPLIT_INCOH_K=3.0`, `SPLIT_LEVEL_RATIO=0.25`,
  `PEAK_LOCK_RADIUS=2` (79–108).
- `phase_lock` (v2, ≈2361–…) and `hps_render_grains` (v2 target, C1 reverted) are untouched;
  `hps_synthesise_next` calls `phase_lock` for `Hps` and `phase_lock_fix` for `HpsFix`.
- Tests: `pv_hps_fix.rs` (g0–g18, 1 ignored = `g1_grain_pitch_identity_f3`), `pv_hps.rs` h1–h13
  (v2 golden semantics), `cli.rs`/`no_alloc.rs` include `hps-fix`.
- Lab: `systems.json` has `cand_pv_hps_fix`; `cand_pv_hps_mr` must be added as a config-only entry
  when the branch is implemented.
- Keep `HpsFix` code and tests intact; `HpsMr` is additive and must leave `Hps` and `HpsFix`
  bit-identical (G0/M11).

---

## 7. Branch A: `HpsMr` dual-resolution harmonic core (rebased on HPS v2)

**Status:** the only active candidate design. `HpsMr` = **HPS v2** (`TransientMode::Hps`) + the
dual-resolution harmonic core. It uses the v2 `phase_lock` rule in both bands, the v2 grain path
(C1 not carried; F3 open), and the v2 mask. It must not call `phase_lock_fix`, `pick_peaks_gated`,
or any HpsFix constant. `Hps` and `HpsFix` remain selectable and bit-identical (M11/G0).
The v2 defects measured in F3/F4/F5 are deliberately retained (single-variable change); they are
known risks, not targets of this branch (§4, §13).

```
raw input x[n]
  │
  ├─ HPS pipeline at N (UNCHANGED: doc 10/11 and Hps v2)
  │     analyse frame j (N FFT) → slot (X_N, Y) → masks m_p/m_h (excess, γ=4)
  │     → p ISTFT (N) → p FIFO → continuous grains (TD_WIN 128 / hop 64 / search 64,
  │        v2 nominal-target WSOLA; C1 reverted)
  │     (NEW) valley crossover fx_j computed here from m_h·Y and stored in the slot
  │
  └─ harmonic synthesis for slot j (same frame schedule a_j, o_j, Δa_j, Δs_j, α_s, fx_j)
        │
        ├─ HIGH band (N = 2048):  magnitude B_hi(f)·m_h·|X_N|, phases/synth = v2 phase_lock
        │      → real IFFT N → × w_N → short ring (len 2N) at o_j
        │
        ├─ LOW band (2N = 4096):  NEW forward real FFT of x at a_j (window 2N, from raw ring)
        │      → magnitude B_lo(f)·m_h_interp(f)·|X_2N|, original phases
        │      → NEW phase_lock_lo = the v2 rule at 2N (own prev_phi_lo/prev_syn_lo),
        │        same Δa, Δs
        │      → real IFFT 2N → × w_2N → long ring (len 2N) at o_j − N/2
        │
        ├─ PERCUSSIVE path (UNCHANGED: v2 grains) → percussive ring (len 2N) at grain_u
        │
        └─ finalize n ∈ [out_emitted, max(0, o_{j+1} − N/2)):
               y = ola_hi/norm_hi + ola_lo/norm_lo + ola_p/norm_p → PV FIFO → resampler → out
```

### 7.1 Frame schedule and time map (unchanged)

`hps_analyse_next` keeps producing the existing slot schedule: frame `j` at integer analysis
centre `a_j`, synthesis start `o_j = round(out_pos)`, `Δa_j = a_j − a_{j−1}`,
`Δs_j = o_j − o_{j−1}`, `in_step`, `out_step` from `α_s`, `r_s` and `α_s` stored per slot
(`hps_slot_*`). Time map is unchanged:

\[
u=\alpha x+\frac{N}{2},\qquad \alpha=\frac{r_p}{\beta},\qquad D=\frac{N}{2}\ \text{(output frames)}
\tag{12.1}
\]

Short band frame `j`: analysis window `[a_j−N/2, a_j+N/2)`, synthesis window `[o_j, o_j+N)`,
centre `o_j+N/2 = α·a_j + D` ✔. Long band frame `j`: analysis window `[a_j−N, a_j+N)` (length
`2N`), synthesis window `[o_j−N/2, o_j+3N/2)` (length `2N`), centre `o_j + N/2 = α·a_j + D` ✔ —
**same content maps to the same output instant**. Percussive grains: `x_left = in_nom −
(N/2)/α`, unchanged ⇒ same map ✔.

### 7.2 Crossover valley (deterministic)

Computed in `hps_process_p_next` for frame `P` (slot `P`), after `hps_mh[P,·]` is filled, from
the **harmonic** masked magnitude `H_k = m_h(k)·Y(k)`:

- Range: `F_MIN = 0.015·Fs`, `F_MAX = 0.06·Fs` (720–2880 Hz at 48 kHz); bin range
  `k_min = max(1, ceil(F_MIN·N/Fs))`, `k_max = min(N/2−1, floor(F_MAX·N/Fs))` (31…122 at
  N = 2048, 48 kHz).
- Frequency smoothing (5-bin window, clamped at the ends):
  `S_k = (1/5)·Σ_{d=−2..2} m_h(clamp(k+d))·Y(clamp(k+d))`.
- Valley bin `k* = argmin_{k ∈ [k_min,k_max]} S_k` (ties → smaller `k`), `f_val = k*·Fs/N`.
- Temporal smoothing (one-pole, τ_x = 0.15 s, per frame using the slot's `Δs`):
  `fx ← fx + (1 − exp(−Δs_P/(τ_x·Fs)))·(f_val − fx)`, then clamp to `[F_MIN, F_MAX]`.
  Reset/first frame: `fx = 0.5·(F_MIN+F_MAX)`. Store `hps_slot_fx[slot] = fx` (`f32` Hz).
- Deterministic and chunk-invariant: depends only on frame spectra and `Δs`.

Band masks (smoothstep over `[fx−Δf, fx+Δf]`):

\[
\Delta f = \max\!\left(\frac{2\,F_s}{N},\ 0.03\,f_x\right),\qquad
B_{hi}(f)=\operatorname{smoothstep}\!\left(\frac{f-(f_x-\Delta f)}{2\Delta f}\right),\qquad
B_{lo}(f)=1-B_{hi}(f)
\tag{12.2}
\]

with `smoothstep(u) = u²(3−2u)` for `u ∈ [0,1]` clamped, 0 below, 1 above. `B_hi(0) = 0`,
`B_lo(Fs/2) = 0`. At `N = 2048, 48 kHz` and `fx ≈ 1.2 kHz`: `Δf ≈ 47 Hz` (±2 bins).

### 7.3 High band (short window: existing `N = 2048` path, `B_hi` magnitude weighting only)

For slot `j` (synthesised in order, as today):

\[
A^{hi}_c(k)=B_{hi}(f_k)\,m_h(j,k)\,|X_{N,c}(j,k)|,\qquad
A^{hi}_{\mathrm{ref}}(k)=\sqrt{A^{hi}_L(k)^2+A^{hi}_R(k)^2}
\tag{12.3}
\]

- Phases and phase locking are the **existing v2 code** (`phase_lock`, unchanged): 3-bin local
  maxima on `A^{hi}_ref` with floor `PEAK_FLOOR·max` (1e-6), midpoint regions, reference channel
  `c* = L if A^{hi}_L(p) ≥ A^{hi}_R(p) else R`, backward-difference IF, `ψ_p = wrap(prev_syn_c*[p]
  + ω̂·Δs)`, `ψ_c(k) = wrap(ψ_p + β(φ_c(k) − φ_c*(p)))`, β = 1.
- Only two things change at the call site: the magnitude arrays are `A^{hi}_L/R` (i.e.
  `mag_l/r/ref` are computed as `B_hi(k)·m_h·|X_N|`) and DC/Nyquist are multiplied by
  `B_hi(0) = 0` / `B_hi(N/2)` (DC goes to the long band). The `phase_lock` function itself is not
  modified, so `Hps` is bit-identical.
- Real inverse FFT `N` → `×w_N` → `ola_l/ola_r` at `o_j`, `norm += w_N²` (ring length `2N`, §8.4).
- State: the existing `prev_phi_l/r`, `prev_syn_l/r` remain the high-band state.

### 7.4 Low band (long window `N_lo = 2N = 4096`, v2 lock rule at 2N)

Computed in `hps_synthesise_next` for slot `j` (input is guaranteed available, §8.3).

1. **Analysis**: extract `x[a_j−N … a_j+N)` from the raw input ring (zeros outside the stream),
   multiply by `w_lo = hann_periodic(2N)`, forward real FFT → `X_lo,c(k)`, `k = 0…N` (`n_bins_lo =
   N+1`, `Ω^{lo}_k = 2πk/(2N)`, `f_k = k·Fs/(2N)`, bin width 11.7 Hz at 48 kHz).
2. **Mask transfer** (harmonic fraction and crossover at 2N bins): for `f_k = k·Fs/(2N)`, let
   `κ = k/2` in N-bin coordinates and interpolate the slot's `m_h` linearly:
   \[
   m_h^{lo}(k)=m_h\!\left(\lfloor\kappa\rfloor\right)+(\kappa-\lfloor\kappa\rfloor)\left(m_h(\lfloor\kappa\rfloor+1)-m_h(\lfloor\kappa\rfloor)\right)
   \tag{12.4}
   \]
   (clamped indices; `m_h(N/2)` for the top). Band mask `B_lo(f_k)` from (12.2).
   `h(k) = B_lo(f_k)·m_h^lo(k)`; magnitudes `A^{lo}_c(k) = h(k)·|X_lo,c(k)|`;
   `A^{lo}_ref(k) = sqrt(A^{lo}_L² + A^{lo}_R²)`; phases `φ^{lo}_c(k) = atan2(Im,Re)`.
3. **Long-resolution phase locking = the v2 rule at 2N, with its own state** (`prev_phi_lo_l/r`,
   `prev_syn_lo_l/r`). Exactly the v2 rule:
   - peaks on `A^{lo}_ref` over `[1, N−1]`: `A > A_{p−1} ∧ A ≥ A_{p+1} ∧ A > PEAK_FLOOR·max(A[1..N])`
     (`PEAK_FLOOR = 1e-6`, the v2 constant), fallback argmax; midpoint regions split the band;
   - per peak `p`: own IF from the reference channel's phases (**backward difference**; the
     long-band spectrum is computed on the fly and no future long spectrum is stored):
   \[
   \hat\omega_p=\Omega^{lo}_p+\frac{\operatorname{wrap}\big(\varphi^{lo}_{c}(j,p)-\varphi^{lo}_{c}(j-1,p)-\Omega^{lo}_p\Delta a_j\big)}{\Delta a_j},
   \qquad
   \psi_p=\operatorname{wrap}\big(\psi^{lo}_{c}(j-1,p)+\hat\omega_p\Delta s_j\big)
   \tag{12.5}
   \]
   \[
   \psi^{lo}_c(j,k)=\operatorname{wrap}\Big(\psi_p+\beta\big(\varphi^{lo}_c(j,k)-\varphi^{lo}_{c}(j,p)\big)\Big),\qquad k\in R_p
   \tag{12.6}
   \]
     with reference channel `c = argmax_c A^{lo}_c(p)` shared by both channels (v2 winner-take-all
     rule at all frequencies); first frame / after reset: `ψ^lo = φ^lo`.
   - Synthesis spectrum `Ŷ_c(k) = A^{lo}_c(k)·e^{jψ^{lo}_c(k)}` (`k=1…N−1`), DC/Nyquist real
     masked (`h(0)·Re X_lo(0)`, `h(N)·Re X_lo(N)` = 0 at Nyquist).
   - The long band therefore makes the same F4/F5 trade-off as v2 in its band: noise-ripple peaks
     exist at 2N resolution too, and a channel-detuned partial pair inside one 2N region is
     subject to the same shared-reference capture. This is accepted for the single-variable test;
     neither is fixed here (§6.4).
4. **Synthesis**: real inverse FFT `2N` → `y_c[n]`; write windowed at `s_lo = o_j − N/2`:
   `ola_lo_c[(s_lo+n) mod 2N] += w_lo[n]·y_c[n]` (`abs = s_lo+n ≥ 0` only),
   `norm_lo[(s_lo+n) mod 2N] += w_lo[n]²` (channel L loop). At α = 1 and `u ≥ D`, the Hann²
   normalizer reconstructs the band signal exactly (WOLA identity; synthesis window applied at
   the same frame index as analysis, §8.1).
5. Update `prev_phi_lo_l/r ← φ^lo`, `prev_syn_lo_l/r ← ψ^lo`.

No randomness, no dither, no per-band level scaling.

### 7.5 Output combination

At finalization of output sample `n < max(0, o_{j+1} − N/2)`:

\[
y_c[n]=\frac{\mathrm{ola}_c[n]}{\max(\mathrm{norm}[n],10^{-4})}
+\frac{\mathrm{ola\_lo}_c[n]}{\max(\mathrm{norm\_lo}[n],10^{-4})}
+\frac{\mathrm{ola\_p}_c[n]}{\max(\mathrm{norm\_p}[n],10^{-4})},
\qquad c\in\{L,R\}
\tag{12.7}
\]

(each term is 0 when its own normalizer is below 10⁻⁴); all ring slots of all three rings are
then cleared. Each stream is normalized independently (complementary components must be summed,
not crossfaded — doc 10 §5.7). Result goes into the unchanged PV FIFO and resampler.

### 7.6 HPS percussive path and legacy paths

- `hps_process_p_next` mask logic (`E = (Y−H̃)+`, `P̃ = median_freq(E)`, `M_p = P̃^γ/(H̃^γ+P̃^γ)`,
  `m_p = M_p·E/Y`, `m_h = 1−m_p`, γ = 4), `p` ISTFT/FIFO, `hps_render_grains` (**v2, nominal-target
  WSOLA; C1 not carried**), `hps_wsola_best_delta`, `hps_x_max`, `hps_can_*` readiness are as
  HPS v2.
- `Hps` (v2) stays exactly as it is; `HpsFix` stays as it is (rejected diagnostic); `HpsMr` is a
  new variant sharing the HPS pipeline via `mres: bool` (`TransientMode::HpsMr`). Dispatch:
  `hps_pipeline()` matches `Hps | HpsFix | HpsMr`; `hps_fix()` stays `mode == HpsFix` (so `HpsMr`
  runs the v2 phase lock); `mres = mode == HpsMr`. `HpsMr` sets ring length `2N`, applies
  §7.2–7.5 and the `N/2` finalization lag.
- `Off`, `Freeze`, `TimeDomain` paths untouched; no onset-triggered TD in `Hps`/`HpsFix`/`HpsMr`.

### 7.7 Packed real FFT — long-band transforms only

`RealFft` currently runs a full `N`-point complex radix-2 FFT on real input (`im` zeroed). **The
v2 call sites are not changed** (packing them would change HPS v2's arithmetic and break
bit-identity). The new long-band transforms use a new packed helper (`forward_real`/`inverse_real`
on a `ComplexFft(N)`), which halves the new transforms' cost without touching `Hps`/`HpsFix`.

Forward (`x[0..N]` real → `X[0..=N/2]`, `N` even):
\[
z[m]=x[2m]+i\,x[2m+1]\ (m=0\ldots\tfrac N2-1),\qquad Z=\mathrm{FFT}_{N/2}(z)
\]
\[
X[k]=\tfrac12\big(Z[k]+\overline{Z[\tfrac N2-k]}\big)-\tfrac i2\,W_N^k\big(Z[k]-\overline{Z[\tfrac N2-k]}\big),
\quad W_N^k=e^{-2\pi i k/N},\quad k=0\ldots\tfrac N2
\tag{12.8}
\]
(index `N/2` wraps to 0). Inverse (`X[0..=N/2]` Hermitian → `x[0..N]` real):
\[
E[k]=\tfrac12\big(X[k]+\overline{X[\tfrac N2-k]}\big),\quad
O[k]=\tfrac12 W_N^{-k}\big(X[k]-\overline{X[\tfrac N2-k]}\big),\quad Z[k]=E[k]+iO[k],
\quad k=0\ldots\tfrac N2-1
\tag{12.9}
\]
`z = IFFT_{N/2}(Z)` (scaled `1/(N/2)`), `x[2m]=Re z[m]`, `x[2m+1]=Im z[m]`.
Here `N` is the length of the real transform (for the long band, `2N` window: the complex FFT is
`N`-point). Verified against the existing complex transform in M0.

---

## 8. Branch A exact semantics

### 8.1 Time map, alignment, finalization

- Alignment delay: `D = N/2` output frames — **unchanged**:
  `latency_output_frames() = round(N/(2·r_s))`, `latency_media_frames() = round(N·β_s/(2·r_s))`
  (`hps_slot_r` per-slot step handling in `run_resampler` unchanged).
- Finalization frontier after synthesising slot `j`: long-band next window start
  `o_{j+1} − N/2`. `hps_finalize_until` is called with `max(0, o_{j+1} − N/2)` instead of
  `o_{j+1}`. (Short band and grains will never touch samples `< o_{j+1}`; long band will never
  touch samples `< o_{j+1} − N/2`.)
- Per-slot finalized count: `(o_{j+1} − N/2) − (o_j − N/2) = Δs_j` (same as v2); PV FIFO and
  resampler logic unchanged.
- Unity reconstruction at α = 1: for content `x ≥ 0` (output `u ≥ D`), all frames covering the
  content map it to the same `u` and all have non-negative synthesis start, so the Hann² WOLA is
  exact in each band; band masks (12.2) are complementary in frequency (ripple only in the
  narrow transition, §13). Output for `u < D` is the pre-history ramp and is trimmed by
  `--exact` / tests.

### 8.2 Latency and lookahead

- Input lookahead required to synthesise frame `S`:
  - HPS mask/p readiness (unchanged): `Fp > x_max(S)` ⇒ analysis reached at least frame
    `S + look + need_k` (stride `look = 4·ceil(α)`, `need_k` as `hps_need_k`) with input
    `≥ a_{S+look+need_k} + N/2`.
  - Long-band analysis needs input `≥ a_S + N` and history `≥ a_S − N`.
  - **Proof that the existing readiness covers the long band** **[DER]**: for α ≥ 1,
    `look·Δa = 4·ceil(α)·H/α ≥ 4H = N`; for α < 1, `look·Δa = 4·H = N`. Hence the p-readiness
    condition already implies `total_in ≥ a_S + N + N/2 > a_S + N`. No new readiness gate and no
    increase in mask lookahead.
  - The long band uses the backward-difference IF only (§7.4), so it reads no future long
    spectrum; no forward-frame read is added anywhere in `HpsMr`.
- **Start delay** (input frames before the first output sample is emitted): first slot `j0` with
  `o_{j0+1} − N/2 > 0`; input needed `= max(a_{j0} + N, a_{k(j0)+look} + N/2)` where `k(j)` is
  the p-frame lead. Computed from the code constants (`HPS_LT=4`, stride `ceil(α)`, `q_cap = 42`):

| α | Δa | stride | look | j0 | v2 start (input / ms) | **Branch A start (input / ms)** | Δ ms |
|---:|---:|---:|---:|---:|---:|---:|---:|
| 0.50 | 512 | 1 | 4 | 4 | 3072 / 64.0 | 4096 / **85.3** | +21.3 |
| 0.80 | 512 | 1 | 4 | 2 | 3072 / 64.0 | 3072 / **64.0** | 0 |
| 1.00 | 512 | 1 | 4 | 2 | 3584 / 74.7 | 3584 / **74.7** | 0 |
| 1.25 | 410 | 2 | 8 | 2 | 4710 / 98.1 | 4710 / **98.1** | 0 |
| 2.00 | 256 | 2 | 8 | 2 | 3840 / 80.0 | 3840 / **80.0** | 0 |
| 4.00 | 128 | 4 | 16 | 2 | 4096 / 85.3 | 4096 / **85.3** | 0 |

  (N = 2048, 48 kHz; at N = 4096: start 149–171 ms, only α = 0.5 grows.) The alignment delay
  itself stays 21.3 ms at pitch 0. The output stream is produced `N/2` output frames later than
  v2 (finalization lag), but its time alignment is identical.
- Parameter-change latency: the slot snapshot (`α_s`, `Δa`, `Δs`, `fx`) is fixed per slot; all
  streams use the same snapshot. The lead is unchanged (≤ 12 frames × H at α = 4 = 128 ms + 20 ms
  smoothing + app ring 85 ms < 400 ms at N = 2048).

### 8.3 Queue / readiness (unchanged)

`hps_q_cap = 2·HPS_LOOK_MAX + 2 + max_need_k = 42` (N = 2048), `hps_a/p/s` stage counters,
`hps_can_analyse`, `hps_can_process_p`, `hps_can_synthesise`, `hps_upto_after_p`, mask stride,
EOF limit `hps_a_limit` are **unchanged**. The long-band forward FFT runs inside
`hps_synthesise_next` from the raw input ring; no new slot queue or stored long spectra.

### 8.4 Ring and FIFO capacities

- Output rings (short harmonic `ola_l/ola_r/norm`, long harmonic `ola_lo_l/ola_lo_r/norm_lo`,
  percussive `ola_p_l/ola_p_r/norm_p`) all have length **`ring_cap = 2N`** when `mres`, `N`
  otherwise (so `Hps`/`HpsFix` keep `N`, bit-identical). Writes:
  - short: `[o_j, o_j+N)`; finalizer frontier `o_j + Δs − N/2`; max lag `1.5N − Δs < 2N` ✔
  - long: `[o_j−N/2, o_j+1.5N)`; frontier `o_j + Δs − N/2`; max lag `2N − Δs < 2N` ✔
  - percussive: writes `< o_{j+1} + TD_WIN`; frontier `o_{j+1} − N/2`; lag `N/2 + TD_WIN (= 1152)
    < 2N` ✔
  Slot index = `abs.rem_euclid(ring_cap)` for the HPS/HpsFix/HpsMr paths; legacy
  `finalize_pv_until` / `synth_channel` keep `% n`.
- Long-band synthesis start `s_lo = o_j − N/2` can be negative only for the first frames; writes
  and normalizer additions with `abs < 0` are skipped (pre-stream zeros) — same rule as `p` OLA.
- **Raw input ring** must retain from `a_S − N` (long window history) to `total_in`; the drop
  after synthesis uses `keep_in = a_S − N` in `mres` (v2/HpsFix use `hps_next_centre() − N/2`).
  Capacity: `in_cap = max(old_cap, MAX_CHUNK_FRAMES + q_cap·H + 2N + 64)` = **33 856** frames at
  N = 2048 (old 16 448); bound `total_in − a_S ≤ MAX_CHUNK_FRAMES + (q_cap−1)·H + N/2` and
  retention `+N` ⇒ ≤ 32 256 < 33 856 ✔. At N = 4096 the formula scales.
- `p` FIFO, p OLA ring, PV FIFO, output FIFO, `hps_x_max`, grain renderer: unchanged (v2).
- EOF (`hps_finish_tail`): last slot `S_last = hps_s − 1`; finalization end
  `pv_end = o_last + N + N/2 = o_last + 1.5N` (long window end) instead of `o_last + N`;
  `rs_stop = pv_end + 1.0`. `hps_drained` unchanged. Tail frames (`hps_a_limit`) use zero-padded
  raw input for the long band automatically (`sample_abs` returns zeros past `total_in`).

### 8.5 Reset / seek / bypass

- Seek = `reset()` + feed from a new position (unchanged); no timestamps.
- `clear_data_state` additions for `mres`: zero `ola_lo_l/ola_lo_r/norm_lo`, `mag_lo_l/r/ref`,
  `phi_lo_l/r`, `prev_phi_lo_l/r`, `syn_lo_l/r`, `prev_syn_lo_l/r`, `peaks_lo/reg_lo_lo/reg_hi_lo`
  (clear), `hps_slot_fx.fill(INIT_FX)`, `fx = INIT_FX`, long scratch zeroed. All existing
  HPS/reset state unchanged. Output after reset is bit-identical to a fresh engine.
- Bypass unchanged (neutral + auto_bypass copies input bit-exact, zero latency).

### 8.6 Dynamic parameters

- `set_params` → targets; `r_s`/`α_s` smoothing, slot snapshot, queue and resampler logic
  unchanged. Long band uses the slot's `Δa`, `Δs`, `α`; short band and grains unchanged. A step or
  ramp therefore keeps all three streams on the same map.
- Crossover `fx` smoothing uses the slot `Δs` (τ_x = 0.15 s); `fx` is per-slot, so a pending frame
  keeps the crossover it was analysed with.
- No mode switch at pitch ratio 1.0; no re-init on parameter change.

### 8.7 Chunk invariance, determinism, no allocation

- Chunk invariance: every decision (frame centres, valley `fx`, band masks, phase state, grain
  positions, wait conditions) depends only on frame index, schedule snapshot, input samples and
  parameters. The long-band forward FFT is computed from the retained raw ring at synthesis, i.e.
  from samples physically present regardless of push chunking; the conservatively larger input
  ring removes any dependence of the retention on chunk size (`hps_can_analyse` unchanged). ⇒
  bit-identical output for any push/pull chunking (M6).
- Determinism: fixed arithmetic order; valley argmin ties → smaller bin; peak/median/WSOLA tie
  rules unchanged from v2; no time/randomness.
- No allocation after `new`: all new buffers fixed-capacity; `push`/`pull`/`set_params`/`reset`/
  `finish` allocate nothing (M6). `new` builds `fft_lo` (packed helper), `win_lo`, rings, phase
  arrays and the larger input ring.

### 8.8 Memory added (N = 2048, `q_cap = 42`, `n_bins_lo = 2049`) **[DER]**

| Item | Bytes |
|---|---:|
| long phase/mag state: 9 arrays × (N+1) f32 (`mag_lo_l/r/ref`, `phi_lo_l/r`, `prev_phi_lo_l/r`, `syn_lo_l/r`, `prev_syn_lo_l/r`) | ~72 KB |
| long FFT scratch `re_lo/im_lo` (2 × 2N f32), `win_lo` (2N), packed complex-FFT twiddles/bitrev + `W_N` table | ~64 KB |
| long output ring `ola_lo_l/ola_lo_r/norm_lo` (3 × 2N f32) | 48 KB |
| short harmonic + percussive rings doubled N → 2N (6 arrays × N extra f32) | 48 KB |
| band/valley scratch (`b_hi`, valley scratch) + `hps_slot_fx` | ~8 KB |
| input ring 16 448 → 33 856 frames × 2 ch × f32 | +136 KB |
| **Total added** | **≈ 376 KB** (peak RSS ≈ 18–19 MB; R3 ≈ 33 MB) |

---

## 9. Branch A implementation map, CPU, and slice

### 9.1 Implementation map (exact touch points in `crates/soundapp-stretch/src/lib.rs`)

Current tree state (after Gate 1): `TransientMode` has `Hps`, `HpsFix`; `hps_pipeline()` matches
`Hps | HpsFix`; `hps_fix()` is `mode == HpsFix`; `phase_lock` (v2) and `phase_lock_fix` coexist;
`hps_render_grains` is v2's. `HpsMr` is additive on top of this.

New constants: `MULTI_RES = 2`, `FX_MIN_FRAC = 0.015`, `FX_MAX_FRAC = 0.06`, `FX_TAU_SEC = 0.15`,
`FX_INIT_FRAC = 0.0375`, `BAND_DF_FRAC = 0.03`, `BAND_DF_BINS = 2.0`. No `HPS_FIX_*` or Stage-1
constant is used by `HpsMr`.

| Function / field | Change |
|---|---|
| `TransientMode` | add `HpsMr`; CLI `hps-mr`; `hps_pipeline()` matches `Hps \| HpsFix \| HpsMr`; `hps_fix()` stays `mode == HpsFix`; add `mres()` = `mode == HpsMr` |
| `StretchEngine::new` | allocate long-band state/rings/FFT; `ring_cap = if mres {2n} else {n}` for `ola_l/ola_r/norm/ola_p_l/ola_p_r/norm_p`; `in_cap` per §8.4; `hps_slot_fx`; `fx = INIT_FX` |
| `hps_process_p_next` | after `hps_mh` fill: valley search over `[k_min,k_max]` on `m_h·Y` (5-bin smoothing), `fx` one-pole update, store `hps_slot_fx[slot]`; mask/p ISTFT code unchanged |
| `hps_synthesise_next` | (i) short band: multiply harmonic magnitudes & DC/Nyq by `B_hi(k)` before the **v2 `phase_lock`** call; (ii) if `mres`: long-band forward real FFT (packed helper) from raw ring at `a_j`, `m_h^lo` interpolation, `B_lo`, `phase_lock_lo` (v2 rule at 2N, §7.4), long IFFT, write long ring at `o_j − N/2` (skip abs<0), update long prev state; (iii) grains unchanged (v2); (iv) `hps_finalize_until(max(0, o_next − N/2))` if `mres` else `o_next`; (v) `keep_in = a_j − N` if `mres` else existing |
| `hps_finalize_until` | if `mres`: sum three normalized terms (12.7) and clear all three ring slot pairs at `n % ring_cap`; else unchanged |
| `hps_finish_tail` | if `mres`: `pv_end = o_last + n + n/2`; else unchanged |
| `clear_data_state` | clear new long-band arrays, `fx`, `hps_slot_fx` (only `mres` fields; v2/HpsFix state untouched) |
| `phase_lock` | **do not modify** (v2, used by `Hps`; bit-identity). Add `phase_lock_lo` as a new function implementing the same v2 rule on the long-band arrays (`mag_lo_l/r/ref`, `phi_lo_l/r`, `prev_phi_lo_l/r`, `prev_syn_lo_l/r`, `syn_lo_l/r`, `peaks_lo/reg_lo_lo/reg_hi_lo`). Do not call `phase_lock_fix` |
| `phase_lock_fix` / `pick_peaks_gated` | **untouched**, unused by `HpsMr` |
| `RealFft` | leave `RealFft` and all v2 call sites untouched; add a separate packed `ComplexFft` + `forward_real`/`inverse_real` helper used only by the long band (M0) |
| `stretch-render` CLI | `--transients hps-mr`; `--stats` prints `mode=hps-mr hps_frames=<n>` |

Pseudocode for the new long-band block inside `hps_synthesise_next` (mres):

```
let n2 = 2 * n; let nb2 = n + 1; let half = n / 2; let a = slot_a; let o = slot_o;
let fx = hps_slot_fx[slot];
let df = (0.03 * fx).max(2.0 * rate / n as f32);
// 1) windowed extraction from raw ring (zeros outside [0, total_in))
for i in 0..n2: (xl, xr) = sample_abs(a - n + i); re[i] = xl * w_lo[i]; ... packed forward_real each ch -> X_lo (re/im, nb2)
// 2) band-weighted harmonic magnitudes and original phases
for k in 0..=n:
    f = k * rate / n2; lo = 1 - smoothstep((f - (fx - df)) / (2*df));
    mh = interp(hps_mh[slot], k as f32 / 2.0);
    h = lo * mh;
    mag_lo_l[k] = h * |X_lo_l[k]|; mag_lo_r[k] = h * |X_lo_r[k]|;
    mag_lo_ref[k] = hypot(mag_lo_l[k], mag_lo_r[k]);
    phi_lo_l[k] = atan2(Im X_lo_l[k], Re X_lo_l[k]); phi_lo_r[k] = ...;
// 3) phase_lock_lo (v2 rule at 2N, backward IF): peaks on mag_lo_ref [1, n-1], PEAK_FLOOR*max,
//    midpoint regions, c* = louder channel at p, omega_hat backward from prev_phi_lo,
//    psi_p = wrap(prev_syn_lo[c*][p] + omega_hat*ds), syn_lo_c[k] = psi_p + beta*(phi_lo_c[k] - phi_lo_c*[p])
//    first frame / reset: syn_lo = phi_lo
// 4) synthesis: Hermitian spectrum mag_lo * exp(j syn_lo), DC/Nyq real (lo * mh interp * Re X)
packed inverse_real each ch -> y_lo; s_lo = o - half;
for i in 0..n2:
    abs = s_lo + i; if abs < 0 { continue; }
    idx = abs.rem_euclid(ring_cap);
    ola_lo_l[idx] += w_lo[i] * y_lo_l[i]; ola_lo_r[idx] += w_lo[i] * y_lo_r[i];
    norm_lo[idx] += w_lo[i] * w_lo[i];
// 5) prev_phi_lo <- phi_lo; prev_syn_lo <- syn_lo
```

Short band changes: before the existing `phase_lock` call, multiply `mag_l/mag_r/mag_ref` and
DC/Nyq by `B_hi(k)` (1 when `!mres`); everything else in `hps_synthesise_next` for the harmonic
path is v2.

### 9.2 CPU impact **[EST]**

Measured v2 (full run): `rtf_cpu` mean 0.076, median 0.069, max ~0.13 at pitch +12; R3 mean
0.088. HpsFix measured 0.080. Because v2's call sites are not packed (bit-identity), `HpsMr` adds
the long band **on top of** the unchanged v2 cost: the long band is 2 real transforms of `2N`
per channel per frame = 4 packed complex-`N` FFTs (each ≈ one `N`-complex FFT) against v2's 3
complex-`N` FFTs per channel per frame (analysis forward, `p` inverse, harmonic inverse) → ≈ +67 %
FFT work on top of v2.

| Change | Effect |
|---|---|
| Long band: 2 packed real transforms of `2N` per channel per frame | ≈ +67 % FFT work vs v2 |
| Long-band phase lock + interpolation + mask (≈ 2×`n_bins` ops, v2 lock rule) | ~+5–10 % |
| **Expected `HpsMr` [EST]** | **≈ 0.11–0.14 typical; worst case at high upward pitch ≈ 0.17–0.19** — measure in M10; likely to exceed R3 (0.088) and v2 (0.076); compare against the prototype's `rtf_wall ≤ 0.25` gate |

Memory: +376 KB resident (§8.8); `peak_rss_mb` expected ≈ 19–20 MB.

Cut line and CPU options:
- If the pass overruns: (1) fixed crossover with the valley computation stubbed
  (`fx = 0.5(F_MIN+F_MAX)`) if the tracker needs debugging; (2) unpacked long-band FFTs (higher
  CPU, still under the `rtf_wall ≤ 0.25` gate) if the packed helper blocks the pass.
- A faster v2 path (packing the v2 transforms too) is **not** in this plan: it changes v2's
  arithmetic and breaks the HPS v2 bit-identity constraint. It would require an explicit owner
  decision accepting a bounded equivalence tolerance (e.g. max abs diff < 1e-6) instead of
  bit-identity; only then could the CPU estimate return to ≈ 0.085–0.11.
- Do **not** cut: shared time map, band complementarity, separate normalizers, v2 phase rule in
  both bands, EOF tail `1.5N`, chunk/reset/no-alloc tests, `Hps`/`HpsFix` bit-identity.

### 9.3 Branch A slice (one worker pass)

1. `TransientMode::HpsMr`, CLI `--transients hps-mr`, `mres()` flag, `hps_pipeline()` extension,
   dispatch, `--stats` `mode=hps-mr`. `hps_fix()` unchanged (`mode == HpsFix`).
2. Long-band state + rings + `ring_cap = 2N` when `mres` only; `hps_finalize_until` sum of three
   normalized terms; `hps_finish_tail` `1.5N`; `clear_data_state` additions.
3. Valley crossover in `hps_process_p_next`; band masks; high-band `B_hi` masking before the
   existing `phase_lock`; `phase_lock_lo` (v2 rule at 2N); long-band forward/mask/lock/inverse/OLA
   at `o_j − N/2`; `keep_in = a_j − N`; input ring cap.
4. Packed real FFT helper for the long-band transforms only (§7.7); M0 equivalence tests against
   a reference complex transform.
5. Tests M0–M11 (§10); existing tests unchanged and passing (`Hps`, `HpsFix`, h1–h13, g0–g18);
   `Hps` and `HpsFix` outputs bit-identical (G0/M11).
6. Optional lab system entry (config-only): `cand_pv_hps_mr` with command
   `["{cand_exe}", "--in", "{in}", "--out", "{out}", "--pitch", "{pitch}", "--tempo", "{tempo}",
   "--transients", "hps-mr"]`; run `diverse` (136 cells) and `full` (450 cells) against `base_r3`.

---

## 10. Branch A tests (new `tests/pv_multires.rs`; extend `no_alloc` / `cli` inputs)

All thresholds are prototype conventions; the goal is to catch gross faults and to expose
behaviour differences vs `Hps` (v2), not to prove perceptual quality. `pv_hps.rs` (h1–h13) and
`pv_hps_fix.rs` (g0–g18, 1 ignored) stay unchanged and must keep passing.

| ID | Test | Stimulus / params | Measurement and gate | Exposes |
|---|---|---|---|---|
| M0 | `m0_packed_real_fft_equivalence` | random + tone signals, real transform lengths ∈ {256, 1024, 2048, 4096, 8192} | packed `forward_real` vs reference complex FFT: max abs error < 1e-5·peak; `inverse_real(forward_real(x))` error < 1e-5; Hermitian symmetry | packed helper correctness (long band only) |
| M1 | `m1_close_partials_resolution` | two sustained sines 40–60 Hz apart in 150–400 Hz (e.g. 180 + 225 Hz, 300 + 345 Hz), α ∈ {0.5, 0.75}; `HpsMr` vs `Hps` (v2) | DFT amplitude at each partial vs the inter-partial midpoint: v3 inter-partial spurious level at least **12 dB lower** than v2 (F2: +11.3 dBc at 2048 → −34 dBc at 4096) and each partial frequency within ±2 cents; AM depth at 5–50 Hz not worse; finite | the core hypothesis (long band resolves close low partials) |
| M2 | `m2_crossover_sweep` | single tones at 0.6×…1.6× `F_MAX`-range points (500, 800, 1000, 1200, 1600, 2200, 3200 Hz), α ∈ {0.8, 1.25}; sustained chord with a partial inside the search range | dominant freq ±2 cents; THD+N ≤ `Hps` + 3 dB; no AM/grain-rate sidebands above −45 dBc; no `fx`-induced modulation (5–50 Hz envelope) > 0.5 dB vs `Hps` | split-partial beating / crossover instability / dead bands |
| M3 | `m3_unity_reconstruction` | auto_bypass off, pitch 0, tempo 1; (a) chord below 700 Hz + chord above 2 kHz; (b) mixed tone + clicks + low noise | after trim `latency_output_frames()`: SNR (a) > 50 dB, (b) > 35 dB and ≥ `Hps` − 3 dB; RMS ±0.5 dB; finite | complementary band masks; three-normalizer sum; long WOLA start |
| M4 | `m4_sustained_harmonic_speech_chord` | (i) 110 Hz harmonic series (30 partials) with 2 partials detuned 1.5 % each, (ii) 6-partial "strings" chord with 5 Hz vibrato + slow attack, (iii) 120 Hz pulse-train through 3-formant filters + breath noise (vowel), (iv) plucked harmonic decay; α ∈ {0.5, 0.75, 0.8, 1.25}; `HpsMr` vs `Hps` | no metric regression vs `Hps` on: THD+N ≤ +3 dB, 5–50 Hz envelope modulation ≤ +1 dB, partial-frequency ±2 cents, onset time ±2 ms, decay-envelope correlation ≥ 0.97; and M1-style improvement recorded | sustained harmonic/orchestral/acoustic/speech behaviour; new artifacts from the long window / mask transfer |
| M5 | `m5_low_bass_and_kick_harmonic` | 45–80 Hz bass tone + harmonics, bass chord with 30 Hz spacing, α ∈ {0.5, 0.75}; `HpsMr` vs `Hps` | pitch ±2 cents; inter-partial level/AM not worse; no new smearing of percussive clicks (h3 gates) | low-band resolution / HPS split stability with long band |
| M6 | `m6_chunk_reset_noalloc` | `HpsMr`, mixed tone+clicks+noise+chord; chunks {64, 333, 2048, 8192} × pulls {17, 1024}; reset mid-stream after a transient; allocator counter | bit-identical output across chunkings; reset == fresh; **0 allocations** across push/pull/set_params/reset/finish | input-ring retention (`a_S − N`), valley determinism, long-band state reset, allocation |
| M7 | `m7_eof_drain` | clicks at end−150 ms, −20 ms, −2 ms; tone to last sample; silence-only; α ∈ {0.5, 1.25}; `HpsMr` | final click energy within 6 dB of input; exact length `round(L/tempo)` ±1; raw length; `finish()` twice + pull → 0; `is_finished()`; all finite; output tail ends at long-window end | `pv_end = o_last + 1.5N`; long-band tail; zero-padded long analysis at EOF |
| M8 | `m8_dynamic_params` | `HpsMr`: pitch 0→+7→−7 st, tempo 0.8→1.25→0.8, extreme step −12/2.0 → +12/0.5 mid-stream on tone+clicks | finite; no sample jump > 1.5× input max delta; click after step ±2 ms; bed frequency ±3 cents after 100 ms; no drift; crossover stays in range | slot snapshot across queued frames; long-band IF/Δ; smoothing |
| M9 | `m9_transient_and_stereo_regression` | h3/h6/h7-style stimuli (click train, tone+click bed, hard-pan, anti-phase, wide noise) with `HpsMr` | same gates as h3/h6/h7 (`smear ≤ 4 ms`, pre ≤ 1.5 ms, count 10, echoes 0; bed dip ≤ 1.5 dB; lr_lag 0, silent channel < −60 dBFS, anti-phase mono sum < −30 dBFS, `lr_corr`/`ms_ratio` within 0.5 dB of input); plus stereo/pannable content: `lr_corr`/`mono_loss` within 0.05 / 0.1 dB of `Hps` | percussive path and stereo unchanged; band split does not disturb the v2 behaviour |
| M10 | `m10_latency_and_perf` | impulse at 10 000, β = 1, pitch 0; 10 s stereo noise+clicks+chords at tempo ∈ {0.5, 1, 2}, pitch {0, +7}; release | peak at `T0 + latency_output_frames()` (±2), `latency_output_frames() == 1024`, `latency_media_frames()` unchanged; report `rtf_wall/rtf_cpu` and `peak_rss`; gate `rtf_wall ≤ 0.25`, expected `rtf_cpu` ≈ 0.11–0.14 typical [EST] | alignment/latency reporting; CPU and memory impact |
| M11 | `m11_prior_modes_unchanged` | fixed mixed input rendered by `Hps` and by `HpsFix` before/after the Branch-A change | both outputs bit-identical (G0 also guards `Hps`) | Stage 0/1 paths are not disturbed |

---

## 11. Owner-listening gate and evaluation plan (Gate 2 only)

Gate 1 (HpsFix) is complete and negative (§6.1). The next listening round is **Gate 2**, on
`cand_pv_hps_mr`, and it is the only gate.

- **Screen before listening (screening only — no flag is proof either way):**
  - `lab.py run --profile diverse` (136 cells, systems `base_r3,cand_pv_hps_mr`) — expect the
    flag envelope of the earlier `cand_pv_off_f4096` run as a first hint (where 4096 helped:
    `DISC`, formant distance on dense sustained material) without its worst onset-recall and
    `DRIFT` losses (the long window is band-limited);
  - `lab.py run --profile full` (450 cells) if budget allows; compare with
    `20261219-111038_full_ad9c02` (v2) and note that the full matrix now also has the HpsFix run
    `20261219-160341_full_7f1e59`;
  - the synthetic tests M1 (close partials), M2 (crossover), M9/M4; plus the existing probes as
    diagnostics: F2 (F2 must pass), F3/F4/F5 must remain as in v2 (no worse, not targeted).
- **Gate 2 (decisive):** the same synchronized 7-cell bundle + a randomized R3-vs-R3 null
  control, "which sounds worse", loudness-matched, systems `base_r3` vs `cand_pv_hps_mr`:
  - must **tie or win** the four original R3 cells (v2 pair numbers per §2.1): pair 1 edward
    (orchestral 0.5×), pair 2 bruno (dense electronic 0.5×), pair 5 absolution (speech 1.25×),
    pair 6 america (acoustic 0.8×);
  - must **not lose** HPS v2's win (pair 3 frou frou electronic/vocal 0.8×) or the v2 ties
    (pair 4 lennox vocal +5 st/1.25×, pair 7 atmo ambience 0.8×);
  - null control must agree.
  - add 2–4 owner-chosen sustained-harmonic excerpts at tempo 0.5–0.75 (strings/pad/chords/piano/
    voice) if a stronger read on the harmonic core is wanted.
- **Stop rules (pre-declared):** if `HpsMr` ties or wins the four R3 cells without losing 3/4/7,
  it becomes the candidate. If it improves none of the R3 cells (same outcome as HpsFix), stop:
  keep R3 (or a new decision) — do not iterate another phase-core bundle. If only some cells
  improve, report exactly which and whether the close-partial M1 test shows the expected effect.
  If a remaining loss points clearly at percussive/low material (not resolution), the deferred
  §12 granular slice is the only remaining bounded lever.

---

## 12. Granular-synthesis note (owner guidance) and the percussive TD path

The HPS TD path **is** a deterministic granular synthesiser: Hann grains of `TD_WIN = 128`
samples (2.67 ms @ 48 kHz), synthesis hop `TD_HOP = 64` (50 % overlap, exact COLA when
`hop_syn = TD_HOP`; smaller at α < 1), content positions on the nominal map `u = αx + N/2`,
overlap alignment by a shared-stereo cosine-NCC WSOLA search (`±TD_SEARCH = ±64` = ±1.33 ms),
grain density fixed by `hop_syn`. There is no random spray, pitch jitter or decorrelation.

**Branch-A decision: geometry and WSOLA target unchanged from v2.** The aligned-target C1 was
implemented in `HpsFix`, regressed clicks (G3: clicks doubled/lost) and was reverted; `HpsMr`
carries the v2 grain path. The F3 transposition defect (1/α for tonal percussive content:
measured 200→100, 500→246, 750→369/1131, 1000→489/1254 Hz at α=2) is therefore **still present**
in Hps v2, HpsFix and HpsMr and stays documented by the ignored test `g1_grain_pitch_identity_f3`
and `g1_f3_open_state_without_c1`. The four listening losses' sustained-harmonic character is not
a grain issue, so the harmonic work proceeds independently; but any future grain fix must pass
the click/echo gates (`g3_wsola_click_on_bed`, h3/h6) before being listened.

**Known limit (measured):** `TD_SEARCH = 64` aligns periods only up to 128 samples (f ≥ 375 Hz);
at α=2 a 200 Hz burst aligns to 0.855·f0 in simulation even with the aligned target. Low
percussive content below ~375 Hz (kick body, low toms) needs a longer grain/search.

**Deferred bounded granular slice (v4, only if a gate/verdict points at percussive/low material
— e.g. a future HpsMr loss on pair 2, or the `syn_clicks_40` / `syn_hardpan` flags):**

- *Known mask limit*: the HPS time-median window spans `2·HPS_LT·H = 8H = 8192` samples =
  **170.7 ms** (@ 48 kHz), so a 1-sample impulse every 40 ms (25 Hz, `syn_clicks_40`) sits inside
  the median span: the mask classifies it as sustained, producing the `SMEAR`/`ECHO`/`LEVEL`/
  `LOUDNESS` flags measured on that item. This is a mask-spacing limit, not the sustained-harmonic
  losses.
- *Deterministic content-adaptive grain geometry*: in `hps_process_p_next` compute per slot the
  low-band percussive ratio `ρ = Σ_{f_k<F_g} |P_c(k)|² / Σ_k |P_c(k)|²` over the masked
  percussive spectrum (`F_g ≈ 300 Hz`). At synthesis pick the slot's geometry by `ρ` with
  hysteresis (`ρ > 0.35` long, `< 0.20` short; no chatter):
  - short (current): `TD_WIN = 128`, `hop = 64`, `search = 64`;
  - long (low band): `TD_WIN_LO = 4·TD_WIN = 512` (10.7 ms spans a period down to ~94 Hz),
    `hop = 256`, `search = 256` (±5.3 ms covers a full period at ~94 Hz) → the same overlap
    correlation then does **phase-synchronous alignment** across the low band.
  Grain window stays Hann, overlap stays 50 %, density stays 1 grain per hop — no stochastic
  parameters. Switching only on slot boundaries; the existing dynamic OLA normalizers handle the
  mixed-window overlap. **Any such slice must also resolve the G3 click regression that killed
  C1** (it is the same overlap-alignment problem at larger reach); treat that as its first test.
- *Explicitly avoided*: random grain times/lengths/pitch offsets, stochastic pan/phase
  decorrelation, randomized density.
- *Not now*: band-splitting `p` into two filtered grain streams per band.

---

## 13. Risks and mitigations

| Risk | Why | Exposure / mitigation |
|---|---|---|
| **`HpsMr` does not improve the R3 cells either** | both prior candidates (v1 PV, HPS v2) lose the same sustained-harmonic cells; HpsFix's phase-core changes made one cell worse without improving any | this is the last bounded architectural hypothesis backed by F2/F1; Gate 2 stop rule: if no R3 cell improves, keep R3 / new decision; no third architecture |
| **Coupling: the rejected HpsFix bundle could have masked a resolution gain** | HpsFix changed the phase core and lost pair 3; HpsMr reverts to v2's phase core, so the only change is resolution | single-variable design; M1/M2 synthetic gates before the listening round; `Hps` v2 bit-identical |
| **v2 phase defects retained (F3/F4/F5)** | HpsMr uses the v2 phase rule and v2 grain path by design | documented in §4/§6.4; not targets of this branch; F3 ignored test, F4 probe, F5 census remain the record; the stereo split is the only future isolated candidate |
| **Crossover partial splitting** | a partial in the transition band is synthesised at two resolutions with separate phase accumulators → beating | valley-adaptive crossover (spectral minimum); M2 sweep; ±2 bins minimum transition; fixed crossover fallback |
| **Long-window time smear on harmonic attacks** | 85 ms window blurs amplitudes/envelopes below crossover | HPS percussive handles broadband transients; M4/M5; high band stays 2048; raise `F_MIN` if attacks suffer |
| **Mask transfer to 2N** | `m_h` interpolated from the N grid | M3/M4/M5; `m_h ≈ 1` on sustained content; masked at transients |
| **CPU growth** | +2 packed transforms of 2N per frame/channel on top of unpacked v2; v2 already has 24 CPU flags at pitch +12 | M10 measures; estimate ≈ 0.11–0.14 typical, 0.17–0.19 worst [EST]; gate `rtf_wall ≤ 0.25`; a packed-v2 change needs an owner decision because it breaks bit-identity |
| **Chunk invariance / retention bugs** | long band reads raw input at synthesis; ring must retain `a_S − N` | `keep_in = a_S − N`; `in_cap` §8.4; M6 chunk matrix |
| **EOF tail** | long window ends `1.5N` after `o_last` | `pv_end = o_last + 1.5N`; M7 |
| **Numerical mismatch between bands at α = 1** | different windows, transition ripple | M3 SNR gates; narrow transition |
| **Regression of validated behaviour** | shared code paths (`hps_synthesise_next`, `finalize`, `clear_data_state`, rings) | `mres`-gated branches only; `Hps` and `HpsFix` bit-identical (G0/M11); existing h1–h13, g0–g18 unchanged and passing |
| **Mask/grain flags on clicks** | `syn_clicks_40` at 25 Hz inside the 170.7 ms time-median span | not addressed by HpsMr; deferred §12; documented as separate from the four losses |
| **F3 transposition interacts with the per-cell verdicts** | grain ×1/α is active in pairs 1, 2, 5, 6 (α = 2, 2, 0.8, 1.25) and pair 3; a fix would be a second variable | C1 reverted (G3); F3 stays open; HpsMr is listened without it; a future grain fix is a separate candidate |

---

## 14. Out of scope for this pass

- Carrying any C1/C2/C3/C4 piece into `HpsMr` (rejected with `HpsFix`; C4's stereo split only as
  a possible separate candidate later); single global longer window; triple resolution / adaptive
  short-band hop grid; RTPGHI / phase-gradient / NSGF; formant-preservation stage; time-aligned
  3-band STFT replacing the pipeline; kick/transient detection; changes to HPS mask constants,
  `p` ISTFT, grain geometry or WSOLA target; packed FFT on v2 call sites; legacy mode changes;
  removing the rejected `HpsFix` mode; lab scripts/`systems.json` edits beyond config-only
  candidate entries (`cand_pv_hps_mr`); SoundApp integration; any edit outside this plan.

---

## 15. Bounded path and worker budget

| Step | Scope | Budget | Exit / stop condition |
|---|---|---|---|
| 0 (done) | Falsification probes F1–F5 (zero-code) | — | Decision matrix §3.7 executed |
| 1 (done, rejected) | **`HpsFix`** (C2/C3/narrow-C4; C1 reverted) + tests g0–g18 + `cand_pv_hps_fix`; diverse + full runs; **Gate 1** | one worker pass (done) | **Gate 1 negative** (R3 5, HpsFix 0, ties 2; lost pair 3). Rejected; no carryover (§6) |
| 2 (next, only remaining design) | **`HpsMr`** on **HPS v2**: long 2N low band + v2 rule, N high band + `B_hi`, valley crossover, v2 percussive; packed long-band FFT helper only; tests M0–M11 (new `pv_multires.rs`); `cand_pv_hps_mr`; diverse + full runs; **Gate 2** | **one to two worker passes** | Gate 2 passes → accept. Gate 2 improves none of the R3 cells → stop: keep R3 (or new decision). Clearly percussive/low residual → §12 deferred slice; otherwise stop. No third architecture without a new decision |
| 3 (optional, separate, not scheduled) | Narrow stereo split (`Hps` v2 + split only) as its own single-change candidate, only if F4 stereo capture is prioritised after the `HpsMr` verdict | one worker pass if requested | its own tests + a separate listening round; never bundled with `HpsMr` |
| — | F3 grain transposition / §12 granular slice | — | open; only after a verdict points at percussive/low material; must pass g3/h3/h6 first |

Every step is mode-gated (`Hps` → `HpsFix` → `HpsMr`) and individually revertable; each worker
brief must carry the current-state map (file:line, symbol names — §6.5, §9.1) and these gates.

---

## 16. Agreement / disagreement with the Gemini Neon strategy review (as amended by Gate 1)

| Gemini point | Status after inspection and the listening round | Position |
|---|---|---|
| (1) loose 3-bin peak picking may cause phasiness/spectral tilt | confirmed in code and magnitude (F5: 260–276 peaks/frame, 57–85 % below −40 dB, 51–83 % of bins owned by them); the actual cause is the −120 dB floor + no valley test, not the 3-bin shape | **agree on the defect; but the fix was tried in HpsFix (C2) and the round was negative. Not carried.** Only as part of a future isolated candidate if ever |
| (1) backward-difference IF may bias phase | confirmed in code; fixed as C3 in HpsFix (trapezoidal, queued next frame) | **agree on the mechanism; not carried** — no isolated listening support; the bundle it lived in lost pair 3 |
| (1) global winner-take-all L/R reference may cause stereo chatter | confirmed in code and measured (F4: L 440 captured by R 442 at α=1.25/2); fixed only in HpsFix's narrow split; blanket per-channel locking above 1 kHz destroyed real stereo (`lr_corr` 0.854→0.109) | **agree on the defect; the narrow split is the only piece with isolated feature-level evidence; not carried** — at most a separate candidate (§6.4) |
| (2) HPS excess mask leaks dense attacks, LF median can miss kicks | `HPS_GAMMA = 4.0` (not 1); time-median span 8H = 170.7 ms; F1 shows `off2048 ≈ hps2048` on the four losses → the mask is not the cause of the losses; mask flags on `syn_clicks_40` are real but separate | **agree on the risk, disagree on relevance to the four losses**; no mask tuning; deferred §12 |
| (2) 128-sample grains at α=2 may repeat tails at 750 Hz | actual defect is different: 1/α transposition of tonal percussive content (F3; 200→100, 750→369/1131, 1000→489/1254 at α=2; ≥1500 preserved); the naive aligned-target fix (C1) regressed clicks (G3) and was reverted | **corrected mechanism; still open** (ignored test); not carried; deferred §12 |
| (3) all four R3 wins are pitch 0 → time-scaling phase core implicated | confirmed (α = 2, 2, 0.8, 1.25); HPS's win is also pitch 0 | **agree** (rules out resampler/formant); **Gate 1 shows the phase core is not easily improvable**: a bounded phase-core change (HpsFix) made it worse; the remaining hypothesis is resolution |
| (4) defer formant preservation | confirmed; the flag even moved with the rejected phase-core bundle (28→38) without a listening gain | **agree**; deferred |
| Run the zero-code FFT sweep 512/1024/2048/4096 before choosing | executed (F1): 78 / 41 / 35 / 38 flagged cells; no fixed window wins | **agree, executed**; supports band-limited long resolution only |
| Prototype one-frame RTPGHI first | not done; HpsFix was the bounded phase-core test (peak gate + trapezoidal IF + narrow split) and it lost pair 3 | **disagree with a heavier phase engine as the next step** — Gate 1 is evidence that the phase core is not where the next win comes from; resolution (`HpsMr`) is the surviving branch |
| Then a time-aligned 3-band STFT **replacing** the pipeline | Branch A is the band-limited 2-band version (valley crossover, complementary masks, per-band rings/normalizers), rebased on v2; 3-band remains unsupported | **agree in principle; 2-band only** |
| Warning: multi-res + HPS retains mask blur/latency/grain buzz | true; Branch A also deliberately retains the v2 phase rule and grain path | **agree**; documented as retained risks (§13) |
| Do not blindly accept constants | verified v2 constants (`HPS_GAMMA = 4.0`, `HPS_LT = 4`, `HPS_LF = 8`, `HPS_LOOK_MAX = 16`, `PEAK_FLOOR = 1e-6`, `TD_WIN = 128`, `TD_HOP = 64`, `TD_SEARCH = 64`, `q_cap = 42`); the plan's own rev-1 constants (F_LOCK = 1 kHz, whole-region gated peaks) were tested and found harmful in HpsFix | **agree**; the rev-1 C2/C4 recipe was corrected by measurement, then the whole bundle was rejected by listening |

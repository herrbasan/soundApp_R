# Offline dual-resolution harmonic-core falsification results (HpsMr, doc 12 §7)

Date: 2026-12-19. Status: **offline whole-file component experiment implemented and measured;
M2 (and M4) fail the predeclared gates, so the branch is stopped. No streaming, no shared-phase
redesign, no second variant, no SoundApp integration, no listening claim.**

## Scope and architecture boundaries

- **Implemented:** an explicitly separate offline module,
  `crates/soundapp-stretch/src/hps_mr_offline.rs`, and tests in
  `crates/soundapp-stretch/tests/pv_multires_offline.rs` (helpers added to
  `tests/common/mod.rs`).
- **Offline-only entry point:** `render_hps_mr_offline_raw` /
  `render_hps_mr_offline_exact(input, OfflineHpsMrConfig, Params)`. Whole interleaved stereo
  input, whole-file spectra, explicit alignment trim (`lag_frames = round(N / (2*r_s))`) and exact
  length `round(L / tempo)`. Allocations/precomputed frames are allowed in this path.
- **Not selectable live:** no `TransientMode::HpsMr`, no CLI flag, no `StretchEngine` path change,
  no `NativeStretchStage` hook, no streaming queues/dynamic parameters/no-allocation work, no
  packed FFT, no grain/formant/stereo changes.
- **Untouched:** `crates/soundapp/**`, `scripts/quality_lab/systems.json`, `lab.py`, root Cargo
  manifests, Bungee files. Existing uncommitted work was preserved.
- **Reuse / bit-identity:** the offline module mirrors the HPS v2 mask (`HPS_LT=4`, `HPS_LF=8`,
  `HPS_GAMMA=4`), p ISTFT/FIFO and percussive grain/WSOLA rules; it uses the v2 phase-lock rule
  independently on the N high band and the 2N low band, the deterministic valley crossover and
  complementary smoothstep masks exactly as doc 12 §7. No `HpsFix` rule or constant is used.
  `lib.rs` changes are visibility-only (`pub mod hps_mr_offline` and `pub(crate)` on reused
  constants/helpers). `Hps`, `HpsFix`, `Off`, `Freeze` and `TimeDomain` outputs remain
  bit-identical (golden digests below; existing G0 passes).
- **Fixed geometry:** auto FFT (`N = 2048` at 48 kHz), pitch 0 for all gates, `tempo = 1/alpha`,
  so `alpha = 0.5 / 0.75 / 0.8 / 1.25` correspond to tempo `2.0 / 1.3333 / 1.25 / 0.8`.

## Predeclared gates and measurement definitions

All measurements are deterministic release-build tests. No threshold was relaxed.

- **M1 close partials:** 4.0 s dual-mono input, 0.15 amplitude per partial at 180+225 Hz and
  300+345 Hz; `alpha ∈ {0.5, 0.8, 1.25}`; HpsMr vs HPS v2. Middle-half Hann DFT: partial
  amplitudes; mid-spur = max amplitude in `[f1+8, f2-8]` Hz relative to the weaker partial;
  partial frequency by zero-padded Hann peak interpolation (cents); AM depth in 5–50 Hz =
  4 ms moving-RMS envelope over the middle half, zero-mean, 2nd-order Butterworth HP 5 Hz + LP
  50 Hz, band RMS / mean envelope (dB). The intended 45 Hz beat is part of the input; artifact AM
  is therefore also measured per isolated partial (±18 Hz brick-wall bandpass) with the same
  envelope metric. Gates: spur ≥12 dB lower than v2; both partials within ±2 cents; isolated
  partial AM not worse than v2.
- **M2 crossover sweep:** 2.5 s tones at 500, 800, 1000, 1200, 1600, 2200, 3200 Hz; 2.5 s steady
  chord 800/1200/1800/2500 Hz; 3.0 s crossfading 900↔2600 Hz moving-valley chord; `alpha ∈ {0.8,
  1.25}`. Middle half: dominant/partial frequency via zero-padded Hann peak (±2 cents);
  THD+N via Hann-weighted least-squares partial fit (threshold `≤ Hps + 3 dB`); sideband =
  maximum 4-term Blackman-Harris spectrum amplitude outside ±4.5 Hz of every driven partial
  (below 20 Hz/Nyquist excluded), relative to the strongest partial (`≤ -45 dBc`); 5–50 Hz
  envelope modulation as above (`≤ Hps + 0.5 dB`).
- **M4 sustained material:** (i) 110 Hz 30-partial harmonic series (partials 5 and 12 detuned
  +1.5 %, 10 ms onset); (ii) 6-partial strings chord with 5 Hz ±0.5 % FM vibrato and 30 ms
  attack; (iii) 120 Hz pulse-train through 730/1090/2440 Hz formant resonators + breath noise,
  25 ms ramp; (iv) 8-partial 110 Hz plucked decay with faster decay on higher partials, 2 ms
  attack; all 2.0 s with onset at 0.2 s; `alpha ∈ {0.5, 0.75, 0.8, 1.25}`. Gates vs HPS v2:
  THD+N `≤ Hps + 3 dB`; 5–50 Hz envelope modulation `≤ Hps + 1 dB`; checked partial frequencies
  within ±2 cents; onset within ±2 ms (measured vs the input-reference onset mapped to output
  time through a matched 10 ms output-domain moving-RMS envelope, 25 % of local peak); pluck
  decay-envelope correlation `≥ 0.97` (5 ms moving-RMS envelopes output vs time-mapped input over
  the post-onset decay region).

## M1 — close partials: **PASS** (all 6 cases)

Input reference: full-signal 5–50 Hz AM −9.76 dB (180+225), −9.77 dB (300+345); isolated partial
AM −51.8/−53.9 dB and −53.3/−53.7 dB.

| Stimulus | α | spur v2 (dBc) | spur HpsMr (dBc) | drop (dB) | cents v2 | cents HpsMr | isolated AM v2 (dB) | isolated AM HpsMr (dB) |
|---|---:|---:|---:|---:|---|---|---:|---:|
| 180+225 | 0.50 | +36.96 | −94.99 | +131.95 | +20.22 / +72.45 | 0.000 / 0.000 | −10.10 / −6.95 | −48.04 / −48.72 |
| 180+225 | 0.80 | +11.72 | −102.86 | +114.58 | −12.95 / +74.61 | 0.000 / 0.000 | −35.57 / −12.23 | −55.39 / −56.67 |
| 180+225 | 1.25 | +35.13 | −50.02 | +85.15 | +7.75 / −64.21 | 0.000 / 0.000 | −35.15 / −20.18 | −53.08 / −51.37 |
| 300+345 | 0.50 | +23.66 | −94.17 | +117.84 | +12.32 / +10.72 | 0.000 / 0.000 | −10.07 / −6.38 | −49.48 / −48.18 |
| 300+345 | 0.80 | +12.13 | −100.74 | +112.87 | −7.72 / +26.04 | 0.000 / 0.000 | −34.22 / −15.66 | −60.65 / −60.76 |
| 300+345 | 1.25 | +38.04 | −54.04 | +92.08 | +5.04 / −41.28 | 0.000 / 0.000 | −38.50 / −15.31 | −53.29 / −55.01 |

All M1 gates pass: spur drops 85–132 dB, both partials are at 0.000 cents, isolated-partial AM is
~30–40 dB better than v2. Full-signal AM is higher for HpsMr than v2 because HpsMr reproduces the
input's real 45 Hz beat while v2 suppresses it; that ambiguity is why the gate uses isolated
partial AM (reported both above).

## M2 — crossover sweep: **FAIL** (decisive gate)

### Single-tone sweep — PASS (14/14 cells)

All cells: dominant frequency 0.00 cents (HpsMr and v2), THD+N improved or equal, sideband ≤
−91.9 dBc, AM ≤ v2. Representative measured rows (full log reproduced by
`cargo test -p soundapp-stretch --release --test pv_multires_offline m2_crossover_sweep_tones -- --nocapture`):

| f0 (Hz) | α | THD+N v2 (dB) | THD+N HpsMr (dB) | sideband HpsMr (dBc) | AM v2 (dB) | AM HpsMr (dB) |
|---:|---:|---:|---:|---:|---:|---:|
| 500 | 0.80 | −104.48 | −134.15 | −91.96 | −152.82 | −154.97 |
| 800 | 0.80 | −132.56 | −134.80 | −92.14 | −95.78 | −95.78 |
| 1000 | 0.80 | −119.57 | −134.78 | −91.95 | −157.88 | −157.57 |
| 1200 | 0.80 | −124.70 | −131.42 | −92.94 | −106.41 | −106.41 |
| 1600 | 0.80 | −121.08 | −132.96 | −93.08 | −118.17 | −118.17 |
| 2200 | 0.80 | −136.66 | −136.06 | −92.14 | −122.46 | −122.46 |
| 3200 | 0.80 | −130.57 | −130.90 | −92.99 | −132.64 | −132.64 |
| 500 | 1.25 | −99.71 | −126.51 | −93.17 | −148.74 | −154.08 |
| 800 | 1.25 | −115.69 | −126.87 | −93.13 | −95.78 | −95.78 |
| 1000 | 1.25 | −126.03 | −134.05 | −93.17 | −154.35 | −156.59 |
| 1200 | 1.25 | −124.38 | −129.50 | −93.26 | −106.41 | −106.41 |
| 1600 | 1.25 | −118.23 | −130.93 | −93.10 | −118.17 | −118.17 |
| 2200 | 1.25 | −133.90 | −133.98 | −93.14 | −122.46 | −122.46 |
| 3200 | 1.25 | −134.36 | −134.83 | −93.12 | −132.62 | −132.62 |

### Chords — **FAIL** (steady chord fails; moving-valley chord passes)

| Stimulus | α | cents max HpsMr | THD+N v2 (dB) | THD+N HpsMr (dB) | sideband v2 (dBc) | sideband HpsMr (dBc) | AM v2 (dB) | AM HpsMr (dB) | verdict |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---|
| steady 800/1200/1800/2500 | 0.80 | 0.01 | −92.10 | **−27.93** | −90.11 | **−31.02** | −65.16 | **−37.44** | **FAIL** |
| steady 800/1200/1800/2500 | 1.25 | 0.23 | −84.42 | **−9.64** | −82.90 | **−27.80** | −65.15 | **−39.36** | **FAIL** |
| moving 900↔2600 | 0.80 | 0.00 | −11.22 | −11.22 | −92.97 | −92.97 | −59.85 | −59.85 | PASS |
| moving 900↔2600 | 1.25 | 0.00 | −11.22 | −11.22 | −94.78 | −94.77 | −67.61 | −67.61 | PASS |

Steady chord failures (both α): THD+N regression (+64 dB / +75 dB worse), sideband above −45 dBc
(−31.0 / −27.8 dBc), and 5–50 Hz modulation > v2 + 0.5 dB (+27.7 / +25.8 dB). Dominant/partial
frequencies remain within ±0.23 cents.

**Mechanism / plan contradiction:** the doc 12 §7.2 valley is `argmin` of the 5-bin smoothed
harmonic magnitude `m_h·Y` in `[0.015 Fs, 0.06 Fs]`. With one tone, far-bin leakage is
frame-invariant and the valley is stable. With multiple partials, far-bin FFT magnitudes are the
interference of all partials' sidelobes and vary frame-to-frame. An instrumented debug run on the
steady chord printed the frame-by-frame `f_val` jumping among four values:
`1007.8, 1500.0, 2132.8, 2859.4 Hz` (gaps between partials and the upper edge), so the smoothed
`fx` (initial 1800 Hz) wanders upward through the transition band while the transition sweeps
across the 2500 Hz partial. Because the high/low bands have independent phase accumulators
(doc 12 §7.4), the repeatedly split partial beats/AMs: measured AM −37/−39 dB (v2 −65 dB),
sidebands −31/−28 dBc, THD+N −28/−10 dB (v2 −92/−84 dB). The 900/2600 crossfade chord has no
intermediate partial for interference ripples to form a mid-range minimum and stays clean.
Sanity chords fully in one band confirm the band cores themselves are sound: all-low
300/400/500 Hz THD+N −88.70 dB (v2 −60.21 dB); all-high 3200/3600/4000 Hz THD+N −84.13 dB
(identical to v2). The failure is in the specified crossover decision, not low/high synthesis.
Per the stop rule, no shared-phase redesign or second variant was attempted.

## M4 — sustained material: **FAIL**

Input reference 5–50 Hz AM: harmonic −24.19 dB, strings −18.91 dB, vowel −22.65 dB, pluck
−26.15 dB. THD+N used the middle half for ≤10 fitted partials and the middle quarter for the
30-partial harmonic series and 25-harmonic vowel to bound runtime; both systems use the same
segment. `onset err` is output onset minus the input-reference onset mapped through tempo;
`delta = mr − v2`. Decay correlation is the 5 ms predeclared metric; 20/50 ms values are shown as
ambiguity diagnostics only.

| Stimulus | α | THD+N v2 | THD+N HpsMr | AM v2 | AM HpsMr | cents max v2 / HpsMr | onset err v2 | onset err HpsMr (delta) | decay corr 5 ms v2 / HpsMr |
|---|---:|---:|---:|---:|---:|---|---:|---:|---:|
| harmonic | 0.50 | −45.75 | **−37.93** | −28.55 | −27.78 | 0.000 / 0.000 | +0.67 | −1.73 (−2.40) | — |
| harmonic | 0.75 | −50.35 | **−47.22** | −26.17 | −25.78 | 0.000 / 0.000 | −1.56 | −1.60 (−0.04) | — |
| harmonic | 0.80 | −50.84 | −57.25 | −25.41 | −25.52 | 0.001 / 0.000 | −1.33 | +1.40 (+2.73) | — |
| harmonic | 1.25 | −50.19 | −62.84 | −25.09 | −26.53 | 0.000 / 0.000 | −1.08 | −1.85 (−0.77) | — |
| strings | 0.50 | −5.51 | −14.72 | −21.55 | **−18.68** | 56.678 / 0.018 | +0.20 | **−2.24 (−2.44)** | — |
| strings | 0.75 | −3.07 | −12.16 | −19.49 | **−18.18** | 49.823 / 0.014 | +1.15 | +0.85 (−0.29) | — |
| strings | 0.80 | −2.55 | −11.71 | −19.74 | **−18.24** | 37.415 / 0.013 | −0.26 | +0.32 (+0.58) | — |
| strings | 1.25 | −1.29 | −8.34 | −18.82 | −18.12 | 38.896 / 0.012 | −1.52 | **−4.31 (−2.79)** | — |
| vowel | 0.50 | −9.46 | −9.36 | −24.37 | −28.81 | 0.678 / 0.098 | +1.32 | −1.11 (−2.44) | — |
| vowel | 0.75 | −8.91 | −8.86 | −24.28 | −27.96 | 0.178 / 0.080 | +3.09 | **+2.28 (−0.81)** | — |
| vowel | 0.80 | −8.80 | −8.77 | −25.27 | −27.62 | 0.112 / 0.082 | +3.22 | **+2.62 (−0.60)** | — |
| vowel | 1.25 | −8.26 | −8.31 | −26.73 | −28.59 | 0.230 / 0.079 | +3.21 | **+3.01 (−0.21)** | — |
| pluck | 0.50 | −8.82 | −8.82 | −24.58 | −25.21 | 0.000 / 0.000 | +0.49 | +1.49 (+1.00) | 0.95954 / 0.97398 |
| pluck | 0.75 | −8.82 | −8.82 | −25.82 | −26.54 | 0.000 / 0.000 | +0.94 | +0.03 (−0.92) | **0.94566 / 0.94917** |
| pluck | 0.80 | −8.82 | −8.82 | −26.00 | −26.48 | 0.000 / 0.000 | +1.25 | −0.89 (−2.15) | **0.94313 / 0.93962** |
| pluck | 1.25 | −8.82 | −8.82 | −26.39 | −27.37 | 0.000 / 0.000 | +1.11 | −0.14 (−1.25) | **0.88887 / 0.89238** |

Decay-correlation smoothing diagnostic (5 ms / 20 ms / 50 ms):
pluck α0.50 v2 0.95954/0.99767/0.99957, mr 0.97398/0.99812/0.99965;
α0.75 v2 0.94566/0.99889/0.99942, mr 0.94917/0.99864/0.99942;
α0.80 v2 0.94313/0.99814/0.99953, mr 0.93962/0.99787/0.99954;
α1.25 v2 0.88887/0.99700/0.99901, mr 0.89238/0.99688/0.99904.

M4 gate failures and ambiguities (recorded, not tuned):

- **Harmonic series THD+N:** HpsMr is +7.82 dB worse at α0.5 and +3.13 dB worse at α0.75
  (both > +3 dB); at α0.8 and α1.25 it is better (−57.25 vs −50.84; −62.84 vs −50.19). All
  partial frequencies are exact (0.000 cents) and all onsets/AM pass. The α0.5/0.75 failures are
  consistent with the same doc 12 §7.2 multi-partial valley instability exposed by M2.
- **Strings chord AM:** the literal overall-envelope 5–50 Hz gate fails at α0.5/0.75/0.8
  (−18.68/−18.18/−18.24 vs v2 −21.55/−19.49/−19.74; limit v2+1 dB). **Ambiguity:** the input's
  own 5–50 Hz envelope modulation is −18.91 dB (the 220/261.63 Hz partials beat at 41.6 Hz);
  HpsMr is within 0.23 dB of the input while v2 suppresses that real beat by 2.6–3.6 dB. The
  metric cannot distinguish preserved input beating from fx-induced AM; under the predeclared
  literal metric it fails. THD+N is much better for HpsMr (−14.72/−12.16/−11.71/−8.34 vs
  −5.51/−3.07/−2.55/−1.29 dB) and partial frequency is exact (≤0.018 cents; v2 is 37–57 cents
  off due to vibrato).
- **Strings onset:** absolute ±2 ms fails at α0.5 (−2.24 ms) and α1.25 (−4.31 ms); v2 errors are
  +0.20 and −1.52 ms, so the relative delta also fails (−2.44 and −2.79 ms). α0.75/0.8 pass.
- **Vowel onset:** absolute ±2 ms fails at α0.75/0.8/1.25 (+2.28/+2.62/+3.01 ms), but v2 has
  +3.09/+3.22/+3.21 ms on the same pulse-train stimulus and the mr−v2 deltas are −0.81/−0.60/
  −0.21 ms. **Ambiguity:** the gate wording does not say whether ±2 ms is absolute or relative
  to Hps; under absolute it fails (measurement dominated by the 120 Hz pulse/10 ms envelope
  crossing definition shared by both engines), under relative-to-Hps it passes. Both reported.
- **Pluck decay correlation:** under the predeclared 5 ms envelope the absolute ≥0.97 gate fails
  at α0.75/0.8/1.25 (0.94917/0.93962/0.89238); v2 also fails there (0.94566/0.94313/0.88887)
  and HpsMr is within 0.0035 of v2. **Ambiguity:** envelope smoothing window changes the metric
  from 0.89–0.95 (5 ms) to ≥0.9969 (20 ms) and ≥0.9990 (50 ms) for both engines; the threshold
  alone does not specify the smoothing scale. Under either the strict 5 ms reading or a
  "no regression vs Hps" reading, the absolute gate is not earned at those α.
- **Vowel THD+N / AM / cents, pluck onset / AM / THD+N:** pass; vowel THD+N is noise-dominated
  (breath noise) and essentially equal between engines.

## Gate verdicts

| Gate | Result | Basis |
|---|---|---|
| M1 close partials | **PASS** | 6/6 cases: spur 85–132 dB lower than v2, 0.000 cents, isolated-partial AM 30–40 dB better |
| M2 crossover sweep | **FAIL** | 14/14 tones pass; steady chord fails THD+N, sideband and AM at both α (valley jitter splits partials); moving-valley chord passes |
| M4 sustained material | **FAIL** | harmonic THD+N at α0.5/0.75; strings AM and onset; vowel onset (absolute ambiguity); pluck decay correlation (5 ms ambiguity) |
| Essential finite/length/alignment | **PASS** | exact length, finite, `lag=1024` at pitch 0, onset alignment −2.2…−4.2 ms at 25 % threshold, empty/short input, repeat determinism |
| Prior modes bit-identical (guard test) | **PASS** | `prior_modes_bit_identical`: Hps `0xed24b26bccb7cfbd`, HpsFix `0xda86b23f03a2a461`, Off `0x8e47a2f3585dc7c1` unchanged; existing G0 passes |

## Full-suite result

- **Default suite** (`cargo test -p soundapp-stretch --release`): **133 passed, 0 failed,
  6 ignored** — the existing 129 passed + 1 ignored F3 test, plus the 4 passing new tests (M1,
  M2 tones, essential, prior-mode bit-identity) and 5 new tests marked `#[ignore]` as documented
  negative gates (`m2_crossover_sweep_chords` and the four `m4_*` gates). Exit status 0; the
  default suite is green because the expected negative experiments are retained, runnable, and
  explicitly ignored like the known F3 test.
- **Explicit negative-gate run** (`cargo test -p soundapp-stretch --release --test
  pv_multires_offline -- --ignored`; add `--nocapture` to print the measured lines): **5 tests,
  5 failed** (exit 101), reproducing the documented M2 steady-chord and M4 gate failures above.
  The assertions were not weakened or removed.
- `stretch-render` CLI was **not changed**; the release library/bin test build succeeds with no
  warnings in the new module/test file.

## Streaming decision

**Not earned. Stop the branch.** M2 (the decisive coherence/crossover gate) fails on the steady
chord, and M4 fails on the harmonic series and (with measurement ambiguities recorded above)
strings/vowel/pluck. Per the predeclared stop rules: no shared-phase redesign, no second variant,
no streaming `HpsMr`, no queues/dynamic parameters/no-allocation work, no SoundApp integration, and
no listening request. The measured failure is recorded as a **plan contradiction**: the doc 12
§7.2 magnitude-valley crossover is not temporally stable on multi-partial spectra, so the
independent-resolution band phases it selects do not remain coherent.

## Files changed in this slice

- `crates/soundapp-stretch/src/hps_mr_offline.rs` (new; offline-only component).
- `crates/soundapp-stretch/src/lib.rs` (module declaration + `pub(crate)` visibility only).
- `crates/soundapp-stretch/tests/pv_multires_offline.rs` (new; M1/M2/M4 + essential + prior-mode bit-identity guard).
- `crates/soundapp-stretch/tests/common/mod.rs` (shared measurement helpers only).
- `docs/research/time-stretching/17-offline-hpsmr-results.md` (this report).

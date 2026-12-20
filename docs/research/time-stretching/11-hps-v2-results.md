# HPS v2 candidate — verification and listening handoff

Status: **valid HPS listening completed: R3 wins 4 pairs, HPS wins 1, and 2 are tied; null control passed**. HPS is substantially closer but not an accepted replacement. It is now available as an opt-in live experiment in SoundApp; R3 remains the default. Multi-resolution v3 was specified but not implemented.
Date: 2026-12-19.

## Owner verdict

Owner marked the worse stimulus as `1:2, 2:1, 3:2, 4:same, 5:1, 6:2, 7:same, 8:same`.

- R3 wins pair 1 (orchestral 0.5×), pair 2 (dense electronic 0.5×), pair 5 (speech 1.25×), and pair 6 (acoustic 0.8×).
- HPS wins pair 3 (electronic/vocal 0.8×).
- Pair 4 (vocal +5 st / 1.25×) and pair 7 (atmosphere 0.8×) are tied.
- Pair 8, the byte-identical null control, is `same`; the round is valid.

This is a major improvement over v1, which was worse in every non-tie pair, but R3 still wins overall. Answers, key, and score are archived under `ab/hps-v2-votes/`. The next architecture targets the remaining harmonic-core losses with multi-resolution processing while preserving the HPS transient path.

## Architecture

`TransientMode::Hps` in `crates/soundapp-stretch` adds the architecture specified in `10-v2-hps-plan.md`:

- Continuous soft harmonic/percussive separation with deterministic median filtering and an excess-mask correction.
- Harmonic content stays on the uninterrupted phase-vocoder/IPL path.
- Only the masked percussive signal is reconstructed and passed through continuous short-grain time-domain processing.
- Separate harmonic and percussive OLA normalizers; outputs sum before the existing pitch resampler.
- Legacy `Off`, `Freeze`, and `TimeDomain` modes remain available; default remains `TimeDomain` for reproducibility.

No Rubber Band source was used for implementation.

## Verification

Independent orchestrator runs:

- `cargo test -p soundapp-stretch --release`: **92 passed, 0 failed**.
- `python scripts/quality_lab/lab.py selftest`: **27 passed, 0 failed**.
- Dynamic HPS regressions cover 96 parameter-change cells across rates and FFT sizes, including extreme α steps, chunk/reset/EOF behavior, and zero allocation.
- Static HPS output remained bit-identical after the dynamic FIFO/WSOLA fixes.

### Diverse run

Run `20261219-105322_diverse_da7db6`:

- 17 diverse items × 8 cells × 2 systems = 272 renders.
- **0 hard failures**.
- **31 flagged cells**, compared with 40 for v1 TimeDomain and 35 for pure-PV Off.
- `DISC`: 1 flag, versus 18 for v1 and 6 for Off.
- `FORMANT_CENTROID`: 12, versus 22 for v1 and 20 for Off.
- `EXTRA_ONSET`: 9, versus 13 for v1 and 12 for Off.

These are screening metrics, not a perceptual verdict.

### Full run

Run **`20261219-111038_full_ad9c02`**:

- 25 items × 18 cells × 2 systems = **900 renders**.
- **0 hard failures, 0 skipped cells**.
- The initial single `G_CLIP` was a harness false positive: actual sample peak was 0.999952, with no sample above 1.0. The counter now means actual over-full-scale samples (`abs(x) > 1.0`); inter-sample true-peak overs remain informational.
- HPS remains slower than R3 at extreme upward pitch, but meets the prototype's real-time gates.

Known perceptual risks: the harmonic PV core is still single-resolution; dense/noisy content can split between paths; narrowband bursts can still smear; formant preservation is not implemented; mask leakage and crest growth remain possible.

## Blind listening

The selected bundle uses the same seven diverse cells as the earlier rounds:

- Orchestral and electronic/polyphonic at 0.5×.
- Audiobook at 1.25×.
- Vocal at +5 st / 1.25×.
- Electronic/vocal, acoustic/vocal, and atmosphere at 0.8×.

One additional randomized R3-vs-R3 null control is included. Actual mapping is balanced: candidate appears in slot 1 four times and slot 2 three times. Null WAVs are byte-identical.

Serve:

```powershell
python -m http.server 8767 --bind 127.0.0.1 --directory target\quality-lab\runs\20261219-111038_full_ad9c02
```

Open: http://127.0.0.1:8767/ab/bundle_1/index.html

For every pair, answer **which stimulus sounds WORSE: `1`, `2`, or `same`**. The number names the worse stimulus, never the preferred one. Notes and confidence are optional.

Answers: `target/quality-lab/runs/20261219-111038_full_ad9c02/ab/answers_1.json`.
Do not open `key_1.json` before answering.

Score:

```powershell
python scripts\quality_lab\lab.py score --run 20261219-111038_full_ad9c02 --bundle 1
```

The listening verdict determines whether HPS advances toward SoundApp integration or returns to DSP architecture work. No automated result is treated as proof of parity with R3.

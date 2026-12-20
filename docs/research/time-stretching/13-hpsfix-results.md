# HpsFix candidate — verification and listening handoff

Status: **HpsFix rejected in a valid listening round: R3 wins 5 pairs, HpsFix wins 0, and 2 are tied**. HPS v2 remains the closer candidate and is now an opt-in live experiment; HpsFix is not integrated. R3 remains the default.
Date: 2026-12-19.

## Owner verdict

Owner marked the worse stimulus as `1:2, 2:1, 3:same, 4:1, 5:2, 6:1, 7:same, 8:same`.

- R3 wins pair 1 (dense electronic 0.5×), pair 2 (orchestral 0.5×), pair 4 (electronic/vocal 0.8×), pair 5 (speech 1.25×), and pair 6 (acoustic 0.8×).
- Pair 3 (vocal +5 st / 1.25×) and pair 7 (atmosphere 0.8×) are tied.
- Pair 8, the byte-identical null control, is `same`; the round is valid.

HpsFix therefore loses the HPS v2 win and improves none of the R3 wins. It is rejected as a candidate, although its fixes remain useful diagnostics. The next dual-resolution branch must be rebased on HPS v2 rather than automatically inheriting C2–C4. Answers, key, and score are archived under `ab/hpsfix-votes/`.

## Implemented corrections

`TransientMode::HpsFix` builds on HPS v2 and the measured falsification in `12-multires-v3-plan.md`:

- Prominence-gated spectral peaks combined with dense background coherence and bounded peak neighborhoods.
- Centered/trapezoidal instantaneous-frequency estimates using the already queued next frame, with backward fallback at EOF.
- Narrow stereo splitting only for genuinely separated partials; correlated content retains a shared phase reference.
- Crossover candidate coverage without dead bands.
- Unchanged frame schedule, HPS mask, latency, queue, and preallocated streaming model.

The proposed aligned-target C1 change was reverted after it doubled or dropped clicks. The F3 grain-transposition experiment remains explicitly open; its gate is the suite's one ignored test, not a silently passing feature.

## Verification

Independent orchestrator checks:

- `cargo test -p soundapp-stretch --release`: **111 passed, 0 failed, 1 ignored** (the disclosed F3 experiment).
- `python scripts/quality_lab/lab.py selftest`: **27 passed, 0 failed**.
- Independent read-only DSP review found no remaining correctness bug in HpsFix.

Measured corrections include:

- Detuned L/R partials retain their own frequencies without stereo capture.
- Same-frequency stereo, anti-phase, level, and mono behavior match HPS closely.
- Level difference versus HPS is approximately −0.05 dB median after the dense-background correction.
- No crossover partial loss; no new allocation, reset, chunking, or EOF regressions.

### Diverse run

Run `20261219-155945_diverse_889a39`:

- 17 items × 8 cells × 2 systems = 272 renders.
- **0 hard failures**.
- 31 flagged cells; no level or stereo-flag cluster remains.

### Full run

Run **`20261219-160341_full_7f1e59`**:

- 25 items × 18 cells × 2 systems = **900 renders**.
- **0 hard failures, 0 skipped cells**.
- Remaining heuristic flags are listening pointers, not quality verdicts.

## Blind listening

The bundle contains the same seven diverse cells as the HPS v2 round, plus one randomized null control:

- Dense electronic and orchestral material at 0.5×.
- Vocal at +5 st / 1.25×.
- Electronic/vocal and acoustic material at 0.8×.
- Audiobook at 1.25×.
- Atmosphere at 0.8×.

Candidate placement is balanced 4/3 between slots. The null-control WAVs are byte-identical. Browser verification loaded all 16 players and measured synchronized switching within approximately 30 ms of the expected continuous position.

Serve:

```powershell
python -m http.server 8767 --bind 127.0.0.1 --directory target\quality-lab\runs\20261219-160341_full_7f1e59
```

Open: http://127.0.0.1:8767/ab/bundle_1/index.html

For every pair, answer **which stimulus sounds WORSE: `1`, `2`, or `same`**. The number names the worse stimulus, never the preferred one.

Answers: `target/quality-lab/runs/20261219-160341_full_7f1e59/ab/answers_1.json`.
Do not open `key_1.json` before answering.

Score:

```powershell
python scripts\quality_lab\lab.py score --run 20261219-160341_full_7f1e59 --bundle 1
```

Gate 1 decides whether HpsFix clears the previous R3 wins without losing the HPS win/ties. If sustained harmonic losses remain, the conditional dual-resolution `HpsMr` branch in `12-multires-v3-plan.md` is the next architecture. No SoundApp integration occurs before an acceptable owner verdict.

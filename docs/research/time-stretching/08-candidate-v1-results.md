# Native stretcher candidate v1 — verification and listening handoff

Status: **candidate v1 rejected in initial owner listening due to strong audible artifacts; not integrated into SoundApp**. The single-music-item corpus was inadequate, and a blinding defect was found afterward; neither limitation makes the audible failure acceptable.
Date: 2026-12-19.

## Initial owner verdict

The owner reported: "Stimulus 1 is always better, Stimulus 2 has strong artefacts." Decoding showed that every real pair placed R3 in slot 1 and the native candidate in slot 2. R3 was therefore clearly preferred, and candidate v1 is rejected in its current form.

The null-control file pairs were byte-identical, but the intended randomization did not actually alternate the systems, so this was not a valid blinded test. The one natural music excerpt was also judged inadequate for general quality conclusions. The next iteration requires a diverse owner-supplied corpus and the quality lab's balanced-randomization fix. No further tuning should be driven by this single excerpt alone.

## Candidate

`crates/soundapp-stretch` is a standalone, zero-dependency Rust library plus `stretch-render` CLI:

- Interleaved stereo `f32`, 8–192 kHz; arbitrary streaming push/pull chunking.
- In-tree radix-2 FFT and single-resolution phase vocoder with peak-based identity phase locking.
- Shared-reference stereo phase handling.
- Selectable transient modes: `Off`, legacy `Freeze`, and default `TimeDomain`.
- `TimeDomain` replaces contaminated long-window PV regions with short, shared-stereo WSOLA grains on the same nominal time map.
- Independent pitch shifting through a 16-tap windowed-sinc resampler; SoundApp tempo semantics are preserved.
- Exact-length offline rendering, raw streaming output, reset/drain, dynamic parameter smoothing, and latency reporting.
- No allocations, locking, blocking, I/O, or debug printing in steady-state library processing.

The implementation was written from the published-algorithm designs in `06-prototype-plan.md` and `07-transient-iteration.md`. Rubber Band source was not used as implementation expression.

## Automated verification

Independently rerun by the orchestrator:

- `cargo test -p soundapp-stretch --release` — **75 passed, 0 failed**.
- `python scripts/quality_lab/lab.py selftest` — **19 passed, 0 failed**.
- Full comparison run: **`20261219-073608_full_636efa`**.
- Matrix: 8 corpus items × 18 pitch/tempo cells × 2 systems = **288 renders**.
- Result: **0 hard failures, 0 skipped cells, 0 alignment failures**.

Focused regressions cover FFT correctness, unity reconstruction, exact duration, pitch accuracy, dynamic changes, dense and sparse transients, extreme ratios, stereo/anti-phase, reset/drain determinism, chunk invariance, zero allocation, clipping, EOF, and real-time throughput.

Transient iteration result at 0.5× speed:

- Original 2048-point PV/freeze impulse smear: approximately **63 ms**.
- Time-domain transient path: approximately **1.3 ms**, with zero measured echoes in the synthetic impulse sweep.
- The final full matrix has no clipping, panic, missing-click, discontinuity, smear, dropout, drift, or alignment flags.

## What remains unproven

The full run still has **13 flagged cells** (15 individual flags):

- `EXTRA_ONSET`: 11 musical cells. This may indicate audible doubling, or attacks preserved more strongly than R3; the metric cannot decide.
- `FORMANT_SHAPE`: 2 cells; `FORMANT_CENTROID`: 1 cell.
- `LOUDNESS`: 1 downward-pitch sweep cell.

Known scope limits:

- No formant-preserved mode yet.
- Fixed stereo engine; no mono/multichannel API beyond CLI mono duplication.
- Simple energy-based transient detector; dense segments can coalesce.
- At extreme compression ratios, short grains can attenuate or closely split single-sample impulses despite passing count/timing gates.
- Only one natural music excerpt is in the current local corpus.
- Whole-process CLI CPU/RSS measurements are not integrated application profiling.
- No `PitchStage` adapter or live SoundApp integration yet.

None of the automated results proves perceptual parity with R3.

## Blind owner listening

Listening exports are canonical 48 kHz stereo PCM16 WAVs. The integrated browser can reject `file://` media even with valid PCM, so serve the run over loopback HTTP:

```powershell
python -m http.server 8767 --bind 127.0.0.1 --directory target\quality-lab\runs\20261219-073608_full_636efa
```

Open:

1. http://127.0.0.1:8767/ab/bundle_1/index.html — 8 real pairs plus one null control.
2. http://127.0.0.1:8767/ab/bundle_2/index.html — 5 real pairs plus one null control.

Both bundles were browser-verified after PCM conversion: all 30 clips expose valid, nonzero durations. Every clip loops; starting one pauses all other players, and each resumes from its own paused position.

Run directory:

`target/quality-lab/runs/20261219-073608_full_636efa/`

For every pair, choose stimulus **1**, **2**, or **same**, with confidence and an optional note. Enter the choices in:

- `ab/answers_1.json`
- `ab/answers_2.json`

Do not open `ab/key_1.json` or `ab/key_2.json` before answering. Each bundle contains an R3-vs-R3 null control.

Score after answering:

```powershell
python scripts\quality_lab\lab.py score --run 20261219-073608_full_636efa --bundle 1
python scripts\quality_lab\lab.py score --run 20261219-073608_full_636efa --bundle 2
```

The report is `target/quality-lab/runs/20261219-073608_full_636efa/report.html`.

## Next decision

Owner listening determines the next step:

- If musical quality is acceptable, add a `PitchStage` adapter and an opt-in live SoundApp engine selection for field testing.
- If specific artifacts are rejected, use the decoded pair results to drive the next DSP iteration.
- Replacement is not complete merely because the standalone candidate exists or passes the metric suite.

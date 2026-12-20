# Native time-stretching research — handover for a fresh session

Date: 2026-12-19.
Status: **Historical research ledger. For the consolidated current state, read [`docs/handover_2026-12-20-bungee-default.md`](handover_2026-12-20-bungee-default.md). Bungee Basic is SoundApp's default and only exposed time-stretch engine; Rubber Band has been removed from source and build; native HPS remains in source/tests but is not exposed in the UI**.

## Decision ledger — who decided what

- **Owner product constraint (2026-12-19):** proprietary sale of SoundApp without GPL obligations or buying a commercial Rubber Band licence requires replacing R3 with an owned or otherwise suitably licensed engine. Native replacement is therefore product-enabling work, not merely an optional quality experiment.
- **Owner listening evidence:** candidate v1 was worse in every non-tie real pair. HPS v2 had 1 win, 2 ties, and 4 losses against R3. HpsFix had 0 wins, 2 ties, and 5 losses. The HPS v2 and HpsFix rounds passed their null controls.
- **Orchestrator decisions:** reject v1 and HpsFix; keep HPS v2 as the closest research baseline but do not integrate it; choose a bounded RTPGHI experiment over the unimplemented HpsMr branch; stop that experiment when its self-declared objective gate failed.
- **Not an owner decision:** stopping all native-replacement research permanently. RTPGHI was never owner-listened, so it has no perceptual verdict.
- **Actual product state:** **Bungee Basic is the default and only exposed Pitch/Time engine** and Rubber Band has been deleted from SoundApp source, build and packaging. Parameters → Pitch / Time has no engine selector or engine text; the owned HPS remains in source and tests but has no UI switch; Tape still takes precedence and neutral Pitch/Time stays passthrough. Neither remaining engine preserves formants, so the old formant control is removed. See `19-bungee-default-r3-removal.md`.
- **Repository state:** the research crate, quality lab, research documents, and live integrations are uncommitted working-tree changes. Current verification: 133 stretch-crate Rust tests passed, 6 ignored (the known F3 experiment plus five documented negative HpsMr gates); 27 quality-lab self-tests passed; 116 SoundApp tests passed, 13 pre-existing environment-dependent tests ignored.
- **Latest autonomous experiment outcomes:** Bungee Basic completed a valid 272-render automated screen with zero hard failures, then a **valid owner listening round: six ties, one R3 win (audiobook 1.25×), zero Bungee wins**. Full-track listening also reported no audible Bungee/R3 difference, and the owner subsequently **locked Bungee in as the default and removed Rubber Band from source/build** (`16`, `18`, `19`). The owned HPS remains as a future experiment and is judged usable outside extremes. The specified offline HpsMr design passed close-partial M1 but failed the decisive steady-chord crossover M2 and M4, so that branch stopped before streaming (`17`). A seven-pair/null RTPGHI bundle is also generated but unserved and unheard.

## Read first

1. `docs/research/time-stretching/19-bungee-default-r3-removal.md` — current engine decision: Bungee default, Rubber Band removed, legacy lab baseline, verification.
2. `docs/research/time-stretching/15-second-research-round.md` — second-round documentation and DeepSeek/Gemini strategy synthesis.
3. `docs/research/time-stretching/16-bungee-screen.md` — Bungee automated screen and valid listening result: six ties, one R3 win; live audition earned.
4. `docs/research/time-stretching/18-bungee-live.md` — live Bungee integration, build/reset/drain semantics, and 120-test verification.
5. `docs/research/time-stretching/17-offline-hpsmr-results.md` — M1 pass, decisive M2/M4 failure; specified HpsMr branch stopped.
6. `docs/research/time-stretching/README.md` — index of all research documents.
7. `docs/research/time-stretching/11-hps-v2-results.md` — closest candidate and valid listening result.
8. `docs/research/time-stretching/12-multires-v3-plan.md` — falsification results, HpsFix record, and unimplemented HpsMr branch.
9. `docs/research/time-stretching/14-rtpghi-spike.md` — implemented RTPGHI and its objective result.
10. `docs/research/time-stretching/09-diverse-listening-round.md` — corpus and listening-method history.

This handover is intentionally neutral about future work. The final stop was the previous orchestrator's strategy recommendation after a self-declared RTPGHI kill gate, **not proof that native replacement is impossible and not an owner-endorsed permanent decision**.

## What changed in the repository

New standalone DSP crate:

- `crates/soundapp-stretch/`
- Zero dependencies; own FFT, WAV I/O, streaming buffers, phase vocoder, HPS, HpsFix, and RTPGHI experiments.
- CLI binary: `stretch-render`.
- The SoundApp crate depends on it only for native-HPS code retained in source/tests (not exposed in the UI); Bungee Basic is the default and only exposed engine.

New evaluation tooling:

- `scripts/quality_lab/`
- Diverse-corpus ingestion, deterministic rendering, diagnostic metrics, reports, balanced blind bundles, synchronized playback, and scoring.
- Listening answers use `worse`, not `preferred`.

Documentation:

- `docs/research/time-stretching/01…19`
- `docs/handover_2026-12-19-native-stretcher.md` (this file)

Workspace edits:

- Root `Cargo.toml` adds `crates/soundapp-stretch` as a member.
- `Cargo.lock` contains the new crate; pre-existing 0.2.10 version updates were preserved.
- No commits were created for this research session.

## Verification state

Live integration added after the research stop recommendation:

- `PlaybackParams.native_stretch` selects `StageKind::Native` only for non-neutral Pitch/Time; default false. The native stage is allocated lazily.
- `NativeStretchStage` adapts the HPS streaming push/pull API to the existing `PitchStage` funnel shared by live playback and offline rendering. It retains input on back-pressure, reports pending latency, resets on stage entry/seek/load, and drains EOF one-shot.
- `PlaybackParams.native_stretch` remains the internal opt-in switch (not persisted, not exposed in the UI); focused tests cover it.
- Focused native tests cover opt-in precedence, pitch quality, drain/reset, and input-ring back-pressure. Independent full run: `cargo test -p soundapp --release` = 114 passed / 0 failed / 13 ignored; `cargo build -p soundapp --release` succeeded. A cloaked Parameters screenshot verified the added control.

Research-crate checks:

```powershell
cargo test -p soundapp-stretch --release
# 133 passed, 0 failed, 6 ignored

python scripts\quality_lab\lab.py selftest
# 27 passed
```

The six ignored tests are the explicitly unresolved F3 grain-pitch experiment and five documented negative HpsMr gates. The HpsMr assertions remain reproducible with `--ignored`; none is a hidden passing feature. See `17-offline-hpsmr-results.md`.

## Candidate history and actual owner verdicts

### Candidate v1 — PV + onset-triggered time-domain segments

- Source basis: `06-prototype-plan.md`, `07-transient-iteration.md`.
- Fixed many streaming/transient correctness issues, but owner identified the candidate as worse in every non-tie real pair across the diverse rounds.
- Rejected. Not integrated.

### HPS v2 — closest candidate

- Mode: `TransientMode::Hps`.
- Continuous harmonic/percussive separation; uninterrupted harmonic PV plus percussive-only short grains.
- Verification: 92 Rust tests at that milestone; 900 full-matrix renders with zero hard failures.
- Valid listening run: `20261219-111038_full_ad9c02`.
- Owner votes identified the worse stimulus; null control passed.

Valid result:

| Material | Outcome |
|---|---|
| Dense electronic 0.5× | R3 preferred |
| Orchestral 0.5× | R3 preferred |
| Electronic/vocal 0.8× | **HPS preferred** |
| Vocal +5 st / 1.25× | Same |
| Speech 1.25× | R3 preferred |
| Acoustic 0.8× | R3 preferred |
| Atmosphere 0.8× | Same |

So HPS had **one win, two ties, four losses**. It was a substantial improvement over v1 but not a replacement. It is the strongest baseline for future discussion.

### HpsFix — rejected regression

- Mode: `TransientMode::HpsFix`.
- Added gated peaks, centered IF, and selective stereo phase handling; required several correctness fixes.
- Valid listening run: `20261219-160341_full_7f1e59`.
- R3 won 5 pairs, HpsFix won 0, and 2 were tied; null passed.
- It lost the HPS v2 win and improved no prior R3-win cell. Rejected as a candidate.

### RTPGHI — implemented, objectively screened, never owner-listened

- Mode: `TransientMode::Rtpghi`.
- Genuine zero-phase-centered, 2× zero-padded, one-frame-lookahead phase-gradient heap integration.
- 129 total Rust tests pass; streaming/reset/chunk/no-allocation behavior tested.
- Reproducible comparison: `20261219-171446_diverse_85982b` (272 renders, 0 hard failures).

Self-declared objective gate results:

- K1: kpax centroid error **0.39 st** versus proposed ≤0.35; bruno **−0.25 st** passed.
- K2: unity white-noise reconstruction exact; stretched white-noise errors −1.13/−0.98/−1.42 dB versus proposed ±0.6 dB.
- K3: CPU passed at about 0.075 RTF versus proposed ≤0.08.
- K4/listening was not run.

Important for the next session: **RTPGHI has no perceptual verdict**. The orchestrator stopped because its own pre-declared objective gate failed. A future owner/session may reasonably revisit that decision rather than treating it as an impossibility proof.

## Most important technical findings

- No single fixed FFT size wins:
  - 512: many level/loudness problems.
  - 1024/2048/4096: different tradeoffs; 4096 helps dense sustained material but hurts onset recall/drift.
- Close partials at N=2048 can collapse badly; N=4096 resolves them. This is the main evidence for a dual-resolution branch.
- HPS grain path F3: tonal percussive content can transpose by 1/α. The attempted aligned-target fix caused click doubling/loss and was reverted.
- Winner-take-all stereo reference can capture slightly detuned content in the other channel.
- HpsFix solved isolated probes but regressed overall listening, so do not automatically carry its changes into a new candidate.
- HpsMr/dual-resolution is specified in `12-multires-v3-plan.md` but **not implemented**.
- Gemini Neon advised that HpsMr may not justify its cost and suggested either stopping or a bounded RTPGHI experiment. That advice was advisory, not an owner decision.

## Diverse corpus and reproducibility

Owner source directory: `H:\Diverse_Test_Files`.

- 17 files: 3 audiobooks, 1 atmosphere recording, 13 varied music tracks.
- 12-second deterministic active excerpts, 48 kHz stereo PCM16.
- One fixed linear gain to sample peak 0.5; no dynamics processing.
- Original files untouched; generated corpus stays under `target/`.
- Source/output hashes and provenance are in `target/quality-lab/corpus/manifest.json`.

Prepare:

```powershell
python scripts\quality_lab\lab.py prepare --diverse-dir H:\Diverse_Test_Files
```

Run HPS comparison:

```powershell
python scripts\quality_lab\lab.py run --profile diverse --systems base_r3,cand_pv_hps
```

Other registered systems include `cand_pv_v0`, `cand_pv_off`, `cand_pv_hps_fix`, `cand_pv_rtpghi`, and FFT diagnostic variants.

Build a selected blind bundle:

```powershell
python scripts\quality_lab\lab.py bundle --run <run_id> --cells "<comma-separated cell ids>"
```

Score:

```powershell
python scripts\quality_lab\lab.py score --run <run_id> --bundle 1
```

Browser playback requires loopback HTTP; `file://` media/fetch is unreliable. The current generator uses PCM16 WAVs, Blob loading, looping, exclusive playback, and same-position switching within a pair.

## Recommended fresh-session protocol

1. Read `Agents.md`, this handover, and the research index.
2. Do not assume the previous stop decision is binding.
3. Discuss strategy with the owner before another long implementation run.
4. Keep the owner informed at strategy, implementation, test, and measurement milestones.
5. Do not integrate any candidate into SoundApp until the owner explicitly accepts its listening quality.

Potential paths to discuss, not choose silently:

- Revisit HPS v2 with targeted harmonic-core work.
- Evaluate RTPGHI perceptually despite the self-declared objective failure.
- Review the unimplemented dual-resolution branch.
- Stop and retain R3 if the owner considers the research cost no longer worthwhile.

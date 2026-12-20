# Time-stretching knowledge base

Status: **Since 2026-12-20 (owner-approved), Bungee Basic is the default Pitch/Time engine; Rubber Band R3 is removed from SoundApp source/build/packaging, and the owned native HPS engine is retained in source/tests but not exposed in the UI — see [19-bungee-default-r3-removal.md](19-bungee-default-r3-removal.md). The earlier rounds below ran while R3 was the default; their results and verdicts are unchanged (Bungee screen: six ties and one R3 win on audiobook 1.25×; HpsFix and HpsMr rejected; RTPGHI unheard).**
Compiled 2026-12-19. The purpose is to understand time-scale modification well enough to judge possible replacements for Rubber Band, then evaluate candidates without making owner listening the development loop. See [the consolidated current handover](../../handover_2026-12-20-bungee-default.md) before interpreting the final stop language in the historical experiment documents.

## Reading order

1. **[Fundamentals](01-fundamentals.md)** — 311 lines, 31 cited sources.
   - Time-scale modification, resampling, and pitch shifting.
   - OLA/SOLA/WSOLA/TD-PSOLA and phase-vocoder equations.
   - Phase coherence, phase locking, transients, multi-resolution analysis, formants, spectral models, and neural methods.
   - Artifact vocabulary, latency/CPU/memory implications, and glossary.

2. **[Existing codebases](02-codebases.md)** — 678 lines; exact source revisions and permalinks.
   - Rubber Band R2 and R3, Signalsmith Stretch, SoundTouch, Bungee, Sonic, and `timestretch-rs`.
   - Native Rust implementations separately from C/C++ bindings.
   - Streaming APIs, buffering, algorithm data flow, transient/stereo/formant handling, licenses, and maintenance signals.
   - Detailed R3 anatomy: multi-resolution analysis, bin classification, adaptive bands, guided phase advance, kick handling, and channel locking.

3. **[Evaluation methods](03-evaluation.md)** — 978 lines, 65 cited sources.
   - Listening tests, objective metrics and their limits, corpora, parameter matrices, and artifact-specific tests.
   - Dynamic parameter changes, seek/reset, streaming latency, CPU, and memory.
   - Fair comparison requirements for Rubber Band R2/R3 and other baselines.
   - Standardized and studied methods are explicitly separated from proposed test designs.

4. **[SoundApp current state](04-soundapp-current-state.md)** — 430 lines with local file/line references.
   - Actual R3 configuration, Tape path, FFmpeg bridge, parameter semantics, buffers, and thread ownership.
   - Seek/reset/EOF behavior, native MIDI/tracker bypass, offline harnesses, and build constraints.
   - Behavioral contract and missing measurements.

5. **[Quality-lab specification](05-quality-lab-spec.md)** — implementable evaluation design.
   - Deterministic corpus/render matrix, artifact metrics, relative-to-R3 flags, reports, and blind bundles.
   - Explicitly rejects a composite quality score and unsupported absolute quality thresholds.

6. **[Native Rust prototype plan](06-prototype-plan.md)** — approved first-stage DSP and crate design.
   - Streaming phase vocoder, identity phase locking, transient freeze, and post-stretch pitch resampling.
   - Clean-room constraints, streaming semantics, focused tests, and measured-failure-driven later stages.

7. **[Transient iteration](07-transient-iteration.md)** — measured replacement for long-window transient damage.
   - Short time-domain WSOLA segments on the nominal time map, with explicit streaming/state/test design.
   - Implementation corrections and final measured results are recorded in `08`.

8. **[Candidate v1 results](08-candidate-v1-results.md)** — verification status and initial listening verdict.
   - 75 Rust tests, 19 harness self-tests, and a 288-render full matrix with zero hard failures.
   - Remaining perceptual questions, scope limits, bundle paths, and scoring commands.

9. **[Diverse listening round](09-diverse-listening-round.md)** — owner-corpus evaluation with corrected blinding.
   - 17 varied excerpts, 272 renders, 26 harness self-tests, and a compact seven-pair owner test.
   - Fixed-headroom corpus preparation, balanced slots, null control, and scoring instructions.

10. **[HPS v2 plan](10-v2-hps-plan.md)** — approved architecture correction after v1's rejection.
    - Continuous harmonic/percussive median separation, uninterrupted harmonic PV, and percussive-only short grains.
    - Queue/lookahead/EOF semantics, focused H-tests, measured Off diagnostic, and explicit remaining core-PV risks.

11. **[HPS v2 results](11-hps-v2-results.md)** — verification and current blind-listening handoff.
    - 92 Rust tests, 27 harness self-tests, 900 full-matrix renders with zero hard failures.
    - Diverse metric comparison, balanced synchronized bundle, and explicit `worse` scoring.

12. **[v3 falsification and HpsFix plan](12-multires-v3-plan.md)** — measured phase-core corrections before multi-resolution.
    - Zero-code FFT sweep plus close-partial, grain-pitch, stereo-capture, and peak-census probes.
    - Approved `HpsFix` slice; conditional dual-resolution `HpsMr` branch and listening gates.

13. **[HpsFix results](13-hpsfix-results.md)** — verified phase-core candidate and listening handoff.
    - 111 Rust tests, 27 harness self-tests, 900 full-matrix renders with zero hard failures.
    - Balanced synchronized bundle, open F3 limitation, and conditional `HpsMr` next step.

14. **[RTPGHI spike plan and result](14-rtpghi-spike.md)** — final kill-gated phase-core experiment.
    - Standalone one-frame phase-gradient integration without HPS/HpsFix carryover.
    - Objective noise/spectrum/CPU screen and a strict owner-listening kill gate.

15. **[Second research round](15-second-research-round.md)** — new primary documentation and reconciled DeepSeek/Gemini advice.
    - Multi-resolution coherence warnings, Signalsmith's corrected historical status, and Bungee as the remaining untested reuse candidate.
    - Bounded Bungee, offline dual-resolution, and zero-code RTPGHI-listening options; no implementation or owner decision included.

16. **[Bungee Basic screen](16-bungee-screen.md)** — standalone MPL-2.0 candidate wrapper, automated comparison, and valid listening result.
    - 23 wrapper checks, 272 diverse renders with zero hard failures, resource/latency results, and diagnostic flags.
    - Valid owner round: six ties, one R3 win (audiobook 1.25×), zero Bungee wins; live opt-in audition earned, not yet integrated.

17. **[Offline HpsMr falsification](17-offline-hpsmr-results.md)** — decisive negative result for the specified dual-resolution design.
    - M1 close-partial improvement passed; M2 steady-chord crossover coherence failed decisively and M4 failed.
    - Streaming is not earned; the branch stopped without redesign or SoundApp integration. Negative gates are reproducible but excluded from the default suite.

18. **[Bungee live integration](18-bungee-live.md)** — third-party MPL-2.0 engine behind the live `PitchStage` funnel.
    - Pinned Stream/build/reset/drain semantics, mutual-exclusive Parameters option, and offline `--bungee` harness.
    - 120 SoundApp tests and release build passed at that milestone; live tempo-change grain-anchor behavior and build prerequisite are documented. Bungee becomes default in `19`.

19. **[Bungee default and R3 removal](19-bungee-default-r3-removal.md)** — owner-approved migration to the third-party default.
    - Exact source/build deletions (`vendor/rubberband`, `RubberBandStage`, `StageKind::R3`), Bungee-default dispatch and UI, frozen legacy `base_r3` lab baseline via `{r3_exe}`, MPL-2.0 packaging notices, and 117 SoundApp tests at that milestone. Its remaining FFmpeg GPL/LGPL blocker was resolved later on 2026-12-20 by the pinned `deps-v2` LGPL-v3 package; see the consolidated handover §7–8.

## Evidence conventions

- `01`: `[EST]` established fact/derivation, `[SRC]` source-reported claim, `[INF]` inference.
- `02`: source observations are tied to exact commits; quality statements are not treated as benchmark results.
- `03`: standards, studies, author measurements, emerging work, and proposed methods have separate labels.
- `04`: current code is authoritative; stale comments and older records are identified where they disagree.

## What this collection does not establish

- For the historical rounds, no owned candidate was accepted as the default; HPS v2 remains wired in source/tests as a non-persisted internal experiment, no longer exposed in the UI. On 2026-12-20 the owner approved the third-party Bungee Basic migration (`19-bungee-default-r3-removal.md`); that is a product decision, not a quality verdict. HpsFix and RTPGHI are not integrated.
- RTPGHI has no owner-listening verdict, and the owner has not made a permanent decision to end native-engine research.
- Existing project quality claims are not independent evidence that one engine is best for SoundApp.
- Objective metrics do not replace listening tests for time-stretch quality.
- Long-term maintainability and real-time safety claims from library documentation remain claims until measured.

## Questions to carry into the judgment phase

- Which audible artifacts matter most for SoundApp's material and parameter ranges?
- Which algorithmic mechanisms address those artifacts, and at what latency/CPU cost?
- What can be learned from existing source without inheriting its license or complexity?
- What evidence would distinguish a real improvement from a flattering synthetic test?
- Which parts of SoundApp's current behavioral contract must remain unchanged?

Temporary repository checkouts used for source inspection were removed after the documents were checked. The cited commit permalinks remain the durable references.

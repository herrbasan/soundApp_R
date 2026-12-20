# SoundApp engine handover — Bungee default and Rubber Band removal

Date: 2026-12-20.
Status: **Bungee Basic is SoundApp's default time-stretch engine. Rubber Band source and build integration are deleted. Native HPS remains in the codebase for future work but has no UI presence. Unreleased.**

## 1. Final product state

- **Tape** remains available and takes precedence when selected.
- Neutral Pitch / Time remains raw passthrough.
- Non-neutral Pitch / Time uses **Bungee Basic** by default.
- **Native HPS v2** remains implemented in `soundapp-stretch` and `NativeStretchStage`, with focused tests, but there is no HPS checkbox, engine selector, or engine text in Parameters.
- **Preserve Formants** was removed because neither remaining engine preserves formants.
- Parameters → Pitch / Time now shows only pitch, stretch, and Reset.
- The offline `--render` default is also Bungee. `--bungee` and `--no-formant` are accepted compatibility no-ops; `--formant` exits 2 with a clear unsupported message.

Bungee is **third-party MPL-2.0 code**, not our own engine. It permits proprietary SoundApp distribution when its file-level source obligations are followed. It does not require a Rubber Band commercial licence.

## 2. Why the engine changed

The project began with the assumption that noncommercial GPL distribution was acceptable. The owner later clarified that proprietary SoundApp sales were a product goal, making licence-independent time stretching necessary.

Our owned-engine work produced useful infrastructure and evidence, but not an all-range R3 replacement:

- Candidate v1 was rejected on listening.
- HPS v2 was the closest owned candidate: one win, two ties, four R3 wins in a valid round. The later live assessment was more favourable: usable outside extremes, but not reliable at extremes.
- HpsFix regressed and was rejected in a valid round: zero wins, two ties, five R3 wins.
- RTPGHI was implemented and objectively screened but never owner-listened. A seven-pair/null bundle remains generated but unheard.
- The specified HpsMr dual-resolution design passed the close-partial M1 probe but failed the decisive steady-chord crossover M2 and M4. Its valley crossover moved across partials and produced severe modulation/sidebands. The branch stopped before streaming or app integration.

Documentation and independent reviews by DeepSeek and Gemini Neon did not find a complete public “R3 recipe.” They did identify phase-coherence and multi-resolution crossover risks and helped prune unproductive directions.

## 3. Why Bungee was accepted

Bungee Basic was the remaining surveyed, suitably licensed music engine without a SoundApp listening verdict. Signalsmith had already been rejected by the owner on music in October despite better sine metrics.

The standalone Bungee wrapper and quality-lab screen established:

- Exact upstream pin: **v2.4.43**, commit **`f52feafedd8e7423982daba1a9a48f7ddfd76f85`**.
- 23/23 focused wrapper checks: pitch, tempo, alignment, stereo, mono, formats, malformed input, repeatability, and no hidden clamping.
- 272 diverse renders, zero hard failures and zero skipped cells.
- Exact output length, median zero lag, no pitch-frequency or clipping gates.
- Faster processing than R3 in the harness, although whole-process scopes differ.

Valid blind listening followed:

- **Six ties and one R3 win**, with a valid null control.
- R3 won only the audiobook at 1.25×.
- Bungee had no wins, but no catastrophic 0.5× or speech/acoustic failure.

After live integration, the owner reported **no audible Bungee/Rubber Band difference in normal full-track use** and explicitly chose Bungee as the default.

## 4. What was removed

- Deleted the complete tracked **`crates/soundapp/vendor/rubberband/`** tree: **81 files**.
- Removed `RubberBandStage`, its FFI, `StageKind::R3`, `PitchChain.rb`, and R3-only tests.
- Removed the dormant Rubber Band filter branch from `vendor/ffmpeg-decoder/decoder.cpp`.
- Removed Rubber Band-specific formant/setter glue from `src/ffmpeg_bridge.cpp`.
- Removed R3 source lists, objects, compile groups, and link integration from `build.rs`.
- Removed R3 packaging notices and GPL text from `make-dist.ps1`.
- Removed the Preserve Formants control and, after follow-up simplification, all HPS/Bungee checkboxes and the static engine label.

Historical research documents retain R3 results because they are evidence, not current product configuration.

## 5. What remains and how it is built

New or retained engine work:

- `crates/soundapp-stretch/`: owned zero-dependency Rust DSP, CLI, tests, and offline experiments.
- `crates/soundapp/src/bungee_shim.cpp`: our only authored Bungee-facing C ABI adapter.
- `build_bungee` in `build.rs`: compiles pinned Bungee Basic and PFFFT into `bungee_bridge.lib` using the app's `/MD` CRT.
- `scripts/prepare-bungee.ps1`: explicit-only checkout helper; refuses to overwrite local modifications.
- `scripts/local-env.ps1`: validates the pinned Bungee checkout and Eigen/PFFFT submodules.
- `scripts/quality_lab/`: corpus rendering, metrics, blind bundles, and the Bungee wrapper.

Build prerequisite: the ignored `.deps/bungee` checkout with Eigen and PFFFT submodules is now required for every SoundApp build, even though Bungee allocation is lazy at runtime.

Bungee reset destroys and recreates both `Stretcher` and `Stream`: constructing a fresh Stream over a used Stretcher aborts in an upstream call-order check. EOF uses bounded, position-driven muted drain. Live tempo changes can re-time a small in-flight portion; this is documented in report 18.

## 6. Historical R3 quality-lab baseline

The pre-migration R3 executable and required runtime DLLs were preserved only under the ignored directory:

`target/quality-lab/legacy-r3/`

This installation is **not source, not packaged, and never the current app**. The lab's `base_r3` and `base_r3_formant` resolve it through `{r3_exe}` so old and new benchmark results cannot be mislabeled or collide. Current default renders identify `engine=bungee`; the frozen installation identifies `engine=r3`.

## 7. Licensing and distribution state

Packaging now carries:

- Bungee's MPL-2.0 licence.
- Upstream URL, tag, exact commit, and Eigen/PFFFT pins.
- Identification of our authored shim.
- A statement that modified Bungee files must be published if ever changed.

**Commercial distribution is not yet cleared.** The pinned FFmpeg bundle identifies itself as `win64-gpl-shared` with a GPLv3 licence, while older build/packaging notes described it as LGPL-2.1-or-later. That inconsistency remains an explicit distribution blocker. Replacing Rubber Band solved only one licensing problem.

## 8. Verification at handover

- **SoundApp:** 116 passed, 0 failed, 13 environment-dependent tests ignored.
- **soundapp-stretch default suite:** 133 passed, 0 failed, 6 ignored (known F3 plus five documented negative HpsMr gates).
- **Quality lab:** 27/27 self-tests.
- **Bungee wrapper:** 23/23 checks.
- Release build succeeds after Rubber Band removal.
- Default Bungee and legacy R3 renders were independently run and produce distinct, correctly labelled outputs.
- `--formant` exits 2 without creating output.
- Cloaked Parameters captures verify the final UI: no engine switch, engine text, or formant row.

The five negative HpsMr tests retain their assertions and are reproducible with `--ignored`; they are not hidden passing features.

## 9. Worktree state and next decisions

**No release or publication was made.** This document records the completed migration; see git history for the commit.

Next sensible decisions, in order:

1. Use the Bungee-default player normally and report any material/ratio-specific defects.
2. Resolve the FFmpeg GPL/LGPL dependency mismatch before any proprietary distribution.
3. Review and commit the finished migration when the owner is satisfied with the working build.
4. Keep owned-engine experiments offline/source-only unless a future result earns another UI experiment.

## 10. Detailed records

- `docs/research/time-stretching/15-second-research-round.md` — new sources and reconciled DeepSeek/Gemini strategy.
- `docs/research/time-stretching/16-bungee-screen.md` — standalone wrapper, automated matrix, and valid listening result.
- `docs/research/time-stretching/17-offline-hpsmr-results.md` — M1 success and decisive M2/M4 failure.
- `docs/research/time-stretching/18-bungee-live.md` — Bungee Stream integration, reset/drain semantics, UI/CLI verification.
- `docs/research/time-stretching/19-bungee-default-r3-removal.md` — exact migration/deletion record and the final no-engine-text follow-up.
- `docs/handover_2026-12-19-native-stretcher.md` — earlier research decision ledger, now historical.

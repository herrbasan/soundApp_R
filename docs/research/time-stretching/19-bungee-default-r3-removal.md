# Bungee Basic default and Rubber Band removal

Date: 2026-12-20.
Status: **Owner-approved migration implemented.** Bungee Basic is the default and only exposed
Pitch/Time engine; the owned native HPS engine is retained in source/tests but is not exposed in
the UI (see §8); Rubber Band is removed from SoundApp source, build and packaging. No commit, no
release. Unrelated uncommitted work in the working tree was preserved.
`crates/soundapp-stretch` DSP and the pinned Bungee upstream were not touched.

## 1. Legacy R3 baseline (preserved before any change)

- Copied the pre-migration `target/release/soundapp_r.exe` (sha256
  `7bae9080078a9fc61f368c08a09f9730eebb0684292557c7cc38b5bc179fff71`) plus its runtime
  DLLs (`avcodec-62`, `avdevice-62`, `avfilter-11`, `avformat-62`, `avutil-60`, `swresample-6`,
  `swscale-9`, `libfluidsynth-3`, `sndfile`) to the **ignored** installation
  `target/quality-lab/legacy-r3/`. It is not repo source and is never packaged.
- Verified before migrating:
  - `--render <wav> --out <wav> --pitch 5 --tempo 1.25 --limit 2` → exit 0,
    `[render] in=2.000s out=1.733s mode=pitchtime engine=r3`, 665492-byte WAV.
  - Same with `--formant` → exit 0, `engine=r3`, 665492-byte WAV.
- The legacy folder holds the legacy exe and DLLs only. `--render` of audio uses the FFmpeg DLLs;
  a SoundFont is not needed for non-MIDI renders (MIDI files are not part of `base_r3`).
- Quality-lab result codes and baseline names were **not** rewritten. `base_r3` and
  `base_r3_formant` keep their historical meaning because their commands now point at this frozen
  installation; `base_pass` and `base_tape` continue to use the current app.

## 2. Quality-lab changes (minimal resolver only)

- `scripts/quality_lab/sysreg.py`: command validation accepts `{r3_exe}`; added `uses_r3_exe()`;
  `expand_command(..., r3_exe=None)` substitutes `{r3_exe}` and raises `RegistryError` when the
  template needs it and none is supplied.
- `scripts/quality_lab/render.py`: `render_cell(..., r3_exe=None)` forwards the resolver to both
  command expansions. The content-addressed cache key already hashes the resolved binary
  (`bin_sha`), so legacy and current renders can never collide.
- `scripts/quality_lab/lab.py`: `DEF_R3_EXE = target/quality-lab/legacy-r3/soundapp_r.exe`, new
  `--r3-exe` override. When any selected system uses `{r3_exe}` and the file is missing, `run`
  fails with a clear message naming the legacy installation and the override. `run.json` records
  `r3_exe` (path/sha/mtime) beside `exe` and `candidate_exe`.
- `scripts/quality_lab/systems.json`: `base_r3` and `base_r3_formant` commands use `{r3_exe}`
  (descriptions note the frozen legacy baseline). Names, roles, semantics, policies and codes are
  unchanged.
- `scripts/quality_lab/selftest.py`: `test_sysreg` asserts `base_r3`/`base_r3_formant` use
  `{r3_exe}`, `base_pass`/`base_tape` do not, the formant template keeps `--formant`, and a
  missing resolver is rejected.

## 3. Engine and UI migration

- `crates/soundapp/src/audio.rs`:
  - Removed the module header's R3 description, `mod rubberband` (all `rb_*` FFI), `RB_RETRIEVE`,
    `RubberBandStage` and its `PitchStage` impl, `PitchChain.rb`, `StageKind::R3`, and
    `PlaybackParams.formant_preserve`.
  - `PitchStage::set_formant` and all implementations were removed (neither remaining engine
    preserves formants).
  - New dispatch `StageKind::of`: **Tape > neutral Pass > Native (when `native_stretch`) > Bungee
    (default)**. No R3 fallback. `bungee_stretch: false` with active parameters still dispatches
    Bungee — there is no invalid no-engine state.
  - `PlaybackParams::default()`: `bungee_stretch: true`, `native_stretch: false`.
    `for_native_source()` still forces neutral shared params (→ Pass). Lazy allocation is kept:
    `PitchChain::new` holds `bungee: None`/`native: None` until an active stage is entered.
  - `render_offline`/`--render` default non-neutral Pitch/Time is Bungee (existing e2e test now
    drives default params).
- `crates/soundapp/src/main.rs`:
  - `PitchEngine`/`set_pitch_engine` (`R3` removed) existed briefly during the migration, then
    were removed in the §8 follow-up. `ParamState.bungee_stretch` default `true`;
    `ParamState.formant` and `formant_available` were removed.
  - Parameters → Pitch / Time: the **Preserve Formants** checkbox is gone (not ghosted). Reset
    still clears only pitch/stretch. In the §8 follow-up both engine checkboxes were replaced by
    one static, non-interactive label `Engine: Bungee Basic (default, MPL-2.0)` — no engine
    switch remains in Parameters.
  - CLI: `--bungee` and `--no-formant` remain accepted compatibility no-ops; `--formant` prints a
    clear unsupported message and exits 2 (never silently ignored). `[render] engine=` reports
    `tape` | `native-hps` | `bungee`; there is no `r3` path.
  - Default screenshot (fully cloaked `--open-window parameters` capture) shows the static
    Bungee label, no engine checkboxes and no Preserve Formants row.

## 4. Exact source/build deletions

- Deleted `crates/soundapp/vendor/rubberband/` completely (81 tracked files, including
  `COPYING`, `LICENSE-shim.md`, `shim.cpp` and the upstream source tree).
- `crates/soundapp/build.rs`: removed `RUBBERBAND_SOURCES` (22 TUs), `RUBBERBAND_DEFINES` (6
  defines), the `vendor/rubberband` `rerun-if-changed` lines, `rb_root`/`rb_shim`/`rb_obj_dir`,
  and the second `cl.exe` group + its `.obj` list. The FFmpeg bridge batch now compiles only
  `src/ffmpeg_bridge.cpp` into `ffmpeg_bridge.lib`. The `build_bungee` group is unchanged.
- `crates/soundapp/src/ffmpeg_bridge.cpp`: removed the `snprintf` interposition, the
  `g_formant_preserve` flag, and the `sa_ffmpeg_set_pitch_semitones` / `sa_ffmpeg_set_tempo` /
  `sa_ffmpeg_set_formant` setters (Rust never declared or called them). Decode, read, seek,
  duration, metadata probe and cover-art decode are unchanged.
- `crates/soundapp/vendor/ffmpeg-decoder/decoder.cpp`: removed the
  `avfilter_get_by_name("rubberband")` branch. The dormant filter graph can no longer invoke
  Rubber Band through the FFmpeg DLL. A non-zero `pitchShift` now fails `initFilters()` loudly;
  `timeStretch != 1.0` still builds the independent `atempo` filter (legitimate tempo-only path,
  unreachable from current Rust). The `closeFilters` comment was updated.
- `midi.rs` / `tracker.rs`: comment wording only (`Tape/PitchTime`, `Bungee`).

## 5. Packaging, license notices and dependency prep

- `scripts/make-dist.ps1`: no Rubber Band copying and no GPL notice. Copies
  `.deps/bungee/LICENSE` → `licenses/Bungee-MPL-2.0.txt`; writes
  `licenses/Bungee-SOURCE-NOTICE.txt` with the upstream URL
  (`https://github.com/bungee-audio-stretch/bungee`), tag `v2.4.43`, exact commit
  `f52feafedd8e7423982daba1a9a48f7ddfd76f85`, submodule pins (eigen
  `c29c800126982c561e8d0b9255dc65474cd98de3`, pffft `02fe7715a5bf8bfd914681c53429600f94e0f536`)
  and the identification of our only authored Bungee-facing file
  `crates/soundapp/src/bungee_shim.cpp`. `NOTICES.txt` replaces the Rubber Band block with the
  Bungee MPL-2.0 block.
- `scripts/local-env.ps1`: validates `.deps/bungee` (`Bungee.h`, `Stream.h`,
  `submodules/eigen/Eigen/Core`, `pffft.c`, `fftpack.c`, `LICENSE`), the HEAD commit against the
  pin, and the submodule status; a missing/mismatched item throws with the
  `prepare-bungee.ps1` instruction.
- New `scripts/prepare-bungee.ps1`: explicit-only clone/fetch/checkout of the pinned commit and
  `submodule update --init --recursive`. It refuses to overwrite local changes in the checkout or
  its submodules. Nothing invokes it automatically; no package manifest changed.
- `README.md` and `Agents.md` describe Bungee as the default and only exposed engine, native HPS
  retained in source/tests but not exposed in the UI, the MPL-2.0 note, the build prerequisite and
  the legacy lab baseline.

## 6. License blocker at this milestone (resolved later on 2026-12-20)

- The FFmpeg pinned bundle is `ffmpeg-N-128100-gceb466cbcd-win64-gpl-shared` with a GPLv3
  `LICENSE.txt`, while the build/packaging notes have described the DLLs as LGPL-2.1-or-later
  (`docs/research/time-stretching/04-soundapp-current-state.md` §12.2). This inconsistency was a
  distribution blocker at the Bungee migration milestone; the packaging notices stated it explicitly
  instead of claiming proprietary licensing was complete.
- **Follow-up:** `deps-v2` replaced that package with the verified unmodified FFmpeg
  `n8.1.4-43-gfc652537fd` `win64-lgpl-shared` build (LGPL v3). Exact source/build provenance,
  checksums, validation, and regression results are in `docs/handover_2026-12-20-bungee-default.md` §7–8.
- Bungee Basic is MPL-2.0 (file-level copyleft); upstream is compiled unmodified from the ignored
  checkout and nothing under `.deps/bungee` is vendored or modified.

## 7. Verification (exact)

Build env: `SOUNDAPP_FFMPEG_INCLUDE=D:\DEV\soundApp_R\.deps\release\ffmpeg\include`,
`SOUNDAPP_FFMPEG_LIB=…\ffmpeg\lib`, `SOUNDAPP_FFMPEG_BIN=…\ffmpeg\bin`,
`SOUNDAPP_SOUNDFONT=…\soundfonts\default.sf2`.

- `cargo build -p soundapp --release`: success.
- `cargo test -p soundapp --release`: **116 passed, 0 failed, 13 ignored** after the §8 follow-up
  (117 before it; pre-migration baseline 120 passed / 13 ignored; the 3 removed tests are the
  R3-only ones: `r3_stage_pitch_quality_gate`,
  `pitch_stage_is_neutral_at_unity_and_preserves_length`, `drain_is_oneshot_until_reset`, and the
  §8 removal of `bungee_engine_selection_is_mutually_exclusive_and_maps_to_params` takes 117 → 116). Default/native tests updated:
  `native_stretch_is_opt_in_and_stage_precedence_holds`,
  `bungee_is_default_and_stage_precedence_holds`,
  `pitch_chain_switching_leaves_no_stale_output` (Bungee/Native/Tape, 6 ordered pairs),
  `render_offline_bungee_e2e` (default `PlaybackParams`), plus `params_tests` default/selection
  tests.
- `cargo test -p soundapp-stretch --release`: **133 passed, 6 ignored** (unchanged).
- `python scripts\quality_lab\lab.py selftest`: **27 passed, 0 failed**.
- Manual CLI E2E (hidden windowless processes), 2 s of `harm_220_8s.wav`, `--pitch 5 --tempo
  1.25 --limit 2`:
  - legacy `target/quality-lab/legacy-r3/soundapp_r.exe` → `engine=r3`, `out=1.733s`, 665492-byte
    WAV.
  - current `target/release/soundapp_r.exe` → `engine=bungee`, `out=1.638s`, 629180-byte WAV,
    `[bungee] Bungee Basic v2.4.43-f52feafedd8e7423982daba1a9a48f7ddfd76f85 live stream ready`.
    The renders are distinct and truthful.
  - current `--formant` → exit 2, `--formant is unsupported: Bungee Basic and native HPS both
    shift the spectrum`, no output file.
  - current `--bungee --no-formant` → exit 0, `engine=bungee`.
- Lab resolver E2E (ignored artefact root `target/quality-lab/_resolver-check`):
  `lab.py run --profile smoke --systems base_r3,base_pass --corpus target\quality-lab\corpus` →
  25 renders, 0 fails, 15 skipped; `run.json` `r3_exe` = legacy path/sha
  `7bae9080…`, `exe` = current build; `base_r3` logs `engine=r3` (legacy), `base_pass` logs the
  current app at neutral params.
- Default Parameters screenshot after the follow-ups: no engine selector, engine text, or Preserve
  Formants row; harness `user.json` restored to its pre-capture values (`dark_mode: true`,
  `ui_zoom: 1.0`). See §9 for the final no-text UI.

## 8. Follow-up — HPS UI switch removed (2026-12-20)

Owner direction: "We don't need the option to switch to HPS, we just have it in the codebase."
UI-only removal; native DSP untouched.

- `crates/soundapp/src/main.rs`:
  - Removed the `Use Native HPS (experimental)` and always-present Bungee checkboxes, replaced by
    one static, non-interactive label `Engine: Bungee Basic (default, MPL-2.0)`.
  - Removed `PitchEngine`, `set_pitch_engine`, the now-unused `draw_ghost_checkbox` helper and the
    UI-specific mutual-exclusion test
    `bungee_engine_selection_is_mutually_exclusive_and_maps_to_params`;
    `native_stretch_is_opt_in_and_maps_to_engine_params` now sets the flags directly.
  - `ParamState.native_stretch`, `bungee_stretch`, `PlaybackParams.native_stretch`, the audio-side
    `NativeStretchStage` and native opt-in tests remain intact for future work; Bungee stays the
    default.
- Docs updated: `Agents.md`, `README.md`, `docs/handover_2026-12-19-native-stretcher.md`,
  `docs/research/time-stretching/README.md`, this file. Historical reports 01–18 untouched.
- Verification: `cargo test -p soundapp --release` **116 passed, 0 failed, 13 ignored**;
  `cargo build -p soundapp --release` success; fully cloaked Parameters screenshot confirmed the
  static label only (no engine checkboxes, no formant row); harness `user.json` restored to
  `dark_mode: true`, `ui_zoom: 1.0`.

## 9. Follow-up — engine text removed entirely (2026-12-20)

Owner clarified that even the static `Engine: Bungee Basic (default, MPL-2.0)` line was unnecessary.
The entire engine-label row was removed from `draw_pitch_time_card`. Pitch / Time now shows only its
pitch, stretch and Reset controls; Bungee remains implicit and default. Native HPS remains source/test
code with no UI presence. Documentation was updated accordingly. This is a layout-only deletion with
no audio or parameter behavior change.

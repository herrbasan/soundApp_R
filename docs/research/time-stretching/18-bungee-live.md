# Bungee Basic live integration

Date: 2026-12-20.
Status: **Bungee Basic is wired through the live `PitchStage` funnel and is now SoundApp's default
Pitch/Time engine (`19-bungee-default-r3-removal.md`). Native HPS remains the owned experimental
alternative; Rubber Band has been removed from source/build. Owner live audition reports no audible
Bungee/R3 difference, and our HPS is judged usable outside extremes. No release, no commit.**

 Bungee is third-party MPL-2.0 source (file-level copyleft), not an owned SoundApp engine:
the upstream checkout is compiled unmodified from `.deps/bungee` and is not in git. This document
records the pin/build, the measured `Bungee::Stream` semantics (including two premises that did not
hold), the reset/drain design, UI/CLI usage, exact verification, and the limits. Only the earlier
valid owner result — six ties, one R3 win (audiobook 1.25x), zero Bungee wins (`16-bungee-screen.md`)
— is claimed; the live opt-in is the audition, not a quality verdict.

## 1. Pin and build

- Checkout: `.deps/bungee` clean at **`f52feafedd8e7423982daba1a9a48f7ddfd76f85`** (`v2.4.43`), with
  the pinned `submodules/eigen`, `submodules/pffft` present. Not tracked in git.
- `crates/soundapp/build.rs` (`build_bungee`) builds **`bungee_bridge.lib`** in `OUT_DIR` with the
  same MSVC batch-file approach as the FFmpeg bridge and libopenmpt:
  - PFFFT (C): `submodules/pffft/pffft.c`, `fftpack.c` — `/O2 /MD /D_USE_MATH_DEFINES /fp:fast`.
  - Bungee (C++20): every `.deps/bungee/src/*.cpp`, unmodified —
    `/O2 /EHsc /std:c++20 /MD /DBUNGEE_SELF_TEST=0 /Deigen_assert=BUNGEE_ASSERT1 /DEIGEN_DONT_PARALLELIZE=1
    /DBUNGEE_VERSION="v2.4.43-f52feafedd8e7423982daba1a9a48f7ddfd76f85"`, include dirs
    `.deps/bungee`, `submodules/eigen`, `submodules/pffft`. MSVC has no `-fwrapv` equivalent; the
    fixed-point phase wrap relies on x64 two's-complement behaviour (same limitation as the lab screen).
  - Shim (C++20): our `crates/soundapp/src/bungee_shim.cpp`, `/O2 /EHsc /std:c++20 /MD`.
  - **CRT is `/MD`** (the app's), not the lab wrapper's `/MT`.
- `SOUNDAPP_*` env overrides are unchanged. A missing pinned checkout or submodule fails the build
  with a panic naming the pin, the clone URL and the submodule requirement.
- `cargo:rerun-if-changed` is emitted for `src/bungee_shim.cpp`, `build.rs`, every compiled Bungee
  source, `bungee/Bungee.h`, `bungee/Stream.h` and both PFFFT sources.
- The shim exports a minimal `extern "C"` ABI: `bungee_create(rate, max_input_frames)`,
  `bungee_destroy`, `bungee_process(handle, in_l, in_r, out_l, out_r, input_frames, output_ideal,
  pitch, out_capacity)`, `bungee_output_position`, `bungee_latency`, `bungee_edition`,
  `bungee_version`, `bungee_max_input_frame_count`. `bungee_process` rejects invalid preconditions
  (zero frames, mismatched/null channel pointers, non-positive/non-finite ideal or pitch, output
  capacity below `ceil(ideal)+1`) with negative codes before touching the engine. `Engine::new`
  asserts `edition == "Basic"`.

## 2. Measured `Bungee::Stream<Basic>` semantics

Streaming uses `Bungee::Stream<Bungee::Basic>` (`.deps/bungee/bungee/Stream.h`), 48 kHz stereo in
all measurements, block = `CHUNK_FRAMES` (8192) for `render_offline` and the stage's internal max;
the live thread feeds up to `STRETCH_CHUNK` (2048) per call, which the stage passes through as a
smaller block. `stretcher.maxInputFrameCount()` is 16385 at 48 kHz.

- **Tempo/pitch**: for a block of N media frames the stage requests
  `outputFrameCountIdeal = N / tempo_ratio` (same in/out rate) and `pitch = 2^(st/12)`; Stream sets
  `speed = N / ideal = tempo`. `process` returns floor/ceil of the carried ideal count; the shim
  proves the bound `<= ceil(ideal) + 1` against the scratch capacity. Tempo is clamped 0.5..2.0
  (same domain as the R3/Tape stages, covering the UI 50–150% slider); pitch ±48 st (Bungee's
  accepted range; the UI's own sliders are ±12).
- **Positions are media (input) frames.** `outputPosition()` is the position of the *next* output
  frame and is **NaN until the first output frame exists**; `latency() = inputPosition() −
  outputPosition()`, also NaN before first output. The first output block starts at a negative
  preroll position (measured start −9728 frames at tempo 1.0, −10112 at 1.25, −8960 at 0.5,
  −9342 at pitch +5/tempo 1.0); the stage trims every frame whose position is `< 0` (in output
  frames: 9728 at tempo 1.0, 17920 at 0.5, 8090 at 1.25 for the 3 s probes).
- **Position tracking**: the next output position is kept from the previous call's
  `outputPosition()`; for the first output block the block start is back-calculated as
  `p_after − got * speed` (the same convention as upstream `cmd/main.cpp`'s `positionBegin`). The
  per-frame step is `(p_after − start) / got`, exact per block.
- **Steady duration**: with media/tempo mixed into blocks the stream's returned frame count carries
  the fractional ideal exactly; after lead trim + drain the kept output equals `round(media / tempo)`
  in every measured steady case (3 s at 48 kHz: tempo 1.0 → 144000 frames, 0.5 → 288000, 1.25 →
  115200; pitch +5 at tempo 1.0 → 144000, at 0.5 → 288000). The stage tests hold ±2 frames.
- **Drain (no upstream flush)**: `Stream` has no reset/flush. EOF drain feeds **muted** blocks
  (`inputPointers = nullptr`; Stream fills zeros) in `BUNGEE_BLOCK_FRAMES` (8192) steps until the
  next output position reaches `media_fed`, emitting only frames whose position is in
  `[0, media_fed)` and trimming frames at/after the end. Muted frames are never added to
  `media_fed`, so positions stay honest. At 48 kHz this needs 1–2 muted blocks after any tempo
  (engine latency ≈ 0.18–0.21 s); the loop is bounded by `BUNGEE_DRAIN_BLOCK_LIMIT = 256` blocks
  (> 40 s of 48 kHz), logs one impossible-state line if exhausted or if the position fails to
  advance, and leaves `drained` clear so a later `drain()` continues forward — emission is
  position-driven, so a retry can never duplicate frames. A completed drain sets `drained`; further
  `drain()` calls are no-ops until `reset()` (verified one-shot in the stage and switching tests).
  New media after a completed drain (a loop turning past the end without a flush) resets the stage.
- **Reset — premise discrepancy**: the brief proposed a fresh `Stream` state or a proven equivalent.
  Measured: a fresh `Stream` constructed over an **already-used** `Stretcher` aborts inside
  upstream `Instrumentation::Call` (`.deps/bungee/src/Instrumentation.cpp`). That call-order check
  is unconditional — a completed `process()` leaves the sequencer expecting `analyseGrain`, while a
  new Stream's first call is `specifyGrain`; the mismatch calls `std::abort()`, and because
  `enableInstrumentation(false)` gates only the log line the abort is silent (exit `0xC0000409`,
  reproduced in a standalone probe compiling the pinned library). **Reset therefore destroys and
  recreates the `Stretcher` together with the `Stream`** (`bungee_create` always builds a fresh
  pair). The reset-rearm test asserts a reset stage's output is frame-for-frame identical to a
  fresh stage's.
- **Latency mapping**: `latency_frames` returns 0 after a completed drain; before the first output
  (`next_position == None`, Stream reports NaN) it returns `media_fed` (all fed media still
  buffered); otherwise `max(media_fed − next_position, 0)` rounded. This equals
  `Stream::latency()` while only media is fed (same units, media frames) and excludes muted drain
  frames, which Stream's own `inputPosition()` would otherwise count. Measured at 48 kHz: 9728
  frames at tempo 1.0, 8960 at 0.5, 10112 at 1.25, 9343 at pitch +5/1.0.
- **Live tempo change (measured behaviour, documented limitation)**: within the first call after a
  tempo change Stream consumes the leftover frames of the previous chunk and repositions its grain
  anchor (1.0 → 1.25 at 48 kHz moved the anchor back ≈ 384 media frames), and the in-flight
  latency tail is re-timed at the new ratio. 1 s at 1.0x then 1 s at 1.25x therefore yields 84762
  output frames, not the naive 86400: 38272 frames were emitted before the change and the remaining
  `96000 − 38272 = 57728` media frames are timed at 1.25 (`38272 + 57728/1.25 = 84454`), plus the
  ≈ 308-frame anchor reposition (6.4 ms). Output stays finite and continuous; this is Bungee's own
  stream behaviour, not hidden by the adapter.

## 3. Stage, selection and UI

- `PlaybackParams.bungee_stretch` (default `false`).
  `StageKind::of`: **Tape > neutral Pass > Bungee > Native HPS > R3** — Bungee takes precedence over
  HPS defensively, but the UI keeps them mutually exclusive. Neutral pitch/tempo still passes
  through (as with R3/HPS) and native tracker/MIDI sources force neutral shared params → Pass.
- `PitchChain` owns `bungee: Option<BungeeStage>` — lazy, so default startup allocates nothing.
  Entering Bungee, seek/load flush and reset all recreate the Stretcher + Stream and clear
  position/drain state. `PitchStage` methods: `set_pitch` (stored, clamped), `set_tempo` (clamped),
  `set_formant` no-op, `reset`, `latency_frames`, `drain`.
- **AUDIO page → Pitch / Time card**: a new full-width checkbox
  **`Use Bungee (experimental, MPL-2.0)`** (id **1225**, verified unused) beneath
  `Use Native HPS (experimental)` (id 1224). Checking Bungee sets `bungee = true, native = false`;
  checking HPS sets `native = true, bungee = false`; unchecking the active one returns to R3
  (`set_pitch_engine`). `Reset` (id 1223) leaves the engine selection untouched. `Preserve Formants`
  ghosts while HPS **or** Bungee is selected (`formant_available`), since neither preserves
  formants. Both flags are session state, not persisted in `user.json`; the card is ghosted while
  Tape is the active engine card, as before.
- `[latency]` log lines name the active engine (` tape` / ` bungee` / ` native-hps`); the first
  Bungee engine creation prints one `[bungee] Bungee Basic v2.4.43-… live stream ready (48000 Hz,
  block 8192 frames)` line.

## 4. Offline `--bungee` CLI

```
soundapp_r.exe --render <in> --out <out.wav> [--pitch <semitones>] [--tempo <ratio>] [--formant|--no-formant] [--bungee]
```

- `--bungee` (boolean, default `false`) sets `bungee_stretch` on the render `PlaybackParams`, so
  `render_offline` drives the identical `PitchChain`/`BungeeStage`. Without `--bungee` the render
  path is unchanged (R3). Neutral pitch/tempo still pass through.
- The `[render]` line gained an `engine=` field (`r3` | `bungee` | `native-hps` | `tape`); `mode=`
  and all other fields are unchanged.

## 5. Verification (exact)

Build env (absolute): `SOUNDAPP_FFMPEG_INCLUDE=D:\DEV\soundApp_R\.deps\release\ffmpeg\include`,
`SOUNDAPP_FFMPEG_LIB=…\ffmpeg\lib`, `SOUNDAPP_FFMPEG_BIN=…\ffmpeg\bin`,
`SOUNDAPP_SOUNDFONT=…\soundfonts\default.sf2`.

- `cargo test -p soundapp --release`: **120 passed, 0 failed, 13 ignored** (baseline before this
  change was 114 passed / 13 ignored; 6 new tests added, none altered).
- `cargo build -p soundapp --release`: success.
- Focused new tests (`-- --nocapture`):
  - `bungee_stretch_is_opt_in_and_stage_precedence_holds` — default off, precedence
    Tape > Pass > Bungee > Native > R3, default chain allocates no Bungee stage.
  - `bungee_stage_pitch_quality_and_drain_lifecycle` — 3 s 440 Hz −9 dBFS +5 st with R = −0.6 L:
    out 144000 frames = media, RMS −12.0 dBFS, shifted 587 Hz gain 0.1774, 440 Hz residual 0.0003,
    max |R + 0.6 L| = 0.0000; second drain empty; reset re-armed and matched a fresh stage
    frame-for-frame.
  - `bungee_stage_tempo_duration_alignment_and_pitch_independence` — tempo 0.5 → 288000 frames
    (expected 288000, diff 0); tempo 1.25 → 115200 (diff 0); shifted 587 Hz present and 440 Hz
    residual < 0.005 at both tempos; amplitude step (1.5 s) landed at 1.220 s in output vs
    1.200 s expected at 1.25x (20 ms analysis window); live tempo change 1.0 → 1.25 produced 84762
    frames vs retimed expectation 84454; drains one-shot.
  - `pitch_chain_switching_leaves_no_stale_output` — all 12 ordered pairs among R3/Bungee/Native/
    Tape switch with silent input leak nothing (peak 0.00000 each); Bungee restarts cleanly after a
    completed drain with a one-shot drain again.
  - `render_offline_bungee_e2e` — 2.000 s stereo WAV through `render_offline` with
    `bungee_stretch`, +5 st, tempo 1.25: out 1.600 s exactly; 587 Hz gain 0.1767, 440 Hz 0.0007;
    76799 frames, all finite.
  - `params_tests::bungee_engine_selection_is_mutually_exclusive_and_maps_to_params` — UI mapping,
    mutual exclusion, formant ghosting, R3 fallback.
- Manual CLI E2E (hidden process, no visible windows), 2 s 440 Hz stereo float32 input:
  - `--pitch 5 --tempo 1.25 --bungee` → `[render] in=2.000s out=1.600s mode=pitchtime engine=bungee
    pitch=+5.0 tempo=1.25 …`, exit 0, `[bungee] Bungee Basic
    v2.4.43-f52feafedd8e7423982daba1a9a48f7ddfd76f85 live stream ready (48000 Hz, block 8192
    frames)` on stderr, 614436-byte float32 stereo WAV.
  - Same args without `--bungee` → `engine=r3`, `out=1.690s`, exit 0 (R3 default path unchanged).

## 6. Limitations and MPL reminder

- **MPL-2.0**: Bungee is third-party, file-level copyleft (`LICENSE` in `.deps/bungee`). Upstream
  source is compiled unmodified from the ignored `.deps/bungee` checkout; nothing under
  `.deps/bungee` is modified, vendored or committed. Our only authored Bungee-facing file is
  `crates/soundapp/src/bungee_shim.cpp`. If a Bungee file is ever modified, MPL-2.0 requires
  publishing that modified file.
- **Build prerequisite**: any soundapp build now requires the pinned `.deps/bungee` checkout with
  its `eigen`/`pffft` submodules (fails loudly otherwise). This is a new external build dependency
  even for users who never enable Bungee; the static lib is linked unconditionally and the engine
  allocation is lazy at runtime.
- **No formant preservation** in Bungee Basic (spectrum shifts with pitch); the UI ghosts Preserve
  Formants while Bungee or HPS is selected.
- **Live tempo changes** carry Bungee's own grain-anchor reposition (~8 ms) and re-time the
  in-flight latency tail at the new ratio (see §2); steady durations are exact within ±2 frames.
- **Latency**: ~0.20 s at 48 kHz is held inside the Bungee stream (9728–10112 media frames,
  tempo-dependent) and is reported through `latency_frames` for position display.
- **MSVC** has no `-fwrapv`; x64 two's-complement wrap is relied upon (unchanged from the screen).
- **No new quality claim**: the only listening evidence remains `16-bungee-screen.md` (six ties,
  one R3 win on audiobook 1.25x, zero Bungee wins, null control passed). This integration exists to
  make Bungee auditionable live; R3 stays default.
- Probe scratch (`target/bungee-probe`) used to measure Stream/reset behaviour was removed after
  the measurements; `target/bungee-render-test` is test output.

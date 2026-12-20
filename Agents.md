# soundApp_R & NUI Rust — Agent Briefing

> **2026-12-20 — BUNGEE DEFAULT, R3 REMOVED:** Bungee Basic (third-party MPL-2.0, pinned `.deps/bungee` v2.4.43 `f52feafedd8e7423982daba1a9a48f7ddfd76f85`) is the default and only exposed Pitch/Time engine; the owned native HPS experiment is retained in source/tests but not exposed in the UI; Rubber Band is removed from SoundApp source, build and packaging (`crates/soundapp/vendor/rubberband/` deleted, `StageKind::R3`/`RubberBandStage` gone). Any build now requires the pinned `.deps/bungee` checkout with its `eigen`/`pffft` submodules (`.\scripts\prepare-bungee.ps1`). The quality lab's `base_r3`/`base_r3_formant` render through the ignored frozen legacy exe at `target/quality-lab/legacy-r3/soundapp_r.exe` (`{r3_exe}`), never the current app. FFmpeg is pinned to the verified unmodified `n8.1.4-43-gfc652537fd` `win64-lgpl-shared` build (LGPL v3); its license and exact source/build provenance ship in distribution packages. Details: `docs/research/time-stretching/19-bungee-default-r3-removal.md`.
> **2026-11-29 — nUI EXTRACTION:** `crates/nui` + `crates/nui-demo` moved out into **`D:\DEV\nUI_rust`** (https://github.com/herrbasan/nUI_rust, public) with full subtree history. soundapp consumes nui via path dep `../../../nUI_rust/crates/nui`; CI clones that repo next to the checkout (optional pin: repo variable `NUI_RUST_REF`). Pre-split state here: tag `pre-nui-split` (= `5fbbfa6`, v0.2.6). Extraction commit `b40aabad`; post-split player screenshot **byte-identical** to the pre-split baseline. Details + next steps (nui-shell, nDeck as second consumer): `docs/handover_2026-11-29-nui-extraction.md`.
> **START HERE:** Read **[`docs/handover_2026-11-10.md`](docs/handover_2026-11-10.md)** — "it quits the moment I interact" was **not** a crash: every field session exited through `request-close`, reached only from Escape, and the Escape edges are generated (release→press gaps of 0.09–0.51 ms, impossible for a human). Fix = the four-signature `escape_ghost_verdict` guard, verified by replaying both measured sessions. Then **[`docs/handover_2026-11-08.md`](docs/handover_2026-11-08.md)** — the playback CPU pass (post-track-end core spin, parking, bulk rtrb, adaptive waveform pacing) and the Monitoring pass (mouse-move analysis freeze root cause, redraw storm, canvas padding). Then **[`docs/handover_2026-11-02.md`](docs/handover_2026-11-02.md)** for the Multi-Track drop fixes, HQ-default change, the dBFS stem VU and the Monitoring OVERVIEW row, **[`docs/handover_2026-10-28.md`](docs/handover_2026-10-28.md)** for the window-toggle root cause, the event log and the output-sample-rate findings, and **[`docs/development_plan.md`](docs/development_plan.md)** for benchmarks, solved rendering/typography/FFmpeg traps, and the longer roadmap. `docs/handover_2026-10-24.md` remains valid for architecture and earlier findings.
> **ROLLBACK POINT:** `288e29b` (`v0.2.2`) is the last owner-validated build before the Escape fix; `v0.2.5` carries the fix. `v0.2.6` adds the stale-end-of-track load fix (silent auto-advance / next-track stall behind a slow `avformat_open_input`). `v0.2.4` is the broken published release — never download it.
> **RESOLVED 2026-10-25 (ALPHATAP field box):** frameless-window DWM composition offset — content displaced down/right, metrics healthy. Root cause: winit's undecorated windows carry `WS_CAPTION|WS_THICKFRAME|…`, and this driver stack places the window surface at that style's frame origin while the client claims the whole window. Fixed by stripping the bits + suppressing non-client painting in `crates/nui/src/render.rs`. Measurements, verified matrix and the one open item (native drag/resize) in **[`docs/handover_alphatap-render-offset-2026-10-25.md`](docs/handover_alphatap-render-offset-2026-10-25.md)**.

**Last app handover:** 2026-11-10 · **Engine handover:** [`docs/handover_2026-12-20-bungee-default.md`](docs/handover_2026-12-20-bungee-default.md) · **Remote:** `https://github.com/herrbasan/soundApp_R` (branch `master`). Uncommitted license-independence research is indexed under **Key Documents** below.

## Diagnostics you will need

- **`event_log.txt`** (next to `user.json`, truncated per session, flushed per line, `[ms #seq]` on every
  line): every key event with its target window, the **OS foreground at that instant** and physical
  modifiers; the global-pass decision and its reason; every queued toggle with its **source**
  (`global-key`/`toolbar`/`dropzone`/`startup`) and the app's logical state next to the OS's own answers
  (`IsWindowVisible`, `DWMWA_CLOAKED`, frames presented); focus transitions polled from the OS; and the
  derived alarms **`DUP-PRESS`** (two presses per physical key), **`BOUNCE`** (same window toggled twice
  in <200 ms), **`REPEAT-ECHO`** (a press refused because the physical key is still down — Windows
  re-delivers key-down to the window that gains focus, and that delivery has no repeat flag; this
  self-sustained a 300 Hz toggle storm in the field), **`STALL`** (a show that never got its frame) and
  **`reveal RETRY`**. `--trace` adds every presented frame. First stop for any "shortcut does nothing / window opens twice / focus behaves oddly"
  report — see **[`docs/window-toggle-diagnostics.md`](docs/window-toggle-diagnostics.md)** for the line
  catalogue, the reading recipes and the reproduced lost-paint root cause.
- **`perf_log.txt`** (same folder): startup, open-to-track-ready, frame-pacing windows, `--render`/`--latency-probe` output.
- **Never trust tracked modifier state** (`ModifiersChanged`) for global shortcuts: it goes stale whenever
  focus leaves while a modifier is held (Alt+Tab / Win / AltGr), and a late event can re-poison it. Ask the
  OS instead (`modifiers_physically_down` → `GetAsyncKeyState`). This bug cost a session — see
  handover_2026-10-28 §1.

## Overview

`soundApp_R` is the native Rust rewrite of SoundApp (reference Electron codebase at `D:\Work\_GIT\SoundApp`), built on **`nui`**, a standalone, high-performance native Rust port of the `nui_wc2` (v3.0.0 `"slate"`, reference at `D:\Work\_GIT\nui_wc2` / `https://github.com/herrbasan/nui_wc2`) design system and component library. **Since 2026-11-29, `nui` lives in its own repository: `D:\DEV\nUI_rust` (https://github.com/herrbasan/nUI_rust).**

This workspace holds **one crate**: `soundapp` (the player application). The reusable `nui` library, **`nui-shell`** (app runtime: window manager, tray, taskbar grouping, drag/resize, single instance) and `nui-demo` (standalone component playground, the iteration surface for all nui design work) live in the sibling `nUI_rust` repo; soundapp consumes both libraries via path deps. All UI-library and shell work happens there now.

## Reference Sources & Development Orchestration

- **Original Electron SoundApp:** `D:\Work\_GIT\SoundApp`. Inspect this codebase to verify reference behavior before porting features or changing parity-sensitive logic. Full Help content is in `D:\Work\_GIT\SoundApp\html\help.html`.
- **Original UI screenshots:** `docs/reference_ui/`. Compare Rust UI work against these captures; the set is still growing and is not yet a complete visual specification.
- The lead agent orchestrates development: break work into bounded tasks, integrate changes, verify results directly, and check in frequently.
- **Implementation orchestration (updated 2026-11-29, owner's instruction):** the Kimi seat **orchestrates and explains**; **deepseek-flash-chat subagents do the hands-on implementation**. This supersedes the 2026-10-28 "lead implements directly" rule (abandoned then for wall-clock reasons). The verification standard is unchanged and non-negotiable: the orchestrator independently verifies every subagent claim (diff review, builds, screenshot hashes) before anything is pushed. During the nUI extraction, `nui-split-B` caught a wrong relative path in its brief, reported it, and corrected it — that behaviour is the standard.
- When a subagent *is* used, the prompt must carry a current-state map (file:line, symbol names, exact gaps), a fixed design, and explicit verification gates — and must report discrepancies rather than improvise. `impl-drop-handoff-2` correctly reported that a premise in its brief was false instead of inventing a fix; that behaviour is the standard.
- Research artefacts live in **`docs/research/`** (e.g. the VU/spectrum scaling spec with formulas and a numerical verification table).

## Key Documents in `docs/`

| Document | Purpose |
|---|---|
| **[`docs/handover_2026-10-24.md`](docs/handover_2026-10-24.md)** | **Current working state** — implemented engines, accepted behavior, verification checkpoints, and final unverified latency change |
| [`docs/handover_2026-12-19-native-stretcher.md`](docs/handover_2026-12-19-native-stretcher.md) | Historical license-independence DSP research — decision ledger, listening results, and the opt-in HPS experiment (R3 was default at that time) |
| [`docs/handover_2026-12-20-bungee-default.md`](docs/handover_2026-12-20-bungee-default.md) | **Current consolidated engine handover** — final product state, decisions, verification, legacy lab baseline, and remaining distribution blocker |
| [`docs/research/time-stretching/19-bungee-default-r3-removal.md`](docs/research/time-stretching/19-bungee-default-r3-removal.md) | Exact migration record — Bungee Basic default, native HPS retained in source/tests but not exposed in the UI, Rubber Band deleted from source/build/packaging, MPL-2.0 notices |
| **[`docs/development_plan.md`](docs/development_plan.md)** | Master roadmap & history — benchmarks, solved traps, Phase 1–3 checklist |
| [`docs/window-toggle-diagnostics.md`](docs/window-toggle-diagnostics.md) | `event_log.txt` line catalogue, reading recipes, and the reproduced lost-first-paint root cause behind "the window never shows" |
| [`docs/FINDINGS.md`](docs/FINDINGS.md) | Initial M1–M4 POC benchmark numbers and 6 core findings |
| [`docs/rust-rewrite-assessment.md`](docs/rust-rewrite-assessment.md) | Full feature inventory of Electron SoundApp and Rust crate mapping |
| [`docs/rust-native-ui-exploration.md`](docs/rust-native-ui-exploration.md) | Bare-metal UI tier analysis and widget inventory |
| [`docs/rust-rendering-options.md`](docs/rust-rendering-options.md) | CPU vs GPU rendering cost model analysis |

## Releases

**Local only.** Use `scripts\build-local.ps1 -Package -Publish` for a full local
build/package/publish, or `scripts\make-release.ps1 -Publish` when the app build
is already current. Never create or push a tag to trigger a cloud build. There is
no GitHub Actions release workflow; publishing uploads local artifacts through
`gh release create/upload`.

## Workspace Architecture (1 crate + external nUI_rust)

```
soundApp_R/
  Cargo.toml              # Workspace root — members: crates/soundapp, crates/soundapp-setup,
                          #   crates/soundapp-stretch (standalone native DSP prototype)
                          #   nui resolves via ../../../nUI_rust/crates/nui (path dep)
  Agents.md               # This file (LLM architectural briefing)
  README.md               # User-facing documentation
  docs/                   # Feasibility, rendering options, native UI exploration, measured findings
  scripts/                # PowerShell 5.1 benchmark/release harnesses (ASCII-only)
                          #   build-local.ps1 = one-command local release build of every nUI_rust
                          #   workspace member + soundapp; -Package adds installer/ZIP, -Publish uploads.
                          #   local-env.ps1 = shared sibling-nUI + pinned FFmpeg/SoundFont + pinned
                          #   Bungee checkout/submodule detection; dot-sourced by build-local.ps1
                          #   and make-release.ps1 (env overrides win).
                          #   prepare-bungee.ps1 = explicit-only clone/checkout of the Bungee pin.
                          #   quality_lab/ = Python diagnostic lab; base_r3/base_r3_formant render
                          #   through target/quality-lab/legacy-r3/soundapp_r.exe ({r3_exe}).
  installer/              # Legacy Inno Setup sources and association assets; M3 removal pending
  crates/
    soundapp-stretch/     # Standalone zero-dependency native time-stretch/pitch candidate + CLI;
                          #   HPS v2 stays in source/tests but is not exposed in the UI; Bungee
                          #   Basic is the default and only exposed Pitch/Time engine
    soundapp/             # SoundApp application crate -> soundapp_r.exe
      assets/icons/       # app.ico (embedded resource ID 1) + per-format association icons
      assets/metronome/   # bundled click WAVs
      build.rs            # Compiles FFmpeg bridge + vendored libopenmpt + pinned Bungee Basic
                          #   (.deps/bungee, MPL-2.0, eigen/pffft submodules); links FluidSynth,
                          #   embeds app.ico, accepts SOUNDAPP_FFMPEG_* dependency overrides
                          #   and stages runtime DLLs
      src/
        main.rs           # Winit ApplicationHandler, GUI-subsystem binary (no console window;
                          #   terminal re-attach for harness output), field perf log, adaptive
                          #   native-only MIDI/tracker Parameters, Monitoring, Mixer, Settings & Help,
                          #   single-instance pipe hand-off, tray icon, three-zone file-drop overlay
                          #   with live OS-cursor zone tracking; main/static windows CPU-rendered,
                          #   Monitoring/Mixer GPU-rendered
        single_instance.rs # Session-local mutex + named-pipe server; later launches forward a file
                          #   path or focus request to the running player, then exit
        perf.rs           # Field-performance log (perf_log.txt next to user.json): session marker,
                          #   first-frame / audio-started / open-to-track-ready ms, 10 s frame-pacing
                          #   windows (frames + >66 ms stalls) — works with no console attached
        eventlog.rs       # Input/window flight recorder (event_log.txt, truncated per session, flushed
                          #   per line): every key event + global-pass decision, window-toggle
                          #   transitions, close/hide paths, and OS-polled focus transitions
        audio.rs          # FFmpeg/libopenmpt/FluidSynth source engines + raw source ring + cpal output
                          #   + audible-edge Tape / Bungee Basic (default) / native-HPS (internal-only) chain
                          #   (FFmpeg only; Tape > Pass > native HPS > Bungee, no R3 path)
                          #   + cosine fades/DSP tap
                          #   + engine-power monitor thread (IAudioClient::Stop after fade drain; condvar
                          #   idle parks; meters gated on engine_stopped)
                          #   + --render offline / --latency-probe harness (scripts/audiotest/)
        mixer.rs          # Independent 20-stem Mixer output graph: per-stem FFmpeg workers + 4 s rings,
                          #   synchronized prebuffer/transport/seek/loop, equal-power pan, mute/solo
                          #   (inaudible stems still consume transport frames), per-stem sync telemetry,
                          #   real VU meters, master gain; main player pauses and Mixer close destroys engine
        ffmpeg_bridge.cpp # C ABI bridge over SoundApp's FFmpegDecoder (decode, seek, metadata + embedded
                          #   cover art decode to 128x128 RGBA); no pitch/tempo glue (Rust owns it)
        bungee_shim.cpp   # Our only authored Bungee-facing file: C ABI over Bungee::Stream<Basic>
                          #   (create/destroy/process/outputPosition/version); Bungee is MPL-2.0
        midi.rs           # FluidSynth 2.6.1 SoundFont synth + SMF parser/tempo map/sequencer
                          #   (+ note-on collection → Monitoring channel timeline)
        tracker.rs        # libopenmpt 0.8.9 tracked-module source engine
        waveform.rs       # Monitoring OVERVIEW: own-thread whole-file scans — FFmpeg peak scan
                          #   (8 kHz, 1600 buckets, adaptive duty, generation-cancelled) for audio,
                          #   offline libopenmpt render for tracker modules, MIDI channel lanes from midi.rs
        dsp.rs            # Real-time 2048-pt Hann FFT (64 log bands), stabilized oscilloscope,
                          #   stereo goniometer & BS.1770-4 K-weighted LUFS
        config.rs         # Persistent user.json configuration loader/writer (fields: dark_mode,
                          #   ui_zoom, master_vol, show_controls, chk_locked, sw_hq_mode,
                          #   sw_keep_tray, output_device, selected_soundfont, window_geometry,
                          #   default_dir)
```

### The binary (nui & nui-demo now live in nUI_rust)

**`crates/soundapp`** → **`soundapp_r.exe`** — minimalist, fast-opening, low-footprint FFmpeg audio player: `480×278` with controls, `480×221` without (`C`); proportional UI scaling via `+`/`-`/`0`, `Ctrl+Wheel`, or undecorated edge/corner drag. Windows GUI subsystem: double-clicked launches never open a console; launched from a terminal the binary re-attaches to it so harness output stays visible (redirected/piped stdout is untouched). Recent additions (2026-10-28): playlist shuffle with history-back Prev, Multi-Track drop taking over playback, Add-zone drop playing instantly, one global key pass (window toggles + theme + controls + `I` reveal work from any window), Parameters lock/reset on close, persisted window geometry & open state, configurable default start directory (OS Music fallback), 0.2 s cover crossfade, and an engine that actually stops while paused. Pitch/Time engines (2026-12-20): Bungee Basic is the default and only exposed engine — Parameters → Pitch / Time has no engine selector or engine text; experimental native HPS is retained in source/tests but not exposed in the UI; the Preserve Formants control is removed (neither engine preserves formants), and `--formant` fails clearly while `--no-formant`/`--bungee` remain accepted compatibility no-ops; default `--render` engine is `bungee`.

**`nui`** (library: renderer `kind = 0..5`, zero-flash `DWMWA_CLOAK` reveal, Swash subpixel text, widgets, layout, window manager) and **`nui-demo`** (`nui_demo.exe`, 6-tab component playground + Inspector + dropzone preview) are documented in `D:\DEV\nUI_rust\Agents.md`. All UI-library work happens there now.

## Test Media & Remote

- **Primary test media:** `Y:\Test Files` (SMB share). Default startup file `Y:\Test Files\Murr_01.mp3`; fallback `D:\Work\_GIT\SoundApp\_Material\mixer_media\Again\01.m4a`.
- **Build prerequisites:** sibling `nUI_rust` checkout, `.deps\release` (unmodified FFmpeg 8.1 LGPL-v3 binaries + SoundFont via `prepare-ci-deps.ps1`), and the pinned `.deps\bungee` checkout (v2.4.43 `f52feafedd8e7423982daba1a9a48f7ddfd76f85`) with its `eigen`/`pffft` submodules (`prepare-bungee.ps1`). `local-env.ps1` validates all of them loudly. Bungee is statically linked; `make-dist.ps1` ships its MPL-2.0 license and a source/provenance notice, plus FFmpeg's LGPL-v3 license and exact source/build provenance.
- **GitHub remote:** `https://github.com/herrbasan/soundApp_R` (public).

## Core Design Principles & Rules

1. **Strict Crate Boundary (`nui` in nUI_rust vs `crates/soundapp` here):**
   - `nui` lives in **`D:\DEV\nUI_rust\crates\nui`** and has **zero** audio or SoundApp dependencies (`winit`, `glow`, `glutin`, `softbuffer`, `swash`, `fontdue`, `tiny-skia`). Keep it 100% general-purpose; it is intended to grow into a publicly adoptable toolkit.
   - soundapp consumes it via `nui = { path = "../../../nUI_rust/crates/nui" }`. Any nui change is made in nUI_rust and is picked up by the next soundapp build — never vendor a copy back into this repo.
   - `nui-demo` (in nUI_rust) depends only on `nui` + `winit` — never on `soundapp`.
2. **Dark Mode by Default (Accessibility):**
   - Always default to `Theme::dark(rem)`. Light mode (`Theme::light(rem)`) is supported and toggleable (`X` key), but every preview, screenshot, and default launch must be dark mode.
3. **Dual-Backend Rendering (`nUI_rust/crates/nui/src/render.rs`):**
   - **GPU Backend (`BackendKind::Gpu`):** Single-draw-call (`glDrawArraysInstanced`) instanced renderer over `kind = 0..5` (rects, borders, soft shadows `kind = 3`, Swash/Fontdue glyphs `kind = 1/2`, AA capsule lines `kind = 4`, RGBA image quads `kind = 5`) with per-instance `clip_rect`.
   - **CPU Pixel Fallback (`BackendKind::Cpu`):** Direct `u32` (`0x00RRGGBB`) blitter over `softbuffer` with static-layer caching (`static_cache: Vec<u32>`) and integer LUT linear-light gamma blending.
4. **Browser-Grade Typography (`nUI_rust/crates/nui/src/text.rs`):**
   - Uses `swash` (OpenType `kern`/`liga` shaping + TrueType hinting + 4-bin horizontal subpixel positioning `0.0, 0.25, 0.5, 0.75`) + shaped-run caching + `2048x2048` glyph atlas.
   - `layout_rotated_ccw45` rasterizes a horizontal run, bilinearly rotates it `-45°` into a cached square atlas glyph (same generation counter as the atlas).
   - Never clear the glyph atlas mid-frame; `TextSystem::prepare_frame()` flushes at frame start if capacity is low.
   - Material Icons are centered using `TextSystem::layout_icon_centered` (true rasterized pixel bounding box `w, h`), never estimated font baselines.
5. **Visual Verification via `--screenshot`:**
   - Run `.\target\release\soundapp_r.exe --screenshot .\target\preview.png --seconds 1` to capture the exact GPU framebuffer via `glReadPixels` and inspect with `view_image`. Use `--open-window <key>` to capture a secondary window, and add `--screenshot-delay <ms>` when the content arrives asynchronously (waveform overview, meters) — without it the capture is the window's *first* frame.
   - A `--screenshot` run is **fully cloaked**: every window stays hidden (`WS_VISIBLE` off) and `DWMWA_CLOAK`ed for the whole run, and no reveal/focus call is made — the capture is safe to run while the machine is in use. Because a hidden window is never asked to paint, the frames a capture needs are rendered from the loop tick (`pump_cloaked_capture`) instead of `request_redraw`.
   - **No visible harness windows without the owner's explicit ok** (2026-11-29: focus-stealing captures interfered with his work — a visible capture window received his keystrokes and flipped the harness profile to light mode / 0.95 zoom).
   - Player captures are **timing-sensitive**: metadata/cover arrive asynchronously, so early frames differ from settled ones. For byte-parity use nui-demo (static content) or `--screenshot-delay`; and the harness profile `target\release\user.json` must stay `dark_mode: true`, `ui_zoom: 1.0` for baseline comparisons.
   - Drag-and-drop cannot be scripted (winit takes drags over OLE): `--drop-probe <mixer|add|replace> "<path;path>"` replays one drop through the real handler and prints the resulting stem list.
   - The release exe is GUI-subsystem: PowerShell captures via pipes (`$out = & exe` returns immediately for GUI children — use `Start-Process -RedirectStandardOutput` or `scripts/measure.ps1`). Field timings land in `perf_log.txt` next to `user.json` regardless.
6. **Zero Idle CPU & Bounded Repaint Loop:**
   - Event-driven (`ControlFlow::Wait`) when static (`0.0%` CPU).
   - **Frames come only from `nui_shell::FrameTicker`** (2026-12-03, replaces the `next_frame`/`WaitUntil` timer). The app owns the ticker (`App::ticker`), wakes it through `AppEvent::FrameTick` (`EventLoop::<AppEvent>::with_user_event`), and `user_event` requests main + visible secondary redraws (or `pump_cloaked_capture`) only while the ticker is still active, then `ack_tick()` **last** so `pending` covers the frame work and winit's queue empties between frames.
   - `about_to_wait` only decides demand: `ticker.set_pacing(high or BASE_PACING)` then `ticker.set_active(animating)`, and `ControlFlow::WaitUntil` only for the `--seconds` auto-quit. Never call `request_redraw()` unconditionally inside `about_to_wait`.
   - Cadence: `Vsync` (compositor-locked) by default, `FixedFps(fps)` with an explicit `--fps`; `set_pacing` switches in place without restarting the thread. Playing with only the player visible runs `BASE_PACING` ~15 Hz (`66 ms`); Monitoring/Mixer visible, a pending load, widget transitions, a file drag, the sync-debug overlay or a cover crossfade → high rate.
7. **Startup latency is a feature, and the first frame must not flash:**
   - FFmpeg audio decoders always open with `threads = 1` (development_plan §3 #9).
   - The player is revealed by uncloaking (`DWMWA_CLOAK`) after the first `swap_buffers`. Windows are created hidden by `Renderer::new` and shown (still cloaked) by `request_reveal()` — `.with_visible(false)` must never be used as the reveal mechanism itself, and windows must never be created visible-before-cloak (one white `WM_ERASEBKGND` frame reaches the compositor in that gap).
   - Audio stream opens first; metadata + cover art are probed on a detached thread.
   - First-frame after a fresh build reads high (~1 s, cold driver/disk caches); warm runs are ~280 ms — compare warm runs only.

# Handover 2026-11-29 — nUI extraction into `nUI_rust`

**Status:** done, verified, pushed. soundApp_R now contains only `crates/soundapp`.

## What happened

- New public repo **https://github.com/herrbasan/nUI_rust**, local **`D:\DEV\nUI_rust`**.
  Contains `crates/nui` (v0.1.0, unchanged code) + `crates/nui-demo`, workspace manifest,
  README, Agents.md, tracked Cargo.lock. Final SHA at extraction: `b87b0f4`.
- History preserved via `git subtree split` (nui: 23 commits, nui-demo: 4). Use
  `git log --follow -- <file>` to trace files across the reparent commit (`959b34a`).
- soundApp_R: extraction commit **`b40aabad`** (17 files, −12,265 lines). Pre-split state tagged
  **`pre-nui-split`** (= `5fbbfa6` = v0.2.6). `split/nui` / `split/nui-demo` local branches remain
  as split artifacts; delete when convenient.
- Dependency: `nui = { path = "../../../nUI_rust/crates/nui" }` in `crates/soundapp/Cargo.toml`
  (three levels up: crates/soundapp → crates → repo root → D:\DEV).
- CI (`release.yml`): clones `https://github.com/herrbasan/nUI_rust` into `../nUI_rust` after
  checkout. Repo variable **`NUI_RUST_REF`** (SHA or tag) pins the nUI_rust revision; unset = master.
- Root `Cargo.toml` workspace deps pruned to winit/cpal/rtrb; nothing else needed restoring.

## Verification (orchestrator, not just subagent claims)

- `cargo build -p nui-demo --release` in nUI_rust: exit 0 (51 s).
- `cargo build --release` in soundApp_R: exit 0 (6m31s). FFmpeg env vars were set to
  `.deps\release\ffmpeg\{include,lib,bin}` for the build; no code change.
- Post-split `--screenshot` is **byte-identical** (SHA256 `950D60BF…0268A3`) to the pre-split
  baseline. Baselines kept at `target\baseline_pre_split.png` / `target\post_split.png`.
- Pre-existing upstream warning `function_casts_as_integer` at nui `window.rs:397` — untouched.

## Process change (owner's instruction)

Kimi seat orchestrates + explains; **deepseek-flash-chat subagents implement**. The orchestrator
verifies independently before pushing. Both split subagents reported false premises in their briefs
(a wrong relative path from the orchestrator) instead of improvising — keep that standard.

## Architecture decisions (with a kimi-k31-chat consultation, workshop session `nui-rust-arch`)

- One repo, **both `nui` and future `nui-shell` public** (adoption ladder), `nui-demo` stays.
- Next: `nui-shell` absorbing soundapp's generic plumbing (window.rs WindowManager/tray/taskbar/
  drag-resize, single_instance.rs, association/installer helpers as configurable mechanisms).
  Renderer/uncloak/cursor-probe primitives stay in `nui`; shell owns winit loop + native lifecycle.
- **nDeck is the forcing second consumer** (service list + log tail exposes the missing input
  layer); nPM later. Generalize only what two consumers require.
- Known general-duty gaps: no IME, limited focus/keyboard nav, winit event dispatch still in the
  soundapp binary (should become `nui::input`).

## Addendum — same evening: nui-shell landed, cloaked captures

- **nui-shell exists** (nUI_rust `384acb3`): `window.rs` moved verbatim (WindowManager/WindowSpec/
  tray/taskbar/drag-resize/focus). `Ui::secondary_window_header` had to stay in nui (inherent impl,
  E0116) and now lives in widgets.rs; `nui::diag::diag` widened to `pub`. Demo pixels byte-identical.
- **soundapp consumes it** (soundApp_R `3f891e7`): pure import switch; `single_instance.rs` deleted
  from the app, now `nui_shell::single_instance` keyed by `INSTANCE_KEY = "SoundAppR-single-instance-v1"`
  (exact old pipe/mutex names — wire-compatible with running older builds).
- **Cloaked captures** (soundApp_R `0af70d9`, nUI_rust `61732cd`): `--screenshot` runs are now
  invisible. Two discovered traps: `Renderer::new` starts with `pending_reveal: true` (so skipping
  `request_reveal()` was not enough — cancel via `cloak_and_hide()`), and a hidden window never gets
  `WM_PAINT` (capture frames are pumped from the loop tick). Verified via event_log:
  `os=0 cloak=1`, no reveal, no focus. Demo cloaked capture byte-identical to baseline.
- **Coordination rule (owner):** no visible app launches without his explicit ok; cloaked captures
  are the default verification. Earlier hash mismatches during the day were environmental
  (async metadata arriving + his keystrokes flipping the harness profile to light/0.95 zoom),
  not rendering regressions.
- Remaining for the framework: file-association/installer helpers, `nui::input` extraction, nDeck
  vertical slice.

## OPEN ITEMS at day end (2026-11-29 ~22:05)

1. **RESOLVED (2026-11-30): CI release v0.2.7 is green and published** (run `46409839414`, tag at
   `bbe8751`): installer + portable zip + SHA256SUMS on the GitHub release. Root cause of the
   packaging failure, proven by the logged OUT_DIR: the runner's newer Cargo nests build-script
   output as `build/<pkg>/<hash>/out`, while the older local Cargo uses `build/<pkg>-<hash>/out` —
   a fixed up-3 parent count therefore landed in `target/release/build` on the runner. Fix:
   build.rs finds the ancestor directory named after `PROFILE` instead of counting parents.
   The nUI_rust clone + `NUI_RUST_REF` pin worked from the first run.
2. **Owner field-test pending:** `dist\SoundAppR-0.2.7-portable.zip` (local, built and smoke-tested)
   goes to other machines; open player, press M/N, judge cold-GPU delay + white flash.
   Evidence so far: slowness is pre-existing (old build 3.1 s, new 0.85 s for cold Mixer) and the
   test machine's RTX 4090 was 93% VRAM-full (22.9/24.5 GB, models loaded). White flash was seen
   only on the new build; the old-build M-key comparison was never completed.
3. **Leftovers:** worktree `D:\DEV\soundApp_R_presplit` (pre-split build for A/B, can be removed
   with `git worktree remove` once the flash question is settled); local branches `split/nui`,
   `split/nui-demo`; `NUI_RUST_REF` repo variable pins `61732cd` — bump it deliberately on the next
   release that should pick up newer nUI_rust.
4. **Fixed along the way:** make-dist smoke test now cloaked (no visible window); make-release
   `-NoInstaller` summary string-concat bug; build.rs DLL staging creates missing dirs + logs.
5. Next session starts here, then the nDeck vertical slice.

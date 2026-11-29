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

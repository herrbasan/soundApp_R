#!/usr/bin/env python
"""SoundApp Quality Lab - relative-to-R3 diagnostics and blind A/B bundles.

A local, deterministic, Python (stdlib + numpy + scipy) harness that renders a
stratified corpus through named systems via soundapp_r.exe --render, computes
diagnostic metrics, raises relative-to-R3 flags (no composite score, no absolute
quality thresholds) and builds blind loudness-matched A/B bundles for listening.

Generated artefacts live under target/quality-lab/ (git-ignored). Code and
configuration live in scripts/quality_lab/. See docs/research/time-stretching/05-quality-lab-spec.md.

Subcommands: prepare, run, report, bundle, score, selftest.
"""
import argparse
import hashlib
import json
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

import ab  # noqa: E402
import manifest as manifest_mod  # noqa: E402
import metrics  # noqa: E402
import render  # noqa: E402
import report  # noqa: E402
import selftest  # noqa: E402
import sysreg  # noqa: E402
import wav  # noqa: E402

REPO_ROOT = HERE.parents[1]
DEF_ROOT = REPO_ROOT / "target" / "quality-lab"
DEF_EXE = REPO_ROOT / "target" / "release" / "soundapp_r.exe"
DEF_CAND_EXE = REPO_ROOT / "target" / "release" / "stretch-render.exe"
# Frozen pre-Bungee-default app: the ignored legacy installation that base_r3/base_r3_formant render through.
DEF_R3_EXE = REPO_ROOT / "target" / "quality-lab" / "legacy-r3" / "soundapp_r.exe"


def _canon(obj):
    return json.dumps(obj, sort_keys=True, separators=(",", ":"), ensure_ascii=True)


def _sha_text(text):
    return hashlib.sha256(text.encode("utf-8")).hexdigest()


def _root(args):
    return Path(args.root).resolve() if getattr(args, "root", None) else DEF_ROOT


def _corpus(args):
    return Path(args.corpus).resolve() if getattr(args, "corpus", None) else (_root(args) / "corpus")


def resolve_run(arg, root):
    p = Path(arg)
    if p.is_dir() and (p / "results.json").is_file():
        return p.resolve()
    p2 = Path(root) / "runs" / arg
    if p2.is_dir():
        return p2.resolve()
    raise FileNotFoundError("run not found: %s (looked in %s/runs)" % (arg, root))


def _load_json(path):
    with open(path, "r", encoding="utf-8") as f:
        return json.load(f)


def cmd_prepare(args):
    corpus = _corpus(args)
    m = manifest_mod.prepare(corpus, music_path=args.music, ffmpeg=args.ffmpeg, repo_root=REPO_ROOT,
                             diverse_dir=args.diverse_dir, ffprobe=args.ffprobe)
    print("prepared %d items in %s" % (len(m["items"]), corpus))
    for it in m["items"]:
        print("  %-34s %-18s tier=%-8s %6.2fs  sha256=%s  %s" % (
            it["id"], it["class"], it["tier"], it["frames"] / 48000.0, it["sha256"][:12], it["path"]))
    div = [it for it in m["items"] if it.get("provenance") == "diverse"]
    if div:
        print("\ndiverse items (%d): item | class | start_s | excerpt_s | gain_db | pre->post peak | source duration_s | source" % len(div))
        for it in div:
            print("  %-34s %-18s start=%7.3f  excerpt=%5.2fs  gain=%+8.4f dB  peak %.4f->%.4f  src_dur=%7.2fs  %s" % (
                it["id"], it["class"], it["start_s"], it["excerpt_s"], it.get("gain_db", 0.0),
                it.get("pre_peak", 0.0), it.get("post_peak", 0.0), it["source_duration_s"], it["source_file"]))
    print("\nffmpeg: %s" % m.get("ffmpeg_version"))
    print("manifest: %s" % (corpus / "manifest.json"))
    return 0


def _expand_profile(matrices, profile, manifest, systems_doc, systems_override):
    profs = matrices["profiles"]
    if profile not in profs:
        raise ValueError("unknown profile %r (available: %s)" % (profile, ", ".join(sorted(profs))))
    prof = profs[profile]
    by_id = {it["id"]: it for it in manifest["items"]}
    if "items" in prof:
        missing = [i for i in prof["items"] if i not in by_id]
        if missing:
            raise ValueError("profile %s references items not in manifest: %s" % (profile, missing))
        items = [by_id[i] for i in prof["items"]]
    else:
        tier = prof.get("tier", "full")
        if tier == "full":
            items = list(manifest["items"])
        else:
            items = [it for it in manifest["items"] if it.get("tier") == tier]
    cells = [(float(p), float(t)) for p, t in prof["cells"]]
    sysnames = list(prof["systems"])
    if systems_override:
        sysnames = [s.strip() for s in systems_override.split(",") if s.strip()]
    for s in sysnames:
        if s not in systems_doc["systems"]:
            raise ValueError("unknown system %r (see scripts/quality_lab/systems.json)" % s)
    return items, cells, sysnames


def _print_progress(i, total, sysname, cid, entry, meta):
    gates = entry.get("gates") or []
    status = "FAIL:" + ",".join(gates) if gates else ("skip" if entry.get("skipped") else "ok")
    if entry.get("align_low") and not gates:
        status += " align_low"
    print("[%3d/%3d] %-16s %-34s %s  %s  wall=%.2fs" % (
        i, total, sysname, cid, status, "cached" if meta.get("cached") else "rendered",
        float(meta.get("wall_s") or 0.0)))


def _compute_hashes(run_doc, manifest_snapshot, systems_snapshot, matrix, thresholds_snapshot):
    return {
        "manifest": _sha_text(_canon(manifest_snapshot)),
        "systems": _sha_text(_canon(systems_snapshot)),
        "matrix": _sha_text(_canon(matrix)),
        "thresholds": _sha_text(_canon(thresholds_snapshot)),
        # canonical run config hash (run_id/created_utc excluded so reruns agree)
        "run_json": _sha_text(_canon({k: v for k, v in run_doc.items() if k not in ("run_id", "created_utc")})),
    }


def _apply_flags_and_summary(records, systems, thresholds_snapshot):
    """Relative flags + deltas per cell (base_r3 is the only reference) and the run summary."""
    n_fail = 0
    for cell in records:
        base_name = "base_r3"
        base_entry = cell["systems"].get(base_name)
        deltas_all = {}
        flags = []
        for sysname, entry in cell["systems"].items():
            if sysname == base_name:
                continue
            if entry.get("skipped"):
                continue
            if entry.get("gates"):
                n_fail += 1
            if entry.get("align_low"):
                flags.append({
                    "code": "ALIGN_LOW", "system": sysname, "metric": "lag_corr",
                    "cand": entry["metrics"].get("lag_corr"),
                    "base": (base_entry or {}).get("metrics", {}).get("lag_corr"),
                    "d_worse": None, "threshold": None, "strength": None, "severity": "info",
                })
            if base_entry is None or base_entry.get("skipped") or entry.get("gates"):
                continue
            d, fl = metrics.evaluate_flags(base_entry, entry, thresholds_snapshot, systems[sysname])
            if d:
                deltas_all[sysname] = d
            for f in fl:
                f["system"] = sysname
            flags.extend(fl)
        cell["deltas"] = deltas_all
        cell["flags"] = flags
    flag_recs = [(cell, f) for cell in records for f in cell.get("flags", []) if f["severity"] == "flag"]
    by_code, by_class, by_tempo = {}, {}, {}
    for cell, f in flag_recs:
        by_code[f["code"]] = by_code.get(f["code"], 0) + 1
        by_class[cell["class"]] = by_class.get(cell["class"], 0) + 1
        tk = "%.2f" % cell["tempo"]
        by_tempo[tk] = by_tempo.get(tk, 0) + 1
    n_renders = sum(1 for cell in records for e in cell["systems"].values() if not e.get("skipped"))
    n_skipped = sum(1 for cell in records for e in cell["systems"].values() if e.get("skipped"))
    summary = {
        "renders": n_renders,
        "fails": n_fail,
        "flagged_cells": len({cell["cell_id"] for cell, _ in flag_recs}),
        "flags_by_code": dict(sorted(by_code.items())),
        "flags_by_class": dict(sorted(by_class.items())),
        "flags_by_tempo": dict(sorted(by_tempo.items())),
        "align_low": sum(1 for cell in records for f in cell.get("flags", []) if f.get("code") == "ALIGN_LOW"),
        "skipped": n_skipped,
    }
    return n_fail, summary


def _print_summary(summary, run_dir, report_path, run_id):
    print("")
    print("renders=%d  fails=%d  flagged_cells=%d  align_low=%d  skipped=%d" % (
        summary["renders"], summary["fails"], summary["flagged_cells"], summary["align_low"], summary["skipped"]))
    if summary["flags_by_code"]:
        print("flags_by_code: " + ", ".join("%s=%d" % (k, v) for k, v in
                                             sorted(summary["flags_by_code"].items(), key=lambda kv: (-kv[1], kv[0]))))
    print("run dir : %s" % run_dir)
    print("report  : %s" % report_path)
    print("bundle  : python scripts/quality_lab/lab.py bundle --run %s" % run_id)


def _matching_manifest(corpus, manifest_snapshot):
    manifest = manifest_mod.load_manifest(corpus)
    cur_by = {it["id"]: it for it in manifest_mod.snapshot(manifest)}
    for it in manifest_snapshot:
        c = cur_by.get(it["id"])
        if c is None or c["sha256"] != it["sha256"] or c["frames"] != it["frames"]:
            raise ValueError("corpus manifest does not match the run snapshot for item %s" % it["id"])
    return manifest


def cmd_run(args):
    root = _root(args)
    corpus = _corpus(args)
    exe_path = Path(args.exe).resolve() if args.exe else DEF_EXE
    cand_exe = Path(args.cand_exe).resolve() if args.cand_exe else DEF_CAND_EXE
    cand_exe_arg = str(cand_exe) if cand_exe.is_file() else None
    cand_exe_info = render.exe_block(cand_exe, REPO_ROOT) if cand_exe.is_file() else None
    run_dir = None

    if args.from_run:
        src = Path(args.from_run)
        run_doc = _load_json(src)
        profile = run_doc["profile"]
        manifest_snapshot = run_doc["manifest_snapshot"]
        systems_snapshot = run_doc["systems_snapshot"]
        thresholds_snapshot = run_doc["thresholds_snapshot"]
        matrix = run_doc["matrix"]
        manifest = manifest_mod.load_manifest(corpus)
        cur = manifest_mod.snapshot(manifest)
        cur_by = {it["id"]: it for it in cur}
        for it in manifest_snapshot:
            c = cur_by.get(it["id"])
            if c is None or c["sha256"] != it["sha256"] or c["frames"] != it["frames"]:
                raise ValueError("run.json manifest snapshot does not match the current corpus for item %s" % it["id"])
        by_id = {it["id"]: it for it in manifest["items"]}
        items = [by_id[i] for i in matrix["items"]]
        cells = [(float(p), float(t)) for p, t in matrix["cells"]]
        sysnames = list(matrix["systems"])
        systems_doc = systems_snapshot
        thresholds = thresholds_snapshot
    else:
        if not (corpus / "manifest.json").is_file():
            print("[prepare] corpus manifest missing under %s - preparing synthetic + music excerpt..." % corpus)
            manifest_mod.prepare(corpus, repo_root=REPO_ROOT)
        manifest = manifest_mod.load_manifest(corpus)
        systems_doc = sysreg.load_systems(HERE / "systems.json")
        thresholds = _load_json(HERE / "thresholds.json")
        matrices = sysreg.load_matrices(HERE / "matrices.json")
        items, cells, sysnames = _expand_profile(matrices, args.profile, manifest, systems_doc, args.systems)
        profile = args.profile
        manifest_snapshot = manifest_mod.snapshot(manifest)
        systems_snapshot = systems_doc
        thresholds_snapshot = thresholds
        matrix = {
            "items": [it["id"] for it in items],
            "cells": [[float(p), float(t)] for p, t in cells],
            "systems": sysnames,
        }

    r3_exe_arg = None
    r3_exe_info = None
    if any(sysreg.uses_r3_exe(systems_doc["systems"][s]) for s in sysnames):
        r3_path = Path(args.r3_exe).resolve() if args.r3_exe else DEF_R3_EXE
        if not r3_path.is_file():
            raise FileNotFoundError(
                "legacy R3 baseline exe not found: %s (base_r3/base_r3_formant render through the ignored "
                "pre-migration installation, never the current app; restore it beside its runtime DLLs or "
                "pass --r3-exe)" % r3_path)
        r3_exe_arg = str(r3_path)
        r3_exe_info = render.exe_block(r3_path, REPO_ROOT)

    exe_info = render.exe_block(exe_path, REPO_ROOT)
    config = {
        "profile": profile,
        "exe_sha256": exe_info["sha256"],
        "manifest": manifest_snapshot,
        "systems": systems_snapshot,
        "matrix": matrix,
        "thresholds": thresholds_snapshot,
    }
    config_hash = hashlib.sha1(_canon(config).encode("utf-8")).hexdigest()[:6]
    now = time.gmtime()
    run_id = "%s_%s_%s" % (time.strftime("%Y%m%d-%H%M%S", now), profile, config_hash)
    created_utc = time.strftime("%Y-%m-%dT%H:%M:%SZ", now)
    run_dir = root / "runs" / run_id
    (run_dir / "renders").mkdir(parents=True, exist_ok=True)
    (run_dir / "logs").mkdir(parents=True, exist_ok=True)
    host = render.host_info()
    bench = bool(args.bench)
    repeats = int(args.repeat) if args.repeat else (3 if bench else 1)
    if not bench:
        repeats = 1

    run_doc = {
        "schema_version": 1,
        "run_id": run_id,
        "created_utc": created_utc,
        "profile": profile,
        "config_hash": config_hash,
        "exe": exe_info,
        "candidate_exe": cand_exe_info,
        "r3_exe": r3_exe_info,
        "host": host,
        "manifest_snapshot": manifest_snapshot,
        "systems_snapshot": systems_snapshot,
        "thresholds_snapshot": thresholds_snapshot,
        "matrix": matrix,
        "render": {
            "sequential": True,
            "gui_hidden": True,
            "mechanism": "soundapp_r.exe --render (offline path: no window, no audio device) + CREATE_NO_WINDOW",
            "bench": bench,
            "repeats": repeats,
            "cache": str(root / "cache" / "renders"),
        },
        "tp_method": "polyphase4x",
        "resource_notes": "--render includes FFmpeg decode and the process image; CPU/RSS are whole-process numbers. "
                           "Deltas vs base_r3 are attributable (same input/decoder); absolute rtf_cpu is not stretcher-only.",
    }
    run_json_path = run_dir / "run.json"
    with open(run_json_path, "w", encoding="utf-8", newline="\n") as f:
        json.dump(run_doc, f, indent=1, sort_keys=True)
        f.write("\n")
    hashes = _compute_hashes(run_doc, manifest_snapshot, systems_snapshot, matrix, thresholds_snapshot)

    systems = systems_doc["systems"]
    cells_defs = [(it, pitch, tempo) for it in items for (pitch, tempo) in cells]
    total = sum(1 for it, p, t in cells_defs for s in sysnames if sysreg.param_supported(systems[s], p, t))
    print("run_id: %s" % run_id)
    print("profile: %s | %d items x %d cells x %d systems (%d renders) | exe sha %s" % (
        profile, len(items), len(cells), len(sysnames), total, exe_info["sha256"][:12]))

    n = 0
    n_renders = 0
    n_skipped = 0
    cache_root = root / "cache"
    src_cache_by_item = {}
    src_wav_by_item = {}
    records = []
    for item in items:
        src_path = manifest_mod.item_path(corpus, item)
        src_wav = wav.read_wav(str(src_path))
        src_wav_by_item[item["id"]] = src_wav
        src_cache_by_item[item["id"]] = metrics.analyze_source(item, src_wav)
    for item in items:
        src_wav = src_wav_by_item[item["id"]]
        scache = src_cache_by_item[item["id"]]
        for pitch, tempo in cells:
            cell = {
                "cell_id": sysreg.cell_id(item["id"], pitch, tempo),
                "item": item["id"],
                "class": item["class"],
                "pitch_st": float(pitch),
                "tempo": float(tempo),
                "systems": {},
            }
            for sysname in sysnames:
                system = systems[sysname]
                if not sysreg.param_supported(system, pitch, tempo):
                    cell["systems"][sysname] = metrics.empty_skipped_entry("skipped: parameter unsupported")
                    n_skipped += 1
                    continue
                n += 1
                meta, out_path = render.render_cell(
                    run_dir, cache_root, exe_path, exe_info["sha256"], sysname, system, item,
                    pitch, tempo, manifest_mod.item_path(corpus, item), item["sha256"],
                    repeats=repeats, bench=bench, cand_exe=cand_exe_arg, r3_exe=r3_exe_arg,
                )
                out_wav, err = render.load_render_wav(out_path)
                if meta.get("rc") != 0 and out_wav is None:
                    err = "rc"
                entry = metrics.analyze_cell(item, src_wav, scache, sysname, system, pitch, tempo,
                                             render.render_meta_short(meta), out_wav, err)
                cell["systems"][sysname] = entry
                n_renders += 1
                _print_progress(n, total, sysname, cell["cell_id"], entry, meta)
            records.append(cell)

    n_fail, summary = _apply_flags_and_summary(records, systems, thresholds_snapshot)
    results = {
        "schema_version": 1,
        "run_id": run_id,
        "created_utc": created_utc,
        "profile": profile,
        "exe": exe_info,
        "host": host,
        "thresholds": thresholds_snapshot,
        "systems": sysnames,
        "cells": records,
        "summary": summary,
        "hashes": hashes,
    }
    report_path = report.write_all(run_dir, results)
    _print_summary(summary, run_dir, report_path, run_id)
    return 0


def cmd_analyze(args):
    """Recompute metrics/flags/results/report from a run's existing renders (no rendering)."""
    root = _root(args)
    rd = resolve_run(args.run, root)
    corpus = _corpus(args)
    run_doc = _load_json(rd / "run.json")
    manifest_snapshot = run_doc["manifest_snapshot"]
    manifest = _matching_manifest(corpus, manifest_snapshot)
    by_id = {it["id"]: it for it in manifest["items"]}
    matrix = run_doc["matrix"]
    items = [by_id[i] for i in matrix["items"]]
    cells = [(float(p), float(t)) for p, t in matrix["cells"]]
    sysnames = list(matrix["systems"])
    systems_doc = run_doc["systems_snapshot"]
    systems = systems_doc["systems"]
    thresholds = run_doc["thresholds_snapshot"]

    old_results = _load_json(rd / "results.json") if (rd / "results.json").is_file() else None
    old_entries = {}
    if old_results:
        for c in old_results.get("cells", []):
            for s, e in c.get("systems", {}).items():
                old_entries[(c["cell_id"], s)] = e

    src_wav, src_cache = {}, {}
    for item in items:
        w = wav.read_wav(str(manifest_mod.item_path(corpus, item)))
        src_wav[item["id"]] = w
        src_cache[item["id"]] = metrics.analyze_source(item, w)

    total = sum(1 for item in items for (p, t) in cells for s in sysnames
                if sysreg.param_supported(systems[s], p, t))
    print("analyze run %s (no rendering; %d renders on disk, %d systems)" % (run_doc["run_id"], total, len(sysnames)))
    n = 0
    records = []
    for item in items:
        for pitch, tempo in cells:
            cid = sysreg.cell_id(item["id"], pitch, tempo)
            cell = {
                "cell_id": cid, "item": item["id"], "class": item["class"],
                "pitch_st": float(pitch), "tempo": float(tempo), "systems": {},
            }
            for sysname in sysnames:
                system = systems[sysname]
                if not sysreg.param_supported(system, pitch, tempo):
                    cell["systems"][sysname] = metrics.empty_skipped_entry("skipped: parameter unsupported")
                    continue
                n += 1
                rpath = rd / "renders" / sysname / (cid + ".wav")
                out_wav, err = render.load_render_wav(rpath)
                oren = (old_entries.get((cid, sysname)) or {}).get("render") or {}
                if out_wav is None and err == "rc":
                    rc = 1
                else:
                    rc = 0
                cpu_user = float(oren.get("cpu_user_s") or 0.0)
                cpu_sys = float(oren.get("cpu_sys_s") or 0.0)
                meta = {
                    "rc": rc, "cached": True,
                    "wall_s": float(oren.get("wall_s") or 0.0),
                    "cpu_user_s": cpu_user, "cpu_sys_s": cpu_sys,
                    "cpu_total_s": float(oren.get("cpu_total_s") or (cpu_user + cpu_sys)),
                    "peak_rss_mb": oren.get("peak_rss_mb"),
                    "log_tail": oren.get("log_tail") or [],
                    "resource_platform": oren.get("resource_platform", "unknown"),
                }
                entry = metrics.analyze_cell(item, src_wav[item["id"]], src_cache[item["id"]], sysname,
                                             system, pitch, tempo, meta, out_wav, err)
                entry["render"]["cached"] = True
                cell["systems"][sysname] = entry
                _print_progress(n, total, sysname, cid, entry, meta)
            records.append(cell)

    n_fail, summary = _apply_flags_and_summary(records, systems, thresholds)
    hashes = _compute_hashes(run_doc, manifest_snapshot, systems_doc, matrix, thresholds)
    results = {
        "schema_version": 1,
        "run_id": run_doc["run_id"],
        "created_utc": run_doc["created_utc"],
        "profile": run_doc.get("profile"),
        "exe": run_doc.get("exe"),
        "host": run_doc.get("host"),
        "thresholds": thresholds,
        "systems": sysnames,
        "cells": records,
        "summary": summary,
        "hashes": hashes,
    }
    report_path = report.write_all(rd, results)
    _print_summary(summary, rd, report_path, run_doc["run_id"])
    return 0


def cmd_report(args):
    rd = resolve_run(args.run, _root(args))
    results = _load_json(rd / "results.json")
    p = report.write_report(rd, results)
    print("report: %s" % p)
    return 0


def cmd_bundle(args):
    rd = resolve_run(args.run, _root(args))
    results = _load_json(rd / "results.json")
    include_items = [s.strip() for s in (args.include_items or "").split(",") if s.strip()]
    cells = [s.strip() for s in (args.cells or "").split(",") if s.strip()]
    if include_items and cells:
        raise ValueError("--cells and --include-items are mutually exclusive")
    if include_items:
        present = {c["item"] for c in results.get("cells", [])}
        missing = [i for i in include_items if i not in present]
        if missing:
            print("note: --include-items ids not present in this run (ignored): %s" % ", ".join(missing))
    out = ab.build_bundles(rd, results, max_pairs=args.max_pairs, seed=args.seed, improved=args.improved,
                           include_items=include_items, cells=cells)
    if not out:
        print("no pairs to bundle for %s (no flags fired%s)" % (
            results["run_id"],
            "" if not (include_items or cells) else ", selected ids matched no valid cell"))
        return 0
    for b in out:
        print("%s: %d pairs (incl. 1 null control)" % (b["bundle"], b["n_pairs"]))
        print("  open    : %s" % (Path(b["dir"]) / "index.html"))
        print("  answers : %s" % b["answers"])
        print("  key     : %s (do not open before scoring)" % b["key"])
        print("  cells   : %s" % ", ".join(b["cells"]))
    print("serve   : %s" % ab.serve_command(rd))
    print("open    : %s" % ab.bundle_url(out[0]["bundle"]))
    if len(out) > 1:
        print("          other bundles: %s" % ", ".join(ab.bundle_url(b["bundle"]) for b in out[1:]))
    print("          (loopback HTTP; the lab does NOT launch a server - file:// media may be rejected by the browser)")
    report.write_report(rd, results)
    print("report updated with bundle links.")
    return 0


def cmd_score(args):
    rd = resolve_run(args.run, _root(args))
    doc = ab.score(rd, bundle=args.bundle, answers_path=args.answers)
    for b in doc["bundles"]:
        if b.get("status") == "no_answers":
            print("%s: no answers yet (%s)" % (b["bundle"], b.get("note")))
            continue
        nc = b["null_control"]
        verdict = "VALID" if b.get("valid") else ("NEEDS_REPEAT" if b.get("needs_repeat") else "UNVALIDATED")
        print("%s: %d pairs | null-control agreement %s/%s (%s) | round=%s" % (
            b["bundle"], len(b["pairs"]), nc["agree"], nc["n"], nc.get("status", "?"), verdict))
        if not b.get("valid"):
            print("  INVALID (%s)" % b["validity"]["reason"])
            print("  win tallies below are UNQUALIFIED - repeat this bundle before drawing conclusions")
        for p in b["pairs"]:
            print("  pair %d  %-34s  %-12s worse=%s" % (p["pair"], p["cell_id"], p["decoded"], p.get("worse")))
        for code, t in sorted(b["tally_by_code"].items()):
            print("  code %-16s cand_win=%d r3_win=%d same=%d unanswered=%d" % (
                code, t.get("cand_win", 0), t.get("r3_win", 0), t.get("same", 0), t.get("unanswered", 0)))
    print("scored: %s" % (rd / "ab" / "scored.json"))
    return 0


def cmd_selftest(args):
    return selftest.main(["-v"] if args.verbose else [])


def build_parser():
    ap = argparse.ArgumentParser(
        prog="lab.py",
        formatter_class=argparse.RawDescriptionHelpFormatter,
        description="SoundApp Quality Lab: render a fixed corpus through base_r3 / base_tape / base_pass / a candidate, "
                    "compute diagnostic metrics, raise relative-to-R3 flags (no composite score) and build blind "
                    "loudness-matched A/B bundles.",
        epilog=(
            "Typical flow:\n"
            "  python scripts/quality_lab/lab.py selftest\n"
            "  python scripts/quality_lab/lab.py prepare\n"
            "  python scripts/quality_lab/lab.py run --profile smoke\n"
            "  python scripts/quality_lab/lab.py bundle --run <run_id>\n"
            "  (fill target/quality-lab/runs/<run_id>/ab/answers_1.json)\n"
            "  python scripts/quality_lab/lab.py score --run <run_id> --bundle 1\n"
            "\n"
            "All artefacts are written under target/quality-lab/. See "
            "docs/research/time-stretching/05-quality-lab-spec.md."
        ),
    )
    sub = ap.add_subparsers(dest="cmd", required=True)

    p = sub.add_parser("prepare", help="generate synthetic corpus + local music excerpt and write manifest.json")
    p.add_argument("--corpus", help="corpus dir (default target/quality-lab/corpus)")
    p.add_argument("--music", help="music source override (default local fallback 01.m4a)")
    p.add_argument("--ffmpeg", help="ffmpeg.exe override")
    p.add_argument("--ffprobe", help="ffprobe.exe override (default: next to ffmpeg)")
    p.add_argument("--diverse-dir", help="owner-supplied diverse audio directory; probes, selects a 12 s high-activity "
                                         "window and decodes 48 kHz stereo PCM16 excerpts under <corpus>/diverse/")
    p.set_defaults(func=cmd_prepare)

    p = sub.add_parser("run", help="render + analyze an iter/smoke/full/diverse matrix and write results/report")
    p.add_argument("--profile", default="smoke", choices=["smoke", "iter", "full", "diverse"],
                   help="matrix profile (default smoke)")
    p.add_argument("--systems", help="comma-separated system ids overriding the profile's system set (see systems.json)")
    p.add_argument("--exe", help="render exe (default target/release/soundapp_r.exe)")
    p.add_argument("--cand-exe", help="binary for command templates using {cand_exe} (default target/release/stretch-render.exe)")
    p.add_argument("--r3-exe", help="legacy R3 render exe for command templates using {r3_exe} "
                                    "(default target/quality-lab/legacy-r3/soundapp_r.exe)")
    p.add_argument("--corpus", help="corpus dir (default target/quality-lab/corpus)")
    p.add_argument("--root", help="artefact root (default target/quality-lab)")
    p.add_argument("--bench", action="store_true", help="bypass cache and re-render (for CPU/RSS medians)")
    p.add_argument("--repeat", type=int, default=0, help="render repeats for --bench (default 3 with --bench, else 1)")
    p.add_argument("--from", dest="from_run", metavar="RUN_JSON", help="re-execute the configuration captured in a run.json")
    p.set_defaults(func=cmd_run)

    p = sub.add_parser("analyze", help="recompute metrics/flags/results/report for an existing run from its renders (no rendering)")
    p.add_argument("--run", required=True, help="run_id or run directory")
    p.add_argument("--root", help="artefact root (default target/quality-lab)")
    p.add_argument("--corpus", help="corpus dir (default target/quality-lab/corpus)")
    p.set_defaults(func=cmd_analyze)

    p = sub.add_parser("report", help="regenerate report.html from an existing run")
    p.add_argument("--run", required=True, help="run_id or run directory")
    p.add_argument("--root", help="artefact root (default target/quality-lab)")
    p.set_defaults(func=cmd_report)

    p = sub.add_parser("bundle", help="build blind loudness-matched A/B bundles for flagged cells")
    p.add_argument("--run", required=True, help="run_id or run directory")
    p.add_argument("--root", help="artefact root (default target/quality-lab)")
    p.add_argument("--max-pairs", type=int, default=8, help="max real pairs per bundle (plus one null control)")
    p.add_argument("--seed", help="bundle seed (default derived from run_id)")
    p.add_argument("--improved", action="store_true", help="also include cells where the candidate is better than base_r3")
    p.add_argument("--include-items", metavar="ITEM[,ITEM...]",
                   help="comma-separated item ids whose cells are always bundled (candidate vs base_r3) in addition to "
                        "flagged cells, e.g. --include-items mus_local_again; forced pairs are deduplicated against "
                        "flagged pairs, marked OWNER_LISTEN in key_<k>.json, and null controls are preserved")
    p.add_argument("--cells", metavar="CELL_ID[,CELL_ID...]",
                   help="comma-separated exact cell ids; bundle ONLY these cells (all other flagged pairs are "
                        "excluded): flagged systems keep their flags, valid unflagged systems become OWNER_LISTEN "
                        "forced pairs, duplicates collapse, one randomized null control is preserved; unknown ids "
                        "fail with the available names. Mutually exclusive with --include-items")
    p.set_defaults(func=cmd_bundle)

    p = sub.add_parser("score", help="score filled answers_<k>.json against the key; writes ab/scored.json")
    p.add_argument("--run", required=True, help="run_id or run directory")
    p.add_argument("--root", help="artefact root (default target/quality-lab)")
    p.add_argument("--bundle", type=int, help="bundle number (default: all bundles)")
    p.add_argument("--answers", help="answers file override")
    p.set_defaults(func=cmd_score)

    p = sub.add_parser("selftest", help="known-answer metric selftests (pure numpy/scipy signals)")
    p.add_argument("-v", "--verbose", action="store_true", help="print tracebacks")
    p.set_defaults(func=cmd_selftest)
    return ap


def main(argv=None):
    ap = build_parser()
    args = ap.parse_args(argv)
    try:
        rc = args.func(args)
    except (FileNotFoundError, ValueError, RuntimeError, sysreg.RegistryError) as e:
        print("error: %s" % e, file=sys.stderr)
        return 2
    return int(rc or 0)


if __name__ == "__main__":
    sys.exit(main())

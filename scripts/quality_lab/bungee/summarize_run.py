#!/usr/bin/env python
"""Compact summary of a quality-lab run: hard failures, flags, CPU/RSS/latency, key metric deltas."""
import argparse
import json
import statistics
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[2]
DEF_ROOT = REPO / "target" / "quality-lab"

KEY_METRICS = [
    "len_ratio", "len_error_ms", "lag_ms", "lag_corr", "drift_ms_per_s",
    "rms_vs_src_db", "lufs_delta_src_db", "true_peak_dbtp", "clip_samples",
    "f0_cents", "f0_max_dev_cents", "thdn_db", "inharm_db", "spur_count",
    "extra_onset_rate", "onset_recall", "disc_events", "formant_centroid_err_st",
    "lr_corr_p05", "mono_loss_db", "rtf_cpu", "rtf_wall", "wall_s", "peak_rss_mb",
]


def median(vals):
    vals = [float(v) for v in vals if v is not None]
    return statistics.median(vals) if vals else None


def fmt(v, nd=4):
    if v is None:
        return "-"
    if isinstance(v, int):
        return str(v)
    return ("%." + str(nd) + "f") % v


def main(argv=None):
    ap = argparse.ArgumentParser()
    ap.add_argument("run")
    ap.add_argument("--root", default=str(DEF_ROOT))
    args = ap.parse_args(argv)
    rd = Path(args.run)
    if not (rd / "results.json").is_file():
        rd = Path(args.root) / "runs" / args.run
    results = json.loads((rd / "results.json").read_text(encoding="utf-8"))
    cells = results["cells"]
    sysnames = results["systems"]
    print("run_id: %s  profile=%s  cells=%d  systems=%s" % (results["run_id"], results.get("profile"), len(cells), sysnames))
    s = results["summary"]
    print("summary: renders=%s fails=%s flagged_cells=%s align_low=%s skipped=%s" % (
        s["renders"], s["fails"], s["flagged_cells"], s["align_low"], s["skipped"]))
    print("flags_by_code(all): " + ", ".join("%s=%d" % kv for kv in s.get("flags_by_code", {}).items()))

    for sysname in sysnames:
        entries = [(c, c["systems"][sysname]) for c in cells if sysname in c["systems"]]
        gates = [(c["cell_id"], e["gates"]) for c, e in entries if e.get("gates")]
        skipped = [c["cell_id"] for c, e in entries if e.get("skipped")]
        flags = [(c, f) for c in cells for f in c.get("flags", []) if f.get("system") == sysname and f.get("severity") == "flag"]
        by_code = {}
        for _, f in flags:
            by_code[f["code"]] = by_code.get(f["code"], 0) + 1
        aligns = [c["cell_id"] for c, e in entries if e.get("align_low")]
        print("\n== %s ==" % sysname)
        print("renders=%d gates=%d skipped=%d flags=%d align_low=%d flags_by_code=%s" % (
            len(entries) - len(skipped), len(gates), len(skipped), len(flags), len(aligns), by_code))
        if gates:
            print("HARD FAILURES: %s" % gates)
        rends = [e.get("render", {}) for _, e in entries if not e.get("skipped")]
        print("resources median: wall_s=%s cpu_total_s=%s cpu_user_s=%s peak_rss_mb=%s rtf_wall=%s rtf_cpu=%s" % (
            fmt(median(r.get("wall_s") for r in rends)),
            fmt(median(r.get("cpu_total_s") for r in rends)),
            fmt(median(r.get("cpu_user_s") for r in rends)),
            fmt(median(r.get("peak_rss_mb") for r in rends), 2),
            fmt(median(e["metrics"].get("rtf_wall") for _, e in entries), 3),
            fmt(median(e["metrics"].get("rtf_cpu") for _, e in entries), 3)))
        wall_vals = [r.get("wall_s") for r in rends if r.get("wall_s") is not None]
        if wall_vals:
            print("resources wall_s min=%.3f max=%.3f  failed_rc=%d cached=%d" % (
                min(wall_vals), max(wall_vals), sum(1 for r in rends if r.get("rc") not in (0, None)),
                sum(1 for r in rends if r.get("cached"))))
        print("latency: lag_ms median=%s max_abs=%s; len_error_ms median=%s max_abs=%s" % (
            fmt(median(e["metrics"].get("lag_ms") for _, e in entries), 3),
            fmt(max((abs(e["metrics"].get("lag_ms") or 0.0) for _, e in entries), default=None), 3),
            fmt(median(e["metrics"].get("len_error_ms") for _, e in entries), 3),
            fmt(max((abs(e["metrics"].get("len_error_ms") or 0.0) for _, e in entries), default=None), 3)))
        if flags:
            codes = {}
            for c, f in flags:
                codes.setdefault(f["code"], []).append((c["cell_id"], f.get("metric"), f.get("cand"), f.get("base"), f.get("d_worse")))
            for code in sorted(codes):
                rows = codes[code]
                ex = rows[0]
                print("  flag %-18s n=%-3d e.g. %s %s cand=%s base=%s d=%s" % (
                    code, len(rows), ex[0], ex[1], fmt(ex[2]), fmt(ex[3]), fmt(ex[4])))

    if len(sysnames) >= 2:
        print("\n== key metric comparison (median over cells; cand vs base_r3 deltas) ==")
        cand = [s for s in sysnames if s != "base_r3"]
        for sysname in cand:
            print("candidate: %s" % sysname)
            print("  %-24s %12s %12s %12s %6s %6s" % ("metric", "base_med", "cand_med", "d_worse_med", "worse", "better"))
            for m in KEY_METRICS:
                bvals, cvals, dvals = [], [], []
                worse = better = 0
                for c in cells:
                    be = c["systems"].get("base_r3")
                    ce = c["systems"].get(sysname)
                    if not be or not ce or be.get("skipped") or ce.get("skipped"):
                        continue
                    bv = be["metrics"].get(m)
                    cv = ce["metrics"].get(m)
                    if bv is not None and cv is not None:
                        bvals.append(bv)
                        cvals.append(cv)
                    d = (c.get("deltas") or {}).get(sysname, {}).get(m)
                    if d:
                        if d.get("d_worse") is not None:
                            dvals.append(d["d_worse"])
                        if d.get("threshold"):
                            if d["d_worse"] > 0:
                                worse += 1
                            elif d["d_worse"] < 0:
                                better += 1
                if not bvals and not dvals:
                    continue
                print("  %-24s %12s %12s %12s %6d %6d" % (
                    m, fmt(median(bvals)), fmt(median(cvals)), fmt(median(dvals)), worse, better))

        print("\n== per-cell flagged candidate cells ==")
        for c in cells:
            cand_flags = [f for f in c.get("flags", []) if f.get("system") in cand and f.get("severity") == "flag"]
            if cand_flags:
                print("  %-44s %s" % (c["cell_id"], ",".join(sorted({f["code"] for f in cand_flags}))))
    return 0


if __name__ == "__main__":
    sys.exit(main())

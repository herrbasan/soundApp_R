"""Results writers: results.json, summary.csv, flags.csv and a self-contained report.html.

The HTML report is fully offline: inline CSS only, no scripts, no external links,
fonts or images. Every number is a diagnostic; there is no composite score.
"""
import csv
import html
import json
from pathlib import Path

SUMMARY_COLS = [
    "run_id", "cell_id", "item", "class", "pitch_st", "tempo", "system", "rc", "len_ratio", "len_error_ms",
    "lag_ms", "lag_corr", "drift_ms_per_s", "f0_cents", "f0_mod_rms_cents", "thdn_db", "spur_count", "inharm_db",
    "click_onset_err_median_ms", "click_onset_err_p95_ms", "click_smear_ms", "click_pre_smear_ms",
    "click_post_smear_ms", "click_echoes_median", "click_missed", "click_extra", "onset_err_median_ms",
    "onset_recall", "extra_onset_rate", "am_rms_db", "phase_jitter_rad", "vert_coherence", "spectral_flux_median",
    "noise_floor_db", "lr_corr", "mono_loss_db", "ms_ratio_db", "lr_lag_samples", "formant_dist_db",
    "formant_centroid_err_st", "disc_events", "dropout_events", "dropout_ms", "clip_samples", "lufs_integrated",
    "true_peak_dbtp", "rms_vs_src_db", "rtf_cpu", "peak_rss_mb", "n_flags", "n_fails",
]

FLAGS_COLS = [
    "run_id", "cell_id", "item", "class", "pitch_st", "tempo", "system", "severity", "code", "metric",
    "cand", "base", "d_worse", "threshold", "strength",
]

_SEV_RANK = {"fail": 0, "flag": 1, "info": 2}


def fmt_num(v):
    if v is None:
        return ""
    if isinstance(v, bool):
        return "1" if v else "0"
    if isinstance(v, int):
        return str(v)
    if isinstance(v, float):
        if v == int(v) and abs(v) < 1e9:
            return str(int(v))
        return ("%.6g" % v)
    return str(v)


def _pitch_str(p):
    p = float(p)
    return ("%+d" % int(round(p))) if abs(p - round(p)) < 1e-9 else ("%+.2f" % p)


def _tempo_str(t):
    return "%.2f" % float(t)


def write_results(run_dir, results):
    p = Path(run_dir) / "results.json"
    with open(p, "w", encoding="utf-8", newline="\n") as f:
        json.dump(results, f, indent=1, sort_keys=True, allow_nan=False)
        f.write("\n")
    return p


def collect_flag_rows(results):
    """All fail + flag + info rows for flags.csv, sorted per spec section 10.3."""
    run_id = results["run_id"]
    rows = []
    for cell in results["cells"]:
        base = {
            "run_id": run_id, "cell_id": cell["cell_id"], "item": cell["item"], "class": cell["class"],
            "pitch_st": _pitch_str(cell["pitch_st"]), "tempo": _tempo_str(cell["tempo"]),
        }
        for sysname, entry in cell["systems"].items():
            for g in entry.get("gates", []):
                rows.append(dict(base, system=sysname, severity="fail", code=g, metric="", cand="", base="",
                                 d_worse="", threshold="", strength=""))
        for fl in cell.get("flags", []):
            rows.append(dict(
                base, system=fl.get("system", ""), severity=fl.get("severity", "flag"), code=fl["code"],
                metric=fl.get("metric", ""), cand=fmt_num(fl.get("cand")), base=fmt_num(fl.get("base")),
                d_worse=fmt_num(fl.get("d_worse")), threshold=fmt_num(fl.get("threshold")),
                strength=fmt_num(fl.get("strength")),
            ))
    def key(r):
        try:
            st = float(r["strength"]) if r["strength"] != "" else -1.0
        except ValueError:
            st = -1.0
        return (_SEV_RANK.get(r["severity"], 3), -st, r["cell_id"], r["system"], r["code"])
    rows.sort(key=key)
    return rows


def write_flags_csv(run_dir, results):
    p = Path(run_dir) / "flags.csv"
    rows = collect_flag_rows(results)
    with open(p, "w", encoding="utf-8", newline="") as f:
        w = csv.DictWriter(f, fieldnames=FLAGS_COLS, lineterminator="\n")
        w.writeheader()
        for r in rows:
            w.writerow(r)
    return p


def write_summary_csv(run_dir, results):
    p = Path(run_dir) / "summary.csv"
    run_id = results["run_id"]
    with open(p, "w", encoding="utf-8", newline="") as f:
        w = csv.DictWriter(f, fieldnames=SUMMARY_COLS, lineterminator="\n")
        w.writeheader()
        for cell in results["cells"]:
            for sysname, entry in cell["systems"].items():
                m = entry.get("metrics", {})
                n_flags = sum(1 for fl in cell.get("flags", [])
                              if fl.get("system") == sysname and fl.get("severity") == "flag")
                n_fails = len(entry.get("gates", []))
                row = {
                    "run_id": run_id, "cell_id": cell["cell_id"], "item": cell["item"], "class": cell["class"],
                    "pitch_st": _pitch_str(cell["pitch_st"]), "tempo": _tempo_str(cell["tempo"]),
                    "system": sysname, "rc": fmt_num(entry.get("render", {}).get("rc")),
                    "n_flags": n_flags, "n_fails": n_fails,
                }
                for c in SUMMARY_COLS[8:-2]:
                    row[c] = fmt_num(m.get(c))
                w.writerow(row)
    return p


def cell_triage_key(cell):
    flags = [f for f in cell.get("flags", []) if f.get("severity") == "flag"]
    max_str = max([float(f.get("strength") or 0.0) for f in flags], default=0.0)
    n_codes = len({f["code"] for f in flags})
    has_fail = any(entry.get("gates") for entry in cell["systems"].values())
    return (0 if has_fail else 1, -max_str, -n_codes, cell["cell_id"])


_CSS = """
body{font-family:Segoe UI,Arial,sans-serif;margin:18px;background:#14161a;color:#d9dee6;font-size:13px}
h1{font-size:20px;margin:0 0 8px}h2{font-size:16px;margin:26px 0 8px;border-bottom:1px solid #333a45;padding-bottom:4px}
h3{font-size:14px;margin:18px 0 6px}
table{border-collapse:collapse;margin:6px 0 12px}
th,td{border:1px solid #333a45;padding:3px 6px;vertical-align:top}
th{background:#1e232b;font-weight:600}
.banner{background:#3a2a12;border:1px solid #a56a1e;color:#ffd08a;padding:8px 12px;font-weight:700;margin:10px 0}
.meta td{border:none;padding:2px 10px 2px 0}
.mono{font-family:Consolas,monospace;font-size:12px}
.ok{color:#8fd18f}.warn{color:#f0b35a}.bad{color:#f07070}.muted{color:#8a93a0}
.fail{background:#3a1717}.flag{background:#3a2f12}
td.hm-na{background:repeating-linear-gradient(45deg,#222831,#222831 5px,#1a1e25 5px,#1a1e25 10px);color:#6a7380;text-align:center}
td.hm-ok{background:#183a23;text-align:right}td.hm-neutral{background:#1c2027;text-align:right}
td.hm-amber{background:#5a4314;text-align:right}td.hm-red{background:#5e1c1c;text-align:right}
details{margin:4px 0 8px}summary{cursor:pointer;color:#9fc4ff}
.notes{color:#8a93a0;font-size:12px;margin:4px 0 8px}
pre{white-space:pre-wrap;margin:4px 0;color:#c9d1d9}
a{color:#8ab4ff}
"""


def _esc(v):
    return html.escape("" if v is None else str(v))


def _cell_class(flags, sysname, code):
    for f in flags:
        if f.get("system") == sysname and f.get("code") == code:
            return "flag"
    return ""


def build_html(results):
    cells = results["cells"]
    run_id = results["run_id"]
    rules = (results.get("thresholds") or {}).get("rules") or {}
    parts = []
    a = parts.append
    a("<!DOCTYPE html><html lang=\"en\"><head><meta charset=\"utf-8\">")
    a("<title>SoundApp Quality Lab - %s</title><style>%s</style></head><body>" % (_esc(run_id), _CSS))
    a("<h1>SoundApp Quality Lab &mdash; <span class=\"mono\">%s</span></h1>" % _esc(run_id))
    a("<div class=\"banner\">Diagnostics only &mdash; no composite score. Only blind listening decides.</div>")
    exe = results.get("exe") or {}
    host = results.get("host") or {}
    th = results.get("thresholds") or {}
    a("<table class=meta>")
    a("<tr><td class=muted>profile</td><td>%s</td><td class=muted>created (UTC)</td><td>%s</td></tr>"
      % (_esc(results.get("profile")), _esc(results.get("created_utc"))))
    a("<tr><td class=muted>exe sha256</td><td class=mono>%s</td><td class=muted>mtime</td><td>%s</td></tr>"
      % (_esc((exe.get("sha256") or "")[:16]), _esc(exe.get("mtime_utc"))))
    a("<tr><td class=muted>host</td><td>%s (%s cores, %s MB RAM)</td><td class=muted>python / numpy / scipy</td><td>%s / %s / %s</td></tr>"
      % (_esc(host.get("cpu")), _esc(host.get("cores")), _esc(host.get("ram_mb")),
         _esc(host.get("python")), _esc(host.get("numpy")), _esc(host.get("scipy"))))
    a("<tr><td class=muted>thresholds</td><td>%s%s</td><td class=muted>systems</td><td>%s</td></tr>"
      % (_esc(th.get("version")), " (provisional)" if th.get("provisional") else "",
         _esc(", ".join(results.get("systems") or []))))
    a("<tr><td class=muted>renders</td><td>%s</td><td class=muted>fails / flagged cells</td><td>%s / %s</td></tr>"
      % (_esc((results.get("summary") or {}).get("renders")), _esc((results.get("summary") or {}).get("fails")),
         _esc((results.get("summary") or {}).get("flagged_cells"))))
    a("</table>")

    # 2. Gates
    a("<h2>1. Contract gates (fail)</h2>")
    fails = []
    for cell in cells:
        for sysname, entry in cell["systems"].items():
            for g in entry.get("gates", []):
                fails.append((cell, sysname, g, entry))
    if not fails:
        a("<p class=ok>No gate failures.</p>")
    else:
        a("<table><tr><th>cell</th><th>system</th><th>gate</th><th>rc</th><th>render log tail</th></tr>")
        for cell, sysname, g, entry in fails:
            tail = "<br>".join(_esc(x) for x in (entry.get("render", {}).get("log_tail") or []))
            a("<tr class=fail><td class=mono>%s</td><td>%s</td><td class=bad>%s</td><td>%s</td><td class=mono>%s</td></tr>"
              % (_esc(cell["cell_id"]), _esc(sysname), _esc(g), _esc(entry.get("render", {}).get("rc")), tail or "&mdash;"))
        a("</table>")

    # 3. Flag overview
    a("<h2>2. Flag overview (relative to base_r3 only)</h2>")
    by_code = {}
    for cell in cells:
        for fl in cell.get("flags", []):
            if fl.get("severity") != "flag":
                continue
            rec = by_code.setdefault(fl["code"], {"n": 0, "classes": set(), "cells": [], "systems": set()})
            rec["n"] += 1
            rec["classes"].add(cell["class"])
            if cell["cell_id"] not in rec["cells"]:
                rec["cells"].append(cell["cell_id"])
            rec["systems"].add(fl.get("system", ""))
    if not by_code:
        a("<p class=muted>No relative flags fired.</p>")
    else:
        a("<table><tr><th>code</th><th>count</th><th>classes</th><th>cells</th><th>systems</th><th>diagnostic meaning</th></tr>")
        for code in sorted(by_code, key=lambda c: (-by_code[c]["n"], c)):
            r = by_code[code]
            desc = (rules.get(code) or {}).get("description", "")
            rl = rules.get(code) or {}
            extra = ""
            if rl:
                extra = " <span class=muted>[%s, rel_k=%s, floor=%s]</span>" % (_esc(rl.get("metric")), _esc(rl.get("rel_k")), _esc(rl.get("floor")))
            a("<tr><td class=mono>%s</td><td>%d</td><td>%s</td><td>%s</td><td>%s</td><td>%s%s</td></tr>"
              % (_esc(code), r["n"], _esc(", ".join(sorted(r["classes"]))),
                 _esc(", ".join(r["cells"])), _esc(", ".join(sorted(r["systems"]))), _esc(desc), extra))
        a("</table>")
    info = [(cell["cell_id"], f["system"], f["code"]) for cell in cells for f in cell.get("flags", [])
            if f.get("severity") == "info"]
    if info:
        a("<p class=warn>Informational: %s</p>" % _esc("; ".join("%s [%s: %s]" % t for t in info)))

    # 4. Heatmaps per flagged metric
    a("<h2>3. Heatmaps per flagged metric</h2>")
    a("<p class=muted>Each cell prints d_worse vs base_r3 (positive = candidate worse). "
      "green = improvement, grey = unflagged, amber = flagged (strength &le; 2), red = flagged (strength &gt; 2), hatched = null.</p>")
    item_order = []
    cell_cols = []
    for cell in cells:
        if cell["item"] not in item_order:
            item_order.append(cell["item"])
        tag = "p%s t%s" % (_pitch_str(cell["pitch_st"]), _tempo_str(cell["tempo"]))
        if tag not in cell_cols:
            cell_cols.append(tag)
    if by_code:
        for code in sorted(by_code):
            rule = rules.get(code) or {}
            metric = rule.get("metric")
            if not metric:
                continue
            a("<h3>%s &mdash; <span class=mono>%s</span> <span class=muted>(%s)</span></h3>"
              % (_esc(code), _esc(metric), _esc(rule.get("description", ""))))
            a("<table><tr><th>item</th>" + "".join("<th>%s</th>" % _esc(c) for c in cell_cols) + "</tr>")
            for item in item_order:
                a("<tr><td class=mono>%s</td>" % _esc(item))
                for tag in cell_cols:
                    cell = None
                    for c in cells:
                        if c["item"] == item and ("p%s t%s" % (_pitch_str(c["pitch_st"]), _tempo_str(c["tempo"]))) == tag:
                            cell = c
                            break
                    if cell is None:
                        a("<td class=hm-na>n/a</td>")
                        continue
                    best = None
                    for sysname, d in (cell.get("deltas") or {}).items():
                        if metric in d:
                            entry = d[metric]
                            if best is None or abs(entry["d_worse"]) > abs(best["d_worse"]):
                                best = entry
                                best = dict(entry, system=sysname)
                    if best is None:
                        a("<td class=hm-na title='null'>null</td>")
                        continue
                    dw = best["d_worse"]
                    thr = best.get("threshold")
                    flagged = any(f.get("system") == best.get("system") and f.get("metric") == metric and f.get("severity") == "flag"
                                  for f in cell.get("flags", []))
                    if flagged:
                        st = abs(dw) / thr if thr else 0.0
                        cls = "hm-red" if st > 2.0 else "hm-amber"
                    elif dw < 0:
                        cls = "hm-ok"
                    else:
                        cls = "hm-neutral"
                    a("<td class=%s>%s</td>" % (cls, _esc("%.2f" % dw if abs(dw) < 1000 else "%.3g" % dw)))
                a("</tr>")
            a("</table>")

    # 5/6. Per-cell tables in triage order
    a("<h2>4. Per-cell detail (triage order: fails first, then max flag strength)</h2>")
    ordered = sorted(cells, key=cell_triage_key)
    for cell in ordered:
        fl = [f for f in cell.get("flags", []) if f.get("severity") == "flag"]
        a("<h3 class=mono>%s <span class=muted>[%s]</span>%s</h3>"
          % (_esc(cell["cell_id"]), _esc(cell["class"]),
             (" &mdash; " + _esc(", ".join("%s x%s" % (c, n) for c, n in _count_codes(fl)))) if fl else ""))
        gates = [(sn, e.get("gates")) for sn, e in cell["systems"].items() if e.get("gates")]
        if gates:
            a("<p class=bad>GATES: %s</p>" % _esc("; ".join("%s: %s" % (sn, ",".join(g)) for sn, g in gates)))
        deltas_by_sys = cell.get("deltas") or {}
        for sysname in sorted(deltas_by_sys):
            d = deltas_by_sys[sysname]
            if not d:
                continue
            a("<table><tr><th>system</th><th>code</th><th>metric</th><th>cand</th><th>base_r3</th><th>d_worse</th><th>threshold</th><th>flag</th></tr>")
            rows = []
            for code, rule in rules.items():
                m = rule.get("metric")
                if m in d:
                    rows.append((code, rule, m, d[m]))
            for code, rule, m, e in rows:
                flag = _cell_class(cell.get("flags", []), sysname, code)
                a("<tr class='%s'><td>%s</td><td class=mono>%s</td><td class=mono>%s</td><td>%s</td><td>%s</td><td>%s</td><td>%s</td><td>%s</td></tr>"
                  % (flag, _esc(sysname), _esc(code), _esc(m), _esc(fmt_num(e["cand"])), _esc(fmt_num(e["base"])),
                     _esc(fmt_num(e["d_worse"])), _esc(fmt_num(e.get("threshold"))),
                     _esc("FLAG" if flag else "")))
            a("</table>")
        # details: full metric set
        sysnames = list(cell["systems"].keys())
        keys = sorted({k for e in cell["systems"].values() for k in (e.get("metrics") or {})})
        a("<details><summary>complete metric set + notes (%d metrics x %d systems)</summary>" % (len(keys), len(sysnames)))
        a("<table><tr><th>metric</th>" + "".join("<th>%s</th>" % _esc(s) for s in sysnames) + "</tr>")
        for k in keys:
            a("<tr><td class=mono>%s</td>" % _esc(k))
            for s in sysnames:
                a("<td>%s</td>" % _esc(fmt_num((cell["systems"][s].get("metrics") or {}).get(k))))
            a("</tr>")
        a("</table>")
        for s in sysnames:
            notes = cell["systems"][s].get("metric_notes") or {}
            if notes:
                txt = "; ".join("%s: %s" % (k, v) for k, v in sorted(notes.items()))
                a("<div class=notes><b>%s</b> notes: %s</div>" % (_esc(s), _esc(txt)))
        a("</details>")

    # 7. A/B bundles
    a("<h2>5. Blind A/B bundles</h2>")
    bundles = results.get("_bundles") or []
    if not bundles:
        a("<p class=muted>No bundles built for this run yet (run <span class=mono>lab.py bundle --run &lt;run&gt;</span>).</p>")
    else:
        a("<table><tr><th>bundle</th><th>pairs</th><th>cells</th><th>answers</th></tr>")
        for b in bundles:
            a("<tr><td><a href=\"%s\">%s</a></td><td>%s</td><td class=mono>%s</td><td class=mono>%s</td></tr>"
              % (_esc(b.get("index_href")), _esc(b.get("bundle")), _esc(b.get("n_pairs")),
                 _esc(", ".join(b.get("cells") or [])), _esc(b.get("answers"))))
        a("</table>")

    # 8. Provenance
    a("<h2>6. Provenance</h2>")
    hashes = results.get("hashes") or {}
    a("<table><tr><th>artefact</th><th>sha256 / value</th></tr>")
    for k in ("manifest", "systems", "matrix", "thresholds", "run_json"):
        if k in hashes:
            a("<tr><td>%s</td><td class=mono>%s</td></tr>" % (_esc(k), _esc(hashes[k])))
    a("<tr><td>tp_method</td><td class=mono>polyphase4x (approximation; 0.1 dB tolerance at boundaries)</td></tr>")
    a("<tr><td>metric status</td><td class=mono>[PROPOSED] diagnostics; no validated TSM quality metric exists</td></tr>")
    a("</table>")
    a("<p class=muted>Older M0 artifacts (target/audiotest) are intentionally not adopted; this lab is M1+M3 (render matrix, relative flags, blind bundles).</p>")
    a("</body></html>")
    return "\n".join(parts)


def _count_codes(flags):
    d = {}
    for f in flags:
        d[f["code"]] = d.get(f["code"], 0) + 1
    return sorted(d.items())


def _scan_bundles(run_dir):
    ab = Path(run_dir) / "ab"
    out = []
    if not ab.is_dir():
        return out
    for kp in sorted(ab.glob("key_*.json")):
        try:
            with open(kp, "r", encoding="utf-8") as f:
                key = json.load(f)
        except Exception:
            continue
        bname = key.get("bundle") or kp.stem.replace("key_", "bundle_")
        cells = [p.get("cell_id") for p in key.get("pairs", []) if not p.get("is_null_control")]
        out.append({
            "bundle": bname,
            "index_href": "ab/%s/index.html" % bname,
            "n_pairs": len(key.get("pairs", [])),
            "cells": cells,
            "answers": "ab/answers_%s.json" % bname.split("_")[-1],
        })
    return out


def write_report(run_dir, results):
    r = dict(results)
    r["_bundles"] = _scan_bundles(run_dir)
    p = Path(run_dir) / "report.html"
    p.write_text(build_html(r), encoding="utf-8", newline="\n")
    return p


def write_all(run_dir, results):
    run_dir = Path(run_dir)
    write_results(run_dir, results)
    write_summary_csv(run_dir, results)
    write_flags_csv(run_dir, results)
    return write_report(run_dir, results)

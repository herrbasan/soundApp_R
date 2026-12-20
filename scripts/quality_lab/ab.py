"""Blind loudness-matched A/B bundles and answer scoring (spec 05 section 11).

Bundle contents never name a system or reveal a gain; the mapping lives only in
ab/key_<k>.json. Stimulus files are loudness-matched to -23 LUFS with a -1 dBTP
ceiling (spec 7.4) and the analysis renders under renders/ are never modified.
"""
import hashlib
import html
import json
import math
import shutil
from pathlib import Path

import numpy as np

import metrics
import wav

LUFS_TARGET = -23.0
TP_CEIL_DB = -1.0
BASE_NAME = "base_r3"
EVENT_CODES = {"ONSET_LATE", "ONSET_SPREAD", "SMEAR", "PRE_SMEAR", "ECHO", "CLICK_COUNT", "DROP", "DISC", "EDGE"}
MAX_EXCERPT_EVENT_S = 8.0
MAX_EXCERPT_S = 15.0
MIDDLE_EXCERPT_S = 12.0


def _h(text):
    return hashlib.sha256(text.encode("utf-8")).hexdigest()


def _order_stream(seed, bname):
    """Deterministic 64-bit words from sha256(seed, bundle, counter) (version-stable shuffle source)."""
    ctr = 0
    while True:
        digest = hashlib.sha256(("%s:%s:order:%d" % (seed, bname, ctr)).encode("utf-8")).digest()
        for off in range(0, 32, 8):
            yield int.from_bytes(digest[off:off + 8], "big")
        ctr += 1


def balanced_order_bits(seed, bname, n):
    """Slot-order bits for n real pairs: exactly floor(n/2) zeros + ceil(n/2) ones, shuffled.

    Bit 1 puts the candidate in slot 1, bit 0 puts base_r3 in slot 1. The permutation is a
    seeded Fisher-Yates over the sha256 stream so a bundle balances slot occupancy instead of
    trusting independent parity bits, which can come out all-equal by chance.
    """
    bits = [0] * (n // 2) + [1] * (n - n // 2)
    words = _order_stream(seed, bname)
    for i in range(n - 1, 0, -1):
        j = next(words) % (i + 1)
        bits[i], bits[j] = bits[j], bits[i]
    return bits


def _null_order_bit(seed, bname, pno):
    return int(_h("%s:%s:%d:null:order" % (seed, bname, pno))[:8], 16) % 2


def _esc(v):
    return html.escape("" if v is None else str(v))


def _r2(v):
    if v is None:
        return None
    v = float(v)
    return round(v, 2) if math.isfinite(v) else None


def _match_loudness(seg):
    lufs_before = metrics.integrated_lufs(seg)
    tp_before = metrics.true_peak_dbtp(seg)
    if lufs_before is None or lufs_before < -70.0:
        return seg, {"gain_db": 0.0, "lufs_before": _r2(lufs_before), "tp_before": _r2(tp_before),
                     "lufs_after": _r2(lufs_before), "tp_after": _r2(tp_before),
                     "loudness_match": "failed"}
    ceiling = TP_CEIL_DB - (tp_before if tp_before is not None else -120.0)
    gain = min(LUFS_TARGET - lufs_before, ceiling)
    y = seg * (10.0 ** (gain / 20.0))
    lufs_after = metrics.integrated_lufs(y)
    tp_after = metrics.true_peak_dbtp(y)
    return y, {"gain_db": _r2(gain), "lufs_before": _r2(lufs_before), "tp_before": _r2(tp_before),
               "lufs_after": _r2(lufs_after), "tp_after": _r2(tp_after), "loudness_match": "ok"}


def _slice_bounds(n_frames, start_s, length_s, sr=48000):
    a = int(round(max(0.0, start_s) * sr))
    n = int(round(length_s * sr))
    b = min(n_frames, a + n)
    if a >= n_frames - sr // 10 or b <= a:
        return None
    return a, b


def _slice(x, start_s, length_s, sr=48000):
    bounds = _slice_bounds(len(x), start_s, length_s, sr)
    if bounds is None:
        return None
    return x[bounds[0]:bounds[1]]


def _pick_excerpt_window(T_base, event_localized):
    if event_localized:
        length = min(MAX_EXCERPT_EVENT_S, T_base)
        start = max(0.0, T_base / 2.0 - length / 2.0)
        return start, length
    if T_base <= MAX_EXCERPT_S:
        return 0.0, T_base
    length = min(MIDDLE_EXCERPT_S, T_base)
    return max(0.0, T_base / 2.0 - length / 2.0), length


def build_bundles(run_dir, results, max_pairs=8, seed=None, improved=False, include_items=None, cells=None):
    """Build blind bundles from flagged cells, plus forced candidate-vs-R3 pairs for include_items/cells.

    include_items: optional iterable of item ids; every cell of those items (each non-base
    system, no gates/skips) is paired against base_r3 even when no flag fired (owner listening
    on musically important material). Forced pairs are deduplicated against flagged pairs and
    carry the trigger code OWNER_LISTEN in key_<k>.json. Every bundle still gets one null control.
    cells: optional iterable of exact cell ids; only these cells are bundled (all other flagged
    pairs are excluded). Flagged systems keep their flags, valid unflagged systems become
    OWNER_LISTEN forced pairs, duplicates collapse, and one null control is still appended.
    Unknown ids raise ValueError naming the available cells. Exclusive with include_items.
    """
    run_dir = Path(run_dir)
    all_cells = results["cells"]
    run_id = results["run_id"]
    if seed is None:
        seed = _h("seed:" + run_id)[:12]
    include_set = {str(x).strip() for x in (include_items or []) if str(x).strip()}
    cell_set = {str(x).strip() for x in (cells or []) if str(x).strip()}
    if cell_set and include_set:
        raise ValueError("cells and include_items are mutually exclusive")
    src_pairs = []
    selected = set()
    if cell_set:
        known = {c["cell_id"] for c in all_cells}
        unknown = sorted(cell_set - known)
        if unknown:
            raise ValueError("unknown cell id(s): %s; available cells: %s"
                             % (", ".join(unknown), ", ".join(sorted(known))))
        sweep = [c for c in all_cells if c["cell_id"] in cell_set]
    else:
        sweep = all_cells
    for cell in sweep:
        base_entry = cell["systems"].get(BASE_NAME)
        if base_entry is None:
            continue
        if cell_set and (base_entry.get("skipped") or base_entry.get("gates")):
            continue
        sysnames = [s for s in sorted(cell["systems"]) if s != BASE_NAME]
        for sysname in sysnames:
            entry = cell["systems"][sysname]
            if entry.get("skipped") or entry.get("gates"):
                continue
            fl = [f for f in cell.get("flags", []) if f.get("system") == sysname]
            qual = [f for f in fl if f.get("severity") == "flag"]
            align = [f for f in fl if f.get("code") == "ALIGN_LOW"]
            extra = []
            if improved:
                for m, d in (cell.get("deltas") or {}).get(sysname, {}).items():
                    if d.get("d_worse") is not None and d.get("threshold"):
                        if d["d_worse"] < -abs(d["threshold"]):
                            extra.append({"code": "IMPROVED:" + m, "metric": m, "cand": d["cand"],
                                          "base": d["base"], "d_worse": d["d_worse"], "severity": "improved"})
            trigger = qual + align + extra
            if not trigger:
                if not cell_set:
                    continue
                # explicitly selected cell, valid but unflagged: owner listening on demand
                selected.add((cell["cell_id"], sysname))
                src_pairs.append({"cell": cell, "system": sysname, "flags": [], "strength": 0.0,
                                  "n_codes": 0, "forced": True})
                continue
            strength = max([float(f.get("strength") or 0.0) for f in qual + extra], default=0.0)
            selected.add((cell["cell_id"], sysname))
            src_pairs.append({"cell": cell, "system": sysname, "flags": trigger, "strength": strength,
                              "n_codes": len({f["code"] for f in qual}), "forced": False})
    if include_set:
        for cell in all_cells:
            if cell.get("item") not in include_set:
                continue
            base_entry = cell["systems"].get(BASE_NAME)
            if base_entry is None or base_entry.get("skipped") or base_entry.get("gates"):
                continue
            for sysname in sorted(s for s in cell["systems"] if s != BASE_NAME):
                entry = cell["systems"][sysname]
                if entry.get("skipped") or entry.get("gates"):
                    continue
                key = (cell["cell_id"], sysname)
                if key in selected:
                    continue
                selected.add(key)
                src_pairs.append({"cell": cell, "system": sysname, "flags": [], "strength": 0.0,
                                  "n_codes": 0, "forced": True})
    if not src_pairs:
        return []
    src_pairs.sort(key=lambda p: (-p["strength"], -p["n_codes"], p["cell"]["cell_id"], p["system"]))
    ab_dir = run_dir / "ab"
    ab_dir.mkdir(parents=True, exist_ok=True)
    bundles_out = []
    sr = metrics.SR
    for k, i0 in enumerate(range(0, len(src_pairs), max_pairs), start=1):
        chunk = src_pairs[i0:i0 + max_pairs]
        bname = "bundle_%d" % k
        bdir = ab_dir / bname
        if bdir.exists():
            shutil.rmtree(bdir)
        bdir.mkdir(parents=True, exist_ok=True)
        entries = [(p, False) for p in chunk] + [(None, True)]  # one null control per bundle
        # Plan emittable entries first so slot-order balance covers the real pairs actually written.
        plan = []
        for pno, (p, is_null) in enumerate(entries, start=1):
            if is_null:
                cell = chunk[0]["cell"]
                sysname = BASE_NAME
                trigger = [{"code": "NULL_CONTROL", "metric": "", "cand": None, "base": None, "d_worse": None}]
            else:
                cell = p["cell"]
                sysname = p["system"]
                if p.get("forced") and not p["flags"]:
                    trigger = [{"code": "OWNER_LISTEN", "metric": "", "cand": None, "base": None,
                                "d_worse": None, "strength": None}]
                else:
                    trigger = [dict(code=f["code"], metric=f.get("metric", ""), cand=f.get("cand"),
                                    base=f.get("base"), d_worse=f.get("d_worse"), strength=f.get("strength"))
                               for f in p["flags"]]
            base_entry = cell["systems"][BASE_NAME]
            cand_entry = cell["systems"][sysname]
            wpath_base = run_dir / "renders" / BASE_NAME / (cell["cell_id"] + ".wav")
            wpath_cand = run_dir / "renders" / sysname / (cell["cell_id"] + ".wav")
            if not wpath_base.is_file() or not wpath_cand.is_file():
                continue
            lag_b = base_entry["metrics"].get("lag_ms") or 0.0
            lag_c = cand_entry["metrics"].get("lag_ms") or 0.0
            n_base = wav.probe_frames(str(wpath_base))
            n_cand = wav.probe_frames(str(wpath_cand))
            event_local = any(t.get("code") in EVENT_CODES for t in trigger)
            start_nom, length = _pick_excerpt_window(n_base / float(sr), event_local)
            if _slice_bounds(n_base, start_nom, length, sr) is None:
                continue
            if _slice_bounds(n_cand, start_nom + (lag_c - lag_b) / 1000.0, length, sr) is None:
                continue
            plan.append({"pno": pno, "p": p, "is_null": is_null, "cell": cell, "sysname": sysname,
                         "trigger": trigger, "wpath_base": wpath_base, "wpath_cand": wpath_cand,
                         "lag_b": lag_b, "lag_c": lag_c, "start_nom": start_nom, "length": length,
                         "order_bit": None})
        real_plan = [e for e in plan if not e["is_null"]]
        for e, bit in zip(real_plan, balanced_order_bits(seed, bname, len(real_plan))):
            e["order_bit"] = bit
        for e in plan:
            if e["is_null"]:
                e["order_bit"] = _null_order_bit(seed, bname, e["pno"])
        blind_pairs = []
        key_pairs = []
        used_opaque = set()
        for e in plan:
            pno = e["pno"]
            p = e["p"]
            is_null = e["is_null"]
            cell = e["cell"]
            sysname = e["sysname"]
            trigger = e["trigger"]
            start_nom = e["start_nom"]
            length = e["length"]
            xb = wav.read_wav(str(e["wpath_base"]))["data"]
            xc = wav.read_wav(str(e["wpath_cand"]))["data"]
            seg_b = _slice(xb, start_nom, length, sr)
            seg_c = _slice(xc, start_nom + (e["lag_c"] - e["lag_b"]) / 1000.0, length, sr)
            if seg_b is None or seg_c is None:
                raise RuntimeError("planned excerpt missing after probe: %s" % cell["cell_id"])
            yb, info_b = _match_loudness(seg_b)
            yc, info_c = _match_loudness(seg_c)
            # The system must move into the chosen slot. Reversing the list instead kept each tuple's
            # original slot label, so base_r3 stayed in slot 1 on every pair (20261219-073608 defect).
            if e["order_bit"] == 1:
                slots = [("1", sysname, yc, info_c), ("2", BASE_NAME, yb, info_b)]
            else:
                slots = [("1", BASE_NAME, yb, info_b), ("2", sysname, yc, info_c)]
            stim_blind = []
            stim_key = []
            for slot, sys, y, info in slots:
                opaque = _h("%s:%s:%d:%s" % (seed, bname, pno, slot))[:8]
                salt = 0
                while opaque in used_opaque:
                    salt += 1
                    opaque = _h("%s:%s:%d:%s:%d" % (seed, bname, pno, slot, salt))[:8]
                used_opaque.add(opaque)
                fname = "%02d_%s.wav" % (int(slot), opaque)
                # PCM16 listening export: browser-playable canonical WAV (analysis renders stay float32)
                wav.write_wav_pcm16(str(bdir / fname), sr, y)
                stim_blind.append({"slot": slot, "file": fname})
                stim_key.append({
                    "slot": slot, "opaque": opaque, "file": fname, "system": sys,
                    "gain_db": info["gain_db"], "lufs_before": info["lufs_before"],
                    "tp_before": info["tp_before"], "lufs_after": info["lufs_after"],
                    "tp_after": info["tp_after"], "loudness_match": info["loudness_match"],
                })
            excerpt = {"start_s": round(start_nom, 2), "end_s": round(start_nom + length, 2)}
            blind_pairs.append({
                "pair": pno, "item_label": cell["item"], "pitch_st": cell["pitch_st"], "tempo": cell["tempo"],
                "excerpt": excerpt, "stimuli": stim_blind,
            })
            key_pairs.append({
                "pair": pno, "cell_id": cell["cell_id"], "class": cell["class"],
                "is_null_control": bool(is_null),
                "candidate_system": None if is_null else sysname,
                "owner_listen_forced": bool((not is_null) and p.get("forced")),
                "excerpt": excerpt, "stimuli": stim_key, "triggering_flags": trigger,
            })
        if not key_pairs:
            continue
        bundle_doc = {"bundle_schema_version": 1, "bundle": bname, "seed": seed, "rater": "owner",
                      "pairs": blind_pairs}
        with open(bdir / "bundle.json", "w", encoding="utf-8", newline="\n") as f:
            json.dump(bundle_doc, f, indent=1, sort_keys=True)
            f.write("\n")
        key_doc = {"key_schema_version": 1, "bundle": bname, "run_id": run_id,
                   "answers_field": ANSWERS_FIELD, "pairs": key_pairs}
        with open(ab_dir / ("key_%d.json" % k), "w", encoding="utf-8", newline="\n") as f:
            json.dump(key_doc, f, indent=1, sort_keys=True)
            f.write("\n")
        answers_doc = {"bundle": bname, "rater": "owner",
                       "ratings": [{"pair": p["pair"], ANSWERS_FIELD: "", "confidence": "", "note": ""}
                                   for p in blind_pairs]}
        with open(ab_dir / ("answers_%d.json" % k), "w", encoding="utf-8", newline="\n") as f:
            json.dump(answers_doc, f, indent=1, sort_keys=True)
            f.write("\n")
        (bdir / "instructions.txt").write_text(_instructions_text(bname, len(blind_pairs), run_dir),
                                               encoding="utf-8", newline="\n")
        (bdir / "index.html").write_text(_bundle_html(bname, blind_pairs, answers_doc), encoding="utf-8", newline="\n")
        bundles_out.append({
            "bundle": bname, "dir": str(bdir), "key": str(ab_dir / ("key_%d.json" % k)),
            "answers": str(ab_dir / ("answers_%d.json" % k)), "n_pairs": len(blind_pairs),
            "cells": [p["cell_id"] for p in key_pairs if not p["is_null_control"]],
        })
    return bundles_out


# Answers name the WORSE stimulus (owner convention, corrected 2026-12-19). New keys declare this
# field; the scorer refuses a bare legacy 'preferred' answer against a bundle that declares it.
ANSWERS_FIELD = "worse"

HTTP_PORT = 8767


def serve_command(run_dir):
    """Static loopback HTTP command for a run directory (never launched by the lab)."""
    return 'python -m http.server %d --bind 127.0.0.1 --directory "%s"' % (HTTP_PORT, str(run_dir))


def bundle_url(bname):
    return "http://127.0.0.1:%d/ab/%s/index.html" % (HTTP_PORT, bname)


def _instructions_text(bname, n_pairs, run_dir):
    k = bname.split("_")[-1]
    return (
        "Blind A/B listening bundle %s (%d pairs; one pair is a hidden null control: both stimuli identical).\n"
        "\n"
        "1. Some browsers reject media loaded from file:// URLs (clips show 0:00). Serve the run directory over\n"
        "   loopback HTTP (plain static files; no external scripts or network, nothing uploaded) and open the\n"
        "   bundle page from there:\n"
        "\n"
        "       %s\n"
        "\n"
        "   then open in the browser:\n"
        "\n"
        "       http://127.0.0.1:%d/ab/bundle_<k>/index.html      (for this bundle: %s)\n"
        "\n"
        "   Stop the server with Ctrl+C when done. The lab never launches a server itself.\n"
        "2. For each pair, listen to Stimulus 1 and Stimulus 2 with the same playback level. Do not change the\n"
        "   system volume between stimuli. Both stimuli are loudness-matched to -23 LUFS with a -1 dBTP ceiling.\n"
        "   Every clip loops. Each WAV is fetched into memory and played from a Blob URL, so seeking does not\n"
        "   depend on HTTP range support; a clip's controls unlock only once it has loaded (a load error is\n"
        "   shown next to the player). Switching: while one stimulus of a pair is playing, starting the other\n"
        "   continues from the same playback position (wrapping modulo the clip length) and pauses the first;\n"
        "   starting a clip from another pair pauses the rest and resumes from its own paused position. A clip\n"
        "   started with no playing sibling resumes from its own paused position.\n"
        "3. Decide which stimulus sounds WORSE (you would rather keep the other one), or 'same' if you cannot\n"
        "   tell a difference. The number you write names the WORSE stimulus, never the preferred one.\n"
        "4. Write your choice into answers_%s.json (a template is already there):\n"
        "   \"worse\": \"1\" | \"2\" | \"same\", \"confidence\": \"low\" | \"med\" | \"high\", \"note\": \"\"\n"
        "5. Run: python scripts/quality_lab/lab.py score --run <run_dir> --bundle %s\n"
        "\n"
        "Only listening decides. The lab metrics and flags are diagnostics, not verdicts.\n"
    ) % (bname, n_pairs, serve_command(run_dir), HTTP_PORT, bundle_url(bname), k, k)


# Inline bundle page script: python http.server has no reliable range/seek support, so every clip is
# fetched into memory and played from a Blob URL; controls stay locked until the clip is ready and a
# load failure is shown as page text next to the player. 'play' is handled in the capture phase so
# native controls and keyboard activation are seen. Starting stimulus B while its same-pair sibling A
# is playing copies A's position (currentTime modulo B's duration: a switch at A's loop boundary
# wraps cleanly), then A pauses and every other pair's playing clip pauses. With no playing sibling
# the started clip resumes its own paused position. Nothing in this script calls .play(), pausing and
# seeking never fire 'play', and the busy flag rejects re-entrant delivery, so the handler cannot
# recurse.
_LISTEN_JS = r"""(function () {
  "use strict";
  var players = Array.prototype.slice.call(document.querySelectorAll("audio"));
  var busy = false;

  function statusOf(el) {
    return el.parentNode ? el.parentNode.querySelector(".status") : null;
  }
  function setStatus(el, text, cls) {
    var s = statusOf(el);
    if (s) {
      s.textContent = text;
      s.className = "status" + (cls ? " " + cls : "");
    }
  }
  function siblingOf(el) {
    var pair = el.getAttribute("data-pair");
    for (var i = 0; i < players.length; i++) {
      if (players[i] !== el && players[i].getAttribute("data-pair") === pair) return players[i];
    }
    return null;
  }
  function syncTarget(t, dur) {
    if (!isFinite(t) || t < 0) return null;
    if (isFinite(dur) && dur > 0) return t % dur;
    return t;
  }
  function lockClip(el, why) {
    el.controls = false;
    el.setAttribute("aria-disabled", "true");
    el.removeAttribute("data-ready");
    try { el.pause(); } catch (e) { /* nothing is loaded: pause is best effort */ }
    setStatus(el, why, "error");
  }
  function loadClip(el) {
    var url = el.getAttribute("data-src");
    el.controls = false;
    el.setAttribute("aria-disabled", "true");
    el.removeAttribute("data-ready");
    setStatus(el, "Loading\u2026", "");
    fetch(url).then(function (resp) {
      if (!resp.ok) throw new Error("HTTP " + resp.status);
      return resp.arrayBuffer();
    }).then(function (buf) {
      el.addEventListener("canplay", function () {
        el.setAttribute("data-ready", "1");
        el.removeAttribute("aria-disabled");
        el.controls = true;
        setStatus(el, "Ready", "ok");
      });
      el.addEventListener("error", function () {
        lockClip(el, "Could not decode " + url + " - open this page over http://127.0.0.1:__PORT__/ab/");
      });
      el.preload = "auto";
      el.src = URL.createObjectURL(new Blob([buf], { type: "audio/wav" }));
      el.load();
    }).catch(function (err) {
      lockClip(el, "Could not load " + url + " (" + (err && err.message ? err.message : err) +
                  ") - open this page over http://127.0.0.1:__PORT__/ab/, not file://");
    });
  }

  document.addEventListener("play", function (ev) {
    var started = ev.target;
    if (busy) return;
    if (!started || started.getAttribute("data-ready") !== "1") {
      if (started && started.pause) started.pause();
      return;
    }
    busy = true;
    var sib = siblingOf(started);
    if (sib && !sib.paused) {
      var target = syncTarget(sib.currentTime, started.duration);
      if (target !== null) started.currentTime = target;
      sib.pause();
    }
    for (var i = 0; i < players.length; i++) {
      var other = players[i];
      if (other !== started && other !== sib && !other.paused) other.pause();
    }
    busy = false;
  }, true);

  for (var i = 0; i < players.length; i++) loadClip(players[i]);
})();"""


def _listen_js():
    return _LISTEN_JS.replace("__PORT__", str(HTTP_PORT))


def _bundle_html(bname, blind_pairs, answers_doc):
    css = ("body{font-family:Segoe UI,Arial,sans-serif;margin:18px;background:#14161a;color:#d9dee6}"
           "h1{font-size:20px}h2{font-size:15px;margin:18px 0 6px;border-bottom:1px solid #333a45;padding-bottom:4px}"
           ".pair{background:#1b2027;border:1px solid #2c3440;border-radius:6px;padding:10px 14px;margin:10px 0}"
           ".stim{display:inline-block;vertical-align:top;margin-right:28px}"
           "audio{width:320px}pre{background:#101318;padding:10px;border:1px solid #2c3440;white-space:pre-wrap}"
           ".muted{color:#8a93a0}label{margin-left:8px}"
           ".status{color:#8a93a0;font-size:12px;margin-left:8px}.status.ok{color:#8fd18f}.status.error{color:#ff8a8a}")
    parts = ["<!DOCTYPE html><html lang=\"en\"><head><meta charset=\"utf-8\">",
             "<title>Blind A/B - %s</title><style>%s</style></head><body>" % (_esc(bname), css),
             "<h1>Blind A/B listening &mdash; %s</h1>" % _esc(bname),
             "<p class=muted>Loudness-matched to -23 LUFS (ceiling -1 dBTP). No external scripts or network. "
             "Each clip loops. While one stimulus of a pair plays, starting the other continues from the same "
             "position (wrapping at the loop boundary) and pauses the first; starting a clip from another pair "
             "pauses the rest and resumes from its own paused position. Controls unlock once a clip has loaded; "
             "a load error is shown next to the player. Which stimulus sounds WORSE: 1, 2, or same? "
             "The number names the worse stimulus, never the preferred one.</p>",
             "<p class=muted>Clips are fetched into memory and played from Blob URLs, so seeking works without "
             "HTTP range support. If a player reports a load error, open this page over loopback HTTP at "
             "http://127.0.0.1:%d/ab/ (see instructions.txt; file:// blocks local fetch).</p>" % HTTP_PORT]
    for p in blind_pairs:
        ex = p["excerpt"]
        parts.append("<div class=pair><h2>Pair %d &mdash; %s &middot; pitch %+d st &middot; tempo %.2f &middot; excerpt %.2f&ndash;%.2f s</h2>"
                     % (p["pair"], _esc(p["item_label"]), int(round(p["pitch_st"])), float(p["tempo"]),
                        ex["start_s"], ex["end_s"]))
        for st in p["stimuli"]:
            parts.append("<div class=stim><div>Stimulus %s</div>"
                         "<audio loop preload=\"none\" data-pair=\"%s\" data-src=\"%s\" aria-disabled=\"true\"></audio>"
                         "<span class=\"status\">Loading&hellip;</span></div>"
                         % (_esc(st["slot"]), _esc(str(p["pair"])), _esc(st["file"])))
        parts.append("</div>")
    parts.append("<h2>Answer template (copy into answers_%s.json; \"worse\" = the WORSE stimulus)</h2><pre>%s</pre>"
                 % (_esc(bname.split("_")[-1]), _esc(json.dumps(answers_doc, indent=1))))
    parts.append("<script>\n%s\n</script>" % _listen_js())
    parts.append("</body></html>")
    return "\n".join(parts)


def _answers_path(ab_dir, k, override=None):
    if override:
        return Path(override)
    return Path(ab_dir) / ("answers_%d.json" % k)


def score_bundle(run_dir, k, answers_path=None):
    run_dir = Path(run_dir)
    ab_dir = run_dir / "ab"
    key_p = ab_dir / ("key_%d.json" % k)
    if not key_p.is_file():
        raise FileNotFoundError("missing %s (run 'lab.py bundle' first)" % key_p)
    with open(key_p, "r", encoding="utf-8") as f:
        key = json.load(f)
    ans_p = _answers_path(ab_dir, k, answers_path)
    if not ans_p.is_file():
        return {"bundle": key["bundle"], "status": "no_answers",
                "note": "answers file not found: %s" % ans_p, "pairs": [],
                "valid": False, "needs_repeat": None, "tallies_qualified": False,
                "validity": {"null_status": "unanswered", "reason": "no answers yet"},
                "null_control": {"n": 0, "agree": 0, "disagree": 0, "agreement_rate": None,
                                 "status": "unanswered"},
                "tally_by_code": {}, "tally_by_class": {}}
    with open(ans_p, "r", encoding="utf-8") as f:
        answers = json.load(f)
    ratings = {int(r["pair"]): r for r in answers.get("ratings", []) if "pair" in r}
    # Keys written since the 2026-12-19 correction declare answers_field="worse"; they refuse a bare
    # legacy 'preferred' answer. Legacy keys (no marker: the two diverse rounds) stored the answer
    # under 'preferred', which always meant the WORSE stimulus, so it is parsed as worse.
    declared_field = key.get("answers_field")
    legacy_field = declared_field is None
    pairs_out = []
    tally_code = {}
    tally_class = {}
    null_n = null_agree = 0
    for p in key["pairs"]:
        pno = int(p["pair"])
        r = ratings.get(pno, {})
        worse = str(r.get(ANSWERS_FIELD, "") or "").strip().lower()
        legacy_val = r.get("preferred", "")
        if not worse and legacy_val not in (None, ""):
            if not legacy_field:
                raise ValueError(
                    "answers pair %d uses legacy 'preferred'=%r but %s expects '%s' (1|2|same = the WORSE "
                    "stimulus); rewrite the answers with a 'worse' field" % (pno, legacy_val, key["bundle"], ANSWERS_FIELD))
            worse = str(legacy_val).strip().lower()
        slot_sys = {s["slot"]: s["system"] for s in p["stimuli"]}
        is_null = bool(p.get("is_null_control"))
        if worse in ("1", "2"):
            worse_sys = slot_sys.get(worse)
            if is_null:
                decoded = "disagree"
            elif worse_sys == BASE_NAME:
                decoded = "cand_win"      # base_r3 is the worse stimulus -> the candidate is better
            else:
                decoded = "r3_win"        # the candidate is the worse stimulus -> base_r3 wins
        elif worse == "same":
            decoded = "agree" if is_null else "same"
        else:
            decoded = "unanswered"
        if is_null:
            if decoded in ("agree", "disagree"):
                null_n += 1
                if decoded == "agree":
                    null_agree += 1
        else:
            codes = {t["code"].split(":")[0] for t in p.get("triggering_flags", [])}
            for c in codes:
                t = tally_code.setdefault(c, {"cand_win": 0, "r3_win": 0, "same": 0, "unanswered": 0})
                t[decoded] = t.get(decoded, 0) + 1
            cls = p.get("class", "?")
            tc = tally_class.setdefault(cls, {"cand_win": 0, "r3_win": 0, "same": 0, "unanswered": 0})
            tc[decoded] = tc.get(decoded, 0) + 1
        pairs_out.append({
            "pair": pno, "cell_id": p["cell_id"], "is_null_control": is_null,
            "worse": worse or None, "decoded": decoded,
            "slot_systems": slot_sys, "confidence": r.get("confidence", ""), "note": r.get("note", ""),
        })
    null_disagree = null_n - null_agree
    if null_n == 0:
        null_status = "unanswered"
        reason = "null control unanswered: repeat the bundle so identical stimuli can validate the round"
    elif null_disagree > 0:
        null_status = "disagree"
        reason = ("null control disagreed (%d/%d marked one copy of identical audio worse): round invalid, "
                  "repeat the bundle" % (null_disagree, null_n))
    else:
        null_status = "agree"
        reason = "null control agreed (%d/%d): round valid" % (null_agree, null_n)
    valid = null_status == "agree"
    return {
        "bundle": key["bundle"], "status": "scored", "run_id": key.get("run_id"),
        "valid": valid, "needs_repeat": not valid,
        "answer_field": ANSWERS_FIELD if not legacy_field else "preferred(legacy=worse)",
        "validity": {"null_status": null_status, "reason": reason},
        "pairs": pairs_out,
        "null_control": {"n": null_n, "agree": null_agree, "disagree": null_disagree,
                         "agreement_rate": round(null_agree / float(null_n), 4) if null_n else None,
                         "status": null_status},
        "tally_by_code": tally_code, "tally_by_class": tally_class,
        "tallies_qualified": valid,
    }


def score(run_dir, bundle=None, answers_path=None):
    run_dir = Path(run_dir)
    ab_dir = run_dir / "ab"
    keys = sorted(int(p.stem.split("_")[-1]) for p in ab_dir.glob("key_*.json")) if ab_dir.is_dir() else []
    if bundle is not None:
        keys = [int(bundle)]
    bundles = [score_bundle(run_dir, k, answers_path if (bundle is not None) else None) for k in keys]
    doc = {"schema_version": 1, "bundles": bundles}
    ab_dir.mkdir(parents=True, exist_ok=True)
    with open(ab_dir / "scored.json", "w", encoding="utf-8", newline="\n") as f:
        json.dump(doc, f, indent=1, sort_keys=True)
        f.write("\n")
    return doc

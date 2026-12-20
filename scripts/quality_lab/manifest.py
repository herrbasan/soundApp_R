"""Corpus definitions, deterministic synthetic generation and local-fallback music preparation.

The manifest + audio are generated under target/quality-lab/corpus/ (generated artefact).
Rules (spec 05 section 4): 48 kHz stereo, <= 30 s, no normalisation, sha256 verified on load.
"""
import hashlib
import json
import os
import shutil
import subprocess
import sys
import wave
from pathlib import Path

import numpy as np

import diverse
import wav

RATE = 48000
FALLBACK_MUSIC = r"D:\Work\_GIT\SoundApp\_Material\mixer_media\Again\01.m4a"
MUSIC_START_S = 8.0
MUSIC_DUR_S = 16.0
GEN_SIGNALS = Path(__file__).resolve().parent.parent / "audiotest" / "gen_signals.py"


def sha256_file(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def _write_pcm16_wav(path, stereo, rate=RATE):
    # Same writer convention as scripts/audiotest/gen_signals.py.
    xi = (np.clip(stereo, -1.0, 1.0) * 32767.0).astype("<i2")
    with wave.open(str(path), "wb") as w:
        w.setnchannels(2)
        w.setsampwidth(2)
        w.setframerate(rate)
        w.writeframes(xi.tobytes())


def _gen_extra_synthetic(path, kind):
    if kind == "clicks_40":
        n = int(4.0 * RATE)
        x = np.zeros(n)
        x[:: int(0.04 * RATE)] = 0.9
        _write_pcm16_wav(path, np.column_stack([x, x]))
    elif kind == "harm_220":
        n = int(8.0 * RATE)
        t = np.arange(n) / float(RATE)
        s = np.zeros(n)
        for k in range(1, 13):
            s += (1.0 / k) * np.sin(2.0 * np.pi * k * 220.0 * t)
        s *= 0.5 / np.sum([1.0 / k for k in range(1, 13)])
        _write_pcm16_wav(path, np.column_stack([s, s]))
    elif kind == "antiphase_1k":
        n = int(6.0 * RATE)
        t = np.arange(n) / float(RATE)
        s = 0.5 * np.sin(2.0 * np.pi * 1000.0 * t)
        _write_pcm16_wav(path, np.column_stack([s, -s]))
    elif kind == "hardpan":
        n = int(6.0 * RATE)
        t = np.arange(n) / float(RATE)
        left = np.zeros(n)
        left[:: int(0.25 * RATE)] = 0.9
        right = 0.4 * np.sin(2.0 * np.pi * 440.0 * t)
        _write_pcm16_wav(path, np.column_stack([left, right]))
    else:
        raise ValueError("unknown synthetic kind %r" % kind)


ITEM_DEFS = [
    {
        "id": "syn_sine_1k",
        "class": "synthetic.sine",
        "tier": "core",
        "file": "synthetic/sine_1k_10s.wav",
        "gen": ("gen_signals", "sine_1k_10s.wav"),
        "source": "scripts/audiotest/gen_signals.py (1 kHz sine, 0.5 amp, 10 s, dual mono)",
        "license": "generated",
        "tags": ["steady", "tonal", "sine", "stereo_correlated"],
        "ground_truth": {"kind": "sine", "f0_hz": 1000.0, "amplitude": 0.5},
        "probe_window": [2.0, 6.0],
        "probe_harmonics": [1],
        "notes": "",
    },
    {
        "id": "syn_sweep",
        "class": "synthetic.sine",
        "tier": "full",
        "file": "synthetic/sweep_10s.wav",
        "gen": ("gen_signals", "sweep_10s.wav"),
        "source": "scripts/audiotest/gen_signals.py (log 20 Hz -> 20 kHz chirp, 10 s)",
        "license": "generated",
        "tags": ["sweep", "wideband", "stereo_correlated"],
        "ground_truth": None,
        "probe_window": None,
        "probe_harmonics": None,
        "notes": "sweep; no ground truth, only reference-free metrics",
    },
    {
        "id": "syn_clicks_250",
        "class": "synthetic.clicks",
        "tier": "core",
        "file": "synthetic/clicks_10s.wav",
        "gen": ("gen_signals", "clicks_10s.wav"),
        "source": "scripts/audiotest/gen_signals.py (1-sample impulses, 250 ms period, 0.9, 10 s)",
        "license": "generated",
        "tags": ["impulsive", "click_train", "stereo_correlated"],
        "ground_truth": {"kind": "clicks", "period_s": 0.25, "first_s": 0.0, "amplitude": 0.9},
        "probe_window": None,
        "probe_harmonics": None,
        "notes": "",
    },
    {
        "id": "syn_clicks_40",
        "class": "synthetic.clicks",
        "tier": "full",
        "file": "synthetic/clicks_40_4s.wav",
        "gen": ("extra", "clicks_40"),
        "source": "scripts/quality_lab/manifest.py (1-sample impulses, 40 ms period, 0.9, 4 s)",
        "license": "generated",
        "tags": ["impulsive", "click_train", "spacing_limit", "stereo_correlated"],
        "ground_truth": {"kind": "clicks", "period_s": 0.04, "first_s": 0.0, "amplitude": 0.9},
        "probe_window": None,
        "probe_harmonics": None,
        "notes": "",
    },
    {
        "id": "syn_harm_220",
        "class": "synthetic.harmonic",
        "tier": "full",
        "file": "synthetic/harm_220_8s.wav",
        "gen": ("extra", "harm_220"),
        "source": "scripts/quality_lab/manifest.py (220 Hz complex, 12 harmonics 1/k, 8 s)",
        "license": "generated",
        "tags": ["steady", "harmonic", "tonal", "stereo_correlated"],
        "ground_truth": {"kind": "harmonic", "f0_hz": 220.0, "harmonics": 12},
        "probe_window": [2.0, 6.0],
        "probe_harmonics": [1, 2, 3],
        "notes": "",
    },
    {
        "id": "syn_antiphase_1k",
        "class": "synthetic.antiphase",
        "tier": "full",
        "file": "synthetic/antiphase_1k_6s.wav",
        "gen": ("extra", "antiphase_1k"),
        "source": "scripts/quality_lab/manifest.py (L=+sin 1 kHz, R=-sin 1 kHz, 6 s)",
        "license": "generated",
        "tags": ["stereo", "antiphase", "stereo_decorrelated"],
        "ground_truth": None,
        "probe_window": None,
        "probe_harmonics": None,
        "notes": "mono mix (L+R)/2 is identically zero; alignment uses stereo energy envelope",
    },
    {
        "id": "syn_hardpan",
        "class": "synthetic.hardpan",
        "tier": "core",
        "file": "synthetic/hardpan_6s.wav",
        "gen": ("extra", "hardpan"),
        "source": "scripts/quality_lab/manifest.py (L: 250 ms impulses 0.9; R: steady 440 Hz sine 0.4; 6 s)",
        "license": "generated",
        "tags": ["stereo", "hardpan", "impulsive"],
        "ground_truth": None,
        "probe_window": None,
        "probe_harmonics": None,
        "notes": "no ground truth: click/pitch metrics N/A; stereo metrics are the target",
    },
    {
        "id": "mus_local_again",
        "class": "music.polyphonic",
        "tier": "core",
        "file": "audio/mus_local_again.wav",
        "gen": ("music", None),
        "source": "D:\\Work\\_GIT\\SoundApp\\_Material\\mixer_media\\Again\\01.m4a @ %.1f-%.1f s via ffmpeg" % (MUSIC_START_S, MUSIC_START_S + MUSIC_DUR_S),
        "license": "local fallback media - not redistributed",
        "tags": ["music", "polyphonic", "natural", "stereo"],
        "ground_truth": None,
        "probe_window": [4.0, 8.0],
        "probe_harmonics": None,
        "notes": "local fallback excerpt; prepared by 'lab.py prepare'",
    },
]


def find_ffmpeg(repo_root, override=None):
    cands = []
    if override:
        cands.append(override)
    env = os.environ.get("SOUNDAPP_FFMPEG_BIN")
    if env:
        cands.append(env)
    w = shutil.which("ffmpeg")
    if w:
        cands.append(w)
    deps = Path(repo_root) / ".deps"
    if deps.is_dir():
        for p in deps.glob("**/ffmpeg.exe"):
            cands.append(str(p))
    for c in cands:
        if c and Path(c).is_file():
            return str(c)
    raise FileNotFoundError(
        "ffmpeg not found (checked SOUNDAPP_FFMPEG_BIN, PATH, %s\\**\\ffmpeg.exe)" % deps
    )


def _ffmpeg_version(ffmpeg):
    try:
        r = subprocess.run([ffmpeg, "-version"], capture_output=True, text=True, timeout=30)
        line = (r.stdout or "").splitlines()[0] if r.stdout else ""
        return line.strip()
    except Exception as e:  # noqa: BLE001 - provenance only
        return "unknown (%s)" % e


def _prepare_diverse(corpus_dir, diverse_dir, ffmpeg, ffprobe, excerpt_s=diverse.EXCERPT_S):
    """Discover, probe, window-select and decode every source under diverse_dir."""
    src_dir = Path(diverse_dir)
    files = diverse.discover(src_dir)
    out_dir = Path(corpus_dir) / "diverse"
    out_dir.mkdir(parents=True, exist_ok=True)
    records = []
    for src in files:
        rule = diverse.classify(src.name)
        meta = diverse.probe_media(ffprobe, src)
        dur = meta["duration_s"]
        start_s, evals = diverse.choose_window(
            dur, lambda s, p=src: diverse.decode_probe_signal(ffmpeg, p, s, diverse.PROBE_WIN_S),
            excerpt_s=excerpt_s)
        rel = "diverse/%s.wav" % rule["id"]
        out_path = Path(corpus_dir) / rel
        raw = diverse.decode_excerpt_float(ffmpeg, src, start_s, excerpt_s)
        y, gain_db, pre_peak, _post_float = diverse.apply_peak_gain(raw, diverse.TARGET_PEAK)
        diverse.write_pcm16_wav(out_path, y)
        info = wav.read_wav(str(out_path))
        if info["rate"] != RATE or info["channels"] != 2 or info["bits"] != 16:
            raise RuntimeError("%s: decoded excerpt is not 48 kHz stereo PCM16" % rule["id"])
        if info["frames"] / float(RATE) > excerpt_s + 0.05:
            raise RuntimeError("%s: decoded excerpt exceeds %.1f s" % (rule["id"], excerpt_s))
        post_peak = float(np.max(np.abs(info["data"])))
        cls_tail = rule["class"].split(".", 1)[1]
        tags = ["diverse", cls_tail, "natural", "stereo"]
        if meta["channels"] == 1:
            tags.append("source_mono")
        records.append({
            "id": rule["id"],
            "class": rule["class"],
            "tier": "diverse",
            "path": rel,
            "sha256": sha256_file(out_path),
            "sample_rate": info["rate"],
            "channels": info["channels"],
            "frames": info["frames"],
            "source": "%s @ %.3f-%.3f s (%.1f s excerpt) via ffmpeg" % (
                src.name, start_s, start_s + excerpt_s, excerpt_s),
            "source_file": src.name,
            "source_path": str(src.resolve()),
            "source_sha256": sha256_file(src),
            "source_bytes": src.stat().st_size,
            "source_duration_s": round(dur, 3),
            "source_codec": meta["codec"],
            "source_sample_rate": meta["sample_rate"],
            "source_channels": meta["channels"],
            "start_s": start_s,
            "excerpt_s": excerpt_s,
            "gain_db": round(gain_db, 6),
            "pre_peak": round(pre_peak, 6),
            "post_peak": round(post_peak, 6),
            "window_selection": {
                "method": "max rms*(1+relative_spectral_flux) over duration-relative %.1f s probes" % diverse.PROBE_WIN_S,
                "candidates": evals,
            },
            "classification": {"rule": rule["match"], "reason": rule["reason"]},
            "provenance": "diverse",
            "license": "owner-supplied test media - not redistributed",
            "tags": tags,
            "ground_truth": None,
            "probe_window": [4.0, 8.0],
            "probe_harmonics": None,
            "notes": "%.1f s PCM16 excerpt prepared by 'lab.py prepare --diverse-dir'; one fixed per-file linear "
                     "peak gain to %.1f, no limiter, no loudness normalisation" % (excerpt_s, diverse.TARGET_PEAK),
        })
    return records


def _carry_over_diverse(corpus_dir, prev_manifest_path):
    """Keep previously prepared diverse items across a plain `prepare` when files still verify."""
    if not Path(prev_manifest_path).is_file():
        return [], None
    with open(prev_manifest_path, "r", encoding="utf-8") as f:
        prev = json.load(f)
    prev_items = [it for it in prev.get("items", []) if it.get("provenance") == "diverse"]
    kept = []
    for it in prev_items:
        p = Path(corpus_dir) / it["path"]
        if not p.is_file() or sha256_file(p) != it.get("sha256") or "gain_db" not in it:
            raise ValueError(
                "previously prepared diverse item %s is missing, changed or predates fixed peak gain (%s); "
                "rerun 'lab.py prepare --diverse-dir <dir>'" % (it["id"], p))
        kept.append(it)
    if not kept:
        return [], None
    return kept, prev.get("diverse_source_dir")


def prepare(corpus_dir, music_path=None, ffmpeg=None, repo_root=None, diverse_dir=None, ffprobe=None):
    corpus_dir = Path(corpus_dir)
    syn_dir = corpus_dir / "synthetic"
    audio_dir = corpus_dir / "audio"
    syn_dir.mkdir(parents=True, exist_ok=True)
    audio_dir.mkdir(parents=True, exist_ok=True)
    music = music_path or FALLBACK_MUSIC
    if not Path(music).is_file():
        raise FileNotFoundError(
            "corpus item mus_local_again cannot be built: music source missing: %s (pass --music)" % music
        )
    root = Path(repo_root) if repo_root else Path(__file__).resolve().parents[2]

    # 1. base synthetic signals from the existing generator (reused as-is)
    if not GEN_SIGNALS.is_file():
        raise FileNotFoundError("missing %s" % GEN_SIGNALS)
    r = subprocess.run([sys.executable, str(GEN_SIGNALS), str(syn_dir)], capture_output=True, text=True, timeout=120)
    if r.returncode != 0:
        raise RuntimeError("gen_signals.py failed: %s" % (r.stderr or r.stdout))
    for fname in ("sine_1k_10s.wav", "sweep_10s.wav", "clicks_10s.wav"):
        if not (syn_dir / fname).is_file():
            raise RuntimeError("gen_signals.py did not produce %s" % fname)

    # 2. extra deterministic synthetic items
    for d in ITEM_DEFS:
        if d["gen"][0] == "extra":
            _gen_extra_synthetic(syn_dir / Path(d["file"]).name, d["gen"][1])

    # 3. local fallback music excerpt (one-time FFmpeg decode, no normalisation)
    ff = find_ffmpeg(root, ffmpeg)
    out_music = audio_dir / "mus_local_again.wav"
    cmd = [ff, "-y", "-hide_banner", "-loglevel", "error",
           "-ss", "%.3f" % MUSIC_START_S, "-i", str(music), "-t", "%.3f" % MUSIC_DUR_S,
           "-ac", "2", "-ar", "48000", "-c:a", "pcm_f32le", str(out_music)]
    r = subprocess.run(cmd, capture_output=True, text=True, timeout=300)
    if r.returncode != 0 or not out_music.is_file():
        raise RuntimeError("ffmpeg failed to prepare mus_local_again: %s" % (r.stderr or r.stdout))

    # 4. diverse corpus excerpts (optional; carried over verified when not re-requested)
    manifest_path = corpus_dir / "manifest.json"
    if diverse_dir is not None:
        ffp = diverse.find_ffprobe(ff, root)
        diverse_items = _prepare_diverse(corpus_dir, diverse_dir, ff, ffp)
        diverse_source_dir = str(Path(diverse_dir).resolve())
    else:
        diverse_items, diverse_source_dir = _carry_over_diverse(corpus_dir, manifest_path)

    # 5. manifest with real hashes/frames
    items = []
    for d in ITEM_DEFS:
        path = corpus_dir / d["file"]
        info = wav.read_wav(str(path))
        if info["rate"] != 48000 or info["channels"] != 2:
            raise RuntimeError("%s: prepared WAV is not 48 kHz stereo" % d["id"])
        if info["frames"] / 48000.0 > 30.0 + 1e-6:
            raise RuntimeError("%s: prepared WAV exceeds 30 s" % d["id"])
        rec = dict(d)
        rec.pop("gen", None)
        rec["path"] = d["file"]
        rec.pop("file", None)
        rec["sha256"] = sha256_file(path)
        rec["sample_rate"] = info["rate"]
        rec["channels"] = info["channels"]
        rec["frames"] = info["frames"]
        items.append(rec)
    items.extend(diverse_items)
    manifest = {
        "manifest_version": 1,
        "created_by": "scripts/quality_lab/manifest.py",
        "music_source": str(music),
        "ffmpeg_version": _ffmpeg_version(ff),
        "items": items,
    }
    if diverse_items:
        manifest["diverse_source_dir"] = diverse_source_dir
        manifest["diverse_excerpt_s"] = diverse.EXCERPT_S
    with open(corpus_dir / "manifest.json", "w", encoding="utf-8", newline="\n") as f:
        json.dump(manifest, f, indent=1, sort_keys=True)
        f.write("\n")
    return manifest


def load_manifest(corpus_dir):
    corpus_dir = Path(corpus_dir)
    mp = corpus_dir / "manifest.json"
    if not mp.is_file():
        raise FileNotFoundError("corpus manifest missing: %s (run 'lab.py prepare')" % mp)
    with open(mp, "r", encoding="utf-8") as f:
        m = json.load(f)
    if m.get("manifest_version") != 1:
        raise ValueError("unsupported manifest_version")
    for it in m.get("items", []):
        p = corpus_dir / it["path"]
        if not p.is_file():
            raise FileNotFoundError("corpus item %s missing: %s" % (it["id"], p))
        got = sha256_file(p)
        if got != it.get("sha256"):
            raise ValueError("corpus item %s sha256 mismatch (manifest %s, file %s)" % (it["id"], it.get("sha256")[:12], got[:12]))
    return m


def item_path(corpus_dir, item):
    return Path(corpus_dir) / item["path"]


def snapshot(manifest):
    """Manifest fields that enter the run config hash (no timestamps, no paths outside)."""
    keep = ("id", "class", "tier", "path", "sha256", "sample_rate", "channels", "frames",
            "tags", "ground_truth", "probe_window", "probe_harmonics")
    out = []
    for it in manifest["items"]:
        out.append({k: it.get(k) for k in keep})
    return out

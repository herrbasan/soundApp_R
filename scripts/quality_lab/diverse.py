"""Diverse natural-corpus discovery, classification and excerpt extraction.

Owner-supplied audio (H:\\Diverse_Test_Files) is never modified and never copied into the
repository: `manifest.prepare(..., diverse_dir=...)` probes each source with ffprobe, selects
one deterministic high-activity 12 s window and decodes only that window with FFmpeg to
48 kHz stereo PCM16 under target/quality-lab/corpus/diverse/.

Window selection never decodes a whole source: a fixed set of duration-relative candidate
starts is probed with a short 8 kHz mono FFmpeg decode, each probe is scored by
rms * (1 + relative spectral flux) and the earliest maximum wins. The selected excerpt is
decoded as float, scaled by one fixed per-file linear gain to a sample peak of 0.5 and only
then written as PCM16 (no limiter, no time-varying gain, no loudness normalisation).
"""
import json
import math
import os
import shutil
import subprocess
import wave
from pathlib import Path

import numpy as np

RATE = 48000
TARGET_PEAK = 0.5
EXCERPT_S = 12.0
PROBE_RATE = 8000
PROBE_WIN_S = 4.0
CANDIDATE_FRACTIONS = (0.05, 0.18, 0.32, 0.46, 0.60, 0.74, 0.88)
AUDIO_EXTS = (".mp3", ".m4b", ".flac", ".wav")
MIN_RMS = 1e-5
PROBE_TIMEOUT_S = 120
PROBE_FRAME = 512
PROBE_HOP = 128

# Explicit, auditable content mapping. `match` is a case-insensitive substring of the
# source file name; exactly one rule must match. No automatic classifier is involved.
CLASS_RULES = (
    {"match": "03 Astrid Lindgren - Madita", "id": "div_madita", "class": "speech.audiobook",
     "reason": "audiobook chapter file name (Madita, Kapitel 3)"},
    {"match": "Age of Legend", "id": "div_age_of_legend", "class": "speech.audiobook",
     "reason": "m4b audiobook chapter (Age of Legend, Part Three Chapter 11)"},
    {"match": "Alastair Reynolds - Absolution Gap", "id": "div_absolution_gap", "class": "speech.audiobook",
     "reason": "audiobook chapter file name (Absolution Gap, 05 of 56)"},
    {"match": "Atmo_Marienplatz_Fashing", "id": "div_atmo_marienplatz", "class": "noise.ambience",
     "reason": "field-recording ambience (Atmo Marienplatz Fashing)"},
    {"match": "Alphabeat - Fascination", "id": "div_alphabeat_fascination", "class": "music.electronic",
     "reason": "dance-pop synth production"},
    {"match": "America - The Last Unicorn", "id": "div_america_last_unicorn", "class": "music.acoustic",
     "reason": "folk/soft-rock acoustic arrangement"},
    {"match": "Annie Lennox - Bare", "id": "div_annie_lennox_thousand_things", "class": "music.vocal",
     "reason": "voice-led ballad, sparse arrangement"},
    {"match": "Bruno Mars - 24K Magic", "id": "div_bruno_mars_24k_magic", "class": "music.polyphonic",
     "reason": "dense funk/R&B band arrangement"},
    {"match": "capsule - Sugarless Girl", "id": "div_capsule_starry_sky", "class": "music.electronic",
     "reason": "electropop synth production"},
    {"match": "Edward Shearmur - K-Pax", "id": "div_edward_shearmur_kpax", "class": "music.orchestral",
     "reason": "film-score orchestral ensemble"},
    {"match": "Frou Frou - Details", "id": "div_frou_frou_flicks", "class": "music.electronic",
     "reason": "layered electronica production"},
    {"match": "Herbie Hancock - Perfect Machine", "id": "div_herbie_hancock_chemical_residue", "class": "music.polyphonic",
     "reason": "full-band electro-funk (drums, bass, keys, brass)"},
    {"match": "Jochen Distelmeyer - Heavy", "id": "div_jochen_distelmeyer_murmel", "class": "music.acoustic",
     "reason": "singer-songwriter guitar/piano arrangement"},
    {"match": "LANY - I Loved You", "id": "div_lany_4ever", "class": "music.electronic",
     "reason": "synth-pop production"},
    {"match": "Matt Lange", "id": "div_matt_lange_this_is_how_it_is", "class": "music.electronic",
     "reason": "progressive house/trance club production"},
    {"match": "Max Elto - Taped Rai EP", "id": "div_max_elto_citylights", "class": "music.vocal",
     "reason": "vocal-led pop, sparse electronic backing"},
    {"match": "Yi Sung Yol & Kim Won Il", "id": "div_yi_sung_yol_sky", "class": "music.vocal",
     "reason": "vocal duet folk-ballad"},
)


def discover(diverse_dir, exts=AUDIO_EXTS):
    """Deterministic sorted list of supported audio files under diverse_dir."""
    d = Path(diverse_dir)
    if not d.is_dir():
        raise FileNotFoundError("diverse corpus directory not found: %s" % d)
    exts = tuple(e.lower() for e in exts)
    files = [p for p in d.rglob("*") if p.is_file() and p.suffix.lower() in exts]
    if not files:
        raise ValueError("no supported audio files (%s) under %s" % (", ".join(exts), d))
    files.sort(key=lambda p: (p.relative_to(d).as_posix().casefold(), p.relative_to(d).as_posix()))
    return files


def classify(filename):
    """Map a source file name to a content class via the explicit CLASS_RULES table."""
    base = Path(filename).name.casefold()
    hits = [r for r in CLASS_RULES if r["match"].casefold() in base]
    if len(hits) != 1:
        raise ValueError(
            "diverse classification for %r matched %d rules (%s); add or fix an explicit CLASS_RULES entry"
            % (Path(filename).name, len(hits), ", ".join(h["match"] for h in hits) or "none"))
    return hits[0]


def candidate_windows(duration_s, excerpt_s=EXCERPT_S, probe_s=PROBE_WIN_S, fractions=CANDIDATE_FRACTIONS):
    """Duration-relative candidate excerpt starts, rounded to 1 ms, deduplicated, ascending."""
    if not (duration_s > 0):
        raise ValueError("invalid duration %r" % (duration_s,))
    if duration_s < excerpt_s:
        raise ValueError("source duration %.3fs is shorter than the %.1fs excerpt" % (duration_s, excerpt_s))
    max_start = duration_s - excerpt_s
    if max_start <= 0.0:
        return [0.0]
    starts = sorted({round(float(f) * max_start, 3) for f in fractions})
    return [s for s in starts if 0.0 <= s <= duration_s - min(probe_s, excerpt_s)]


def activity_evidence(x, rate=PROBE_RATE):
    """Level (RMS) plus onset evidence (mean positive spectral flux relative to mean magnitude)."""
    x = np.asarray(x, dtype=np.float64)
    if x.ndim > 1:
        x = x.mean(axis=1)
    if x.size == 0:
        return {"rms": 0.0, "flux": 0.0, "score": 0.0}
    rms = float(np.sqrt(np.mean(x * x)))
    frame = PROBE_FRAME if rate <= PROBE_RATE else PROBE_FRAME * 4
    hop = PROBE_HOP if rate <= PROBE_RATE else PROBE_HOP * 4
    flux = 0.0
    if x.size >= frame * 2:
        n_frames = (x.size - frame) // hop + 1
        window = np.hanning(frame)
        idx = np.arange(frame)[None, :] + hop * np.arange(n_frames)[:, None]
        mag = np.abs(np.fft.rfft(x[idx] * window, axis=1))
        pos = np.maximum(np.diff(mag, axis=0), 0.0)
        denom = float(np.mean(mag)) * mag.shape[1]
        if denom > 0.0:
            flux = float(np.mean(pos.sum(axis=1)) / denom)
    score = rms * (1.0 + flux)
    return {"rms": round(rms, 6), "flux": round(flux, 6), "score": round(score, 6)}


def choose_window(duration_s, signal_fn, excerpt_s=EXCERPT_S, probe_s=PROBE_WIN_S,
                  fractions=CANDIDATE_FRACTIONS, min_rms=MIN_RMS):
    """Probe every candidate window and pick the highest activity score (earliest on ties)."""
    starts = candidate_windows(duration_s, excerpt_s, probe_s, fractions)
    evals = []
    for start in starts:
        ev = activity_evidence(signal_fn(start))
        rec = {"start_s": start}
        rec.update(ev)
        evals.append(rec)
    best = evals[0]
    for rec in evals[1:]:
        if rec["score"] > best["score"]:
            best = rec
    if best["rms"] < min_rms:
        raise ValueError(
            "no non-silent candidate window for duration %.1fs (max rms %.6g at %.3fs)"
            % (duration_s, best["rms"], best["start_s"]))
    return best["start_s"], evals


def find_ffprobe(ffmpeg_path=None, repo_root=None):
    cands = []
    env = os.environ.get("SOUNDAPP_FFPROBE_BIN")
    if env:
        cands.append(env)
    if ffmpeg_path:
        sib = Path(ffmpeg_path).with_name("ffprobe.exe" if os.name == "nt" else "ffprobe")
        cands.append(str(sib))
    w = shutil.which("ffprobe")
    if w:
        cands.append(w)
    if repo_root is not None:
        deps = Path(repo_root) / ".deps"
        if deps.is_dir():
            for p in deps.glob("**/ffprobe.exe"):
                cands.append(str(p))
    for c in cands:
        if c and Path(c).is_file():
            return str(c)
    raise FileNotFoundError("ffprobe not found (checked SOUNDAPP_FFPROBE_BIN, sibling of ffmpeg, PATH, .deps)")


def probe_media(ffprobe, path, timeout=60):
    """Header-only probe: duration and first audio stream fields (never decodes the file)."""
    cmd = [ffprobe, "-v", "error", "-show_entries",
           "format=duration:stream=codec_type,codec_name,channels,sample_rate",
           "-of", "json", str(path)]
    r = subprocess.run(cmd, capture_output=True, text=True, timeout=timeout)
    if r.returncode != 0:
        raise RuntimeError("ffprobe failed for %s: %s" % (path, (r.stderr or r.stdout or "").strip()))
    try:
        doc = json.loads(r.stdout)
        dur = float(doc["format"]["duration"])
    except (ValueError, KeyError, TypeError) as e:
        raise RuntimeError("ffprobe returned unusable metadata for %s: %s" % (path, e))
    if not math.isfinite(dur) or dur <= 0:
        raise RuntimeError("ffprobe returned invalid duration %r for %s" % (dur, path))
    audio = [s for s in doc.get("streams", []) if s.get("codec_type") == "audio"]
    if not audio:
        raise RuntimeError("no audio stream in %s" % path)
    a = audio[0]
    return {
        "duration_s": dur,
        "codec": a.get("codec_name"),
        "channels": int(a.get("channels") or 0),
        "sample_rate": int(a.get("sample_rate") or 0),
    }


def decode_probe_signal(ffmpeg, path, start_s, dur_s, timeout=PROBE_TIMEOUT_S):
    """Short low-rate mono decode of one candidate window (piped, never whole-file)."""
    cmd = [ffmpeg, "-v", "error", "-nostdin", "-ss", "%.3f" % start_s, "-i", str(path),
           "-t", "%.3f" % dur_s, "-vn", "-map", "0:a:0",
           "-ac", "1", "-ar", str(PROBE_RATE), "-f", "f32le", "-"]
    r = subprocess.run(cmd, capture_output=True, timeout=timeout)
    if r.returncode != 0:
        raise RuntimeError("ffmpeg probe decode failed for %s @ %.3fs: %s"
                           % (path, start_s, r.stderr.decode("utf-8", "replace").strip()))
    return np.frombuffer(r.stdout, dtype="<f4").astype(np.float64)


def decode_excerpt_float(ffmpeg, path, start_s, dur_s, timeout=300):
    """Decode one excerpt window to 48 kHz stereo float32 (pipe; no PCM16 clipping yet)."""
    cmd = [ffmpeg, "-v", "error", "-nostdin", "-ss", "%.3f" % start_s, "-i", str(path),
           "-t", "%.3f" % dur_s, "-vn", "-map", "0:a:0",
           "-ac", "2", "-ar", str(RATE), "-f", "f32le", "-"]
    r = subprocess.run(cmd, capture_output=True, timeout=timeout)
    if r.returncode != 0:
        raise RuntimeError("ffmpeg failed to decode excerpt from %s @ %.3fs: %s"
                           % (path, start_s, r.stderr.decode("utf-8", "replace").strip()))
    x = np.frombuffer(r.stdout, dtype="<f4").astype(np.float64)
    if x.size == 0 or x.size % 2 != 0:
        raise RuntimeError("ffmpeg returned %d float samples (not stereo) for %s @ %.3fs"
                           % (x.size, path, start_s))
    return x.reshape(-1, 2)


def apply_peak_gain(x, target_peak=TARGET_PEAK):
    """One fixed linear gain so max|y| == target_peak; no limiter, no time-varying gain."""
    x = np.asarray(x, dtype=np.float64)
    pre_peak = float(np.max(np.abs(x))) if x.size else 0.0
    if not (pre_peak > 0.0):
        raise ValueError("cannot apply peak gain to a silent excerpt")
    gain = target_peak / pre_peak
    y = x * gain
    gain_db = 20.0 * math.log10(gain)
    return y, gain_db, pre_peak, float(np.max(np.abs(y)))


def write_pcm16_wav(path, stereo, rate=RATE):
    path = Path(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    # 32768 full-scale: read-back divides by 32768, so a 0.5 peak round-trips exactly.
    xi = np.rint(np.clip(stereo, -1.0, 1.0) * 32768.0).clip(-32768, 32767).astype("<i2")
    with wave.open(str(path), "wb") as w:
        w.setnchannels(2)
        w.setsampwidth(2)
        w.setframerate(rate)
        w.writeframes(xi.tobytes())

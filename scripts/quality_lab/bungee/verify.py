#!/usr/bin/env python
"""Focused verification probes for the Bungee Basic wrapper.

Checks the wrapper's CLI/format contract and Bungee's measured semantics:
neutral pass, +5 st sine frequency, tempo 0.5 / 1.25 exact duration and alignment,
stereo linkage, mono/float32 acceptance, non-finite rejection, clipping preservation,
and repeatable renders. Artifacts go to target/quality-lab/bungee-verify/.
"""
import argparse
import hashlib
import json
import math
import struct
import subprocess
import sys
from pathlib import Path

import numpy as np

HERE = Path(__file__).resolve().parent
LAB = HERE.parent
if str(LAB) not in sys.path:
    sys.path.insert(0, str(LAB))
import wav  # noqa: E402

REPO = HERE.parents[2]
DEF_EXE = REPO / "target" / "release" / "bungee-render.exe"
WORK = REPO / "target" / "quality-lab" / "bungee-verify"
SR = 48000


def write_f32(path, rate, x, channels=2):
    y = np.asarray(x, dtype="<f4")
    if y.ndim == 1:
        y = np.column_stack([y] * channels)
    ch = y.shape[1]
    data = y.tobytes()
    pad = b"\x00" if len(data) & 1 else b""
    fmt = struct.pack("<HHIIHH", 3, ch, rate, rate * ch * 4, ch * 4, 32)
    body = b"fmt " + struct.pack("<I", 16) + fmt + b"data" + struct.pack("<I", len(data)) + data + pad
    path.write_bytes(b"RIFF" + struct.pack("<I", 4 + len(body)) + b"WAVE" + body)


def write_pcm16(path, rate, x, channels=2):
    y = np.asarray(x, dtype=np.float64)
    if y.ndim == 1:
        y = np.column_stack([y] * channels)
    q = np.rint(np.clip(y, -1.0, 1.0) * 32767.0).astype("<i2")
    data = q.tobytes()
    fmt = struct.pack("<HHIIHH", 1, y.shape[1], rate, rate * y.shape[1] * 2, y.shape[1] * 2, 16)
    body = b"fmt " + struct.pack("<I", 16) + fmt + b"data" + struct.pack("<I", len(data)) + data
    path.write_bytes(b"RIFF" + struct.pack("<I", 4 + len(body)) + b"WAVE" + body)


def run(exe, inp, out, pitch, tempo):
    p = subprocess.run([str(exe), "--in", str(inp), "--out", str(out),
                        "--pitch", str(pitch), "--tempo", str(tempo)],
                       stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=300)
    return p.returncode, p.stdout.decode("utf-8", "replace"), p.stderr.decode("utf-8", "replace")


def fft_peak_hz(x, sr):
    n = len(x)
    w = np.hanning(n)
    spec = np.abs(np.fft.rfft(x * w))
    k = int(np.argmax(spec[1:]) + 1)
    if 1 <= k < len(spec) - 1:
        a, b, c = spec[k - 1], spec[k], spec[k + 1]
        denom = (a - 2 * b + c)
        delta = 0.5 * (a - c) / denom if denom != 0 else 0.0
        k = k + delta
    return k * sr / float(n)


def envelope(x, sr, win_ms=8.0):
    w = max(1, int(sr * win_ms / 1000.0))
    k = np.ones(w) / w
    y = np.convolve(np.abs(x), k, mode="same")
    step = max(1, int(sr * 0.002))
    return y[::step], sr / float(step)


def best_lag_ms(env_ref, ref_sr, env_out, max_lag_s=0.1):
    step = ref_sr
    maxl = int(max_lag_s * step)
    a = env_ref - env_ref.mean()
    b = env_out - env_out.mean()
    n = min(len(a), len(b))
    lags = range(-maxl, maxl + 1)
    best, best_v = 0, -1e30
    for L in lags:
        if L >= 0:
            x, y = a[: n - L], b[L:n]
        else:
            x, y = a[-L:n], b[: n + L]
        v = float(np.dot(x, y))
        if v > best_v:
            best_v, best = v, L
    return best * 1000.0 / step


def resample_time_map(x, tempo, out_frames):
    # expected output at output sample t reads input at t*tempo
    idx = np.arange(out_frames, dtype=np.float64) * tempo
    idx = np.clip(idx, 0, len(x) - 1)
    i0 = np.floor(idx).astype(np.int64)
    i1 = np.minimum(i0 + 1, len(x) - 1)
    f = idx - i0
    return x[i0] * (1 - f) + x[i1] * f


def main(argv=None):
    ap = argparse.ArgumentParser()
    ap.add_argument("--exe", default=str(DEF_EXE))
    args = ap.parse_args(argv)
    exe = Path(args.exe).resolve()
    if not exe.is_file():
        print("verify: exe not found: %s" % exe)
        return 2
    WORK.mkdir(parents=True, exist_ok=True)
    results = []
    ok_all = True

    def check(name, cond, detail):
        nonlocal ok_all
        ok_all = ok_all and bool(cond)
        results.append({"check": name, "pass": bool(cond), "detail": detail})
        print("%s %-34s %s" % ("PASS" if cond else "FAIL", name, detail))

    def out_info(path, exp_frames, rate=SR):
        w = wav.read_wav(str(path))
        assert w["rate"] == rate and w["channels"] == 2 and w["format_tag"] == 3 and w["bits"] == 32, \
            "format %s" % ({k: w[k] for k in ("rate", "channels", "format_tag", "bits")},)
        assert w["frames"] == exp_frames, "frames %d != %d" % (w["frames"], exp_frames)
        assert np.all(np.isfinite(w["data"])), "non-finite output"
        return w

    # Inputs
    n4 = 4 * SR
    t4 = np.arange(n4) / SR
    sine = 0.5 * np.sin(2 * np.pi * 1000.0 * t4)
    f_sine = WORK / "sine_pcm16.wav"
    write_pcm16(f_sine, SR, np.column_stack([sine, sine]))

    # gated bursts for alignment: 80 ms tone every 300 ms, 6 s
    n6 = 6 * SR
    t6 = np.arange(n6) / SR
    burst = np.zeros(n6)
    for start in np.arange(0.25, 5.75, 0.30):
        a = int(start * SR)
        m = int(0.08 * SR)
        ramp = int(0.010 * SR)
        seg = 0.5 * np.sin(2 * np.pi * 880.0 * t6[:m])
        env = np.ones(m)
        env[:ramp] = 0.5 - 0.5 * np.cos(np.pi * np.arange(ramp) / ramp)
        env[-ramp:] = env[:ramp][::-1]
        burst[a:a + m] += seg * env
    f_burst = WORK / "bursts_f32.wav"
    write_f32(f_burst, SR, np.column_stack([burst, burst]))

    # stereo distinct + antiphase
    left = 0.4 * np.sin(2 * np.pi * 440.0 * t4)
    right = 0.4 * np.sin(2 * np.pi * 700.0 * t4)
    f_stereo = WORK / "stereo_pcm16.wav"
    write_pcm16(f_stereo, SR, np.column_stack([left, right]))
    anti = 0.4 * np.sin(2 * np.pi * 1000.0 * t4)
    f_anti = WORK / "antiphase_f32.wav"
    write_f32(f_anti, SR, np.column_stack([anti, -anti]))
    f_mono = WORK / "mono_pcm16.wav"
    write_pcm16(f_mono, SR, sine, channels=1)
    f_mono_f32 = WORK / "mono_f32.wav"
    write_f32(f_mono_f32, SR, sine, channels=1)

    # 1. neutral pass (pitch 0, tempo 1.0)
    o = WORK / "neutral.wav"
    rc, so, se = run(exe, f_sine, o, 0, 1.0)
    if rc != 0:
        check("neutral", False, "rc=%d %s" % (rc, se.strip()))
    else:
        w = out_info(o, n4)
        a, b = sine, w["data"][:, 0]
        mid = slice(SR // 2, n4 - SR // 2)
        # lag via cross-correlation on the middle 2 s
        x = a[SR:3 * SR]
        y = b[SR:3 * SR]
        corr = np.correlate(y, x, mode="full")
        lag = int(np.argmax(corr)) - (len(x) - 1)
        g = float(np.dot(x, y) / math.sqrt(np.dot(x, x) * np.dot(y, y)))
        rms_db = 20 * math.log10(float(np.sqrt(np.mean(b[mid] ** 2)) / np.sqrt(np.mean(a[mid] ** 2))))
        maxdiff = float(np.max(np.abs(a[mid] - b[mid])))
        check("neutral format+length", True, "48k f32 stereo frames=%d" % w["frames"])
        check("neutral pass", abs(lag) <= 2 and g > 0.99 and abs(rms_db) < 0.1,
              "lag=%d samples corr=%.5f rms=%.4f dB maxdiff=%.5f peak=%.4f" % (lag, g, rms_db, maxdiff, float(np.abs(b).max())))

    # 2. +5 st sine frequency (tempo 1.0 and 0.5: pitch independent of tempo)
    target_hz = 1000.0 * 2.0 ** (5.0 / 12.0)
    for tempo in (1.0, 0.5):
        o = WORK / ("p5_t%s.wav" % ("1" if tempo == 1.0 else "0.5"))
        rc, so, se = run(exe, f_sine, o, 5, tempo)
        exp = int(round(n4 / tempo))
        if rc != 0:
            check("+5st freq t=%s" % tempo, False, "rc=%d %s" % (rc, se.strip()))
            continue
        w = out_info(o, exp)
        seg = w["data"][int(0.5 * SR):int(2.5 * SR), 0]
        hz = fft_peak_hz(seg, SR)
        err = hz - target_hz
        check("+5st sine frequency t=%s" % tempo, abs(err) < 1.0,
              "peak=%.2f Hz target=%.2f Hz err=%+.3f Hz frames=%d" % (hz, target_hz, err, w["frames"]))
        check("+5st stereo channels equal t=%s" % tempo, float(np.max(np.abs(w["data"][:, 0] - w["data"][:, 1]))) < 1e-6,
              "max|L-R|=%.3g" % float(np.max(np.abs(w["data"][:, 0] - w["data"][:, 1]))))

    # 3. tempo 0.5 and 1.25 exact duration and alignment
    for tempo in (0.5, 1.25):
        o = WORK / ("burst_t%s.wav" % ("0.5" if tempo == 0.5 else "1.25"))
        rc, so, se = run(exe, f_burst, o, 0, tempo)
        exp = int(round(n6 / tempo))
        if rc != 0:
            check("tempo %s" % tempo, False, "rc=%d %s" % (rc, se.strip()))
            continue
        w = out_info(o, exp)
        check("tempo %.2f exact length" % tempo, w["frames"] == exp,
              "frames=%d expected=%d (round(N/tempo))" % (w["frames"], exp))
        env_out, sr_o = envelope(w["data"][:, 0], SR)
        env_ref_raw = resample_time_map(burst, tempo, w["frames"])
        env_ref, _ = envelope(env_ref_raw, SR)
        lag = best_lag_ms(env_ref, sr_o, env_out, max_lag_s=0.08)
        # drift: four quarters
        q = len(env_out) // 4
        lags = []
        for k in range(4):
            sl = slice(k * q, (k + 1) * q)
            lags.append(best_lag_ms(env_ref[sl], sr_o, env_out[sl], max_lag_s=0.05))
        drift = max(lags) - min(lags)
        check("tempo %.2f alignment" % tempo, abs(lag) <= 8.0 and drift <= 3.0,
              "lag=%+.2f ms quarter_lags=[%s] drift=%.2f ms" % (lag, ", ".join("%+.2f" % v for v in lags), drift))

    # 4. stereo linkage / channel separation
    o = WORK / "stereo.wav"
    rc, so, se = run(exe, f_stereo, o, 5, 1.25)
    exp = int(round(n4 / 1.25))
    if rc != 0:
        check("stereo", False, "rc=%d %s" % (rc, se.strip()))
    else:
        w = out_info(o, exp)
        seg = slice(int(0.4 * SR), int(2.0 * SR))
        L = w["data"][seg, 0]
        R = w["data"][seg, 1]
        specL = np.abs(np.fft.rfft(L * np.hanning(len(L))))
        freqs = np.fft.rfftfreq(len(L), 1.0 / SR)
        pL = freqs[int(np.argmax(specL[1:]) + 1)]
        specR = np.abs(np.fft.rfft(R * np.hanning(len(R))))
        pR = freqs[int(np.argmax(specR[1:]) + 1)]
        tL = 440.0 * 2.0 ** (5.0 / 12.0)
        tR = 700.0 * 2.0 ** (5.0 / 12.0)
        cLR = float(np.dot(L, R) / math.sqrt(np.dot(L, L) * np.dot(R, R)))
        check("stereo channel separation",
              abs(pL - tL) < 2.0 and abs(pR - tR) < 2.0 and abs(cLR) < 0.2,
              "L peak=%.1f (exp %.1f) R peak=%.1f (exp %.1f) corrLR=%+.3f" % (pL, tL, pR, tR, cLR))
    o = WORK / "antiphase.wav"
    rc, so, se = run(exe, f_anti, o, 0, 0.8)
    if rc != 0:
        check("antiphase", False, "rc=%d %s" % (rc, se.strip()))
    else:
        w = out_info(o, int(round(n4 / 0.8)))
        seg = slice(int(0.3 * SR), int(2.0 * SR))
        L, R = w["data"][seg, 0], w["data"][seg, 1]
        cLR = float(np.dot(L, R) / math.sqrt(np.dot(L, L) * np.dot(R, R)))
        check("antiphase preserved (linked stereo)", cLR < -0.95 and (np.std(L) > 0.05),
              "corrLR=%+.4f stdL=%.3f stdR=%.3f" % (cLR, float(np.std(L)), float(np.std(R))))

    # 5. mono PCM16 input accepted -> stereo output
    o = WORK / "mono_out.wav"
    rc, so, se = run(exe, f_mono, o, 0, 1.0)
    if rc != 0:
        check("mono input", False, "rc=%d %s" % (rc, se.strip()))
    else:
        w = out_info(o, n4)
        eq = float(np.max(np.abs(w["data"][:, 0] - w["data"][:, 1])))
        check("mono PCM16 input -> stereo", w["channels"] == 2 and eq < 1e-6,
              "channels=%d max|L-R|=%.3g frames=%d" % (w["channels"], eq, w["frames"]))
    o = WORK / "mono_f32_out.wav"
    rc, so, se = run(exe, f_mono_f32, o, 0, 1.0)
    if rc != 0:
        check("mono float32 input", False, "rc=%d %s" % (rc, se.strip()))
    else:
        w = out_info(o, n4)
        eq = float(np.max(np.abs(w["data"][:, 0] - w["data"][:, 1])))
        check("mono float32 input -> stereo", w["channels"] == 2 and eq < 1e-6,
              "channels=%d max|L-R|=%.3g frames=%d" % (w["channels"], eq, w["frames"]))

    # 6. clipping / near-full-scale preservation (float32 input, no clamp)
    t2 = np.arange(2 * SR) / SR
    hi = np.column_stack([1.2 * np.sin(2 * np.pi * 440.0 * t2), 0.99997 * np.sin(2 * np.pi * 700.0 * t2)])
    f_hi = WORK / "hot_f32.wav"
    write_f32(f_hi, SR, hi)
    o = WORK / "hot_out.wav"
    rc, so, se = run(exe, f_hi, o, 0, 1.0)
    if rc != 0:
        check("clipping preservation", False, "rc=%d %s" % (rc, se.strip()))
    else:
        w = out_info(o, 2 * SR)
        seg = slice(SR // 2, 3 * SR // 2)
        rms_in = float(np.sqrt(np.mean(hi[seg, 0] ** 2)))
        rms_out = float(np.sqrt(np.mean(w["data"][seg, 0] ** 2)))
        peakL = float(np.abs(w["data"][seg, 0]).max())
        rms_in_r = float(np.sqrt(np.mean(hi[seg, 1] ** 2)))
        rms_out_r = float(np.sqrt(np.mean(w["data"][seg, 1] ** 2)))
        check("clipping preservation (float32 no clamp)",
              np.isfinite(w["data"]).all() and peakL > 1.0 and abs(20 * math.log10(rms_out / rms_in)) < 0.5
              and abs(20 * math.log10(rms_out_r / rms_in_r)) < 0.5,
              "peakL=%.4f (>1.0) rmsL %.3f->%.3f dB rmsR %.3f->%.3f dB" % (
                  peakL, rms_in, rms_out, rms_in_r, rms_out_r))

    # 7. non-finite and malformed inputs fail loudly
    bad_nan = WORK / "bad_nan.wav"
    xbad = np.zeros((SR, 2), dtype=np.float32)
    xbad[100, 0] = np.nan
    write_f32(bad_nan, SR, xbad)
    o = WORK / "bad_nan_out.wav"
    rc, so, se = run(exe, bad_nan, o, 0, 1.0)
    check("non-finite input rejected", rc != 0 and "non-finite" in se and not o.exists(),
          "rc=%d stderr=%s" % (rc, se.strip()))
    bad_inf = WORK / "bad_inf.wav"
    xbad[100, 0] = np.inf
    write_f32(bad_inf, SR, xbad)
    rc, so, se = run(exe, bad_inf, o, 0, 1.0)
    check("infinite input rejected", rc != 0 and "non-finite" in se, "rc=%d stderr=%s" % (rc, se.strip()))

    trunc = WORK / "truncated.wav"
    raw = f_sine.read_bytes()
    trunc.write_bytes(raw[:-2000])
    rc, so, se = run(exe, trunc, o, 0, 1.0)
    check("truncated WAV rejected", rc != 0 and "malformed" in se, "rc=%d stderr=%s" % (rc, se.strip()))

    badfmt = WORK / "pcm24.wav"
    fmt = struct.pack("<HHIIHH", 1, 2, SR, SR * 6, 6, 24)
    data = b"\x00" * (SR * 6)
    body = b"fmt " + struct.pack("<I", 16) + fmt + b"data" + struct.pack("<I", len(data)) + data
    badfmt.write_bytes(b"RIFF" + struct.pack("<I", 4 + len(body)) + b"WAVE" + body)
    rc, so, se = run(exe, badfmt, o, 0, 1.0)
    check("unsupported format rejected", rc != 0 and "unsupported" in se, "rc=%d stderr=%s" % (rc, se.strip()))

    badch = WORK / "three_ch.wav"
    fmt = struct.pack("<HHIIHH", 1, 3, SR, SR * 6, 6, 16)
    data = b"\x00" * (SR * 6)
    body = b"fmt " + struct.pack("<I", 16) + fmt + b"data" + struct.pack("<I", len(data)) + data
    badch.write_bytes(b"RIFF" + struct.pack("<I", 4 + len(body)) + b"WAVE" + body)
    rc, so, se = run(exe, badch, o, 0, 1.0)
    check("unsupported channels rejected", rc != 0 and "channel" in se, "rc=%d stderr=%s" % (rc, se.strip()))

    p = subprocess.run([str(exe), "--in", str(f_sine)], stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=60)
    check("usage error on missing --out", p.returncode == 2, "rc=%d stderr=%s" % (p.returncode, p.stderr.decode().strip()))
    p = subprocess.run([str(exe), "--in", str(f_sine), "--out", str(o), "--tempo", "0"],
                       stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=60)
    check("zero tempo rejected", p.returncode == 2, "rc=%d stderr=%s" % (p.returncode, p.stderr.decode().strip()))

    # 8. repeatability / reset independence: A, B, A byte-identical
    oa1 = WORK / "rep_a1.wav"
    ob = WORK / "rep_b.wav"
    oa2 = WORK / "rep_a2.wav"
    rc1, _, _ = run(exe, f_stereo, oa1, 5, 0.8)
    rc2, _, _ = run(exe, f_sine, ob, -7, 1.25)
    rc3, _, _ = run(exe, f_stereo, oa2, 5, 0.8)
    h = [hashlib.sha256(p.read_bytes()).hexdigest() for p in (oa1, oa2)]
    check("repeatable render (A,B,A identical)", rc1 == 0 and rc2 == 0 and rc3 == 0 and h[0] == h[1],
          "sha256=%s..." % h[0][:16])

    (WORK / "verify.json").write_text(json.dumps({"exe": str(exe), "checks": results}, indent=1), encoding="utf-8")
    npass = sum(1 for r in results if r["pass"])
    print("verify: %d/%d passed" % (npass, len(results)))
    return 0 if ok_all else 1


if __name__ == "__main__":
    sys.exit(main())

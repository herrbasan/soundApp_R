"""Known-answer selftests for the quality lab (pure numpy/scipy signals; no corpus).

Each test builds its own signal with a known mathematical answer and checks the
metric implementation against it. Run: python scripts/quality_lab/lab.py selftest
"""
import json
import math
import os
import re
import shutil
import struct
import subprocess
import sys
import traceback
import wave
from pathlib import Path

import numpy as np
from scipy.signal import resample_poly

import ab
import diverse
import manifest
import metrics
import render
import report
import sysreg
import wav

SR = 48000
HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1] / "target" / "quality-lab" / "_selftest"


def _t(dur, sr=SR):
    return np.arange(int(round(dur * sr)), dtype=np.float64) / sr


def _sine(f, dur, amp=0.5, sr=SR):
    return amp * np.sin(2.0 * np.pi * f * _t(dur, sr))


def _st(x, y=None):
    return np.column_stack([x, x if y is None else y])


def _tmp(name):
    d = ROOT / name
    if d.exists():
        shutil.rmtree(d)
    d.mkdir(parents=True, exist_ok=True)
    return d


def test_wav_roundtrip():
    d = _tmp("wav")
    x = _st(_sine(1000, 0.25, 0.5), _sine(1000, 0.25, 0.25))
    p = d / "f32.wav"
    wav.write_wav_f32(str(p), SR, x)
    r = wav.read_wav(str(p))
    assert r["rate"] == SR and r["channels"] == 2 and r["format_tag"] == 3 and r["frames"] == len(x)
    assert float(np.max(np.abs(r["data"] - x))) < 1e-6
    # int16
    p16 = d / "i16.wav"
    xi = (np.clip(x, -1, 1) * 32767.0).astype("<i2")
    with wave.open(str(p16), "wb") as w:
        w.setnchannels(2)
        w.setsampwidth(2)
        w.setframerate(SR)
        w.writeframes(xi.tobytes())
    r16 = wav.read_wav(str(p16))
    assert r16["format_tag"] == 1 and r16["bits"] == 16 and abs(r16["data"][1000, 0] - x[1000, 0]) < 1e-3
    # 24-bit PCM
    p24 = d / "i24.wav"
    v = np.round(x * 8388607.0).astype(np.int32).reshape(-1)
    b = np.empty((len(v), 3), dtype=np.uint8)
    b[:, 0] = v & 0xFF
    b[:, 1] = (v >> 8) & 0xFF
    b[:, 2] = (v >> 16) & 0xFF
    data = b.tobytes()
    fmt = struct.pack("<HHIIHH", 1, 2, SR, SR * 2 * 3, 6, 24)
    with open(p24, "wb") as f:
        f.write(b"RIFF" + struct.pack("<I", 4 + 8 + len(fmt) + 8 + len(data)) + b"WAVE"
                + b"fmt " + struct.pack("<I", len(fmt)) + fmt + b"data" + struct.pack("<I", len(data)) + data)
    r24 = wav.read_wav(str(p24))
    assert r24["bits"] == 24 and float(np.max(np.abs(r24["data"] - x))) < 2e-6
    # PCM16 listening-export writer: canonical 44-byte header, tag 1, clamp, exact frames
    pcm = d / "export16.wav"
    y = _st(_sine(440.0, 0.5, 0.8), _sine(440.0, 0.5, 0.4))
    y[100, 0] = 1.5      # out of legal range -> clamp to +1.0
    y[101, 1] = -1.5     # -> clamp to -1.0
    wav.write_wav_pcm16(str(pcm), SR, y)
    rp = wav.read_wav(str(pcm))
    assert rp["format_tag"] == 1 and rp["bits"] == 16 and rp["rate"] == SR and rp["channels"] == 2, rp
    assert rp["frames"] == len(y), (rp["frames"], len(y))
    assert abs(rp["data"][100, 0] - 32767.0 / 32768.0) < 1e-9, rp["data"][100, 0]
    assert abs(rp["data"][101, 1] + 32767.0 / 32768.0) < 1e-9, rp["data"][101, 1]
    inr = np.ones(len(y), dtype=bool)
    inr[100:102] = False
    assert float(np.max(np.abs(rp["data"][inr] - y[inr]))) <= 1.6 / 32768.0
    body = pcm.read_bytes()
    assert body[:4] == b"RIFF" and body[8:12] == b"WAVE" and body[12:16] == b"fmt " and body[36:40] == b"data"
    assert struct.unpack_from("<I", body, 4)[0] == len(body) - 8
    assert struct.unpack_from("<I", body, 40)[0] == len(body) - 44 == len(y) * 4
    # garbage must raise
    pg = d / "bad.wav"
    pg.write_bytes(b"not a wav file at all")
    try:
        wav.read_wav(str(pg))
        raise AssertionError("garbage accepted")
    except wav.WavError:
        pass


def test_alignment():
    dur = 10.0
    n = int(dur * SR)
    src = np.zeros(n)
    src[::12000] = 0.9
    src = src + 0.05 * _sine(440, dur)
    comp = resample_poly(src, 1, 2)  # 2x speed -> dur_scale 0.5
    delay = int(0.030 * SR)
    out = np.concatenate([np.zeros(delay), comp])
    al = wav.align(_st(src), _st(out), 0.5)
    assert abs(al["lag_ms"] - 30.0) <= 2.0, al
    assert al["lag_corr"] > 0.9 and al["confidence"] == "high", al
    assert al["drift_ms_per_s"] is not None and abs(al["drift_ms_per_s"]) < 2.0, al
    rng = np.random.default_rng(7)
    noise = rng.standard_normal(n) * 0.1
    al2 = wav.align(_st(src), _st(noise), 1.0)
    assert al2["confidence"] == "low" and al2["lag_corr"] < 0.5, al2
    # steady tone: flat envelope -> no timing structure, lag 0, high confidence (not align_low)
    st = _sine(1000, 5.0, 0.5)
    al3 = wav.align(_st(st), _st(st), 1.0)
    assert al3["confidence"] == "high" and al3["flat"] is True and al3["lag_ms"] == 0.0, al3
    # hardpan: impulses on L only stay visible in the peak envelope
    hp = np.column_stack([np.zeros(n), _sine(440, dur, 0.4)])
    hp[::12000, 0] = 0.9
    al4 = wav.align(hp, hp, 1.0)
    assert al4["confidence"] == "high" and al4["lag_corr"] > 0.9, al4


def test_click_metrics():
    dur, period = 10.0, 0.25
    item = {"id": "t", "class": "synthetic.clicks", "frames": int(dur * SR), "sample_rate": SR,
            "ground_truth": {"kind": "clicks", "period_s": period, "first_s": 0.0, "amplitude": 0.9}}
    n = int(dur * SR)
    step = int(period * SR)
    x = np.zeros(n)
    x[::step] = 0.9
    cm = metrics.click_metrics(_st(x), item, 1.0, 0.0)
    assert cm["click_missed"] == 0 and cm["click_extra"] == 0, cm
    assert cm["click_echoes_median"] == 0 and abs(cm["click_onset_err_median_ms"]) <= 1.0, cm
    assert cm["click_smear_ms"] <= 2.0 and cm["click_count_err"] == 0, cm
    # echo 8 ms after each click at 0.8 amplitude -> detected as extra peak + smear
    xe = np.zeros(n + 1000)
    xe[:n] = x
    xe[384::step] += 0.8
    cm2 = metrics.click_metrics(_st(xe), item, 1.0, 0.0)
    assert cm2["click_echoes_median"] >= 1 and cm2["click_smear_ms"] >= 6.0, cm2
    # one missed click
    xm = x.copy()
    xm[5 * step] = 0.0
    cm3 = metrics.click_metrics(_st(xm), item, 1.0, 0.0)
    assert cm3["click_missed"] == 1 and cm3["click_count_err"] == 1, cm3
    # one extra click at half period (125 ms > 100 ms cap)
    xx = x.copy()
    xx[step // 2] = 0.9
    cm4 = metrics.click_metrics(_st(xx), item, 1.0, 0.0)
    assert cm4["click_extra"] == 1 and cm4["click_missed"] == 0, cm4
    # event-map direction: 2x speed (dur_scale 0.5) + 20 ms lag -> all clicks found
    comp = resample_poly(x, 1, 2)
    out = np.concatenate([np.zeros(int(0.020 * SR)), comp])
    cm5 = metrics.click_metrics(_st(out), item, 0.5, 20.0)
    assert cm5["click_missed"] == 0 and cm5["click_extra"] == 0 and abs(cm5["click_onset_err_median_ms"]) <= 1.5, cm5


def test_pitch_thd():
    x = _sine(1000, 5.0, 0.5)
    pm, note = metrics.pitch_metrics(x, 1000.0)
    assert note is None and abs(pm["f0_cents"]) < 0.2, pm
    assert pm["f0_mod_rms_cents"] < 0.5 and pm["octave_error_frac"] == 0.0, pm
    sp = metrics.sine_purity(x)
    # Hann leakage floor for the spec definition is around -60 dB on a perfect sine
    assert sp["thdn_db"] < -50.0 and sp["spur_count"] == 0, sp
    # known distortion: 3rd harmonic at -40 dBc must raise THD+N to about -40 dB
    xd = x + 0.005 * np.sin(2.0 * np.pi * 3000.0 * _t(5.0))
    spd = metrics.sine_purity(xd)
    assert -45.0 < spd["thdn_db"] < -35.0 and spd["thdn_db"] > sp["thdn_db"] + 15.0, spd
    f_bad = 1000.0 * 2.0 ** (20.0 / 1200.0)
    pmb, _ = metrics.pitch_metrics(_sine(f_bad, 5.0, 0.5), 1000.0)
    assert abs(pmb["f0_cents"] - 20.0) < 0.3, pmb
    f_ok = 1000.0 * 2.0 ** (5.0 / 12.0)
    pmc, _ = metrics.pitch_metrics(_sine(f_ok, 5.0, 0.5), f_ok)
    assert abs(pmc["f0_cents"]) < 0.2, pmc


def test_harmonic():
    t = _t(4.0)
    w = np.array([1.0 / k for k in range(1, 13)])
    s = sum((1.0 / k) * np.sin(2.0 * np.pi * k * 220.0 * t) for k in range(1, 13))
    s *= 0.5 / float(np.sum(w))
    h = metrics.inharmonic_db(s, 220.0)
    assert h is not None and h < -20.0, h
    s2 = s + 0.1 * np.sin(2.0 * np.pi * 1500.0 * t)
    h2 = metrics.inharmonic_db(s2, 220.0)
    assert h2 > h + 10.0, (h, h2)


def test_periodic_click_alignment():
    # 40 ms click train: envelope xcorr is ambiguous every 40 ms -> false lag/drift
    dur, period = 4.0, 0.04
    item = {"id": "t", "class": "synthetic.clicks", "frames": int(dur * SR), "sample_rate": SR,
            "ground_truth": {"kind": "clicks", "period_s": period, "first_s": 0.0, "amplitude": 0.9}}
    n = int(dur * SR)
    step = int(period * SR)
    src = np.zeros(n)
    src[::step] = 0.9
    # output: same train shifted by 80.5 ms = 2 periods + 0.5 ms (true onset offset 0.5 ms)
    out = np.zeros(n)
    out[int(round(0.0805 * SR))::step] = 0.9
    est = metrics.click_alignment(out, item, 1.0)
    assert est["ok"] is True, est
    assert abs(est["lag_ms"] - 0.5) <= 0.6, est            # canonical modulo-period lag, not 80 ms
    assert abs(est["drift_ms_per_s"]) < 0.5, est           # no false periodic drift
    cm = metrics.click_metrics(_st(out), item, 1.0, est["lag_ms"])
    # the first two expected clicks fall before the shifted train (boundary), the rest match at ~0 ms
    assert cm["click_missed"] <= 2 and cm["click_extra"] == 0 and abs(cm["click_onset_err_median_ms"]) <= 1.0, cm
    # genuine period mismatch: 40.5 ms actual period -> residual grows 0.5 ms per click = 12.5 ms/s
    idx = np.round(np.arange(0, dur, 0.0405) * SR).astype(int)
    idx = idx[idx < n]
    out2 = np.zeros(n)
    out2[idx] = 0.9
    est2 = metrics.click_alignment(out2, item, 1.0)
    assert est2["ok"] is True and abs(est2["drift_ms_per_s"] - 12.5) < 1.0, est2


def test_dropout_gating():
    # clicks with silent gaps: unchanged silence must NOT count as a dropout
    dur, period = 4.0, 0.04
    n = int(dur * SR)
    clicks = np.zeros(n)
    clicks[:: int(period * SR)] = 0.9
    item = {"tags": ["impulsive", "click_train"]}
    ungated = metrics.defect_metrics(_st(clicks), item, None)
    gated = metrics.defect_metrics(_st(clicks), item, None, src_mono=clicks, dur_scale=1.0, lag_ms=0.0)
    assert ungated["dropout_events"] >= 1, ungated      # edge-padded ref fires on the gaps
    assert gated["dropout_events"] == 0, gated           # source is silent there -> not unexpected
    # intentional silence inside the source (0.4 s gap in a tone), output unchanged -> no dropout
    t = _t(3.0)
    tone = 0.3 * np.sin(2.0 * np.pi * 440.0 * t)
    tone[int(1.3 * SR):int(1.7 * SR)] = 0.0
    ungated2 = metrics.defect_metrics(_st(tone), {}, None)
    gated2 = metrics.defect_metrics(_st(tone), {}, None, src_mono=tone, dur_scale=1.0, lag_ms=0.0)
    assert ungated2["dropout_events"] >= 1, ungated2
    assert gated2["dropout_events"] == 0, gated2
    # true unexpected loss during active source audio -> counted
    t5 = _t(5.0)
    src = 0.3 * np.sin(2.0 * np.pi * 440.0 * t5)
    out = src.copy()
    out[2 * SR:2 * SR + int(0.05 * SR)] = 0.0
    gated3 = metrics.defect_metrics(_st(out), {}, None, src_mono=src, dur_scale=1.0, lag_ms=0.0)
    assert gated3["dropout_events"] == 1 and 35.0 <= gated3["dropout_ms"] <= 65.0, gated3
    # time-mapped gating: 2x speed (dur_scale 0.5) + 20 ms lag, clean tone -> no dropout
    comp = resample_poly(src, 1, 2)
    out_speed = np.concatenate([np.zeros(int(0.020 * SR)), comp])
    gated4 = metrics.defect_metrics(_st(out_speed), {}, None, src_mono=src, dur_scale=0.5, lag_ms=20.0)
    assert gated4["dropout_events"] == 0, gated4
    # time-stretched click train (dur_scale 0.8, 32 ms output period) with silent gaps:
    # exact mapped-interval activity keeps every gap inactive -> no dropout
    out8 = np.zeros(int(round(n * 0.8)))
    out8[int(round(0.0005 * SR))::int(round(period * 0.8 * SR))] = 0.9
    ungated8 = metrics.defect_metrics(_st(out8), item, None)
    gated5 = metrics.defect_metrics(_st(out8), item, None, src_mono=clicks, dur_scale=0.8, lag_ms=0.5)
    assert ungated8["dropout_events"] >= 1, ungated8
    assert gated5["dropout_events"] == 0, gated5


def test_sweep_disc_suppressed():
    sr = SR
    t = _t(2.0, sr)
    f0, f1 = 20.0, 20000.0
    k = math.log(f1 / f0) / 2.0
    sw = 0.5 * np.sin(2.0 * np.pi * f0 * (np.exp(k * t) - 1.0) / k)
    x = _st(sw)
    sysd = {"stage_semantics": {"couples_pitch_tempo": False}, "formant_policy": "n/a",
            "length_policy": "rt_lead_tail", "level_reference": True}
    meta = {"rc": 0, "cached": True, "wall_s": 0.1, "cpu_user_s": 0.05, "cpu_sys_s": 0.0,
            "cpu_total_s": 0.05, "peak_rss_mb": 10.0, "log_tail": [], "resource_platform": "windows"}
    wavd = {"rate": sr, "channels": 2, "format_tag": 3, "bits": 32, "frames": len(x), "data": x}
    item = {"id": "t", "class": "synthetic.sine", "tags": ["sweep", "wideband"], "frames": len(x),
            "sample_rate": sr, "ground_truth": None, "probe_window": None}
    scache = metrics.analyze_source(item, wavd)
    entry = metrics.analyze_cell(item, wavd, scache, "base_r3", sysd, 0.0, 1.0, meta, wavd, None)
    assert entry["metrics"]["disc_events"] is None and entry["metrics"]["disc_max_dbfs"] is None, entry["metrics"]["disc_events"]
    assert "sweep" in entry["metric_notes"].get("disc_events", "").lower(), entry["metric_notes"].get("disc_events")
    assert entry["gates"] == [], entry["gates"]
    # the same HF signal on a non-sweep item does produce DISC counts (suppression is sweep-specific)
    df = metrics.defect_metrics(x, {"tags": []}, None)
    assert df["disc_events"] is not None and df["disc_events"] > 0, df
    # clipping gate is retained for the sweep item, but only for actual over-full-scale samples
    xc = x.copy()
    xc[1000:1010] = 1.00001
    wavc = {"rate": sr, "channels": 2, "format_tag": 3, "bits": 32, "frames": len(xc), "data": xc}
    entry_c = metrics.analyze_cell(item, wavd, scache, "base_r3", sysd, 0.0, 1.0, meta, wavc, None)
    assert "G_CLIP" in entry_c["gates"], entry_c["gates"]
    assert entry_c["metrics"]["disc_events"] is None
    xfull = x.copy()
    xfull[1000:1010] = 1.0
    wavf = {"rate": sr, "channels": 2, "format_tag": 3, "bits": 32, "frames": len(xfull), "data": xfull}
    entry_f = metrics.analyze_cell(item, wavd, scache, "base_r3", sysd, 0.0, 1.0, meta, wavf, None)
    assert "G_CLIP" not in entry_f["gates"], entry_f["gates"]


def test_tonal():
    t = _t(6.0)
    # bin-centred in the N=4096 analysis grid (85 bins = 996.09375 Hz): the +-2-bin
    # coherence region and the harmonic mask then contain only the main lobe
    f0 = 85.0 * SR / 4096.0
    x = 0.5 * np.sin(2.0 * np.pi * f0 * t)
    tm = metrics.tonal_metrics(x, f0, [1])
    assert tm["am_rms_db"] < -60.0, tm
    assert tm["phase_jitter_rad"] < 0.05, tm
    assert tm["vert_coherence"] > 0.95, tm
    assert tm["spectral_flux_median"] < 0.01, tm
    assert tm["noise_floor_db"] < -40.0, tm
    am = 0.5 * (1.0 + 0.2 * np.sin(2.0 * np.pi * 4.0 * t)) * np.sin(2.0 * np.pi * f0 * t)
    tma = metrics.tonal_metrics(am, f0, [1])
    assert -22.0 < tma["am_rms_db"] < -14.0, tma
    assert tma["am_rms_db"] > tm["am_rms_db"] + 20.0, (tm, tma)


def test_stereo():
    s = _sine(1000, 3.0, 0.5)
    st = metrics.stereo_metrics(_st(s, s))
    assert abs(st["lr_corr"] - 1.0) < 1e-6 and abs(st["mono_loss_db"]) < 0.01, st
    assert st["lr_lag_samples"] == 0
    st2 = metrics.stereo_metrics(_st(s, -s))
    assert abs(st2["lr_corr"] + 1.0) < 1e-6 and st2["mono_loss_db"] > 100.0, st2
    # anti-phase correlated content: |r| peak is at lag 0 even though r = -1
    assert st2["lr_lag_samples"] == 0, st2
    st3 = metrics.stereo_metrics(_st(s, np.roll(s, 5)))
    assert st3["lr_lag_samples"] == 5, st3
    st3n = metrics.stereo_metrics(_st(s, -np.roll(s, 7)))
    assert st3n["lr_lag_samples"] == 7, st3n
    rng = np.random.default_rng(3)
    a = 0.1 * rng.standard_normal(len(s))
    b = 0.1 * rng.standard_normal(len(s))
    st4 = metrics.stereo_metrics(_st(a, b))
    assert abs(st4["mono_loss_db"] - 3.01) < 0.3 and abs(st4["lr_corr"]) < 0.1, st4
    # uncorrelated channels: no meaningful peak -> lag is null, not a random argmax bin
    assert st4["lr_lag_samples"] is None, st4
    # hardpan-like content (L click train, R 440 Hz sine): essentially uncorrelated -> no lag
    n = len(s)
    hard_l = np.zeros(n)
    hard_l[::12000] = 0.9
    hard_r = 0.4 * np.sin(2.0 * np.pi * 440.0 * np.arange(n) / SR)
    st5 = metrics.stereo_metrics(_st(hard_l, hard_r))
    assert abs(st5["lr_corr"]) < 0.05 and st5["lr_lag_samples"] is None, st5
    # weak correlation below the provisional 0.5 floor -> no lag
    rng2 = np.random.default_rng(9)
    c = rng2.standard_normal(n)
    d = 0.3 * c + rng2.standard_normal(n)
    st6 = metrics.stereo_metrics(_st(0.1 * c, 0.1 * d))
    assert st6["lr_lag_samples"] is None, st6
    # correlated delayed non-periodic signal in noise (peak ~0.79) -> correct lag reported
    tt = _t(3.0)
    chirp = 0.5 * np.sin(2.0 * np.pi * (200.0 * tt + 500.0 * tt * tt))
    noisy = 0.9 * np.roll(chirp, -9) + 0.25 * rng2.standard_normal(len(chirp))
    st7 = metrics.stereo_metrics(_st(chirp, noisy))
    assert st7["lr_lag_samples"] == -9, st7


def test_loudness():
    t = _t(5.0)
    amp = 10.0 ** (-23.0 / 20.0)
    x = _st(amp * np.sin(2.0 * np.pi * 1000.0 * t))
    L = metrics.integrated_lufs(x)
    assert L is not None and abs(L + 23.0) < 0.1, L
    tp = metrics.true_peak_dbtp(x)
    assert tp is not None and abs(tp + 23.0) < 0.1, tp
    tp2 = metrics.true_peak_dbtp(_st(0.5 * np.sin(2.0 * np.pi * 1000.0 * t)))
    assert abs(tp2 + 6.02) < 0.1, tp2
    # relative gate: -20 LUFS segment then -40 LUFS segment -> reads ~ -20 LUFS
    amp20 = 10.0 ** ((-20.0 - 0.0067) / 20.0)
    loud = amp20 * np.sin(2.0 * np.pi * 1000.0 * _t(10.0))
    quiet = (amp20 / 10.0) * np.sin(2.0 * np.pi * 1000.0 * _t(10.0))
    L2 = metrics.integrated_lufs(_st(np.concatenate([loud, quiet])))
    assert L2 is not None and abs(L2 + 20.0) < 0.25, L2
    # absolute gate: silence is unmeasurable, not 0
    assert metrics.integrated_lufs(np.zeros((SR, 2))) is None
    # K-weighting known answer: the 48 kHz shelf+RLB response is -1.1335 dB at 100 Hz,
    # so an equal-amplitude 100 Hz stereo sine reads -0.691 + 20log10(amp) - 1.1335 LUFS
    y100 = _st(amp * np.sin(2.0 * np.pi * 100.0 * t))
    L100 = metrics.integrated_lufs(y100)
    expected100 = -0.691 + 20.0 * math.log10(amp) - 1.1335
    assert L100 is not None and abs(L100 - expected100) < 0.2, (L100, expected100)


def test_defects():
    t = _t(5.0)
    s = 0.3 * np.sin(2.0 * np.pi * 440.0 * t)
    s[2 * SR:2 * SR + int(0.05 * SR)] = 0.0
    df = metrics.defect_metrics(_st(s), {}, None)
    assert df["dropout_events"] == 1 and 35.0 <= df["dropout_ms"] <= 65.0, df
    c = s.copy()
    c[1000:1005] = 1.00001
    assert metrics.clip_count(_st(c)) >= 5
    tone = 0.3 * np.sin(2.0 * np.pi * 440.0 * _t(2.0))
    e = np.concatenate([np.zeros(int(0.1 * SR)), tone, np.zeros(int(0.1 * SR))])
    df2 = metrics.defect_metrics(_st(e), {}, None)
    assert abs(df2["lead_silence_ms"] - 100.0) <= 5.0 and abs(df2["tail_silence_ms"] - 100.0) <= 5.0, df2
    q = 0.01 * np.sin(2.0 * np.pi * 440.0 * t)
    q[SR] = 0.9
    dq = metrics.defect_metrics(_st(q), {}, None)
    assert dq["disc_events"] >= 1 and dq["disc_max_dbfs"] > -5.0, dq


def test_clip_count_threshold():
    # only samples strictly above full scale count as clipping (old >=0.999 heuristic was a false positive)
    for peak in (0.999, 0.999952, 1.0):
        x = _st(np.array([peak, -peak, 0.5, 0.0]))
        assert metrics.clip_count(x) == 0, (peak, metrics.clip_count(x))
    x = _st(np.array([1.00001, -1.00001, 0.999999, 0.0]))
    assert metrics.clip_count(x) == 4, metrics.clip_count(x)   # 2 over-full-scale samples x 2 channels

    # inter-sample over stays in TRUE_PEAK (informational), never clip_samples: an fs/4 sine at 45 deg
    # normalised to sample peak exactly 1.0 has continuous peak sqrt(2) (+3.01 dBTP)
    k = np.arange(512)
    over = np.sin(0.5 * math.pi * k + math.pi / 4.0)
    over = over / float(np.max(np.abs(over)))
    assert float(np.max(np.abs(over))) == 1.0
    xo = _st(over)
    assert metrics.clip_count(xo) == 0, metrics.clip_count(xo)
    tp = metrics.true_peak_dbtp(xo)
    assert 2.9 < tp < 3.3, tp      # ~+3 dBTP: sample peak 1.0 yet true peak clearly above 0 dBTP

    # source-relative gate: output peaks at 0.999952 or exactly 1.0 over a clean source are not
    # G_CLIP; a sample above full scale is; the true-peak metric field is untouched by the rule
    sr = SR
    t = _t(1.0)
    src = 0.5 * np.sin(2.0 * np.pi * 440.0 * t)
    item = {"id": "clip_probe", "class": "synthetic.sine", "tags": [], "frames": len(src),
            "sample_rate": sr, "ground_truth": None, "probe_window": None}
    sysd = {"stage_semantics": {"couples_pitch_tempo": False}, "formant_policy": "shifted",
            "length_policy": "exact", "level_reference": True}
    meta = {"rc": 0, "cached": True, "wall_s": 0.1, "cpu_user_s": 0.05, "cpu_sys_s": 0.0,
            "cpu_total_s": 0.05, "peak_rss_mb": 10.0, "log_tail": [], "resource_platform": "windows"}
    src_wav = {"rate": sr, "channels": 2, "format_tag": 3, "bits": 32, "frames": len(src), "data": _st(src)}
    scache = metrics.analyze_source(item, src_wav)
    for peak, clipped in ((0.999, False), (0.999952, False), (1.0, False), (1.00001, True)):
        out = src.copy()
        out[1000:1005] = peak
        out[2000:2005] = -peak
        out_wav = {"rate": sr, "channels": 2, "format_tag": 3, "bits": 32, "frames": len(out), "data": _st(out)}
        entry = metrics.analyze_cell(item, src_wav, scache, "cand_test", sysd, 0.0, 1.0, meta, out_wav, None)
        assert entry["metrics"]["clip_samples"] == (20 if clipped else 0), (peak, entry["metrics"]["clip_samples"])
        assert ("G_CLIP" in entry["gates"]) == clipped, (peak, entry["gates"])
        assert entry["metrics"]["true_peak_dbtp"] is not None, peak   # measured as before, never gated here


def test_formant():
    t = _t(4.0)
    ks = np.arange(1, 31)
    amps = np.exp(-0.5 * ((np.log2(ks * 220.0 / 1000.0)) / 0.8) ** 2)
    s = sum(amps[i] * np.sin(2.0 * np.pi * (i + 1) * 220.0 * t) for i in range(len(ks)))
    s *= 0.5 / float(np.sum(amps))
    fm = metrics.formant_metrics(s, s, 1.0, "preserved")
    assert fm["formant_dist_db"] < 0.05 and abs(fm["formant_centroid_err_st"]) < 0.05, fm
    s2 = resample_poly(s, 1, 2)  # octave up, half length
    fm2 = metrics.formant_metrics(s2, s, 2.0, "shifted")
    fm3 = metrics.formant_metrics(s2, s, 2.0, "preserved")
    # third-octave band quantisation leaves ~1.5 dB residual on a clean octave shift
    assert fm2["formant_dist_db"] < 2.5 and abs(fm2["formant_centroid_err_st"]) < 0.5, fm2
    assert fm3["formant_dist_db"] > fm2["formant_dist_db"] + 5.0, (fm2, fm3)
    assert fm3["formant_centroid_err_st"] > 6.0, fm3


def test_flags():
    rules = {
        "A": {"metric": "m_hw", "mode": "higher_worse", "rel_k": 0.25, "floor": 2.0, "description": ""},
        "B": {"metric": "m_hb", "mode": "higher_better", "rel_k": 0.25, "floor": 0.02, "description": ""},
        "C": {"metric": "m_dz", "mode": "distance_zero", "rel_k": 0.25, "floor": 1.0, "description": ""},
        "D": {"metric": "m_d1", "mode": "distance_one", "rel_k": 0.0, "floor": 0.002, "description": ""},
        "LEVEL": {"metric": "rms_vs_src_db", "mode": "distance_zero", "rel_k": 0.25, "floor": 0.5, "description": ""},
    }
    base = {"metrics": {"m_hw": 10.0, "m_hb": 0.9, "m_dz": -5.0, "m_d1": 1.001, "rms_vs_src_db": 0.1}}
    cand = {"metrics": {"m_hw": 13.0, "m_hb": 0.7, "m_dz": -8.0, "m_d1": 1.01, "rms_vs_src_db": 1.5}}
    deltas, flags = metrics.evaluate_flags(base, cand, {"rules": rules}, {"level_reference": True})
    codes = {f["code"] for f in flags}
    # B: d_worse = 0.2 < 0.25*0.9 = 0.225 -> not flagged (relative tolerance)
    assert codes == {"A", "C", "D", "LEVEL"}, codes
    by = {f["code"]: f for f in flags}
    assert abs(by["A"]["strength"] - 13.0 - 10.0) > 0 and abs(by["A"]["strength"] - (3.0 / 2.5)) < 1e-3, by["A"]
    assert by["A"]["severity"] == "flag"
    assert deltas["m_hb"]["d_worse"] == 0.2
    better = {"metrics": {"m_hw": 5.0, "m_hb": 0.95, "m_dz": -5.5, "m_d1": 1.0, "rms_vs_src_db": 0.05}}
    _, f2 = metrics.evaluate_flags(base, better, {"rules": rules}, {"level_reference": True})
    assert f2 == [], f2
    _, f3 = metrics.evaluate_flags(base, cand, {"rules": rules}, {"level_reference": False})
    assert "LEVEL" not in {f["code"] for f in f3}
    # thresholds.json ships all 34 spec codes and no composite score
    with open(HERE / "thresholds.json", "r", encoding="utf-8") as f:
        th = json.load(f)
    assert len(th["rules"]) == 34 and th["provisional"] is True
    assert not any(k for k in th if "score" in k.lower() or "grade" in k.lower())


def test_sysreg():
    reg = sysreg.load_systems(HERE / "systems.json")
    sysd = reg["systems"]
    for need in ("base_r3", "base_tape", "base_pass"):
        assert need in sysd
    d, f = sysreg.sem_tuple(sysd["base_r3"], 5, 0.8)
    assert abs(d - 1.25) < 1e-12 and abs(f - 2.0 ** (5.0 / 12.0)) < 1e-12
    d, f = sysreg.sem_tuple(sysd["base_tape"], 5, 0.8)
    rp = 2.0 ** (5.0 / 12.0)
    assert abs(d - 1.0 / (0.8 * rp)) < 1e-12 and abs(f - 0.8 * rp) < 1e-12
    assert sysreg.param_supported(sysd["base_pass"], 0, 1.0)
    assert not sysreg.param_supported(sysd["base_pass"], 5, 1.0)
    assert sysreg.cell_id("syn_sine_1k", 5, 0.8) == "syn_sine_1k__p+5__t0.80"
    assert sysreg.cell_id("x", -7, 1.0) == "x__p-7__t1.00"
    # base_r3/base_r3_formant render only through the frozen legacy installation.
    assert sysreg.uses_r3_exe(sysd["base_r3"]) and sysreg.uses_r3_exe(sysd["base_r3_formant"])
    assert not sysreg.uses_r3_exe(sysd["base_pass"]) and not sysreg.uses_r3_exe(sysd["base_tape"])
    argv = sysreg.expand_command(sysd["base_r3"], "exe.exe", "in.wav", "out.wav", 5, 0.8, r3_exe="r3.exe")
    assert argv[:2] == ["r3.exe", "--render"] and "--pitch" in argv and "+5" in argv and "0.80" in argv
    argv_f = sysreg.expand_command(sysd["base_r3_formant"], "exe.exe", "in.wav", "out.wav", 5, 0.8, r3_exe="r3.exe")
    assert argv_f[:2] == ["r3.exe", "--render"] and "--formant" in argv_f, argv_f
    try:
        sysreg.expand_command(sysd["base_r3"], "exe.exe", "in.wav", "out.wav", 5, 0.8)
        raise AssertionError("missing r3_exe accepted")
    except sysreg.RegistryError:
        pass
    cands = [k for k, v in sysd.items() if v["role"] == "candidate"]
    assert cands, "systems.json needs a configurable candidate entry"
    if "cand_pv_v0" in sysd:
        argv2 = sysreg.expand_command(sysd["cand_pv_v0"], "exe.exe", "in.wav", "out.wav", -7, 1.25,
                                      cand_exe="cand.exe")
        assert argv2[0] == "cand.exe" and "--in" in argv2 and "-7" in argv2 and "1.25" in argv2, argv2
        try:
            sysreg.expand_command(sysd["cand_pv_v0"], "exe.exe", "in.wav", "out.wav", 0, 1.0)
            raise AssertionError("missing cand_exe accepted")
        except sysreg.RegistryError:
            pass
    assert "cand_bungee" in sysd, "systems.json needs the Bungee Basic candidate"
    b = sysd["cand_bungee"]
    assert b["role"] == "candidate" and b["length_policy"] == "exact" and b["formant_policy"] == "shifted", b
    assert b["stage_semantics"]["couples_pitch_tempo"] is False, b
    assert sysreg.param_supported(b, 5, 1.25) and sysreg.param_supported(b, 0, 0.5), b
    argv3 = sysreg.expand_command(b, "exe.exe", "in.wav", "out.wav", 5, 1.25, cand_exe="bungee-render.exe")
    assert argv3 == ["bungee-render.exe", "--in", "in.wav", "--out", "out.wav",
                     "--pitch", "+5", "--tempo", "1.25"], argv3
    d3, f3 = sysreg.sem_tuple(b, 5, 0.5)
    assert abs(d3 - 2.0) < 1e-12 and abs(f3 - 2.0 ** (5.0 / 12.0)) < 1e-12
    try:
        sysreg.expand_command(b, "exe.exe", "in.wav", "out.wav", 0, 1.0)
        raise AssertionError("missing cand_exe accepted for cand_bungee")
    except sysreg.RegistryError:
        pass


def _check_listening_html(ih, n_audio):
    """Static guarantees of the bundle page: Blob-loaded clips, locked controls, sync state machine."""
    audios = re.findall(r"<audio\b[^>]*>", ih)
    assert len(audios) == n_audio, (len(audios), n_audio)
    pairs_seen = {}
    for tag in audios:
        assert re.search(r"\sloop(\s|>|=)", tag), tag            # loop enabled on every player
        assert not re.search(r"\scontrols(\s|=|>)", tag), tag    # controls withheld until the clip is ready
        assert not re.search(r"\ssrc=", tag), tag                # no direct src: playback uses Blob URLs
        assert "autoplay" not in tag, tag
        assert 'preload="none"' in tag, tag
        assert 'aria-disabled="true"' in tag, tag
        m = re.search(r'data-src="(\d{2}_[0-9a-f]{8}\.wav)"', tag)
        assert m, tag
        mp = re.search(r'data-pair="(\d+)"', tag)
        assert mp, tag
        pairs_seen.setdefault(mp.group(1), []).append(m.group(1))
    assert len(pairs_seen) * 2 == n_audio and all(len(v) == 2 for v in pairs_seen.values()), pairs_seen
    assert ih.count('class="status"') == n_audio and ih.count("Loading&hellip;") == n_audio
    scripts = re.findall(r"<script\b[^>]*>(.*?)</script>", ih, re.S)
    assert len(scripts) == 1, len(scripts)
    assert "<script src" not in ih.lower()
    code = scripts[0]
    # blob loading: fetch -> arrayBuffer -> Blob -> object URL; controls unlock only on canplay
    assert "fetch(url)" in code and "arrayBuffer()" in code, code
    assert 'new Blob([buf], { type: "audio/wav" })' in code and "URL.createObjectURL" in code, code
    assert "el.controls = true" in code and 'el.setAttribute("data-ready", "1")' in code, code
    assert "canplay" in code and "Could not load" in code and "Could not decode" in code, code
    # locked until ready: the play handler refuses/pauses any clip without data-ready
    assert 'started.getAttribute("data-ready") !== "1"' in code and "started.pause()" in code, code
    # capture-phase listener, re-entrancy guard, no programmatic play() that could recurse
    assert 'document.addEventListener("play"' in code and "}, true);" in code, code
    assert "if (busy) return;" in code and "busy = true;" in code and ".play(" not in code, code
    # same-pair sync: sibling position copied modulo duration, sibling paused, other pairs paused
    assert "siblingOf(started)" in code and "t % dur" in code and "sib.currentTime" in code, code
    assert "started.currentTime = target" in code and "sib.pause();" in code and "other.pause();" in code, code
    urls = re.findall(r"https?://[^\s\"'<>]+", ih)
    assert all(u.startswith("http://127.0.0.1:8767") for u in urls), urls


# Node harness that runs the bundle page's inline script against a minimal DOM stub and drives the
# listening state machine: locked controls, Blob loading, same-pair time sync, loop wrap, cross-pair
# resume, exclusive playback. CLIPS and SCRIPT are injected by the Python test.
_STATE_HARNESS = r'''"use strict";
const vm = require("vm");
function assert(cond, msg) { if (!cond) { console.error("FAIL: " + msg); process.exit(1); } }
function makeElement(attrs) {
  const listeners = {};
  const el = {
    paused: true, currentTime: 0, duration: 12.0, controls: false, preload: "none",
    _attrs: Object.assign({}, attrs),
    getAttribute(name) { return Object.prototype.hasOwnProperty.call(this._attrs, name) ? this._attrs[name] : null; },
    setAttribute(name, v) { this._attrs[name] = String(v); },
    removeAttribute(name) { delete this._attrs[name]; },
    addEventListener(type, fn) { (listeners[type] = listeners[type] || []).push(fn); },
    _fire(type) { (listeners[type] || []).forEach((fn) => fn()); },
    pause() { this.paused = true; },
    load() {},
    parentNode: null
  };
  Object.defineProperty(el, "src", {
    get() { return this._src || ""; },
    set(v) { this._src = v; }
  });
  return el;
}
const clips = __CLIPS__;
const els = clips.map((c) => {
  const el = makeElement({ "data-src": c.src, "data-pair": c.pair, "aria-disabled": "true" });
  el.duration = c.duration;
  el._status = { textContent: "Loading\u2026", className: "status" };
  el.parentNode = {
    querySelector(sel) { return sel === ".status" ? el._status : null; }
  };
  return el;
});
const docListeners = {};
const document = {
  querySelectorAll(sel) {
    assert(sel === "audio", "unexpected selector " + sel);
    return els.slice();
  },
  addEventListener(type, fn, capture) {
    assert(capture === true, "listeners must be capture phase");
    (docListeners[type] = docListeners[type] || []).push(fn);
  }
};
function firePlay(el) {
  el.paused = false;                       // browser order: paused flips false, then capture 'play'
  (docListeners.play || []).forEach((fn) => fn({ target: el }));
}
const fetches = [];
function fetch(url) {
  fetches.push(url);
  return Promise.resolve({ ok: true, status: 200, arrayBuffer: () => Promise.resolve(new ArrayBuffer(16)) });
}
let blobCount = 0;
const URL = { createObjectURL(blob) { blobCount += 1; return "blob:fake/" + blobCount; } };
class Blob { constructor(parts, opts) { this.parts = parts; this.type = opts && opts.type; } }
vm.runInNewContext(__SCRIPT__, { document, fetch, URL, Blob, isFinite, console });
const tick = () => new Promise((r) => setImmediate(r));
(async function main() {
  for (const el of els) {
    assert(el.paused === true && el.controls === false, "initially locked");
    assert(el.getAttribute("data-ready") === null && el.getAttribute("aria-disabled") === "true", "not ready");
  }
  assert(fetches.length === els.length, "every clip fetched once, got " + fetches.length);
  firePlay(els[0]);
  assert(els[0].paused === true, "pre-ready play must pause the clip");
  await tick(); await tick();
  for (const el of els) {
    assert(el._src.startsWith("blob:fake/"), "clip src must be a Blob URL, got " + el._src);
    assert(el._status.textContent === "Loading\u2026", "still loading before canplay");
    el._fire("canplay");
    assert(el.controls === true && el.getAttribute("data-ready") === "1", "unlocked on canplay");
    assert(el.getAttribute("aria-disabled") === null, "aria-disabled cleared");
    assert(el._status.textContent === "Ready", "status ready");
  }
  const a = els[0], b = els[1], c = els[2], d = els[3];   // pair 1: a,b ; pair 2: c,d
  assert(a.getAttribute("data-pair") === b.getAttribute("data-pair"), "pair 1 layout");
  assert(a.getAttribute("data-pair") !== c.getAttribute("data-pair"), "pair 2 layout");
  a.currentTime = 2.5;
  firePlay(a);                                            // no active sibling: keeps own position
  assert(a.paused === false && a.currentTime === 2.5, "first start keeps own position");
  a.currentTime = 3.25;
  firePlay(b);                                            // B while A playing: sync from A, pause A
  assert(Math.abs(b.currentTime - 3.25) < 1e-9, "B synced to A, got " + b.currentTime);
  assert(a.paused === true && b.paused === false, "A paused, B playing");
  assert(els.filter((e) => !e.paused).length === 1, "exclusive playback after switch");
  c.currentTime = 1.5;
  firePlay(c);                                            // other pair: resume own position, pause B
  assert(c.paused === false && Math.abs(c.currentTime - 1.5) < 1e-9, "cross-pair start keeps own position");
  assert(b.paused === true, "B paused by other-pair start");
  a.currentTime = 4.0;
  firePlay(a);                                            // sibling B paused: resumes own paused position
  assert(Math.abs(a.currentTime - 4.0) < 1e-9 && a.paused === false, "no active sibling keeps own position");
  assert(c.paused === true, "C paused");
  a.duration = 12.0; b.duration = 11.5;
  a.currentTime = 11.75;
  firePlay(b);                                            // loop boundary: 11.75 % 11.5 = 0.25
  assert(Math.abs(b.currentTime - 0.25) < 1e-9, "modulo near loop boundary, got " + b.currentTime);
  assert(a.paused === true && b.paused === false, "swap at loop boundary");
  b.pause();
  b.currentTime = 6.0;
  firePlay(b);                                            // sibling A paused: own paused position
  assert(Math.abs(b.currentTime - 6.0) < 1e-9 && b.paused === false, "resume after silence keeps own position");
  firePlay(a);                                            // symmetric switch back: A from B's 6.0
  assert(Math.abs(a.currentTime - 6.0) < 1e-9 && b.paused === true && a.paused === false, "symmetric switch");
  assert(els.filter((e) => !e.paused).length === 1, "exclusive playback at the end");
  assert(d.paused === true, "untouched clip stays paused");
  console.log("STATE_OK");
})().catch((e) => { console.error(e && e.stack ? e.stack : e); process.exit(1); });
'''


def test_ab_listening_state():
    blind = [
        {"pair": 1, "item_label": "item_a", "pitch_st": 0.0, "tempo": 1.0,
         "excerpt": {"start_s": 0.0, "end_s": 12.0},
         "stimuli": [{"slot": "1", "file": "01_0a1b2c3d.wav"}, {"slot": "2", "file": "02_4e5f6a7b.wav"}]},
        {"pair": 2, "item_label": "item_b", "pitch_st": 5.0, "tempo": 0.8,
         "excerpt": {"start_s": 0.0, "end_s": 12.0},
         "stimuli": [{"slot": "1", "file": "01_11223344.wav"}, {"slot": "2", "file": "02_55667788.wav"}]},
    ]
    answers = {"bundle": "bundle_1", "rater": "owner", "ratings": []}
    ih = ab._bundle_html("bundle_1", blind, answers)
    _check_listening_html(ih, 4)
    script = re.search(r"<script\b[^>]*>(.*?)</script>", ih, re.S).group(1)
    clips = []
    for tag in re.findall(r"<audio\b[^>]*>", ih):
        clips.append({
            "src": re.search(r'data-src="([^"]+)"', tag).group(1),
            "pair": re.search(r'data-pair="([^"]+)"', tag).group(1),
            "duration": 12.0,
        })
    assert len(clips) == 4
    node = shutil.which("node")
    assert node, "node is required to execute the bundle listening state-machine selftest"
    d = _tmp("ab_state")
    harness = _STATE_HARNESS.replace("__CLIPS__", json.dumps(clips)).replace("__SCRIPT__", json.dumps(script))
    hp = d / "harness.js"
    hp.write_text(harness, encoding="utf-8", newline="\n")
    r = subprocess.run([node, str(hp)], capture_output=True, text=True, timeout=120)
    assert r.returncode == 0 and "STATE_OK" in r.stdout, (r.returncode, r.stdout, r.stderr)


def test_score_null_validity():
    """Answers name the WORSE stimulus (owner convention): decode matrix, null validity, guards."""
    d = _tmp("score_validity")
    run_dir = d / "run"
    ab_dir = run_dir / "ab"
    ab_dir.mkdir(parents=True, exist_ok=True)
    key = {
        "key_schema_version": 1, "bundle": "bundle_1", "run_id": "20990101-000000_iter_abcdef",
        "answers_field": "worse",
        "pairs": [
            # pair 1: base_r3 in slot 1, candidate in slot 2
            {"pair": 1, "cell_id": "a__p+5__t0.80", "class": "synthetic.sine", "is_null_control": False,
             "candidate_system": "cand_test", "owner_listen_forced": False,
             "excerpt": {"start_s": 0.0, "end_s": 2.0},
             "stimuli": [{"slot": "1", "system": "base_r3", "file": "01_aaaaaaaa.wav"},
                         {"slot": "2", "system": "cand_test", "file": "02_bbbbbbbb.wav"}],
             "triggering_flags": [{"code": "SMEAR", "metric": "click_smear_ms", "cand": 9.0, "base": 5.0,
                                   "d_worse": 4.0, "strength": 2.0}]},
            # pair 2: candidate in slot 1, base_r3 in slot 2
            {"pair": 2, "cell_id": "b__p+5__t0.80", "class": "synthetic.sine", "is_null_control": False,
             "candidate_system": "cand_test", "owner_listen_forced": False,
             "excerpt": {"start_s": 0.0, "end_s": 2.0},
             "stimuli": [{"slot": "1", "system": "cand_test", "file": "01_eeeeeeee.wav"},
                         {"slot": "2", "system": "base_r3", "file": "02_ffffffff.wav"}],
             "triggering_flags": [{"code": "SMEAR", "metric": "click_smear_ms", "cand": 9.0, "base": 5.0,
                                   "d_worse": 4.0, "strength": 2.0}]},
            # pair 3: null control
            {"pair": 3, "cell_id": "a__p+5__t0.80", "class": "synthetic.sine", "is_null_control": True,
             "candidate_system": None, "owner_listen_forced": False,
             "excerpt": {"start_s": 0.0, "end_s": 2.0},
             "stimuli": [{"slot": "1", "system": "base_r3", "file": "01_cccccccc.wav"},
                         {"slot": "2", "system": "base_r3", "file": "02_dddddddd.wav"}],
             "triggering_flags": [{"code": "NULL_CONTROL", "metric": "", "cand": None, "base": None,
                                   "d_worse": None}]},
        ],
    }

    def write_key(doc):
        with open(ab_dir / "key_1.json", "w", encoding="utf-8", newline="\n") as f:
            json.dump(doc, f, indent=1, sort_keys=True)

    def score_with(w1, w2, wnull, field="worse"):
        ans = {"bundle": "bundle_1", "rater": "owner",
               "ratings": [{"pair": 1, field: w1, "confidence": "high", "note": ""},
                           {"pair": 2, field: w2, "confidence": "high", "note": ""},
                           {"pair": 3, field: wnull, "confidence": "", "note": ""}]}
        with open(ab_dir / "answers_1.json", "w", encoding="utf-8", newline="\n") as f:
            json.dump(ans, f, indent=1)
        return ab.score(run_dir, 1)["bundles"][0]

    write_key(key)
    # decode matrix with the null answered 'same' (round valid): the number is the WORSE stimulus.
    # pair 1 (R3 slot1, cand slot2): worse=1 -> R3 is worse -> cand_win; worse=2 -> cand worse -> r3_win.
    cases = [
        ("1", "2", {"1": "cand_win", "2": "cand_win"}),    # R3-worse in p1, R3-worse (slot2) in p2
        ("2", "1", {"1": "r3_win", "2": "r3_win"}),        # cand-worse in both
        ("1", "1", {"1": "cand_win", "2": "r3_win"}),      # p1 base slot1 worse -> cand; p2 cand slot1 worse -> R3
        ("2", "2", {"1": "r3_win", "2": "cand_win"}),      # p1 cand slot2 worse -> R3; p2 base slot2 worse -> cand
        ("same", "same", {"1": "same", "2": "same"}),
    ]
    for w1, w2, expect in cases:
        b = score_with(w1, w2, "same")
        dec = {p["pair"]: p["decoded"] for p in b["pairs"]}
        assert dec[1] == expect["1"] and dec[2] == expect["2"], (w1, w2, dec)
        assert dec[3] == "agree", (w1, w2, dec)
        assert b["valid"] is True and b["needs_repeat"] is False and b["tallies_qualified"] is True, b
        assert b["answer_field"] == "worse", b
        # ruled-out reversal: a worse-numbered slot can never decode as a win for the system in that slot
        for p in b["pairs"][:2]:
            if p["worse"] in ("1", "2"):
                worse_sys = p["slot_systems"][p["worse"]]
                win = "cand_win" if worse_sys == "base_r3" else "r3_win"
                assert p["decoded"] == win, (p, worse_sys)
        t = b["tally_by_code"]["SMEAR"]
        assert t["cand_win"] == list(expect.values()).count("cand_win"), (w1, w2, t)
        assert t["r3_win"] == list(expect.values()).count("r3_win"), (w1, w2, t)
        assert t["same"] == list(expect.values()).count("same"), (w1, w2, t)
        got_w = {p["pair"]: p["worse"] for p in b["pairs"]}
        assert got_w == {1: w1, 2: w2, 3: "same"}, got_w
        assert all("preferred" not in p for p in b["pairs"]), b["pairs"]

    # null control: cannot name a worse copy without invalidating the round
    for wn in ("1", "2"):
        b = score_with("1", "2", wn)
        assert b["status"] == "scored" and b["valid"] is False and b["needs_repeat"] is True, b
        assert b["tallies_qualified"] is False, b
        assert b["null_control"]["status"] == "disagree" and b["null_control"]["disagree"] == 1, b
        assert b["validity"]["null_status"] == "disagree" and "null control" in b["validity"]["reason"], b["validity"]
        dec = {p["pair"]: p["decoded"] for p in b["pairs"]}
        assert dec == {1: "cand_win", 2: "cand_win", 3: "disagree"}, dec
        assert b["tally_by_code"]["SMEAR"]["cand_win"] == 2, b["tally_by_code"]  # tallies still available
    with open(ab_dir / "scored.json", "r", encoding="utf-8") as f:
        doc = json.load(f)
    assert doc["bundles"][0]["valid"] is False and doc["bundles"][0]["needs_repeat"] is True

    # null left unanswered -> not validated, still needs repeat
    b = score_with("1", "2", "")
    assert b["valid"] is False and b["needs_repeat"] is True, b
    assert b["null_control"]["status"] == "unanswered" and b["tallies_qualified"] is False, b
    assert b["tally_by_code"]["SMEAR"]["cand_win"] == 2, b["tally_by_code"]

    # a newly generated bundle (answers_field declared) never silently interprets legacy 'preferred'
    try:
        score_with("1", "2", "same", field="preferred")
        raise AssertionError("legacy preferred accepted by a worse-field bundle")
    except ValueError as e:
        msg = str(e)
        assert "preferred" in msg and "worse" in msg and "bundle_1" in msg, msg
    # empty worse + empty legacy -> plain unanswered, no error
    b = score_with("1", "2", "same")
    assert b["valid"] is True

    # legacy key without answers_field (the two diverse rounds): 'preferred' values were stored, but
    # the owner's convention was always that the number names the WORSE stimulus -> same decode
    legacy = {k: v for k, v in key.items() if k != "answers_field"}
    write_key(legacy)
    b = score_with("1", "2", "same", field="preferred")
    dec = {p["pair"]: p["decoded"] for p in b["pairs"]}
    assert dec == {1: "cand_win", 2: "cand_win", 3: "agree"}, dec
    assert b["valid"] is True and b["answer_field"] == "preferred(legacy=worse)", b
    b = score_with("2", "1", "same", field="preferred")
    dec = {p["pair"]: p["decoded"] for p in b["pairs"]}
    assert dec == {1: "r3_win", 2: "r3_win", 3: "agree"}, dec
    b = score_with("1", "2", "1", field="preferred")     # legacy null naming a worse copy -> invalid
    assert b["valid"] is False and b["needs_repeat"] is True and b["null_control"]["status"] == "disagree", b
    # a legacy key also accepts an explicit 'worse' field (new field takes precedence)
    b = score_with("2", "1", "same", field="worse")
    dec = {p["pair"]: p["decoded"] for p in b["pairs"]}
    assert dec == {1: "r3_win", 2: "r3_win", 3: "agree"}, dec

    # no answers file -> no_answers, explicitly not valid
    write_key(key)
    (ab_dir / "answers_1.json").unlink()
    b = ab.score(run_dir, 1)["bundles"][0]
    assert b["status"] == "no_answers" and b["valid"] is False and b["tallies_qualified"] is False, b


def test_ab_bundle():
    d = _tmp("ab")
    run_dir = d / "run"
    (run_dir / "renders" / "base_r3").mkdir(parents=True, exist_ok=True)
    (run_dir / "renders" / "cand_test").mkdir(parents=True, exist_ok=True)
    cells = []
    for i, (item, pitch, tempo) in enumerate([("syn_clicks_250", 5.0, 0.8), ("syn_sine_1k", 0.0, 0.8)]):
        cid = "%s__p%+d__t%.2f" % (item, int(pitch), tempo)
        base_x = _st(0.2 * np.sin(2 * np.pi * 440 * _t(4.0)))
        cand_x = _st(0.05 * np.sin(2 * np.pi * 440 * _t(4.0)))
        wav.write_wav_f32(str(run_dir / "renders" / "base_r3" / (cid + ".wav")), SR, base_x)
        wav.write_wav_f32(str(run_dir / "renders" / "cand_test" / (cid + ".wav")), SR, cand_x)
        cells.append({
            "cell_id": cid, "item": item, "class": "synthetic.clicks" if i == 0 else "synthetic.sine",
            "pitch_st": pitch, "tempo": tempo,
            "systems": {
                "base_r3": {"skipped": [], "gates": [], "metrics": {"lag_ms": 0.0}},
                "cand_test": {"skipped": [], "gates": [], "metrics": {"lag_ms": 0.0}},
            },
            "flags": [{"code": "SMEAR", "system": "cand_test", "metric": "click_smear_ms", "cand": 9.0,
                       "base": 5.0, "d_worse": 4.0, "threshold": 2.0, "strength": 2.0, "severity": "flag"}],
            "deltas": {},
        })
    results = {"run_id": "20990101-000000_smoke_abcdef", "cells": cells, "systems": ["base_r3", "cand_test"]}
    out = ab.build_bundles(run_dir, results, max_pairs=8, seed="deadbeefcafe")
    assert len(out) == 1, out
    bdir = run_dir / "ab" / "bundle_1"
    for fn in ("bundle.json", "index.html", "instructions.txt"):
        assert (bdir / fn).is_file(), fn
    assert (run_dir / "ab" / "key_1.json").is_file() and (run_dir / "ab" / "answers_1.json").is_file()
    # blind: no system name anywhere in the bundle directory or filenames
    for p in bdir.rglob("*"):
        assert "cand_test" not in p.name and "base_r3" not in p.name
        if p.is_file():
            raw = p.read_bytes()
            assert b"cand_test" not in raw and b"base_r3" not in raw, p.name
    instr = (bdir / "instructions.txt").read_text(encoding="utf-8")
    assert "python -m http.server 8767 --bind 127.0.0.1 --directory" in instr, instr
    assert "/ab/bundle_<k>/index.html" in instr and "http://127.0.0.1:8767" in instr, instr
    assert "http://127.0.0.1:8767/ab/bundle_1/index.html" in instr and "file://" in instr, instr
    ih = (bdir / "index.html").read_text(encoding="utf-8")
    assert "No external scripts or network" in ih and "No scripts, no network" not in ih, ih
    assert "http://127.0.0.1:8767" in ih, ih
    with open(bdir / "bundle.json", "r", encoding="utf-8") as f:
        bdoc = json.load(f)
    with open(run_dir / "ab" / "key_1.json", "r", encoding="utf-8") as f:
        key = json.load(f)
    assert len(bdoc["pairs"]) == 3 and len(key["pairs"]) == 3
    # answers schema: new bundles declare and use 'worse' (the WORSE stimulus), never 'preferred'
    assert key.get("answers_field") == "worse", key.keys()
    tpl = json.loads((run_dir / "ab" / "answers_1.json").read_text(encoding="utf-8"))
    assert tpl["ratings"] and all("worse" in r and "preferred" not in r for r in tpl["ratings"]), tpl
    assert "WORSE" in instr and '"worse"' in instr and '"preferred"' not in instr, instr
    assert "sounds WORSE" in ih and '"worse"' in ih.replace("&quot;", '"'), ih
    assert "&quot;preferred&quot;" not in ih and '"preferred"' not in ih, ih
    _check_listening_html(ih, len(bdoc["pairs"]) * 2)
    nulls = [p for p in key["pairs"] if p["is_null_control"]]
    assert len(nulls) == 1, key["pairs"]
    import re
    for p in bdoc["pairs"]:
        assert len(p["stimuli"]) == 2
        for st in p["stimuli"]:
            assert re.match(r"^\d{2}_[0-9a-f]{8}\.wav$", st["file"]), st
            assert (bdir / st["file"]).is_file()
            # listening export: canonical PCM16 stereo WAV, browser-playable nonzero duration
            wr = wav.read_wav(str(bdir / st["file"]))
            assert wr["format_tag"] == 1 and wr["bits"] == 16, (st["file"], wr["format_tag"], wr["bits"])
            assert wr["rate"] == SR and wr["channels"] == 2, st["file"]
            assert wr["frames"] > SR // 2, (st["file"], wr["frames"])  # > 0.5 s, never 0 s
            ex = p["excerpt"]
            assert abs(wr["frames"] - int(round((ex["end_s"] - ex["start_s"]) * SR))) <= 1, (wr["frames"], ex)
            assert os.path.getsize(bdir / st["file"]) == 44 + wr["frames"] * 4
    for kp in key["pairs"]:
        for st in kp["stimuli"]:
            if st["loudness_match"] == "ok":
                assert abs(st["lufs_after"] + 23.0) <= 0.5, st
            assert st["tp_after"] is None or st["tp_after"] <= -0.9, st
    # round-trip score with a filled answers file: answers name the WORSE stimulus, so marking the
    # base_r3 slot worse makes the candidate the win
    ans = {"bundle": "bundle_1", "rater": "owner", "ratings": []}
    for kp in key["pairs"]:
        if kp["is_null_control"]:
            worse = "same"
        elif kp["pair"] == 1:
            worse = next(s["slot"] for s in kp["stimuli"] if s["system"] == "base_r3")
        else:
            worse = "same"
        ans["ratings"].append({"pair": kp["pair"], "worse": worse, "confidence": "high", "note": ""})
    with open(run_dir / "ab" / "answers_1.json", "w", encoding="utf-8", newline="\n") as f:
        json.dump(ans, f, indent=1)
    scored = ab.score(run_dir, 1)
    assert (run_dir / "ab" / "scored.json").is_file()
    b = scored["bundles"][0]
    assert b["status"] == "scored" and b["null_control"]["agreement_rate"] == 1.0, b
    decoded = {p["pair"]: p["decoded"] for p in b["pairs"]}
    assert decoded[1] == "cand_win" and decoded[2] == "same", decoded
    assert b["tally_by_code"]["SMEAR"]["cand_win"] == 1 and b["tally_by_code"]["SMEAR"]["same"] == 1, b
    # no answers -> graceful
    (run_dir / "ab" / "answers_1.json").unlink()
    sc2 = ab.score(run_dir, 1)
    assert sc2["bundles"][0]["status"] == "no_answers"


def test_ab_include_items():
    d = _tmp("ab_include")
    run_dir = d / "run"
    (run_dir / "renders" / "base_r3").mkdir(parents=True, exist_ok=True)
    (run_dir / "renders" / "cand_test").mkdir(parents=True, exist_ok=True)
    specs = [
        ("mus_local_again", 0.0, 1.0, True),     # flagged
        ("mus_local_again", 0.0, 0.8, False),    # unflagged -> forced by --include-items
        ("syn_clicks_250", 5.0, 0.8, True),      # flagged
        ("syn_clicks_250", 5.0, 1.0, False),     # unflagged, other item -> not bundled
    ]
    cells = []
    for item, pitch, tempo, flagged in specs:
        cid = "%s__p%+d__t%.2f" % (item, int(pitch), tempo)
        base_x = _st(0.2 * np.sin(2 * np.pi * 440 * _t(3.0)))
        cand_x = _st(0.08 * np.sin(2 * np.pi * 440 * _t(3.0)))
        wav.write_wav_f32(str(run_dir / "renders" / "base_r3" / (cid + ".wav")), SR, base_x)
        wav.write_wav_f32(str(run_dir / "renders" / "cand_test" / (cid + ".wav")), SR, cand_x)
        cell = {
            "cell_id": cid, "item": item,
            "class": "music.polyphonic" if item.startswith("mus") else "synthetic.clicks",
            "pitch_st": pitch, "tempo": tempo,
            "systems": {
                "base_r3": {"skipped": [], "gates": [], "metrics": {"lag_ms": 0.0}},
                "cand_test": {"skipped": [], "gates": [], "metrics": {"lag_ms": 0.0}},
            },
            "flags": [], "deltas": {},
        }
        if flagged:
            cell["flags"] = [{"code": "DISC", "system": "cand_test", "metric": "disc_events", "cand": 5.0,
                              "base": 1.0, "d_worse": 4.0, "threshold": 1.0, "strength": 4.0, "severity": "flag"}]
        cells.append(cell)
    results = {"run_id": "20990101-000000_iter_abcdef", "cells": cells, "systems": ["base_r3", "cand_test"]}

    def pairs_of(k):
        with open(run_dir / "ab" / ("key_%d.json" % k), "r", encoding="utf-8") as f:
            return json.load(f)["pairs"]

    # default: only flagged cells are bundled (2 flagged + 1 null control)
    out0 = ab.build_bundles(run_dir, results, max_pairs=8, seed="aabbccddeeff")
    assert len(out0) == 1 and out0[0]["n_pairs"] == 3, out0
    k0 = pairs_of(1)
    assert sum(1 for p in k0 if p["is_null_control"]) == 1
    real0 = [(p["cell_id"], p["candidate_system"]) for p in k0 if not p["is_null_control"]]
    assert len(real0) == 2 and len(set(real0)) == 2, real0

    # include_items forces the unflagged cell of the matching item; no duplicates; null control kept
    out1 = ab.build_bundles(run_dir, results, max_pairs=8, seed="aabbccddeeff",
                            include_items=["mus_local_again"])
    assert len(out1) == 1 and out1[0]["n_pairs"] == 4, out1
    k1 = pairs_of(1)
    assert sum(1 for p in k1 if p["is_null_control"]) == 1, k1
    real1 = [(p["cell_id"], p["candidate_system"]) for p in k1 if not p["is_null_control"]]
    assert len(real1) == len(set(real1)) == 3, real1
    cells_in = {c for c, _ in real1}
    assert "mus_local_again__p+0__t0.80" in cells_in and "syn_clicks_250__p+5__t1.00" not in cells_in, real1
    by_cell = {p["cell_id"]: p for p in k1 if not p["is_null_control"]}
    forced = by_cell["mus_local_again__p+0__t0.80"]
    assert forced["owner_listen_forced"] is True
    assert [t["code"] for t in forced["triggering_flags"]] == ["OWNER_LISTEN"], forced["triggering_flags"]
    flagged_pair = by_cell["mus_local_again__p+0__t1.00"]
    assert flagged_pair["owner_listen_forced"] is False
    assert [t["code"] for t in flagged_pair["triggering_flags"]] == ["DISC"], flagged_pair["triggering_flags"]
    bdir = run_dir / "ab" / "bundle_1"
    for p in bdir.rglob("*"):
        if p.is_file():
            raw = p.read_bytes()
            assert b"cand_test" not in raw and b"base_r3" not in raw, p.name
    for wf in sorted(bdir.glob("*.wav")):
        wr = wav.read_wav(str(wf))
        assert wr["format_tag"] == 1 and wr["bits"] == 16 and wr["rate"] == SR and wr["channels"] == 2, wf.name
        assert wr["frames"] > SR // 2, (wf.name, wr["frames"])
    _check_listening_html((bdir / "index.html").read_text(encoding="utf-8"), 4 * 2)
    for st in forced["stimuli"]:
        assert st["loudness_match"] == "ok" and abs(st["lufs_after"] + 23.0) <= 0.5, st
    # scoring tallies the forced pair under OWNER_LISTEN (answers name the WORSE stimulus)
    ans = {"bundle": "bundle_1", "rater": "owner", "ratings": []}
    for p in k1:
        if p["is_null_control"]:
            worse = "same"
        elif p["cell_id"] == "mus_local_again__p+0__t0.80":
            worse = next(s["slot"] for s in p["stimuli"] if s["system"] == "base_r3")
        else:
            worse = "same"
        ans["ratings"].append({"pair": p["pair"], "worse": worse, "confidence": "high", "note": ""})
    with open(run_dir / "ab" / "answers_1.json", "w", encoding="utf-8", newline="\n") as f:
        json.dump(ans, f, indent=1)
    b = ab.score(run_dir, 1)["bundles"][0]
    assert b["null_control"]["agreement_rate"] == 1.0, b
    assert b["tally_by_code"]["OWNER_LISTEN"]["cand_win"] == 1, b["tally_by_code"]
    assert b["tally_by_code"]["DISC"]["same"] == 2, b["tally_by_code"]
    # unknown include ids are ignored; max_pairs still puts one null control in every bundle
    out2 = ab.build_bundles(run_dir, results, max_pairs=2, seed="aabbccddeeff",
                            include_items=["mus_local_again", "no_such_item"])
    assert len(out2) == 2, out2
    for k in (1, 2):
        kp = pairs_of(k)
        assert sum(1 for p in kp if p["is_null_control"]) == 1, (k, kp)
    allreal = [(p["cell_id"], p["candidate_system"])
               for k in (1, 2) for p in pairs_of(k) if not p["is_null_control"]]
    assert len(allreal) == 3 and len(set(allreal)) == 3, allreal


def test_ab_balanced_order():
    # unit: balanced, shuffled, deterministic slot-order bits
    for n in range(0, 10):
        seqs = []
        for si in range(24):
            seed = "%012x" % (0x100000 + si * 7919)
            b1 = ab.balanced_order_bits(seed, "bundle_1", n)
            assert b1 == ab.balanced_order_bits(seed, "bundle_1", n), (seed, n)
            assert len(b1) == n and set(b1) <= {0, 1}, (seed, n, b1)
            assert sum(b1) == n - n // 2, (seed, n, b1)        # ones=ceil(n/2), zeros=floor(n/2)
            if n >= 2:
                assert 0 < sum(b1) < n, (seed, n, b1)          # both systems get slot 1
            seqs.append(tuple(b1))
        if n >= 4:
            # a parity rule makes every sequence alternate; the shuffle has adjacent equal bits
            assert any(s[i] == s[i + 1] for s in seqs for i in range(n - 1)), (n, seqs)
            # slot is not a deterministic function of index: many distinct permutations per size
            min_distinct = 6 if n == 4 else (8 if n == 5 else 12)
            assert len(set(seqs)) >= min_distinct, (n, len(set(seqs)))
    # bundle name changes the permutation; the first pair's slot is not fixed across seeds
    assert len({tuple(ab.balanced_order_bits("0000000000aa", "bundle_%d" % k, 8)) for k in range(1, 6)}) > 1
    assert {ab.balanced_order_bits("%012x" % (0x200000 + si), "bundle_1", 6)[0] for si in range(32)} == {0, 1}
    assert {ab._null_order_bit("%012x" % (0x400000 + si), "bundle_1", 9) for si in range(32)} == {0, 1}

    # end-to-end: keys, slots and audio agree; balance holds for several seeds and bundle sizes
    d = _tmp("ab_balanced")
    run_dir = d / "run"
    exp_dir = d / "expect"
    exp_dir.mkdir(parents=True, exist_ok=True)
    (run_dir / "renders" / "base_r3").mkdir(parents=True, exist_ok=True)
    (run_dir / "renders" / "cand_test").mkdir(parents=True, exist_ok=True)
    n_cells = 7   # odd count: a bundle may differ by 1, never more
    cells = []
    for i in range(n_cells):
        cid = "syn_sine_1k__p%+d__t0.80" % i
        base_x = _st(0.2 * np.sin(2 * np.pi * 440 * _t(2.0)))
        cand_x = _st(0.08 * np.sin(2 * np.pi * 660 * _t(2.0)))
        wav.write_wav_f32(str(run_dir / "renders" / "base_r3" / (cid + ".wav")), SR, base_x)
        wav.write_wav_f32(str(run_dir / "renders" / "cand_test" / (cid + ".wav")), SR, cand_x)
        cells.append({
            "cell_id": cid, "item": "syn_sine_1k", "class": "synthetic.sine",
            "pitch_st": float(i), "tempo": 0.8,
            "systems": {
                "base_r3": {"skipped": [], "gates": [], "metrics": {"lag_ms": 0.0}},
                "cand_test": {"skipped": [], "gates": [], "metrics": {"lag_ms": 0.0}},
            },
            "flags": [{"code": "SMEAR", "system": "cand_test", "metric": "click_smear_ms", "cand": 9.0,
                       "base": 5.0, "d_worse": 4.0, "threshold": 2.0, "strength": 2.0, "severity": "flag"}],
            "deltas": {},
        })
    results = {"run_id": "20990101-000000_iter_abcdef", "cells": cells, "systems": ["base_r3", "cand_test"]}
    pcm_cache = {}

    def expected_pcm(cell_id, sysname):
        key = (cell_id, sysname)
        if key not in pcm_cache:
            x = wav.read_wav(str(run_dir / "renders" / sysname / (cell_id + ".wav")))["data"]
            y, _info = ab._match_loudness(x)   # 2 s renders: the whole render is the excerpt, lag 0
            tmp = exp_dir / ("%s_%s.wav" % (cell_id.replace("+", "p"), sysname))
            wav.write_wav_pcm16(str(tmp), SR, y)
            pcm_cache[key] = tmp.read_bytes()
        return pcm_cache[key]

    def check_bundle(bundle_no, n_real):
        bdir = run_dir / "ab" / ("bundle_%d" % bundle_no)
        keyd = json.loads((run_dir / "ab" / ("key_%d.json" % bundle_no)).read_text(encoding="utf-8"))
        bdoc = json.loads((bdir / "bundle.json").read_text(encoding="utf-8"))
        assert len(keyd["pairs"]) == len(bdoc["pairs"]) == n_real + 1, (bundle_no, n_real)
        real = [p for p in keyd["pairs"] if not p["is_null_control"]]
        assert len(real) == n_real, (bundle_no, len(real))
        cand_slot1 = sum(1 for p in real if next(s["slot"] for s in p["stimuli"] if s["system"] == "cand_test") == "1")
        base_slot1 = n_real - cand_slot1
        assert abs(cand_slot1 - base_slot1) <= 1, (bundle_no, cand_slot1, base_slot1)
        if n_real % 2 == 0:
            assert cand_slot1 == base_slot1, (bundle_no, cand_slot1, base_slot1)
        if n_real >= 2:
            assert cand_slot1 >= 1 and base_slot1 >= 1, (bundle_no, cand_slot1, base_slot1)
        for kp in keyd["pairs"]:
            assert len(kp["stimuli"]) == 2
            by_slot = {s["slot"]: s for s in kp["stimuli"]}
            assert set(by_slot) == {"1", "2"}, kp["stimuli"]
            if kp["is_null_control"]:
                assert by_slot["1"]["system"] == by_slot["2"]["system"] == "base_r3"
            else:
                assert {by_slot["1"]["system"], by_slot["2"]["system"]} == {"base_r3", "cand_test"}
            for s in kp["stimuli"]:
                # the audio in each slot is the PCM16 export of the render the key names for that slot
                assert (bdir / s["file"]).read_bytes() == expected_pcm(kp["cell_id"], s["system"]), \
                    (bundle_no, kp["pair"], s)
        return [next(s["slot"] for s in p["stimuli"] if s["system"] == "cand_test") for p in real]

    first_slot_across_seeds = set()
    for si in range(12):
        seed = "%012x" % (0x300000 + si * 131)
        out = ab.build_bundles(run_dir, results, max_pairs=8, seed=seed)
        assert len(out) == 1 and out[0]["n_pairs"] == n_cells + 1, out
        first_slot_across_seeds.add(check_bundle(1, n_cells)[0])
    assert first_slot_across_seeds == {"1", "2"}, first_slot_across_seeds

    # regeneration with the same seed reproduces every byte (keys, bundle docs and audio)
    seed = "0f0e0d0c0b0a"
    ab_root = run_dir / "ab"

    def snapshot():
        ab.build_bundles(run_dir, results, max_pairs=8, seed=seed)
        return {p.relative_to(ab_root).as_posix(): p.read_bytes()
                for p in sorted(ab_root.rglob("*")) if p.is_file()}

    snap = snapshot()
    again = snapshot()
    assert snap == again, sorted(set(snap) ^ set(again))
    key_before = json.loads(snap["key_1.json"].decode("utf-8"))
    ab.build_bundles(run_dir, results, max_pairs=8, seed="ffffffffffff")
    key_other = json.loads((ab_root / "key_1.json").read_text(encoding="utf-8"))
    assert key_before != key_other

    # smaller bundles balance each chunk on its own (7 real pairs -> 3 + 3 + 1)
    out = ab.build_bundles(run_dir, results, max_pairs=3, seed="a1b2c3d4e5f6")
    assert [b["n_pairs"] for b in out] == [4, 4, 2], out
    for k, n_real in enumerate((3, 3, 1), start=1):
        check_bundle(k, n_real)

    # a missing render drops its pair before the balance is drawn: 7 - 1 = 6 real pairs, still 3/3
    (run_dir / "renders" / "cand_test" / (cells[3]["cell_id"] + ".wav")).unlink()
    out = ab.build_bundles(run_dir, results, max_pairs=8, seed="123456789abc")
    assert len(out) == 1 and out[0]["n_pairs"] == 7, out
    check_bundle(1, 6)


def test_ab_cells():
    d = _tmp("ab_cells")
    run_dir = d / "run"
    exp_dir = d / "expect"
    exp_dir.mkdir(parents=True, exist_ok=True)
    for sysname in ("base_r3", "cand_test"):
        (run_dir / "renders" / sysname).mkdir(parents=True, exist_ok=True)
    # p0 flagged (listed), p1 unflagged (listed), p2 flagged (NOT listed), p3 unflagged (listed twice),
    # p4 unflagged but gated (listed -> invalid, no pair), p5 unflagged (listed)
    specs = [
        ("p0", True, False),
        ("p1", False, False),
        ("p2", True, False),
        ("p3", False, False),
        ("p4", False, True),
        ("p5", False, False),
    ]
    cells = []
    for i, (_, flagged, gated) in enumerate(specs):
        cid = "syn_sine_1k__p+%d__t0.80" % i
        base_x = _st(0.2 * np.sin(2 * np.pi * 440 * _t(2.0)))
        cand_x = _st(0.08 * np.sin(2 * np.pi * 660 * _t(2.0)))
        wav.write_wav_f32(str(run_dir / "renders" / "base_r3" / (cid + ".wav")), SR, base_x)
        wav.write_wav_f32(str(run_dir / "renders" / "cand_test" / (cid + ".wav")), SR, cand_x)
        cells.append({
            "cell_id": cid, "item": "syn_sine_1k", "class": "synthetic.sine",
            "pitch_st": float(i), "tempo": 0.8,
            "systems": {
                "base_r3": {"skipped": [], "gates": [], "metrics": {"lag_ms": 0.0}},
                "cand_test": {"skipped": [], "gates": ["G_CLIP"] if gated else [], "metrics": {"lag_ms": 0.0}},
            },
            "flags": ([{"code": "SMEAR", "system": "cand_test", "metric": "click_smear_ms", "cand": 9.0,
                        "base": 5.0, "d_worse": 4.0, "threshold": 2.0, "strength": 2.0, "severity": "flag"}]
                      if flagged else []),
            "deltas": {},
        })
    results = {"run_id": "20990101-000000_iter_abcdef", "cells": cells, "systems": ["base_r3", "cand_test"]}
    C = lambda i: "syn_sine_1k__p+%d__t0.80" % i

    def read_key():
        return json.loads((run_dir / "ab" / "key_1.json").read_text(encoding="utf-8"))

    # baseline: without --cells both flagged cells (p0, p2) are bundled and unflagged ones are not
    ab.build_bundles(run_dir, results, max_pairs=8, seed="111122223333")
    default_cells = {p["cell_id"] for p in read_key()["pairs"] if not p["is_null_control"]}
    assert default_cells == {C(0), C(2)}, default_cells

    pcm_cache = {}

    def expected_pcm(cell_id, sysname):
        key = (cell_id, sysname)
        if key not in pcm_cache:
            x = wav.read_wav(str(run_dir / "renders" / sysname / (cell_id + ".wav")))["data"]
            y, _info = ab._match_loudness(x)
            tmp = exp_dir / ("%s_%s.wav" % (cell_id.replace("+", "p"), sysname))
            wav.write_wav_pcm16(str(tmp), SR, y)
            pcm_cache[key] = tmp.read_bytes()
        return pcm_cache[key]

    listed = [C(0), C(1), C(3), C(3), C(4), C(5), C(0)]   # duplicates; p2 flagged but unlisted; p4 gated
    out = ab.build_bundles(run_dir, results, max_pairs=8, seed="111122223333", cells=listed)
    assert len(out) == 1 and out[0]["n_pairs"] == 5, out        # p0, p1, p3, p5 + one null control
    key = read_key()
    real = [p for p in key["pairs"] if not p["is_null_control"]]
    nulls = [p for p in key["pairs"] if p["is_null_control"]]
    assert len(real) == 4 and len(nulls) == 1, key["pairs"]
    by_cell = {p["cell_id"]: p for p in real}
    assert set(by_cell) == {C(0), C(1), C(3), C(5)}, sorted(by_cell)
    assert C(2) not in by_cell and C(4) not in by_cell               # unlisted flagged / gated dropped
    assert by_cell[C(0)]["owner_listen_forced"] is False             # flagged pair keeps its flags
    assert [t["code"] for t in by_cell[C(0)]["triggering_flags"]] == ["SMEAR"]
    assert by_cell[C(0)]["candidate_system"] == "cand_test"
    for i in (1, 3, 5):                                              # unflagged -> forced OWNER_LISTEN
        p = by_cell[C(i)]
        assert p["owner_listen_forced"] is True, p
        assert [t["code"] for t in p["triggering_flags"]] == ["OWNER_LISTEN"], p["triggering_flags"]
        assert p["candidate_system"] == "cand_test"
    bdir = run_dir / "ab" / "bundle_1"
    nb = {s["slot"]: s for s in nulls[0]["stimuli"]}
    assert nb["1"]["system"] == nb["2"]["system"] == "base_r3" and set(nb) == {"1", "2"}
    assert (bdir / nb["1"]["file"]).read_bytes() == (bdir / nb["2"]["file"]).read_bytes()
    for kp in key["pairs"]:
        for s in kp["stimuli"]:
            # audio vs key: each slot holds the PCM16 export of the render named for that slot
            assert (bdir / s["file"]).read_bytes() == expected_pcm(kp["cell_id"], s["system"]), (kp["pair"], s)
        syss = [s["system"] for s in kp["stimuli"]]
        assert len(set(syss)) == (1 if kp["is_null_control"] else 2), syss

    # unknown ids fail loudly with the available names and write nothing
    try:
        ab.build_bundles(run_dir, results, max_pairs=8, seed="111122223333", cells=[C(0), "syn_sine_1k__p+99__t0.80"])
        raise AssertionError("unknown cell accepted")
    except ValueError as e:
        msg = str(e)
        assert "syn_sine_1k__p+99__t0.80" in msg, msg
        assert all(C(i) in msg for i in range(6)), msg              # available names listed
    assert read_key() == key                                        # failed selection never touched the key
    # --cells and --include-items are mutually exclusive
    try:
        ab.build_bundles(run_dir, results, max_pairs=8, seed="111122223333", cells=[C(0)], include_items=["syn_sine_1k"])
        raise AssertionError("cells + include_items accepted")
    except ValueError as e:
        assert "mutually exclusive" in str(e), e

    # balanced slots over seeds: 4 real pairs -> exact 2/2, both slot arrangements occur
    first_slots = set()
    for si in range(12):
        seed = "%012x" % (0x500000 + si * 97)
        out = ab.build_bundles(run_dir, results, max_pairs=8, seed=seed, cells=listed)
        assert len(out) == 1 and out[0]["n_pairs"] == 5, out
        kp = read_key()
        real = [p for p in kp["pairs"] if not p["is_null_control"]]
        assert len(real) == 4 and len([p for p in kp["pairs"] if p["is_null_control"]]) == 1
        cand_slot1 = sum(1 for p in real
                         if next(s["slot"] for s in p["stimuli"] if s["system"] == "cand_test") == "1")
        assert cand_slot1 == 2, (seed, cand_slot1)                   # even count: exact balance
        first_slots.add(next(s["slot"] for s in real[0]["stimuli"] if s["system"] == "cand_test"))
    assert first_slots == {"1", "2"}, first_slots


def test_report_and_csv():
    results = {
        "schema_version": 1, "run_id": "20990101-000000_smoke_abcdef",
        "created_utc": "2099-01-01T00:00:00Z", "profile": "smoke",
        "exe": {"path": "x.exe", "sha256": "0" * 64, "mtime_utc": "2099-01-01T00:00:00Z"},
        "host": {"cpu": "test", "cores": 4, "ram_mb": 1024, "os": "test", "python": "3", "numpy": "n", "scipy": "s"},
        "thresholds": {"version": "v0-provisional", "provisional": True,
                       "rules": {"SMEAR": {"metric": "click_smear_ms", "mode": "higher_worse", "rel_k": 0.25,
                                           "floor": 2.0, "description": "transient smear width"}}},
        "systems": ["base_r3", "cand_x"],
        "cells": [{
            "cell_id": "a__p+5__t0.80", "item": "a", "class": "synthetic.clicks", "pitch_st": 5.0, "tempo": 0.8,
            "systems": {
                "base_r3": {"render": {"rc": 0}, "metrics": {"click_smear_ms": 5.0, "len_ratio": 1.0},
                            "metric_notes": {}, "gates": [], "skipped": []},
                "cand_x": {"render": {"rc": 0}, "metrics": {"click_smear_ms": 9.0, "len_ratio": 1.0},
                           "metric_notes": {"f0_cents": "no ground truth"}, "gates": [], "skipped": []},
            },
            "deltas": {"cand_x": {"click_smear_ms": {"cand": 9.0, "base": 5.0, "d_worse": 4.0, "threshold": 2.0}}},
            "flags": [{"code": "SMEAR", "system": "cand_x", "metric": "click_smear_ms", "cand": 9.0, "base": 5.0,
                       "d_worse": 4.0, "threshold": 2.0, "strength": 2.0, "severity": "flag"}],
        }],
        "summary": {"renders": 2, "fails": 0, "flagged_cells": 1, "flags_by_code": {"SMEAR": 1}},
        "hashes": {"manifest": "m", "systems": "s", "matrix": "x", "thresholds": "t"},
    }
    d = _tmp("report")
    report.write_all(d, results)
    html = (d / "report.html").read_text(encoding="utf-8")
    assert "Diagnostics only" in html and "SMEAR" in html and "cand_x" in html
    assert "<script" not in html.lower() and "http://" not in html and "https://" not in html
    rows = list(__import__("csv").DictReader((d / "summary.csv").open(encoding="utf-8")))
    assert len(rows) == 2 and rows[0]["cell_id"] == "a__p+5__t0.80"
    frows = list(__import__("csv").DictReader((d / "flags.csv").open(encoding="utf-8")))
    assert len(frows) == 1 and frows[0]["code"] == "SMEAR"
    # determinism: writing twice yields identical bytes
    b1 = (d / "results.json").read_bytes(), (d / "summary.csv").read_bytes()
    report.write_all(d, results)
    b2 = (d / "results.json").read_bytes(), (d / "summary.csv").read_bytes()
    assert b1 == b2
    # no composite score anywhere in results
    low = json.dumps(results).lower()
    assert '"score"' not in low and '"grade"' not in low


def test_diverse_discovery():
    d = _tmp("diverse_discover")
    for rel in ("z.MP3", "a.m4b", "b.flac", "c.WAV", "notes.txt", "cover.jpg", "sub/inner.mp3"):
        p = d / rel
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_bytes(b"")
    got = [p.relative_to(d).as_posix() for p in diverse.discover(d)]
    assert got == ["a.m4b", "b.flac", "c.WAV", "sub/inner.mp3", "z.MP3"], got
    # deterministic across repeated calls
    assert got == [p.relative_to(d).as_posix() for p in diverse.discover(d)]
    empty = _tmp("diverse_discover_empty")
    (empty / "readme.txt").write_bytes(b"")
    try:
        diverse.discover(empty)
        raise AssertionError("empty dir should raise ValueError")
    except ValueError:
        pass
    try:
        diverse.discover(d / "missing")
        raise AssertionError("missing dir should raise FileNotFoundError")
    except FileNotFoundError:
        pass


def test_diverse_classify():
    samples = {
        "03 Astrid Lindgren - Madita - Kapitel 3.mp3": "speech.audiobook",
        "Age of Legend\uA789 Book Four - 12 - Chapter 11.m4b": "speech.audiobook",
        "Alastair Reynolds - Absolution Gap - 05 of 56.mp3": "speech.audiobook",
        "Atmo_Marienplatz_Fashing_03_99.flac": "noise.ambience",
        "Alphabeat - Fascination (Alphabeat vs. FrankMusik).mp3": "music.electronic",
        "America - The Last Unicorn - That's All I've Got To Say.mp3": "music.acoustic",
        "Annie Lennox - Bare - A Thousand Beautiful Things.mp3": "music.vocal",
        "Bruno Mars - 24K Magic - 24K Magic.mp3": "music.polyphonic",
        "capsule - Sugarless Girl (Digital Version) - Starry Sky.mp3": "music.electronic",
        "Edward Shearmur - K-Pax (OST) - Grand Central.mp3": "music.orchestral",
        "Frou Frou - Details - Flicks.mp3": "music.electronic",
        "Herbie Hancock - Perfect Machine - Chemical Residue.mp3": "music.polyphonic",
        "Jochen Distelmeyer - Heavy - Murmel.mp3": "music.acoustic",
        "LANY - I Loved You. - 4EVER!.mp3": "music.electronic",
        "Matt Lange - I Can\u2019t Forgive - This Is How It Is (Original Mix).mp3": "music.electronic",
        "Max Elto - Taped Rai EP - Citylights.mp3": "music.vocal",
        "Yi Sung Yol & Kim Won Il - Wonderful Days [Disc 1] - Sky.mp3": "music.vocal",
    }
    ids = []
    for name, cls in samples.items():
        r = diverse.classify(name)
        assert r["class"] == cls, (name, r)
        ids.append(r["id"])
        assert r["reason"], name
    assert len(set(ids)) == len(samples)
    assert all(i.startswith("div_") for i in ids)
    assert {diverse.classify(n)["class"] for n in samples} == {
        "speech.audiobook", "noise.ambience", "music.vocal", "music.acoustic",
        "music.orchestral", "music.electronic", "music.polyphonic"}
    assert len(diverse.CLASS_RULES) == len(samples)
    for bad in ("unknown track.mp3", "03 Astrid Lindgren - Madita - Age of Legend.mp3"):
        try:
            diverse.classify(bad)
            raise AssertionError("should reject %r" % bad)
        except ValueError:
            pass


def test_diverse_window():
    # candidate windows are duration-relative, ms-rounded, sorted, inside the file
    w = diverse.candidate_windows(120.0, 12.0, 4.0, (0.5, 0.1, 0.9))
    assert w == [10.8, 54.0, 97.2], w
    assert diverse.candidate_windows(12.0, 12.0, 4.0, (0.05, 0.9)) == [0.0]
    try:
        diverse.candidate_windows(8.0, 12.0, 4.0)
        raise AssertionError("short duration should raise")
    except ValueError:
        pass
    # loudest candidate wins; silence elsewhere
    dur, target = 60.0, 28.8
    sig = lambda s: (_sine(440, 4.0, 0.5, 8000) if abs(s - target) < 1e-6 else np.zeros(int(4.0 * 8000)))
    start, evals = diverse.choose_window(dur, sig, 12.0, 4.0, (0.05, 0.2, 0.4, 0.6, 0.8, 0.9))
    assert start == target, (start, target)
    assert len(evals) == 6 and all("start_s" in e and "score" in e for e in evals)
    # onset evidence: gated bursts beat a steady sine after RMS matching
    t = np.arange(int(4.0 * 8000)) / 8000.0
    steady = 0.25 * np.sin(2.0 * np.pi * 440.0 * t)
    bursts = steady * (np.sin(2.0 * np.pi * 4.0 * t) > 0.0)
    bursts *= float(np.sqrt(np.mean(steady ** 2)) / np.sqrt(np.mean(bursts ** 2)))
    e_steady = diverse.activity_evidence(steady)
    e_bursts = diverse.activity_evidence(bursts)
    assert abs(e_steady["rms"] - e_bursts["rms"]) < 1e-4
    assert e_bursts["flux"] > e_steady["flux"] + 0.01, (e_steady, e_bursts)
    assert e_bursts["score"] > e_steady["score"]
    # ties pick the earliest candidate; all-silence sources fail loudly
    flat = lambda s: _sine(440, 4.0, 0.2, 8000)
    assert diverse.choose_window(60.0, flat, 12.0, 4.0, (0.8, 0.2))[0] == 9.6
    try:
        diverse.choose_window(60.0, lambda s: np.zeros(32000), 12.0, 4.0, (0.1, 0.5))
        raise AssertionError("silent source should raise")
    except ValueError:
        pass


def test_diverse_gain():
    d = _tmp("diverse_gain")
    t = _t(0.5)
    for name, amp in (("quiet", 0.1), ("normalized", 0.5), ("hot", 1.8)):
        x = _st(amp * np.sin(2.0 * np.pi * 440.0 * t), 0.7 * amp * np.sin(2.0 * np.pi * 660.0 * t))
        y, gain_db, pre, post = diverse.apply_peak_gain(x, diverse.TARGET_PEAK)
        assert abs(pre - amp) < 1e-12, (name, pre)
        assert abs(gain_db - 20.0 * math.log10(0.5 / amp)) < 1e-9, (name, gain_db)
        assert abs(post - 0.5) < 1e-9 and float(np.max(np.abs(y))) <= 0.5 + 1e-12, name
        p = d / (name + ".wav")
        diverse.write_pcm16_wav(p, y)
        r = wav.read_wav(str(p))
        assert r["rate"] == 48000 and r["channels"] == 2 and r["format_tag"] == 1 and r["bits"] == 16
        assert r["frames"] == len(x), (name, r["frames"], len(x))
        peak = float(np.max(np.abs(r["data"])))
        assert abs(peak - 0.5) < 1e-6, (name, peak)
    # identity on an already 0.5-peak input, attenuation on a hot input that would clip PCM16
    assert abs(diverse.apply_peak_gain(_st(0.5 * np.sin(2.0 * np.pi * 440.0 * t)))[1]) < 1e-12
    hot = _st(1.8 * np.sin(2.0 * np.pi * 440.0 * t))
    _, g_hot, pre_hot, _ = diverse.apply_peak_gain(hot)
    assert pre_hot > 1.0 and g_hot < 0.0
    try:
        diverse.apply_peak_gain(np.zeros((100, 2)))
        raise AssertionError("silent input should raise")
    except ValueError:
        pass


TESTS = [
    ("wav_roundtrip", test_wav_roundtrip),
    ("alignment", test_alignment),
    ("click_metrics", test_click_metrics),
    ("periodic_click_alignment", test_periodic_click_alignment),
    ("pitch_thd", test_pitch_thd),
    ("harmonic", test_harmonic),
    ("tonal", test_tonal),
    ("stereo", test_stereo),
    ("loudness", test_loudness),
    ("defects", test_defects),
    ("clip_count_threshold", test_clip_count_threshold),
    ("dropout_gating", test_dropout_gating),
    ("sweep_disc_suppressed", test_sweep_disc_suppressed),
    ("formant", test_formant),
    ("flags", test_flags),
    ("sysreg", test_sysreg),
    ("ab_bundle", test_ab_bundle),
    ("ab_include_items", test_ab_include_items),
    ("ab_balanced_order", test_ab_balanced_order),
    ("ab_cells", test_ab_cells),
    ("ab_listening_state", test_ab_listening_state),
    ("score_null_validity", test_score_null_validity),
    ("report_csv", test_report_and_csv),
    ("diverse_discovery", test_diverse_discovery),
    ("diverse_classify", test_diverse_classify),
    ("diverse_window", test_diverse_window),
    ("diverse_gain", test_diverse_gain),
]


def run_all(verbose=False):
    passed = failed = 0
    lines = []
    for name, fn in TESTS:
        try:
            fn()
            passed += 1
            lines.append("PASS %s" % name)
        except Exception:  # noqa: BLE001 - report every failure
            failed += 1
            lines.append("FAIL %s" % name)
            if verbose:
                lines.append(traceback.format_exc())
    if ROOT.exists():
        shutil.rmtree(ROOT, ignore_errors=True)
    return passed, failed, lines


def main(argv=None):
    verbose = "-v" in (argv or sys.argv[1:])
    p, f, lines = run_all(verbose)
    for ln in lines:
        print(ln)
    print("selftest: %d passed, %d failed" % (p, f))
    return 0 if f == 0 else 1


if __name__ == "__main__":
    sys.exit(main())

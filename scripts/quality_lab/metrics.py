"""Diagnostic metric catalogue for the SoundApp quality lab (spec 05 section 8).

Every metric is a deterministic, named diagnostic computed on one render WAV
against the corpus source WAV and the system's declared semantics. No metric is
a quality verdict; all quality-adjacent logic lives in evaluate_flags (deltas
vs base_r3 only, no composite score).
"""
import math

import numpy as np
from scipy.signal import correlate as _sig_correlate
from scipy.signal import find_peaks, resample_poly, sosfilt

import wav

SR = 48000

METRIC_KEYS = [
    "len_ratio", "len_error_ms", "lag_ms", "lag_corr", "drift_ms_per_s",
    "f0_cents", "f0_mod_rms_cents", "f0_max_dev_cents", "octave_error_frac",
    "thdn_db", "spur_count", "spur_max_dbfs",
    "inharm_db", "src_inharm_db",
    "click_onset_err_median_ms", "click_onset_err_p95_ms", "click_smear_ms", "click_pre_smear_ms",
    "click_post_smear_ms", "click_echoes_median", "click_missed", "click_extra", "click_count_err",
    "onset_err_median_ms", "onset_err_p95_ms", "onset_recall", "extra_onset_rate",
    "am_rms_db", "phase_jitter_rad", "vert_coherence", "spectral_flux_median", "spectral_flux_p95",
    "noise_floor_db", "src_vert_coherence", "src_noise_floor_db",
    "lr_corr", "lr_corr_p05", "mono_loss_db", "ms_ratio_db", "lr_lag_samples",
    "src_lr_corr", "src_mono_loss_db", "src_ms_ratio_db",
    "formant_dist_db", "formant_centroid_err_st",
    "disc_events", "disc_max_dbfs", "dropout_events", "dropout_ms", "longest_dropout_ms",
    "lead_silence_ms", "tail_silence_ms", "edge_silence_ms", "clip_samples",
    "lufs_integrated", "true_peak_dbtp", "rms_dbfs", "rms_vs_src_db", "lufs_delta_src_db",
    "src_lufs_integrated", "src_rms_dbfs",
    "rtf_cpu", "rtf_wall", "css_out", "peak_rss_mb", "wall_s",
]

_INT_METRICS = {
    "spur_count", "click_missed", "click_extra", "click_echoes_median", "disc_events",
    "dropout_events", "clip_samples", "lr_lag_samples",
}
_TWO_DEC = ("_db", "_dbfs", "_ms", "_cents", "_ms_per_s", "_st")
_TWO_DEC_NAMES = {"lufs_integrated", "true_peak_dbtp", "rms_dbfs", "rms_vs_src_db",
                  "lufs_delta_src_db", "src_lufs_integrated", "src_rms_dbfs", "peak_rss_mb"}

# ITU-R BS.1770-4/-5 48 kHz K-weighting biquads (shelf then RLB high-pass).
# Coefficients verified against the standard's published 48 kHz table (see selftest:
# 1 kHz stereo sine at -23 dBFS peak reads -23.0 LUFS).
K_SOS = np.array([
    [1.53512485958697, -2.69169618940638, 1.19839281085285, 1.0, -1.69065929318241, 0.73248077421585],
    [1.0, -2.0, 1.0, 1.0, -1.99004745483398, 0.99007225036621],
])


def round_metric(name, v):
    if v is None:
        return None
    try:
        f = float(v)
    except (TypeError, ValueError):
        return v
    if not math.isfinite(f):
        return None
    if name in _INT_METRICS:
        return int(round(f))
    if name in _TWO_DEC_NAMES or name.endswith(_TWO_DEC):
        return round(f, 2)
    return round(f, 4)


def _r4(v):
    if v is None:
        return None
    v = float(v)
    return round(v, 4) if math.isfinite(v) else None


def _median(a):
    return float(np.median(a)) if len(a) else None


def _pct(a, q):
    return float(np.percentile(a, q)) if len(a) else None


def _db20(v, floor=1e-12):
    return 20.0 * math.log10(max(float(v), floor))


def _wrap(x):
    return (x + np.pi) % (2.0 * np.pi) - np.pi


# ---------------------------------------------------------------- pitch / purity

def _parabolic_peak(X, k, sr, nfft):
    y0 = math.log(float(X[k - 1]) + 1e-30)
    y1 = math.log(float(X[k]) + 1e-30)
    y2 = math.log(float(X[k + 1]) + 1e-30)
    den = y0 - 2.0 * y1 + y2
    delta = 0.5 * (y0 - y2) / den if abs(den) > 1e-20 else 0.0
    delta = max(-0.5, min(0.5, delta))
    return (k + delta) * sr / float(nfft)


def estimate_f0_global(seg, f0_exp, sr=SR):
    if len(seg) < 1024 or float(np.max(np.abs(seg))) < 1e-9:
        return None
    s = seg - seg.mean()
    wlen = len(s)
    nfft = 1 << int(math.ceil(math.log2(wlen * 4)))
    X = np.abs(np.fft.rfft(s * np.hanning(wlen), nfft))
    freqs = np.fft.rfftfreq(nfft, 1.0 / sr)
    band = np.where((freqs >= 0.97 * f0_exp) & (freqs <= 1.03 * f0_exp))[0]
    if len(band) < 3:
        return None
    k = int(band[int(np.argmax(X[band]))])
    if k <= 0 or k >= len(X) - 1:
        return None
    return _parabolic_peak(X, k, sr, nfft)


def f0_frame_track(seg, f0_exp, sr=SR, n_fft=16384, hop=4096):
    if len(seg) < n_fft:
        seg = np.pad(seg, (0, n_fft - len(seg)))
    if float(np.max(np.abs(seg))) < 1e-9:
        return np.zeros(0)
    win = np.hanning(n_fft)
    freqs = np.fft.rfftfreq(n_fft, 1.0 / sr)
    band = np.where((freqs >= 0.97 * f0_exp) & (freqs <= 1.03 * f0_exp))[0]
    if len(band) < 3:
        return np.zeros(0)
    starts = np.arange(0, len(seg) - n_fft + 1, hop)
    out = []
    for s in starts:
        X = np.abs(np.fft.rfft(seg[s:s + n_fft] * win))
        k = int(band[int(np.argmax(X[band]))])
        if 0 < k < len(X) - 1:
            out.append(_parabolic_peak(X, k, sr, n_fft))
        else:
            out.append(np.nan)
    return np.asarray(out, dtype=np.float64)


def pitch_metrics(seg, f0_exp, sr=SR):
    out = {}
    f_est = estimate_f0_global(seg, f0_exp, sr)
    if f_est is None:
        out["f0_cents"] = None
        return out, "no f0 peak in 0.97..1.03 * f0_exp"
    out["f0_cents"] = 1200.0 * math.log2(f_est / f0_exp)
    tr = f0_frame_track(seg, f0_exp, sr)
    good = tr[np.isfinite(tr) & (tr > 0)]
    if len(good) >= 3:
        f_med = float(np.median(good))
        c = 1200.0 * np.log2(good / f_med)
        out["f0_mod_rms_cents"] = float(np.sqrt(np.mean(c * c)))
        out["f0_max_dev_cents"] = float(np.max(np.abs(c)))
        out["octave_error_frac"] = float(np.mean(np.abs(1200.0 * np.log2(good / f0_exp)) > 600.0))
        return out, None
    return out, "f0 frame track too short"


def sine_purity(mono, sr=SR):
    """THD+N and spurious peaks, continuity with scripts/audiotest/analyze_wav.py."""
    n = len(mono)
    wlen = min(n // 3, 4 * sr)
    if wlen < 2048 or float(np.max(np.abs(mono))) < 1e-9:
        return None
    s = (n - wlen) // 2
    seg = mono[s:s + wlen]
    X = np.fft.rfft(seg * np.hanning(wlen))
    mag = np.abs(X)
    freqs = np.fft.rfftfreq(wlen, 1.0 / sr)
    if len(mag) < 4 or float(np.max(mag[1:])) <= 0.0:
        return None
    peak_i = int(np.argmax(mag[1:]) + 1)
    f_dom = float(freqs[peak_i])
    tol = max(0.005 * f_dom, 5.0 * sr / wlen)
    cluster = np.abs(freqs - f_dom) <= tol
    p_tot = float(np.sum(mag[1:] ** 2))
    p_sig = float(np.sum(mag[cluster] ** 2))
    if p_sig <= 0.0:
        return None
    thdn = 10.0 * math.log10(max(p_tot - p_sig, 1e-24) / p_sig)
    dbfs = 20.0 * np.log10(2.0 * mag / (wlen * 0.5) + 1e-15)
    peaks, _ = find_peaks(dbfs)
    band = (freqs >= 20.0) & (freqs <= 20000.0)
    spur = [int(i) for i in peaks if band[i] and dbfs[i] > -60.0 and not cluster[i]]
    return {
        "thdn_db": thdn,
        "spur_count": len(spur),
        "spur_max_dbfs": float(np.max(dbfs[spur])) if spur else None,
        "f_dom": f_dom,
    }


def inharmonic_db(seg, f0_exp, sr=SR):
    n_fft, hop = 32768, 16384
    if len(seg) < 1024 or float(np.max(np.abs(seg))) < 1e-9:
        return None
    if len(seg) < n_fft:
        seg = np.pad(seg, (0, n_fft - len(seg)))
    win = np.hanning(n_fft)
    starts = np.arange(0, len(seg) - n_fft + 1, hop)
    P = np.zeros(n_fft // 2 + 1)
    for s in starts:
        X = np.fft.rfft(seg[s:s + n_fft] * win)
        P += np.abs(X) ** 2
    P /= float(len(starts))
    freqs = np.fft.rfftfreq(n_fft, 1.0 / sr)
    df = sr / float(n_fft)
    H = int(math.floor(16000.0 / f0_exp))
    sig = np.zeros(len(P), dtype=bool)
    for h in range(1, H + 1):
        fc = h * f0_exp
        tol = max(0.005 * fc, 2.0 * df)
        sig |= np.abs(freqs - fc) <= tol
    band = (freqs >= 20.0) & (freqs <= 16000.0)
    p_sig = float(P[band & sig].sum())
    p_tot = float(P[band].sum())
    if p_tot <= 0.0 or p_sig <= 0.0:
        return None
    return 10.0 * math.log10(max(p_tot - p_sig, 1e-30) / p_sig)


# ---------------------------------------------------------------- clicks

def click_ground_truth_times(item):
    gt = item.get("ground_truth") or {}
    if gt.get("kind") != "clicks":
        return None
    dur = item["frames"] / float(item.get("sample_rate", SR))
    if gt.get("times_s"):
        return np.asarray(gt["times_s"], dtype=np.float64)
    period = float(gt.get("period_s", 0.25))
    first = float(gt.get("first_s", 0.0))
    out = []
    k = 0
    while k < 100000:
        t = first + k * period
        if t >= dur - 1e-9:
            break
        out.append(t)
        k += 1
    return np.asarray(out, dtype=np.float64)


def _click_half_spacings(ts, period_out, cap=0.100):
    if ts.size <= 1:
        return np.full(ts.size, min(0.5 * period_out, cap))
    h = np.full(ts.size, cap)
    d = np.diff(ts)
    half = 0.5 * d
    h[:-1] = np.minimum(h[:-1], half)
    h[1:] = np.minimum(h[1:], half)
    return np.minimum(h, cap)


def click_alignment(out_mono, item, dur_scale, sr=SR):
    """Robust lag/drift for ground-truth click trains from matched detected onsets.

    Periodic click trains make the envelope cross-correlation ambiguous: every multiple
    of the click period is an equally valid xcorr peak, so an arbitrary peak yields a
    false lag (e.g. 80 ms = 2 x 40 ms) and a false half-window drift. Instead each
    expected click time e_k = t_k * dur_scale is matched to the nearest significant
    1 ms-envelope peak within half a period; the onset crossing (same definition as
    click_metrics) gives residual r_k. Residuals are unwrapped with the click period
    and a robust linear fit gives lag (intercept at t=0) and drift (slope, ms/s).
    Returns None or dict(ok, lag_ms, drift_ms_per_s, spread_ms, matched, expected).
    """
    ts = click_ground_truth_times(item)
    if ts is None or ts.size == 0:
        return None
    gt = item["ground_truth"]
    period_out = float(gt.get("period_s", 0.25)) * dur_scale
    S = min(0.5 * period_out, 0.125)
    H = min(0.5 * period_out, 0.100)
    e = ts * dur_scale
    n = len(out_mono)
    T = n / float(sr)
    if n < sr // 100 or period_out <= 0.0:
        return None
    env, _starts = wav.frame_rms(out_mono * out_mono, sr, 1.0)
    if len(env) < 10 or float(env.max()) <= 1e-6:
        return None
    pk, _ = find_peaks(env, height=0.1 * float(env.max()), distance=2)
    if len(pk) == 0:
        return None
    pk_t = (pk + 0.5) / 1000.0
    expected_n = int(np.sum((e >= S) & (e <= T - S)))
    tt, rr = [], []
    for ek in e:
        if ek < S or ek > T - S:
            continue
        j = int(np.argmin(np.abs(pk_t - ek)))
        if abs(float(pk_t[j]) - ek) > S:
            continue
        tp = float(pk_t[j])
        a = max(0, int(round((tp - 0.020) * sr)))
        b = min(n, int(round((tp + 0.020) * sr)))
        peak_k = float(np.max(np.abs(out_mono[a:b]))) if b > a else 0.0
        if peak_k < 1e-4:
            continue
        j0 = max(0, int(math.floor((tp - H) * 1000.0)))
        j1 = min(len(env), int(math.ceil((tp + H) * 1000.0)) + 1)
        if j1 <= j0:
            continue
        w = env[j0:j1]
        ab = np.where(w >= 0.1 * peak_k)[0]
        if ab.size == 0:
            continue
        t_det = (j0 + ab[0] + 0.5) / 1000.0
        tt.append(ek)
        rr.append((t_det - ek) * 1000.0)
    if len(rr) < 3:
        return {"ok": False, "lag_ms": None, "drift_ms_per_s": None, "spread_ms": None,
                "matched": len(rr), "expected": expected_n}
    tt = np.asarray(tt, dtype=np.float64)
    rr = np.asarray(rr, dtype=np.float64)
    P = period_out * 1000.0
    u = np.empty_like(rr)
    u[0] = rr[0]
    for k in range(1, len(rr)):
        u[k] = rr[k] + P * round((u[k - 1] - rr[k]) / P)
    keep = np.ones(len(u), dtype=bool)
    coef = np.array([float(np.median(rr)), 0.0])
    for _ in range(3):
        if int(keep.sum()) < 3:
            return {"ok": False, "lag_ms": None, "drift_ms_per_s": None, "spread_ms": None,
                    "matched": int(keep.sum()), "expected": expected_n}
        A = np.vstack([np.ones(int(keep.sum())), tt[keep]]).T
        coef, *_ = np.linalg.lstsq(A, u[keep], rcond=None)
        res = u - (coef[0] + coef[1] * tt)
        med = float(np.median(res[keep]))
        mad = float(np.median(np.abs(res[keep] - med)))
        new_keep = np.abs(res - med) <= max(3.0, 5.0 * 1.4826 * mad)
        if np.array_equal(new_keep, keep):
            break
        keep = new_keep
    n_keep = int(keep.sum())
    res = (u - (coef[0] + coef[1] * tt))[keep]
    spread = float(np.percentile(res, 75) - np.percentile(res, 25)) if n_keep >= 2 else float("inf")
    ok = n_keep >= max(3, int(math.ceil(0.5 * expected_n))) and spread <= 5.0
    return {
        "ok": bool(ok),
        "lag_ms": float(coef[0]),
        "drift_ms_per_s": float(coef[1]),
        "spread_ms": spread,
        "matched": n_keep,
        "expected": expected_n,
    }


def click_metrics(out_x, item, dur_scale, lag_ms, sr=SR):
    ts = click_ground_truth_times(item)
    if ts is None or ts.size == 0:
        return None
    m = wav.mono(out_x)
    n = len(m)
    if n < sr // 100:
        return None
    T = n / float(sr)
    lag_s = 0.0 if lag_ms is None else lag_ms / 1000.0
    # t_out = t_in * dur_scale (dur_scale = 1/beta for pitch-preserving systems; spec 7.1
    # writes t_in = t_out/dur_scale - the 7.2/8.5 event formula t_k/dur_scale is inverted)
    e = ts * dur_scale + lag_s
    gt = item["ground_truth"]
    period_src = float(gt.get("period_s", 0.25))
    period_out = period_src * dur_scale
    env, starts = wav.frame_rms(m * m, sr, 1.0)
    nf = len(env)
    if nf < 10:
        return None
    H = _click_half_spacings(e, period_out)
    recs = []
    peak_all = 0.0
    for i, ek in enumerate(e):
        Hk = float(H[i])
        if ek < -0.05 or ek > T + 0.05:
            continue
        a = max(0, int(round((ek - 0.020) * sr)))
        b = min(n, int(round((ek + 0.020) * sr)))
        peak_k = float(np.max(np.abs(m[a:b]))) if b > a else 0.0
        rec = {"ek": ek, "peak": peak_k, "err": None, "smear": None, "pre": None, "post": None,
               "echoes": 0, "missed": True}
        j0 = max(0, int(math.floor((ek - Hk) * 1000.0)))
        j1 = min(nf, int(math.ceil((ek + Hk) * 1000.0)) + 1)
        if peak_k >= 1e-4 and j1 > j0:
            w = env[j0:j1]
            above = np.where(w >= 0.1 * peak_k)[0]
            if above.size:
                t_det = (j0 + above[0] + 0.5) / 1000.0
                rec["err"] = (t_det - ek) * 1000.0
                rec["missed"] = False
                w05 = np.where(w >= 0.05 * peak_k)[0]
                first = (j0 + w05[0] + 0.5) / 1000.0
                last = (j0 + w05[-1] + 0.5) / 1000.0
                rec["smear"] = (last - first) * 1000.0
                rec["pre"] = (ek - first) * 1000.0
                rec["post"] = (last - ek) * 1000.0
                pk, _ = find_peaks(w, height=0.1 * peak_k, distance=2)
                rec["echoes"] = max(0, len(pk) - 1)
                peak_all = max(peak_all, peak_k)
        recs.append(rec)
    errs = [r["err"] for r in recs if r["err"] is not None]
    smears = [r["smear"] for r in recs if r["smear"] is not None]
    pres = [r["pre"] for r in recs if r["pre"] is not None]
    posts = [r["post"] for r in recs if r["post"] is not None]
    echoes = [r["echoes"] for r in recs if not r["missed"]]
    missed = sum(1 for r in recs if r["missed"])
    # extra peaks: above 0.1 * max peak, not within H_k of any mapped click
    extra = 0
    if peak_all > 0.0 and e.size:
        pk_all, _ = find_peaks(env, height=0.1 * peak_all, distance=2)
        for pi in pk_all:
            t = (pi + 0.5) / 1000.0
            j = int(np.argmin(np.abs(e - t)))
            if abs(e[j] - t) > float(H[j]):
                extra += 1
    out = {
        "click_onset_err_median_ms": _median(errs),
        "click_onset_err_p95_ms": _pct(np.abs(errs), 95) if errs else None,
        "click_smear_ms": _median(smears),
        "click_pre_smear_ms": _median(pres),
        "click_post_smear_ms": _median(posts),
        "click_echoes_median": int(round(np.median(echoes))) if echoes else None,
        "click_missed": int(missed),
        "click_extra": int(extra),
    }
    out["click_count_err"] = out["click_missed"] + out["click_extra"]
    return out


# ---------------------------------------------------------------- natural onsets

def detect_onsets(mono, sr=SR, n_fft=1024, hop=256, cap=200):
    if len(mono) < n_fft or float(np.max(np.abs(mono))) < 1e-9:
        return np.zeros(0)
    win = np.hanning(n_fft)
    n_frames = 1 + (len(mono) - n_fft) // hop
    nb = n_fft // 2 + 1
    S = np.empty((n_frames, nb), dtype=np.float32)
    chunk = 1024
    idx_base = np.arange(n_fft)[None, :]
    for c0 in range(0, n_frames, chunk):
        c1 = min(n_frames, c0 + chunk)
        idx = idx_base + hop * np.arange(c0, c1)[:, None]
        fr = mono[idx] * win
        S[c0:c1] = np.log1p(1000.0 * np.abs(np.fft.rfft(fr, axis=1)))
    flux = np.zeros(n_frames, dtype=np.float64)
    flux[1:] = np.maximum(S[1:] - S[:-1], 0.0).sum(axis=1)
    hop_s = hop / float(sr)
    half = max(1, int(round(0.5 / hop_s)))
    pad = np.pad(flux, (half, half), mode="edge")
    win_view = np.lib.stride_tricks.sliding_window_view(pad, 2 * half + 1)
    med = np.median(win_view, axis=1)
    mad = np.median(np.abs(win_view - med[:, None]), axis=1)
    thr = med + 3.0 * mad
    dist = max(1, int(round(0.05 / hop_s)))
    peaks, _ = find_peaks(flux, height=thr, distance=dist)
    times = (peaks * hop + n_fft / 2.0) / float(sr)
    return times[:cap]


def natural_onset_metrics(out_x, src_onsets, dur_scale, lag_ms, sr=SR):
    if src_onsets is None or len(src_onsets) == 0:
        return None
    out_on = detect_onsets(wav.mono(out_x), sr)
    if len(out_on) == 0:
        return {"onset_recall": 0.0, "extra_onset_rate": None,
                "onset_err_median_ms": None, "onset_err_p95_ms": None}
    lag_s = 0.0 if lag_ms is None else lag_ms / 1000.0
    e = src_onsets * dur_scale + lag_s
    # greedy nearest-first unique matching within +-60 ms
    pairs = []
    for i, ek in enumerate(e):
        for j, ot in enumerate(out_on):
            d = abs(ot - ek)
            if d <= 0.060:
                pairs.append((d, i, j))
    pairs.sort()
    used_i, used_j = set(), set()
    errs = []
    for d, i, j in pairs:
        if i in used_i or j in used_j:
            continue
        used_i.add(i)
        used_j.add(j)
        errs.append((out_on[j] - e[i]) * 1000.0)
    matched = len(errs)
    K = len(e)
    extras = len(out_on) - matched
    return {
        "onset_recall": matched / float(K),
        "extra_onset_rate": (extras / float(matched)) if matched > 0 else None,
        "onset_err_median_ms": _median(errs),
        "onset_err_p95_ms": _pct(np.abs(errs), 95) if errs else None,
    }


# ---------------------------------------------------------------- tonal

def _dirichlet(z, n):
    z = np.asarray(z, dtype=np.float64)
    den = n * np.sin(np.pi * z / n)
    out = np.zeros_like(z)
    nz = np.abs(den) > 1e-12
    out[nz] = np.sin(np.pi * z[nz]) / den[nz]
    out[~nz] = np.where(np.abs(z[~nz]) < 1e-9, 1.0, 0.0)
    return out


def _hann_dtft(x, n):
    """DTFT of the symmetric Hann window at offset x bins (x = bin - true_peak)."""
    ph = np.exp(1j * np.pi * x * (n - 1) / n)
    sgn = np.exp(-1j * np.pi * (n - 1) / n)
    return ph * (0.5 * _dirichlet(x, n) - 0.25 * sgn * _dirichlet(x - 1.0, n)
                 - 0.25 * np.conj(sgn) * _dirichlet(x + 1.0, n))


def tonal_metrics(seg, f0_exp, partials, sr=SR):
    n_fft, hop = 4096, 512
    if len(seg) < n_fft or float(np.max(np.abs(seg))) < 1e-9:
        return None
    win = np.hanning(n_fft)
    n_frames = 1 + (len(seg) - n_fft) // hop
    idx = np.arange(n_fft)[None, :] + hop * np.arange(n_frames)[:, None]
    X = np.fft.rfft(seg[idx] * win, axis=1)
    freqs = np.fft.rfftfreq(n_fft, 1.0 / sr)
    mag = np.abs(X)
    rows = np.arange(n_frames)
    ams, jits, vcs = [], [], []
    for h in partials:
        kb = int(round(h * f0_exp / (sr / float(n_fft))))
        if kb < 3 or kb > len(freqs) - 4:
            continue
        lo, hi = kb - 3, kb + 4
        ks = lo + np.argmax(mag[:, lo:hi], axis=1)
        A = mag[rows, ks]
        meanA = float(np.mean(A))
        if meanA <= 1e-12:
            continue
        ams.append(20.0 * math.log10(max(float(np.std(A)), 1e-15) / meanA))
        ph = np.angle(X[rows, ks])
        dphi = _wrap(np.diff(ph))
        if len(dphi) >= 2:
            dbar = math.atan2(float(np.mean(np.sin(dphi))), float(np.mean(np.cos(dphi))))
            dj = _wrap(dphi - dbar)
            jits.append(float(np.sqrt(np.mean(dj * dj))))
        # Vertical coherence, window-deconvolved. The literal +-2-bin complex sum on
        # Hann-windowed spectra cancels for a clean sinusoid (Hann's +-1-bin DTFT
        # coefficients are negative), giving ~0 where the proxy intends 1. Dividing each
        # bin by the Hann DTFT at its offset from the tracked peak restores the coherent
        # case (V=1) while uncorrelated bin phases still reduce V.
        y0 = np.log(mag[rows, np.maximum(ks - 1, 0)] + 1e-30)
        y1 = np.log(mag[rows, ks] + 1e-30)
        y2 = np.log(mag[rows, np.minimum(ks + 1, mag.shape[1] - 1)] + 1e-30)
        den_p = y0 - 2.0 * y1 + y2
        delta = np.where(np.abs(den_p) > 1e-20, 0.5 * (y0 - y2) / den_p, 0.0)
        delta = np.clip(delta, -0.5, 0.5)
        kpeak = ks + delta
        offs = np.arange(-2, 3)
        kk = np.clip(ks[:, None] + offs[None, :], 0, X.shape[1] - 1)
        W = _hann_dtft(kk - kpeak[:, None], n_fft)
        vals = X[rows[:, None], kk]
        use = np.abs(W) >= 0.15 * np.max(np.abs(W), axis=1, keepdims=True)
        Y = np.where(use, vals / np.where(use, W, 1.0), 0.0)
        num = np.abs(Y.sum(axis=1)) ** 2
        den_v = use.sum(axis=1) * np.sum(np.abs(Y) ** 2, axis=1)
        vcs.append(float(np.mean(num / np.maximum(den_v, 1e-30))))
    out = {}
    if ams:
        out["am_rms_db"] = float(np.median(ams))
    if jits:
        out["phase_jitter_rad"] = float(np.median(jits))
    if vcs:
        out["vert_coherence"] = float(np.mean(vcs))
    band = (freqs >= 20.0) & (freqs <= 16000.0)
    mb = mag[:, band]
    num = np.maximum(mb[1:] - mb[:-1], 0.0).sum(axis=1)
    den = np.maximum(mb[1:].sum(axis=1), 1e-30)
    fl = num / den
    out["spectral_flux_median"] = float(np.median(fl))
    out["spectral_flux_p95"] = float(np.percentile(fl, 95))
    P = np.mean(mag ** 2, axis=0)
    sig = np.zeros(len(P), dtype=bool)
    for h in partials:
        fc = h * f0_exp
        tol = max(0.005 * fc, 2.0 * sr / float(n_fft))
        sig |= np.abs(freqs - fc) <= tol
    tot = float(P[band].sum())
    if tot > 0.0:
        out["noise_floor_db"] = float(10.0 * math.log10(max(float(P[band & ~sig].sum()), 1e-30) / tot))
    return out


# ---------------------------------------------------------------- formant envelope

def formant_metrics(out_seg, src_seg, freq_scale, policy, sr=SR):
    if policy not in ("shifted", "preserved"):
        return None
    if len(out_seg) < 1024 or len(src_seg) < 1024:
        return None
    if float(np.max(np.abs(out_seg))) < 1e-9 or float(np.max(np.abs(src_seg))) < 1e-9:
        return None
    n_fft, hop = 2048, 512
    win = np.hanning(n_fft)

    def avg_power(seg):
        if len(seg) < n_fft:
            seg = np.pad(seg, (0, n_fft - len(seg)))
        nf = 1 + (len(seg) - n_fft) // hop
        idx = np.arange(n_fft)[None, :] + hop * np.arange(nf)[:, None]
        X = np.fft.rfft(seg[idx] * win, axis=1)
        return np.mean(np.abs(X) ** 2, axis=0)

    freqs = np.fft.rfftfreq(n_fft, 1.0 / sr)
    f_b = 100.0 * 2.0 ** (np.arange(19) / 3.0)

    def bands(P):
        B = np.zeros(19)
        for b in range(19):
            lo = f_b[b] * 2.0 ** (-1.0 / 6.0)
            hi = f_b[b] * 2.0 ** (1.0 / 6.0)
            B[b] = float(P[(freqs >= lo) & (freqs < hi)].sum())
        E = 10.0 * np.log10(B + 1e-30)
        v = E >= (float(np.max(E)) - 40.0)
        s = np.full(19, np.nan)
        if int(v.sum()) >= 3:
            s[v] = E[v] - float(np.mean(E[v]))
        return B, E, s

    B_out, E_out, s_out = bands(avg_power(out_seg))
    B_src, E_src, s_src = bands(avg_power(src_seg))
    shift = 3.0 * math.log2(freq_scale) if policy == "shifted" else 0.0
    tgt = np.full(19, np.nan)
    for b in range(19):
        p = b - shift
        i0 = int(math.floor(p))
        frac = p - i0
        i1 = min(i0 + 1, 18)
        if i0 < 0 or i0 > 18:
            continue
        if math.isfinite(s_src[i0]) and math.isfinite(s_src[i1]):
            tgt[b] = s_src[i0] * (1.0 - frac) + s_src[i1] * frac
    valid = np.isfinite(s_out) & np.isfinite(tgt)
    if int(valid.sum()) < 3:
        return {"formant_dist_db": None, "formant_centroid_err_st": None}
    # Re-centre both shapes over the common valid band set: the per-side mean subtraction
    # above uses each side's own valid set, which would otherwise inject a constant offset
    # whenever a shifted target covers a different subset of bands.
    a = s_out[valid] - float(np.mean(s_out[valid]))
    b = tgt[valid] - float(np.mean(tgt[valid]))
    dist = float(np.sqrt(np.mean((a - b) ** 2)))
    w_out = 10.0 ** (s_out[valid] / 10.0)
    w_tgt = 10.0 ** (tgt[valid] / 10.0)
    c_out = float(np.sum(f_b[valid] * w_out) / np.sum(w_out))
    c_tgt = float(np.sum(f_b[valid] * w_tgt) / np.sum(w_tgt))
    err = 12.0 * math.log2(c_out / c_tgt) if (c_out > 0 and c_tgt > 0) else None
    return {"formant_dist_db": dist, "formant_centroid_err_st": err}


# ---------------------------------------------------------------- stereo

def _pearson(a, b):
    if len(a) < 2:
        return None
    sa = float(np.std(a))
    sb = float(np.std(b))
    if sa <= 1e-15 or sb <= 1e-15:
        return None
    return float(np.mean((a - a.mean()) * (b - b.mean())) / (sa * sb))


def stereo_metrics(x, sr=SR):
    n = len(x)
    L = x[:, 0]
    R = x[:, 1]
    frame = int(0.25 * sr)
    nf = n // frame
    if nf >= 1:
        Lf = L[: nf * frame].reshape(nf, frame)
        Rf = R[: nf * frame].reshape(nf, frame)
        ms = 0.5 * (np.mean(Lf ** 2, axis=1) + np.mean(Rf ** 2, axis=1))
        active = np.sqrt(ms) > 10.0 ** (-60.0 / 20.0)
        act_idx = np.where(active)[0]
    else:
        Lf = Rf = None
        act_idx = np.zeros(0, dtype=int)
    if nf >= 1 and act_idx.size > 0:
        La = Lf[act_idx].reshape(-1)
        Ra = Rf[act_idx].reshape(-1)
    elif nf < 1:
        La, Ra = L, R
    else:
        return {"lr_corr": None, "lr_corr_p05": None, "mono_loss_db": None,
                "ms_ratio_db": None, "lr_lag_samples": None}
    out = {}
    out["lr_corr"] = _pearson(La, Ra)
    if nf >= 1 and act_idx.size >= 2:
        fr = []
        for i in act_idx:
            c = _pearson(Lf[i], Rf[i])
            if c is not None:
                fr.append(c)
        out["lr_corr_p05"] = float(np.percentile(fr, 5)) if fr else None
    else:
        out["lr_corr_p05"] = None
    m = 0.5 * (La + Ra)
    s = 0.5 * (La - Ra)
    e_lr = float(np.mean(0.5 * (La ** 2 + Ra ** 2))) if len(La) else 0.0
    e_m = float(np.mean(m ** 2)) if len(m) else 0.0
    e_s = float(np.mean(s ** 2)) if len(s) else 0.0
    out["mono_loss_db"] = 10.0 * math.log10(max(e_lr, 1e-20) / max(e_m, 1e-20))
    out["ms_ratio_db"] = 10.0 * math.log10(max(e_s, 1e-20) / max(e_m, 1e-20))
    # cross-channel lag in [-256, +256] samples; positive = R lags L.
    # A lag is only reported when the normalised cross-correlation peak is meaningful;
    # uncorrelated channels (e.g. hardpan: clicks on L, sine on R) otherwise produce a
    # random argmax bin and false LR_DESYNC flags. Strongest ABSOLUTE peak is used so
    # anti-phase correlated content (r = -1 at lag 0) also reports lag 0.
    out["lr_lag_samples"] = None
    if len(La) >= 1024:
        Ld = La - La.mean()
        Rd = Ra - Ra.mean()
        ds, curve = _lag_corr_curve(Ld, Rd, 256)
        absc = np.abs(curve)
        peak = float(np.max(absc))
        if peak >= LAG_MIN_ABS_CORR:
            near = np.where(absc >= peak - 1e-6)[0]
            # periodic material repeats the peak every period; prefer the smallest |lag|
            best_i = int(near[int(np.argmin(np.abs(ds[near])))])
            out["lr_lag_samples"] = int(ds[best_i])
    return out


LAG_MIN_ABS_CORR = 0.5


def _lag_corr_curve(Ld, Rd, max_lag):
    """Normalised cross-correlation for lags d in [-max_lag, +max_lag].

    r(d) = sum_n Ld[n] * Rd[n + d] / sqrt(E_L(overlap) * E_R(overlap)).
    Positive d means R lags L (Rd[n] ~ Ld[n - d]).
    """
    n = len(Ld)
    cc = _sig_correlate(Ld, Rd, mode="full", method="fft")
    c = n - 1
    csL = np.concatenate(([0.0], np.cumsum(Ld * Ld)))
    csR = np.concatenate(([0.0], np.cumsum(Rd * Rd)))
    ds = np.arange(-max_lag, max_lag + 1)
    out = np.zeros(len(ds), dtype=np.float64)
    for i, d in enumerate(ds):
        if d >= 0:
            num = cc[c - d]
            eL = csL[n - d] - csL[0]
            eR = csR[n] - csR[d]
        else:
            dd = -d
            num = cc[c + dd]
            eL = csL[n] - csL[dd]
            eR = csR[n - dd] - csR[0]
        den = math.sqrt(max(float(eL) * float(eR), 0.0))
        if den > 1e-12:
            out[i] = float(num) / den
    return ds, out


# ---------------------------------------------------------------- loudness

def k_weight(x, sr=SR):
    if sr != SR:
        raise ValueError("BS.1770 coefficients are fixed to 48 kHz; got %d" % sr)
    return sosfilt(K_SOS, x, axis=0)


def integrated_lufs(x, sr=SR):
    """ITU-R BS.1770-4 integrated loudness (stereo weights 1.0), returns None if silent."""
    if len(x) == 0:
        return None
    y = k_weight(x, sr)
    e = np.sum(y * y, axis=1) if y.ndim == 2 else y * y
    n = len(e)
    block = int(0.4 * sr)
    hop = int(0.1 * sr)
    if n < block:
        z = np.array([float(np.mean(e))])
    else:
        cs = np.concatenate(([0.0], np.cumsum(e)))
        starts = np.arange(0, n - block + 1, hop)
        z = (cs[starts + block] - cs[starts]) / float(block)
    if len(z) == 0 or float(np.max(z)) <= 0.0:
        return None
    with np.errstate(divide="ignore"):
        l = -0.691 + 10.0 * np.log10(np.maximum(z, 1e-30))
    g1 = l >= -70.0
    if not np.any(g1):
        return None
    gamma = -0.691 + 10.0 * math.log10(float(np.mean(z[g1]))) - 10.0
    g2 = g1 & (l >= gamma)
    if not np.any(g2):
        return None
    return -0.691 + 10.0 * math.log10(float(np.mean(z[g2])))


def true_peak_dbtp(x, sr=SR):
    if len(x) == 0:
        return None
    pk = 0.0
    for ch in range(x.shape[1]):
        y = resample_poly(x[:, ch], 4, 1)
        pk = max(pk, float(np.max(np.abs(y))))
    if pk <= 0.0:
        return None
    return 20.0 * math.log10(pk)


def rms_dbfs(x):
    if len(x) == 0:
        return None
    v = float(np.sqrt(np.mean(0.5 * (x[:, 0] ** 2 + x[:, 1] ** 2)) if x.shape[1] == 2 else np.mean(x ** 2)))
    return 20.0 * math.log10(max(v, 1e-12))


def clip_count(x):
    # Actual over-full-scale samples only (|x| > 1.0). The earlier >= 0.999 headroom heuristic
    # flagged 0.999952 peaks as clipping (G_CLIP false positive); inter-sample overs beyond full
    # scale belong to true_peak_dbtp, which stays an informational flag.
    return int(np.count_nonzero(np.abs(x) > 1.0))


# ---------------------------------------------------------------- defects

SWEEP_DISC_NOTE = "suppressed for sweep item: legitimate high-frequency (20 kHz) sample deltas are not a discontinuity diagnostic"


def defect_metrics(x, item, click_e_times, sr=SR, src_mono=None, dur_scale=1.0, lag_ms=0.0):
    m = wav.mono(x)
    n = len(m)
    out = {}
    sweep_item = ("sweep" in (item.get("tags") or [])) or ("sweep" in str(item.get("class", "")))
    # discontinuities (suppressed for the log sweep: HF sample deltas are the signal)
    if sweep_item:
        out["disc_events"] = None
        out["disc_max_dbfs"] = None
        out["_disc_note"] = SWEEP_DISC_NOTE
    elif n >= 2:
        d = np.abs(np.diff(m))
        nz = d[d > 0]
        med = float(np.median(nz)) if nz.size else 0.0
        theta = max(25.0 * med, 5e-3)
        bad = d > theta
        if click_e_times is not None and len(click_e_times):
            tt = np.arange(n - 1) / float(sr)
            for ek in click_e_times:
                bad[(tt >= ek - 0.004) & (tt <= ek + 0.004)] = False
        starts = bad & ~np.concatenate(([False], bad[:-1]))
        out["disc_events"] = int(np.count_nonzero(starts))
        out["disc_max_dbfs"] = _db20(float(np.max(d[bad]))) if np.any(bad) else None
    # dropouts: 10 ms RMS frames, 5 ms hop, local median +-500 ms reference.
    # Gated on time-mapped source activity: silence where the source is also silent
    # (click-train gaps, intentional pauses) is not an unexpected loss.
    env, _ = wav.frame_rms(m * m, sr, 10.0, 5.0)
    if len(env) >= 20:
        half = 100  # +-500 ms at 5 ms hop (spec 8.10)
        pad = np.pad(env, (half, half), mode="edge")
        win = np.lib.stride_tricks.sliding_window_view(pad, 2 * half + 1)
        ref = np.median(win, axis=1)
        drop = (env < ref * 10.0 ** (-40.0 / 20.0)) & (ref > 10.0 ** (-50.0 / 20.0))
        if src_mono is not None and len(src_mono) > 0 and dur_scale > 0.0:
            # map each output frame's exact sample span back to source time and measure
            # source RMS over that span (frame quantisation would smear click gaps)
            ns = len(src_mono)
            cs = np.concatenate(([0.0], np.cumsum(src_mono * src_mono, dtype=np.float64)))
            sr_f = float(sr)
            hop_s = int(round(sr * 0.005))
            frame_s = int(round(sr * 0.010))
            s0 = np.arange(len(env), dtype=np.float64) * hop_s
            lag_s = (lag_ms or 0.0) / 1000.0
            t_in0 = ((s0 / sr_f) - lag_s) / float(dur_scale)
            t_in1 = (((s0 + frame_s) / sr_f) - lag_s) / float(dur_scale)
            a = np.rint(t_in0 * sr_f).astype(np.int64)
            b = np.rint(t_in1 * sr_f).astype(np.int64)
            inside = (t_in1 > 0.0) & (t_in0 < ns / sr_f)
            # 0.5 ms inset: an impulse touching the mapped span boundary belongs to the
            # neighbouring output frame (sub-sample rounding), not to this one
            guard = int(round(0.0005 * sr_f))
            a_c = np.clip(a + guard, 0, ns)
            b_c = np.clip(b - guard, 0, ns)
            has_span = (b_c - a_c) > 0
            cnt = np.maximum(b_c - a_c, 1)
            rms_map = np.where(has_span, np.sqrt(np.maximum((cs[b_c] - cs[a_c]) / cnt, 0.0)), 0.0)
            src_active = inside & has_span & (rms_map > 10.0 ** (-50.0 / 20.0))
            drop = drop & src_active
        idx = np.where(drop)[0]
        events, total_ms, longest = 0, 0.0, 0.0
        if idx.size:
            runs = np.split(idx, np.where(np.diff(idx) > 1)[0] + 1)
            events = len(runs)
            for r in runs:
                dur_ms = (len(r) - 1) * 5.0 + 10.0
                total_ms += dur_ms
                longest = max(longest, dur_ms)
        out["dropout_events"] = int(events)
        out["dropout_ms"] = float(total_ms)
        out["longest_dropout_ms"] = float(longest)
    else:
        out["dropout_events"] = 0
        out["dropout_ms"] = 0.0
        out["longest_dropout_ms"] = 0.0
    # lead/tail silence (5 ms RMS < -70 dBFS)
    en5, _ = wav.frame_rms(wav.energy(x), sr, 5.0)
    thr = 10.0 ** (-70.0 / 20.0)
    if len(en5):
        lead = 0
        for v in en5:
            if v < thr:
                lead += 1
            else:
                break
        tail = 0
        for v in en5[::-1]:
            if v < thr:
                tail += 1
            else:
                break
        out["lead_silence_ms"] = float(lead * 5.0)
        out["tail_silence_ms"] = float(tail * 5.0)
    else:
        out["lead_silence_ms"] = None
        out["tail_silence_ms"] = None
    return out


# ---------------------------------------------------------------- source analysis

def is_natural(item):
    return item["class"].startswith("music.") or item["class"].startswith("voice.")


def analyze_source(item, src_wav):
    x = src_wav["data"]
    m = wav.mono(x)
    return {
        "frames": src_wav["frames"],
        "mono": m,
        "energy": wav.energy(x),
        "rms_dbfs": rms_dbfs(x),
        "lufs_integrated": integrated_lufs(x),
        "clip_samples": clip_count(x),
        "stereo": stereo_metrics(x),
        "onsets": detect_onsets(m) if is_natural(item) else None,
    }


# ---------------------------------------------------------------- cell analysis

def _output_probe(mono, item, dur_scale, lag_ms, aligned, sr=SR, max_len=2.0):
    n = len(mono)
    pw = item.get("probe_window")
    lag_s = 0.0 if lag_ms is None else lag_ms / 1000.0
    note = None
    if pw and aligned:
        start = pw[0] * dur_scale + lag_s
        length = (pw[1] - pw[0]) * dur_scale
    else:
        length = min(max_len, n / float(sr))
        start = max(0.0, n / float(sr) / 2.0 - length / 2.0)
        if pw and not aligned:
            note = "unaligned: middle of output used"
    length = min(length, max_len)
    a = int(round(max(0.0, start) * sr))
    b = min(n, int(round((max(0.0, start) + length) * sr)))
    if a >= n or (b - a) < int(0.2 * sr):
        return None, "probe segment too short"
    return mono[a:b], note


def _source_probe(src_mono, item, dur_scale, aligned, sr=SR, out_len=None, max_len=2.0):
    n = len(src_mono)
    pw = item.get("probe_window")
    if pw and aligned:
        start = pw[0]
        length = (pw[1] - pw[0]) if out_len is None else out_len / dur_scale
    else:
        length = min(max_len, n / float(sr))
        start = max(0.0, n / float(sr) / 2.0 - length / 2.0)
    length = min(length, max_len)
    a = int(round(max(0.0, start) * sr))
    b = min(n, int(round((max(0.0, start) + length) * sr)))
    if a >= n or (b - a) < int(0.2 * sr):
        return None
    return src_mono[a:b]


def analyze_cell(item, src_wav, src_cache, system_name, system, pitch, tempo, render_meta, out_wav, render_error):
    """Compute gates + all applicable metrics for one (item, cell, system).

    render_meta: dict(rc, cached, wall_s, cpu_user_s, cpu_sys_s, peak_rss_mb, log_tail, ...)
    out_wav: dict from wav.read_wav or None; render_error: None | "rc" | "header: ..."
    Returns the system entry dict {render, metrics, metric_notes, gates, skipped, align_low}.
    """
    sr = SR
    dur_scale, freq_scale = _semantics(system, pitch, tempo)
    src_frames = src_cache["frames"]
    expected_frames = src_frames * dur_scale
    notes = {}
    metrics = {}
    gates = []

    def nulls(reason):
        for k in METRIC_KEYS:
            metrics[k] = None
            notes[k] = reason
        return _finish(metrics, notes, gates, render_meta, out_wav, False, dur_scale)

    if out_wav is None:
        if render_error == "rc" or render_meta.get("rc") not in (0, None):
            gates.append("G_RC")
            return nulls("render failed (rc != 0 or output missing)")
        gates.append("G_HDR")
        return nulls(render_error or "invalid WAV header")

    x = out_wav["data"]
    frames_out = out_wav["frames"]
    if frames_out == 0:
        gates.append("G_SHORT")
        return nulls("empty output")
    nonfinite = int(np.count_nonzero(~np.isfinite(x)))
    if nonfinite > 0:
        gates.append("G_FINITE")
        return nulls("non-finite samples (%d)" % nonfinite)

    m = wav.mono(x)
    out_s = frames_out / float(sr)
    # --- length / alignment
    metrics["len_ratio"] = frames_out / expected_frames
    metrics["len_error_ms"] = (frames_out - expected_frames) / float(sr) * 1000.0
    ts = click_ground_truth_times(item)
    click_align = click_alignment(m, item, dur_scale, sr) if (ts is not None and len(ts)) else None
    if click_align is not None and click_align.get("ok"):
        # periodic click trains: envelope xcorr has equivalent peaks every period, so the
        # global lag/drift come from matched detected onsets vs expected click times
        al = wav.align(src_wav["data"], x, dur_scale, sr, lag_hint_ms=click_align["lag_ms"])
        al["lag_ms"] = click_align["lag_ms"]
        al["drift_ms_per_s"] = click_align["drift_ms_per_s"]
        al["confidence"] = "high"
        al["method"] = "click_onsets"
    else:
        al = wav.align(src_wav["data"], x, dur_scale, sr)
        if ts is not None and len(ts):
            # click train but onset fit inconsistent: half-window envelope drift is
            # period-ambiguous, so do not report a drift number
            al["drift_ms_per_s"] = None
            al["click_fallback"] = True
    lag_ms = al["lag_ms"]
    metrics["lag_ms"] = lag_ms
    metrics["lag_corr"] = al["lag_corr"]
    metrics["drift_ms_per_s"] = al["drift_ms_per_s"]
    aligned = al["confidence"] == "high" and lag_ms is not None
    align_low = not aligned
    if align_low:
        notes["alignment"] = "low (lag_corr=%.3f); reference-referenced metrics are null or use the output middle" % (al["lag_corr"] or 0.0)
    elif al.get("method") == "click_onsets":
        notes["alignment"] = "lag/drift from %d matched click onsets (spread %.2f ms)" % (
            click_align["matched"], click_align["spread_ms"])
    elif al.get("flat"):
        notes["alignment"] = "flat envelope (steady tone): no timing structure, lag assumed 0"
        notes["lag_corr"] = "flat envelope: correlation undefined"
    if metrics["lag_corr"] is None and "lag_corr" not in notes:
        notes["lag_corr"] = "envelope correlation not available at the click-onset lag"
    if metrics["drift_ms_per_s"] is None:
        if al.get("click_fallback"):
            notes["drift_ms_per_s"] = "click-onset fit inconsistent; periodic envelope drift not reported"
        elif al.get("flat"):
            notes["drift_ms_per_s"] = "flat envelope: drift undefined"
        else:
            notes["drift_ms_per_s"] = "half-window alignment too weak"
    if lag_ms is None:
        notes["lag_ms"] = "no usable envelope"
    # --- loudness / level
    lufs = integrated_lufs(x, sr)
    metrics["lufs_integrated"] = lufs
    if lufs is None:
        notes["lufs_integrated"] = "below -70 LUFS (unmeasurable)"
    metrics["true_peak_dbtp"] = true_peak_dbtp(x, sr)
    metrics["rms_dbfs"] = rms_dbfs(x)
    metrics["rms_vs_src_db"] = metrics["rms_dbfs"] - src_cache["rms_dbfs"]
    metrics["src_lufs_integrated"] = src_cache["lufs_integrated"]
    metrics["src_rms_dbfs"] = src_cache["rms_dbfs"]
    if lufs is not None and src_cache["lufs_integrated"] is not None:
        metrics["lufs_delta_src_db"] = lufs - src_cache["lufs_integrated"]
    else:
        notes["lufs_delta_src_db"] = "source or output loudness unmeasurable"
    metrics["clip_samples"] = clip_count(x)
    # --- stereo
    st = stereo_metrics(x, sr)
    for k in ("lr_corr", "lr_corr_p05", "mono_loss_db", "ms_ratio_db", "lr_lag_samples"):
        metrics[k] = st.get(k)
        if st.get(k) is None:
            if k == "lr_lag_samples":
                notes[k] = "no lag: |normalized cross-correlation peak| < %.2f or insufficient active samples" % LAG_MIN_ABS_CORR
            else:
                notes[k] = "no active frames"
    sst = src_cache["stereo"]
    metrics["src_lr_corr"] = sst.get("lr_corr")
    metrics["src_mono_loss_db"] = sst.get("mono_loss_db")
    metrics["src_ms_ratio_db"] = sst.get("ms_ratio_db")
    # --- defects
    click_e_out = None
    if ts is not None and aligned:
        click_e_out = ts * dur_scale + lag_ms / 1000.0
    df = defect_metrics(x, item, click_e_out, sr, src_mono=src_cache["mono"], dur_scale=dur_scale,
                        lag_ms=(lag_ms if lag_ms is not None else 0.0))
    disc_note = df.pop("_disc_note", None)
    for k, v in df.items():
        metrics[k] = v
        if v is None:
            notes[k] = "not computable"
    if disc_note:
        notes["disc_events"] = disc_note
        notes["disc_max_dbfs"] = disc_note
    if metrics.get("lead_silence_ms") is not None and metrics.get("tail_silence_ms") is not None:
        metrics["edge_silence_ms"] = metrics["lead_silence_ms"] + metrics["tail_silence_ms"]
    else:
        notes["edge_silence_ms"] = "edges unavailable"
    # --- pitch / purity / harmonic / tonal
    gt = item.get("ground_truth") or {}
    kind = gt.get("kind")
    steady = ("steady" in (item.get("tags") or [])) or kind in ("sine", "harmonic")
    out_probe = None
    if kind in ("sine", "harmonic") and gt.get("f0_hz"):
        f0_hz = float(gt["f0_hz"])
        f0_exp = f0_hz * freq_scale
        out_probe, probe_note = _output_probe(m, item, dur_scale, lag_ms, aligned, sr)
        if out_probe is None:
            for k in ("f0_cents", "f0_mod_rms_cents", "f0_max_dev_cents", "octave_error_frac"):
                notes[k] = probe_note
        else:
            if probe_note:
                notes["probe"] = probe_note
            pm, pnote = pitch_metrics(out_probe, f0_exp, sr)
            for k in ("f0_cents", "f0_mod_rms_cents", "f0_max_dev_cents", "octave_error_frac"):
                metrics[k] = pm.get(k)
                if pm.get(k) is None:
                    notes[k] = pnote or "not computed"
        if kind == "sine":
            sp = sine_purity(m, sr)
            if sp is None:
                for k in ("thdn_db", "spur_count", "spur_max_dbfs"):
                    notes[k] = "signal too short or silent"
            else:
                metrics["thdn_db"] = sp["thdn_db"]
                metrics["spur_count"] = sp["spur_count"]
                metrics["spur_max_dbfs"] = sp["spur_max_dbfs"]
                if sp["spur_max_dbfs"] is None:
                    notes["spur_max_dbfs"] = "no spurs above -60 dBFS"
        else:
            if out_probe is not None:
                metrics["inharm_db"] = inharmonic_db(out_probe, f0_exp, sr)
                if metrics["inharm_db"] is None:
                    notes["inharm_db"] = "probe segment unusable"
            else:
                notes["inharm_db"] = "probe segment unavailable"
            src_seg = _source_probe(src_cache["mono"], item, dur_scale, aligned, sr)
            if src_seg is not None:
                metrics["src_inharm_db"] = inharmonic_db(src_seg, f0_hz, sr)
                if metrics["src_inharm_db"] is None:
                    notes["src_inharm_db"] = "source probe unusable"
            else:
                notes["src_inharm_db"] = "source probe too short"
    else:
        for k in ("f0_cents", "f0_mod_rms_cents", "f0_max_dev_cents", "octave_error_frac",
                  "thdn_db", "spur_count", "spur_max_dbfs", "inharm_db", "src_inharm_db"):
            notes[k] = "no f0/sine/harmonic ground truth"
    if steady:
        partials = item.get("probe_harmonics") or ([1] if kind == "sine" else [1, 2, 3])
        src_probe = _source_probe(src_cache["mono"], item, dur_scale, aligned, sr)
        if out_probe is None:
            out_probe, _ = _output_probe(m, item, dur_scale, lag_ms, aligned, sr)
        tm = tonal_metrics(out_probe, (float(gt.get("f0_hz", 1000.0)) * freq_scale), partials, sr) if out_probe is not None else None
        if tm is None:
            for k in ("am_rms_db", "phase_jitter_rad", "vert_coherence", "spectral_flux_median",
                      "spectral_flux_p95", "noise_floor_db"):
                notes[k] = "probe segment unavailable"
        else:
            for k in ("am_rms_db", "phase_jitter_rad", "vert_coherence", "spectral_flux_median",
                      "spectral_flux_p95", "noise_floor_db"):
                metrics[k] = tm.get(k)
                if tm.get(k) is None:
                    notes[k] = "partial outside analysis band"
        if src_probe is not None:
            stm = tonal_metrics(src_probe, float(gt.get("f0_hz", 1000.0)), partials, sr)
            if stm:
                metrics["src_vert_coherence"] = stm.get("vert_coherence")
                metrics["src_noise_floor_db"] = stm.get("noise_floor_db")
        for k in ("src_vert_coherence", "src_noise_floor_db"):
            if metrics.get(k) is None:
                notes[k] = "source probe unavailable"
    else:
        for k in ("am_rms_db", "phase_jitter_rad", "vert_coherence", "spectral_flux_median",
                  "spectral_flux_p95", "noise_floor_db", "src_vert_coherence", "src_noise_floor_db"):
            notes[k] = "not a steady tonal item"
    # --- clicks
    if ts is not None:
        if not aligned:
            for k in ("click_onset_err_median_ms", "click_onset_err_p95_ms", "click_smear_ms",
                      "click_pre_smear_ms", "click_post_smear_ms", "click_echoes_median",
                      "click_missed", "click_extra", "click_count_err"):
                notes[k] = "unaligned (lag_corr=%.3f)" % al["lag_corr"]
        else:
            cm = click_metrics(x, item, dur_scale, lag_ms, sr)
            if cm is None:
                for k in ("click_onset_err_median_ms", "click_onset_err_p95_ms", "click_smear_ms",
                          "click_pre_smear_ms", "click_post_smear_ms", "click_echoes_median",
                          "click_missed", "click_extra", "click_count_err"):
                    notes[k] = "click metric not computable"
                notes["click_missed"] = "signal too short"
            else:
                for k, v in cm.items():
                    metrics[k] = v
                    if v is None:
                        notes[k] = "no detected click crossing"
    else:
        for k in ("click_onset_err_median_ms", "click_onset_err_p95_ms", "click_smear_ms",
                  "click_pre_smear_ms", "click_post_smear_ms", "click_echoes_median",
                  "click_missed", "click_extra", "click_count_err"):
            notes[k] = "no clicks ground truth"
    # --- natural onsets
    if is_natural(item):
        if not aligned:
            for k in ("onset_err_median_ms", "onset_err_p95_ms", "onset_recall", "extra_onset_rate"):
                notes[k] = "unaligned (lag_corr=%.3f)" % al["lag_corr"]
        else:
            om = natural_onset_metrics(x, src_cache["onsets"], dur_scale, lag_ms, sr)
            if om is None:
                for k in ("onset_err_median_ms", "onset_err_p95_ms", "onset_recall", "extra_onset_rate"):
                    notes[k] = "no source onsets detected"
            else:
                for k, v in om.items():
                    metrics[k] = v
                    if v is None:
                        notes[k] = "no matched onsets"
    else:
        for k in ("onset_err_median_ms", "onset_err_p95_ms", "onset_recall", "extra_onset_rate"):
            notes[k] = "not a natural (music/voice) item"
    # --- formant envelope
    policy = system.get("formant_policy", "n/a")
    if policy not in ("shifted", "preserved"):
        notes["formant_dist_db"] = "formant_policy n/a for this system"
        notes["formant_centroid_err_st"] = "formant_policy n/a for this system"
    elif not is_natural(item) or not item.get("probe_window"):
        notes["formant_dist_db"] = "no probe window on a natural item"
        notes["formant_centroid_err_st"] = "no probe window on a natural item"
    elif not aligned:
        notes["formant_dist_db"] = "unaligned (lag_corr=%.3f)" % al["lag_corr"]
        notes["formant_centroid_err_st"] = "unaligned (lag_corr=%.3f)" % al["lag_corr"]
    else:
        out_seg, _pn = _output_probe(m, item, dur_scale, lag_ms, True, sr)
        src_seg = _source_probe(src_cache["mono"], item, dur_scale, True, sr,
                                out_len=(len(out_seg) / float(sr)) if out_seg is not None else None)
        fm = formant_metrics(out_seg, src_seg, freq_scale, policy, sr) if (out_seg is not None and src_seg is not None) else None
        if fm is None:
            notes["formant_dist_db"] = "probe segment unavailable"
            notes["formant_centroid_err_st"] = "probe segment unavailable"
        else:
            metrics["formant_dist_db"] = fm["formant_dist_db"]
            metrics["formant_centroid_err_st"] = fm["formant_centroid_err_st"]
            for k in ("formant_dist_db", "formant_centroid_err_st"):
                if fm[k] is None:
                    notes[k] = "too few valid bands"
    # --- resources
    cpu_total = float(render_meta.get("cpu_total_s") or 0.0)
    wall = float(render_meta.get("wall_s") or 0.0)
    metrics["rtf_cpu"] = cpu_total / out_s if out_s > 0 else None
    metrics["rtf_wall"] = wall / out_s if out_s > 0 else None
    metrics["css_out"] = metrics["rtf_cpu"]
    metrics["peak_rss_mb"] = render_meta.get("peak_rss_mb")
    metrics["wall_s"] = wall
    for k in ("rtf_cpu", "rtf_wall", "css_out", "peak_rss_mb", "wall_s"):
        if metrics.get(k) is None:
            notes[k] = "resource data unavailable"
    # --- contract gates
    if metrics["rms_dbfs"] < -90.0 and src_cache["rms_dbfs"] > -60.0:
        gates.append("G_SILENT")
    if frames_out < 0.5 * expected_frames:
        gates.append("G_SHORT")
    if metrics["clip_samples"] > src_cache["clip_samples"]:
        gates.append("G_CLIP")
    if system.get("length_policy") == "exact" and abs(frames_out - round(expected_frames)) > 1:
        gates.append("G_LEN_EXACT")
    return _finish(metrics, notes, gates, render_meta, out_wav, align_low, dur_scale)


def _semantics(system, pitch, tempo):
    r_p = 2.0 ** (float(pitch) / 12.0)
    beta = float(tempo)
    if system["stage_semantics"]["couples_pitch_tempo"]:
        return 1.0 / (beta * r_p), beta * r_p
    return 1.0 / beta, r_p


def _finish(metrics, notes, gates, render_meta, out_wav, align_low, dur_scale):
    rounded = {}
    for k in METRIC_KEYS:
        v = metrics.get(k)
        rounded[k] = round_metric(k, v)
        if rounded[k] is None and k not in notes:
            notes[k] = "not applicable"
    # drop notes for metrics that ended up non-null
    clean_notes = {k: v for k, v in notes.items() if k not in rounded or rounded[k] is None}
    entry = {
        "render": {
            "rc": render_meta.get("rc"),
            "cached": bool(render_meta.get("cached", False)),
            "frames": out_wav["frames"] if out_wav is not None else None,
            "out_s": round(out_wav["frames"] / float(SR), 4) if out_wav is not None else None,
            "wall_s": round(float(render_meta.get("wall_s") or 0.0), 4),
            "cpu_user_s": round(float(render_meta.get("cpu_user_s") or 0.0), 4),
            "cpu_sys_s": round(float(render_meta.get("cpu_sys_s") or 0.0), 4),
            "cpu_total_s": round(float(render_meta.get("cpu_total_s") or 0.0), 4),
            "peak_rss_mb": round_metric("peak_rss_mb", render_meta.get("peak_rss_mb")),
            "tp_method": "polyphase4x",
            "log_tail": render_meta.get("log_tail") or [],
            "resource_platform": render_meta.get("resource_platform", "unknown"),
        },
        "metrics": rounded,
        "metric_notes": clean_notes,
        "gates": gates,
        "skipped": [],
        "align_low": bool(align_low),
    }
    return entry


def empty_skipped_entry(reason):
    metrics = {k: None for k in METRIC_KEYS}
    notes = {k: reason for k in METRIC_KEYS}
    return {
        "render": {"rc": None, "cached": False, "frames": None, "out_s": None, "wall_s": 0.0,
                   "cpu_user_s": 0.0, "cpu_sys_s": 0.0, "cpu_total_s": 0.0, "peak_rss_mb": None,
                   "tp_method": "polyphase4x", "log_tail": [], "resource_platform": "unknown"},
        "metrics": metrics,
        "metric_notes": notes,
        "gates": [],
        "skipped": [reason],
        "align_low": False,
    }


# ---------------------------------------------------------------- relative flags

def _d_worse(mode, cand, base):
    if mode == "higher_worse":
        return cand - base
    if mode == "higher_better":
        return base - cand
    if mode == "distance_zero":
        return abs(cand) - abs(base)
    if mode == "distance_one":
        return abs(cand - 1.0) - abs(base - 1.0)
    raise ValueError("unknown flag mode %r" % mode)


def evaluate_flags(base_entry, cand_entry, thresholds, system):
    """Compare one non-R3 system entry against base_r3 on the same cell.

    Returns (deltas, flags). Flag records carry severity='flag'. No composite score.
    """
    base_m = base_entry.get("metrics", {})
    cand_m = cand_entry.get("metrics", {})
    level_ref = system.get("level_reference", True)
    deltas = {}
    flags = []
    for code in sorted(thresholds["rules"]):
        rule = thresholds["rules"][code]
        if code == "LEVEL" and not level_ref:
            continue
        m = rule["metric"]
        cand = cand_m.get(m)
        base = base_m.get(m)
        if cand is None or base is None:
            continue
        dw = _d_worse(rule["mode"], float(cand), float(base))
        thr = max(float(rule["rel_k"]) * abs(float(base)), float(rule["floor"]))
        deltas[m] = {"cand": cand, "base": base, "d_worse": _r4(dw), "threshold": _r4(thr)}
        if thr > 0.0 and dw > thr:
            flags.append({
                "code": code,
                "metric": m,
                "cand": cand,
                "base": base,
                "d_worse": _r4(dw),
                "threshold": _r4(thr),
                "strength": _r4(dw / thr),
                "severity": "info" if rule.get("informational") else "flag",
            })
    return deltas, flags

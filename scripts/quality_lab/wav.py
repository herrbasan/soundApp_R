"""WAV loading/writing, envelope helpers and global envelope alignment.

The lab only ever analyses 48 kHz stereo renders; read_wav validates the RIFF
structure and decodes IEEE float (32/64) and PCM (16/24/32) to float64.
read_wav never normalises, trims, DC-removes or resamples.
"""
import math
import struct

import numpy as np

SR = 48000


class WavError(Exception):
    pass


def read_wav(path):
    with open(path, "rb") as f:
        raw = f.read()
    if len(raw) < 12 or raw[0:4] != b"RIFF" or raw[8:12] != b"WAVE":
        raise WavError("not a RIFF/WAVE file")
    pos = 12
    fmt = None
    data = None
    while pos + 8 <= len(raw):
        cid = raw[pos:pos + 4]
        size = struct.unpack_from("<I", raw, pos + 4)[0]
        body = raw[pos + 8:pos + 8 + size]
        pos += 8 + size + (size & 1)
        if cid == b"fmt ":
            if len(body) < 16:
                raise WavError("short fmt chunk")
            tag, ch, rate, _byterate, _align, bits = struct.unpack_from("<HHIIHH", body, 0)
            fmt = (tag, ch, rate, bits)
        elif cid == b"data":
            data = body
    if fmt is None or data is None:
        raise WavError("missing fmt or data chunk")
    tag, ch, rate, bits = fmt
    if ch < 1 or ch > 8:
        raise WavError("bad channel count %d" % ch)
    if tag == 3 and bits in (32, 64):
        dt = "<f4" if bits == 32 else "<f8"
        bps = bits // 8
        n = len(data) // (ch * bps)
        x = np.frombuffer(data[: n * ch * bps], dtype=dt).astype(np.float64)
    elif tag == 1 and bits == 16:
        n = len(data) // (ch * 2)
        x = np.frombuffer(data[: n * ch * 2], dtype="<i2").astype(np.float64) / 32768.0
    elif tag == 1 and bits == 32:
        n = len(data) // (ch * 4)
        x = np.frombuffer(data[: n * ch * 4], dtype="<i4").astype(np.float64) / 2147483648.0
    elif tag == 1 and bits == 24:
        n = len(data) // (ch * 3)
        b = np.frombuffer(data[: n * ch * 3], dtype=np.uint8).reshape(-1, 3).astype(np.int32)
        v = b[:, 0] | (b[:, 1] << 8) | (b[:, 2] << 16)
        v = np.where(v & 0x800000, v - 0x1000000, v)
        x = v.astype(np.float64) / 8388608.0
    else:
        raise WavError("unsupported format tag=%d bits=%d" % (tag, bits))
    frames = len(x) // ch
    x = x[: frames * ch].reshape(frames, ch)
    return {
        "rate": rate,
        "channels": ch,
        "format_tag": tag,
        "bits": bits,
        "frames": frames,
        "data": x,
    }


def probe_frames(path):
    """Header-only frame count for a validated RIFF/WAVE file (no sample decode)."""
    with open(path, "rb") as f:
        f.seek(0, 2)
        size_total = f.tell()
        f.seek(0)
        head = f.read(12)
        if len(head) < 12 or head[0:4] != b"RIFF" or head[8:12] != b"WAVE":
            raise WavError("not a RIFF/WAVE file")
        pos = 12
        fmt = None
        data_size = None
        while pos + 8 <= size_total:
            f.seek(pos)
            ch = f.read(8)
            cid = ch[0:4]
            size = struct.unpack_from("<I", ch, 4)[0]
            if cid == b"fmt ":
                body = f.read(min(size, 16))
                if len(body) < 16:
                    raise WavError("short fmt chunk")
                tag, nch, _rate, _br, _al, bits = struct.unpack_from("<HHIIHH", body, 0)
                if nch < 1 or nch > 8:
                    raise WavError("bad channel count %d" % nch)
                if not ((tag == 3 and bits in (32, 64)) or (tag == 1 and bits in (16, 24, 32))):
                    raise WavError("unsupported format tag=%d bits=%d" % (tag, bits))
                fmt = (nch, bits)
            elif cid == b"data":
                data_size = size
            pos += 8 + size + (size & 1)
    if fmt is None or data_size is None:
        raise WavError("missing fmt or data chunk")
    return data_size // (fmt[0] * (fmt[1] // 8))


def write_wav_f32(path, sr, x):
    y = np.asarray(x, dtype="<f4")
    if y.ndim == 1:
        y = y[:, None]
    frames, ch = y.shape
    data = y.tobytes()
    pad = b"\x00" if (len(data) & 1) else b""
    fmt = struct.pack("<HHIIHH", 3, ch, sr, sr * ch * 4, ch * 4, 32)
    chunks = b"fmt " + struct.pack("<I", len(fmt)) + fmt + b"data" + struct.pack("<I", len(data)) + data + pad
    with open(path, "wb") as f:
        f.write(b"RIFF" + struct.pack("<I", 4 + len(chunks)) + b"WAVE" + chunks)


def write_wav_pcm16(path, sr, x):
    """Standards-compliant RIFF/WAVE PCM16 (format tag 1) writer for listening exports.

    Canonical 44-byte header (fmt chunk 16 bytes, PCM tag 1) because browser <audio>
    stacks fail on IEEE-float WAVs written without the optional 'fact' chunk (0 s duration).
    Samples are clamped to [-1, 1] and quantised to 16-bit signed PCM (round to
    nearest); sample rate, channel count and frame count are preserved exactly and
    no other processing is applied.
    """
    y = np.asarray(x, dtype=np.float64)
    if y.ndim == 1:
        y = y[:, None]
    frames, ch = y.shape
    if not np.all(np.isfinite(y)):
        raise ValueError("non-finite samples in PCM16 export")
    q = np.rint(np.clip(y, -1.0, 1.0) * 32767.0).astype("<i2")
    data = q.tobytes()
    if len(data) & 1:
        data += b"\x00"
    fmt = struct.pack("<HHIIHH", 1, ch, int(sr), int(sr) * ch * 2, ch * 2, 16)
    riff_size = 4 + (8 + len(fmt)) + (8 + len(data))
    with open(path, "wb") as f:
        f.write(b"RIFF" + struct.pack("<I", riff_size) + b"WAVE")
        f.write(b"fmt " + struct.pack("<I", len(fmt)) + fmt)
        f.write(b"data" + struct.pack("<I", len(data)))
        f.write(data)


def mono(x):
    return x.mean(axis=1) if x.ndim == 2 else x


def energy(x):
    """Per-sample energy: (L^2+R^2)/2 for stereo (equals mono^2 when L==R; survives antiphase)."""
    if x.ndim == 2:
        return 0.5 * (x[:, 0] ** 2 + x[:, 1] ** 2)
    return x * x


def frame_rms(energy_1d, sr, frame_ms, hop_ms=None):
    """RMS over frames of a per-sample energy signal. Returns (rms, start_sample_indices)."""
    frame = max(1, int(round(sr * frame_ms / 1000.0)))
    hop = frame if hop_ms is None else max(1, int(round(sr * hop_ms / 1000.0)))
    n = len(energy_1d)
    if n < frame:
        return np.zeros(0, dtype=np.float64), np.zeros(0, dtype=np.int64)
    starts = np.arange(0, n - frame + 1, hop, dtype=np.int64)
    cs = np.concatenate(([0.0], np.cumsum(energy_1d, dtype=np.float64)))
    msq = (cs[starts + frame] - cs[starts]) / float(frame)
    return np.sqrt(np.maximum(msq, 0.0)), starts


def _warp_env(env_in, dur_scale, n_out):
    j = np.arange(n_out, dtype=np.float64)
    idx = j / float(dur_scale)
    out = np.zeros(n_out, dtype=np.float64)
    valid = idx <= (len(env_in) - 1)
    if np.any(valid):
        out[valid] = np.interp(idx[valid], np.arange(len(env_in), dtype=np.float64), env_in)
    return out


def frame_peak(x, sr, frame_ms):
    """Per-frame peak |x| envelope (max over samples and channels).

    Peak rather than RMS: impulses on one channel (hardpan) or sparse click trains
    stay visible in the envelope instead of being averaged away.
    """
    frame = max(1, int(round(sr * frame_ms / 1000.0)))
    n = len(x)
    if n < frame:
        return np.zeros(0, dtype=np.float64)
    nf = n // frame
    xs = x if x.ndim == 2 else x[:, None]
    ch = xs.shape[1]
    out = np.empty(nf, dtype=np.float64)
    chunk = 4000
    for c0 in range(0, nf, chunk):
        c1 = min(nf, c0 + chunk)
        seg = xs[c0 * frame:c1 * frame].reshape(c1 - c0, frame, ch)
        out[c0:c1] = np.max(np.abs(seg), axis=(1, 2))
    return out


def _is_flat_env(env):
    """True when the envelope carries no timing structure (steady tone)."""
    if len(env) == 0:
        return False
    m = float(np.max(env))
    if m <= 0.0:
        return False
    act = env[env >= 0.1 * m]
    if len(act) == 0:
        return False
    silence_frac = 1.0 - len(act) / float(len(env))
    cv = float(np.std(act) / np.mean(act)) if np.mean(act) > 0 else 0.0
    return silence_frac <= 0.05 and cv < 0.1


def _corr_one(env_out, env_in_w, lag):
    n = len(env_out)
    m = len(env_in_w)
    j0 = max(0, lag)
    j1 = min(n, m + lag)
    if j1 - j0 < 8:
        return None
    a = env_out[j0:j1]
    b = env_in_w[j0 - lag:j1 - lag]
    sa = float(a.std())
    sb = float(b.std())
    if sa <= 1e-12 or sb <= 1e-12:
        return None
    return float(np.mean((a - a.mean()) * (b - b.mean())) / (sa * sb))


def _best_lag(env_out, env_in_w, lo, hi):
    if len(env_out) == 0 or len(env_in_w) == 0:
        return 0, -2.0
    best_lag, best_r = 0, -2.0
    for lag in range(lo, hi + 1):
        r = _corr_one(env_out, env_in_w, lag)
        if r is not None and r > best_r:
            best_lag, best_r = lag, r
    return best_lag, best_r


def align(src_x, out_x, dur_scale, sr=SR, lag_hint_ms=None):
    """Global envelope alignment (spec 05 section 7.2).

    The envelope is the per-frame peak amplitude (max over channels), so sparse
    clicks and single-channel hardpan material stay visible. A steady envelope with
    no timing structure (flat: steady tone) yields lag 0 / lag_corr null / high
    confidence with flat=True - there is nothing to align, not a low-confidence cell.
    lag_ms positive = output is delayed relative to the expected map
    t_out = t_in * dur_scale. Correlation runs over every overlapping frame
    (digital-zero gaps carry the click-train timing contrast and must not be masked).

    lag_hint_ms: constrained mode for periodic click trains. The lag (and drift) come
    from matched click onsets supplied by the caller; this function only evaluates the
    envelope correlation at (hint +-2 ms) instead of searching the periodic xcorr peaks.
    """
    if lag_hint_ms is not None:
        e_in1 = frame_peak(src_x, sr, 1.0)
        e_out1 = frame_peak(out_x, sr, 1.0)
        out = {"lag_ms": float(lag_hint_ms), "lag_corr": None, "drift_ms_per_s": None,
               "confidence": "high", "flat": False, "method": "click_onsets"}
        if len(e_in1) < 20 or len(e_out1) < 20 or float(e_in1.max()) <= 0.0 or float(e_out1.max()) <= 0.0:
            return out
        e_in_w1 = _warp_env(e_in1, dur_scale, len(e_out1))
        h = int(round(lag_hint_ms))
        _l1, r1 = _best_lag(e_out1, e_in_w1, h - 2, h + 2)
        out["lag_corr"] = None if r1 <= -2.0 else float(r1)
        return out
    e_in5 = frame_peak(src_x, sr, 5.0)
    e_out5 = frame_peak(out_x, sr, 5.0)
    if len(e_in5) < 20 or len(e_out5) < 20 or float(e_in5.max()) <= 0.0 or float(e_out5.max()) <= 0.0:
        return {"lag_ms": None, "lag_corr": 0.0, "drift_ms_per_s": None, "confidence": "low", "flat": False,
                "method": "envelope"}
    if _is_flat_env(e_in5) or _is_flat_env(e_out5):
        return {"lag_ms": 0.0, "lag_corr": None, "drift_ms_per_s": None, "confidence": "high", "flat": True,
                "method": "flat"}
    e_in_w5 = _warp_env(e_in5, dur_scale, len(e_out5))
    l5, _r5 = _best_lag(e_out5, e_in_w5, -30, 30)

    e_in1 = frame_peak(src_x, sr, 1.0)
    e_out1 = frame_peak(out_x, sr, 1.0)
    e_in_w1 = _warp_env(e_in1, dur_scale, len(e_out1))
    center = int(round(l5 * 5.0))
    l1, r1 = _best_lag(e_out1, e_in_w1, center - 10, center + 10)

    # drift: independent lag on the first and second half of the output
    drift = None
    n5 = len(e_out5)
    half = n5 // 2
    lags = []
    ok = True
    for seg in ((0, half), (half, n5)):
        o = e_out5[seg[0]:seg[1]]
        iw = e_in_w5[seg[0]:seg[1]]
        if len(o) < 40 or _is_flat_env(o):
            ok = False
            break
        ll, rr = _best_lag(o, iw, -30, 30)
        if rr < 0.3:
            ok = False
            break
        lags.append(ll * 5.0)
    if ok and len(lags) == 2:
        half_s = (len(out_x) / float(sr)) / 2.0
        if half_s > 0:
            drift = (lags[1] - lags[0]) / half_s
    conf = "high" if r1 >= 0.5 else "low"
    out = {"lag_ms": float(l1), "lag_corr": float(r1), "drift_ms_per_s": drift, "confidence": conf, "flat": False,
           "method": "envelope"}
    return out

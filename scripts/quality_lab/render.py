"""Sequential child-process rendering with CPU/RSS capture and a content-addressed cache.

soundapp_r.exe --render is an offline, windowless path; children are launched
sequentially with CREATE_NO_WINDOW (no console, no GUI, no focus). Nothing here
ever launches the GUI or touches target/release/user.json.
"""
import ctypes
import hashlib
import json
import os
import platform
import shutil
import statistics
import subprocess
import sys
import threading
import time
from pathlib import Path

import numpy as np
import scipy

import sysreg
import wav

CREATE_NO_WINDOW = 0x08000000


class FILETIME(ctypes.Structure):
    _fields_ = [("dwLowDateTime", ctypes.c_uint32), ("dwHighDateTime", ctypes.c_uint32)]


class PROCESS_MEMORY_COUNTERS_EX(ctypes.Structure):
    _fields_ = [
        ("cb", ctypes.c_uint32),
        ("PageFaultCount", ctypes.c_uint32),
        ("PeakWorkingSetSize", ctypes.c_size_t),
        ("WorkingSetSize", ctypes.c_size_t),
        ("QuotaPeakPagedPoolUsage", ctypes.c_size_t),
        ("QuotaPagedPoolUsage", ctypes.c_size_t),
        ("QuotaPeakNonPagedPoolUsage", ctypes.c_size_t),
        ("QuotaNonPagedPoolUsage", ctypes.c_size_t),
        ("PagefileUsage", ctypes.c_size_t),
        ("PeakPagefileUsage", ctypes.c_size_t),
        ("PrivateUsage", ctypes.c_size_t),
    ]


class MEMORYSTATUSEX(ctypes.Structure):
    _fields_ = [
        ("dwLength", ctypes.c_uint32),
        ("dwMemoryLoad", ctypes.c_uint32),
        ("ullTotalPhys", ctypes.c_uint64),
        ("ullAvailPhys", ctypes.c_uint64),
        ("ullTotalPageFile", ctypes.c_uint64),
        ("ullAvailPageFile", ctypes.c_uint64),
        ("ullTotalVirtual", ctypes.c_uint64),
        ("ullAvailVirtual", ctypes.c_uint64),
        ("ullAvailExtendedVirtual", ctypes.c_uint64),
    ]


def _win_api():
    k = ctypes.WinDLL("kernel32", use_last_error=True)
    k.OpenProcess.restype = ctypes.c_void_p
    k.OpenProcess.argtypes = [ctypes.c_uint32, ctypes.c_int, ctypes.c_uint32]
    k.CloseHandle.argtypes = [ctypes.c_void_p]
    k.GetProcessTimes.argtypes = [ctypes.c_void_p] + [ctypes.POINTER(FILETIME)] * 4
    k.GetProcessTimes.restype = ctypes.c_int
    pm = None
    try:
        pm = ctypes.WinDLL("psapi", use_last_error=True)
        pm.GetProcessMemoryInfo.argtypes = [ctypes.c_void_p, ctypes.POINTER(PROCESS_MEMORY_COUNTERS_EX), ctypes.c_uint32]
        pm.GetProcessMemoryInfo.restype = ctypes.c_int
    except Exception:
        pm = None
    return k, pm


def _proc_times(k, h):
    c, e, kn, us = FILETIME(), FILETIME(), FILETIME(), FILETIME()
    if not k.GetProcessTimes(h, ctypes.byref(c), ctypes.byref(e), ctypes.byref(kn), ctypes.byref(us)):
        return None
    def ft(f):
        return ((f.dwHighDateTime << 32) | f.dwLowDateTime) / 1e7
    return ft(us), ft(kn)


def _proc_mem(pm, h):
    if pm is None:
        return None
    c = PROCESS_MEMORY_COUNTERS_EX()
    c.cb = ctypes.sizeof(PROCESS_MEMORY_COUNTERS_EX)
    if not pm.GetProcessMemoryInfo(h, ctypes.byref(c), c.cb):
        return None
    return int(c.WorkingSetSize), int(c.PeakWorkingSetSize)


def run_process(argv, timeout=900):
    t0 = time.perf_counter()
    kwargs = {}
    if os.name == "nt":
        kwargs["creationflags"] = CREATE_NO_WINDOW
    p = subprocess.Popen(argv, stdout=subprocess.PIPE, stderr=subprocess.PIPE, **kwargs)
    hproc = None
    k = pm = None
    sampler = None
    stop = threading.Event()
    samples = []
    if os.name == "nt":
        try:
            k, pm = _win_api()
            hproc = k.OpenProcess(0x1000 | 0x0400 | 0x0010, False, p.pid)
        except Exception:
            hproc = None
            k = pm = None
        if hproc and pm is not None:
            def _sample():
                while not stop.is_set():
                    mem = _proc_mem(pm, hproc)
                    if mem:
                        samples.append(mem[0])
                    if stop.wait(0.025):
                        break
            sampler = threading.Thread(target=_sample, daemon=True)
            sampler.start()
    timed_out = False
    try:
        out_b, err_b = p.communicate(timeout=timeout)
    except subprocess.TimeoutExpired:
        timed_out = True
        p.kill()
        out_b, err_b = p.communicate()
    wall = time.perf_counter() - t0
    rc = p.returncode
    stop.set()
    if sampler is not None:
        sampler.join(timeout=0.5)
    cpu_user = cpu_sys = peak_rss_mb = None
    platform_tag = "unknown"
    if os.name == "nt" and hproc:
        try:
            times = _proc_times(k, hproc)
            if times:
                cpu_user, cpu_sys = times
            mem = _proc_mem(pm, hproc)
            if mem and mem[1] > 0:
                peak_rss_mb = mem[1] / 1048576.0
            elif samples:
                peak_rss_mb = max(samples) / 1048576.0
            platform_tag = "windows"
        finally:
            k.CloseHandle(hproc)
    elif os.name != "nt":
        import resource  # noqa: PLC0415
        ru = resource.getrusage(resource.RUSAGE_CHILDREN)
        cpu_user = ru.ru_utime
        cpu_sys = ru.ru_stime
        peak_rss_mb = ru.ru_maxrss / 1024.0
        platform_tag = "fallback"
    else:
        platform_tag = "fallback"
        if samples:
            peak_rss_mb = max(samples) / 1048576.0
    stdout = (out_b or b"").decode("utf-8", errors="replace")
    stderr = (err_b or b"").decode("utf-8", errors="replace")
    return {
        "rc": rc,
        "timed_out": timed_out,
        "wall_s": wall,
        "cpu_user_s": float(cpu_user or 0.0),
        "cpu_sys_s": float(cpu_sys or 0.0),
        "cpu_total_s": float((cpu_user or 0.0) + (cpu_sys or 0.0)),
        "peak_rss_mb": peak_rss_mb,
        "platform": platform_tag,
        "stdout": stdout,
        "stderr": stderr,
    }


def _tail_lines(text, n):
    lines = [ln for ln in (text or "").splitlines() if ln.strip() != ""]
    return lines[-n:]


def sha256_file(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def host_info():
    info = {
        "cpu": platform.processor() or os.environ.get("PROCESSOR_IDENTIFIER", "unknown"),
        "cores": os.cpu_count(),
        "ram_mb": None,
        "os": platform.platform(),
        "python": platform.python_version(),
        "numpy": np.__version__,
        "scipy": scipy.__version__,
    }
    if os.name == "nt":
        try:
            k = ctypes.WinDLL("kernel32", use_last_error=True)
            st = MEMORYSTATUSEX()
            st.dwLength = ctypes.sizeof(MEMORYSTATUSEX)
            if k.GlobalMemoryStatusEx(ctypes.byref(st)):
                info["ram_mb"] = int(st.ullTotalPhys // (1024 * 1024))
        except Exception:
            pass
    return info


def exe_block(exe_path, repo_root):
    p = Path(exe_path)
    if not p.is_file():
        raise FileNotFoundError("render exe not found: %s" % p)
    try:
        rel = str(p.resolve().relative_to(Path(repo_root).resolve()))
    except ValueError:
        rel = str(p)
    mt = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime(p.stat().st_mtime))
    return {"path": rel.replace("/", "\\"), "sha256": sha256_file(p), "mtime_utc": mt}


def render_key(exe_sha, system, pitch, tempo, input_sha, bin_sha=None):
    payload = {
        "exe_sha": exe_sha,
        "bin_sha": bin_sha or "",
        "command": system["command"],
        "pitch": round(float(pitch), 4),
        "tempo": round(float(tempo), 4),
        "input_sha": input_sha,
    }
    return hashlib.sha256(json.dumps(payload, sort_keys=True).encode("utf-8")).hexdigest()


def load_render_wav(path):
    """Returns (wav_dict, None) or (None, 'rc'/'header: reason')."""
    p = Path(path)
    if not p.is_file():
        return None, "rc"
    try:
        w = wav.read_wav(str(p))
    except Exception as e:  # noqa: BLE001 - header validation is the gate
        return None, "header: %s" % e
    if w["rate"] != 48000 or w["channels"] != 2:
        return None, "header: rate=%d channels=%d (need 48000/2)" % (w["rate"], w["channels"])
    return w, None


def render_cell(run_dir, cache_dir, exe_path, exe_sha, system_name, system, item, pitch, tempo,
                input_path, input_sha, repeats=1, bench=False, cand_exe=None, r3_exe=None):
    """Render one (system, item, cell) sequentially, using the cache unless bench.

    Returns (meta, out_path). meta has rc, cached, resource numbers, log_tail.
    """
    run_dir = Path(run_dir)
    cid = sysreg.cell_id(item["id"], pitch, tempo)
    out_path = run_dir / "renders" / system_name / (cid + ".wav")
    log_path = run_dir / "logs" / ("%s__%s.log" % (system_name, cid))
    out_path.parent.mkdir(parents=True, exist_ok=True)
    log_path.parent.mkdir(parents=True, exist_ok=True)
    first_argv = sysreg.expand_command(system, exe_path, input_path, out_path, pitch, tempo, cand_exe, r3_exe)
    bin_sha = ""
    try:
        if Path(first_argv[0]).is_file():
            bin_sha = sha256_file(first_argv[0])
    except OSError:
        bin_sha = ""
    key = render_key(exe_sha, system, pitch, tempo, input_sha, bin_sha)
    cdir = Path(cache_dir) / "renders" / key[:20]

    if not bench and cdir.is_dir() and (cdir / "out.wav").is_file() and (cdir / "meta.json").is_file():
        shutil.copyfile(cdir / "out.wav", out_path)
        with open(cdir / "meta.json", "r", encoding="utf-8") as f:
            meta = json.load(f)
        meta["cached"] = True
        so = (cdir / "stdout.log").read_text(encoding="utf-8") if (cdir / "stdout.log").is_file() else ""
        se = (cdir / "stderr.log").read_text(encoding="utf-8") if (cdir / "stderr.log").is_file() else ""
        log_path.write_text(so + se, encoding="utf-8", newline="\n")
        return meta, out_path

    n = max(1, int(repeats))
    runs = []
    for _ in range(n):
        if out_path.exists():
            try:
                out_path.unlink()
            except OSError:
                pass
        argv = sysreg.expand_command(system, exe_path, input_path, out_path, pitch, tempo, cand_exe, r3_exe)
        res = run_process(argv, timeout=900)
        res["argv"] = argv
        runs.append(res)
    good = [r for r in runs if r["rc"] == 0]
    pick = good[0] if good else runs[-1]
    meta = {
        "rc": pick["rc"],
        "cached": False,
        "timed_out": any(r["timed_out"] for r in runs),
        "wall_s": round(float(statistics.median([r["wall_s"] for r in (good or runs)])), 4),
        "cpu_user_s": round(float(statistics.median([r["cpu_user_s"] for r in (good or runs)])), 4),
        "cpu_sys_s": round(float(statistics.median([r["cpu_sys_s"] for r in (good or runs)])), 4),
        "cpu_total_s": round(float(statistics.median([r["cpu_total_s"] for r in (good or runs)])), 4),
        "peak_rss_mb": (round(float(statistics.median([r["peak_rss_mb"] for r in (good or runs)
                                                       if r["peak_rss_mb"] is not None])), 2)
                        if any(r["peak_rss_mb"] is not None for r in (good or runs)) else None),
        "platform": pick["platform"],
        "resource_platform": pick["platform"],
        "repeats": n,
        "argv": pick["argv"],
        "stdout_tail": _tail_lines(pick["stdout"], 3),
        "stderr_tail": _tail_lines(pick["stderr"], 3),
        "log_tail": _tail_lines(pick["stdout"] + "\n" + pick["stderr"], 3),
    }
    full_log = ""
    for i, r in enumerate(runs):
        full_log += "--- run %d rc=%s wall=%.3fs ---\n%s%s" % (i + 1, r["rc"], r["wall_s"], r["stdout"], r["stderr"])
    log_path.write_text(full_log, encoding="utf-8", newline="\n")
    if meta["rc"] == 0 and out_path.is_file():
        cdir.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(out_path, cdir / "out.wav")
        with open(cdir / "meta.json", "w", encoding="utf-8", newline="\n") as f:
            json.dump(meta, f, indent=1, sort_keys=True)
        (cdir / "stdout.log").write_text(pick["stdout"], encoding="utf-8", newline="\n")
        (cdir / "stderr.log").write_text(pick["stderr"], encoding="utf-8", newline="\n")
    return meta, out_path


def render_meta_short(meta):
    """The subset analyze_cell consumes."""
    return {
        "rc": meta.get("rc"),
        "cached": meta.get("cached", False),
        "wall_s": meta.get("wall_s", 0.0),
        "cpu_user_s": meta.get("cpu_user_s", 0.0),
        "cpu_sys_s": meta.get("cpu_sys_s", 0.0),
        "cpu_total_s": meta.get("cpu_total_s", 0.0),
        "peak_rss_mb": meta.get("peak_rss_mb"),
        "log_tail": meta.get("log_tail", []),
        "resource_platform": meta.get("resource_platform", meta.get("platform", "unknown")),
    }

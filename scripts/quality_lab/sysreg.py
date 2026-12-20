"""System registry (systems.json) loading, validation, command expansion and semantics."""
import json
import math
import re

ID_RE = re.compile(r"^[a-z][a-z0-9_]{1,31}$")
ROLES = ("baseline", "candidate")
FORMANT_POLICIES = ("shifted", "preserved", "n/a")
LENGTH_POLICIES = ("exact", "rt_lead_tail")


class RegistryError(Exception):
    pass


def load_systems(path):
    with open(path, "r", encoding="utf-8") as f:
        data = json.load(f)
    if data.get("schema_version") != 1:
        raise RegistryError("systems.json: unsupported schema_version")
    systems = data.get("systems")
    if not isinstance(systems, dict) or "base_r3" not in systems:
        raise RegistryError("systems.json: missing systems map or required base_r3")
    for name, s in systems.items():
        if not ID_RE.match(name):
            raise RegistryError("bad system id %r" % name)
        if name.startswith("base_") and s.get("role") != "baseline":
            raise RegistryError("%s: base_ prefix requires role=baseline" % name)
        if name.startswith("cand_") and s.get("role") != "candidate":
            raise RegistryError("%s: cand_ prefix requires role=candidate" % name)
        if s.get("role") not in ROLES:
            raise RegistryError("%s: bad role" % name)
        sem = s.get("stage_semantics") or {}
        if not isinstance(sem.get("couples_pitch_tempo"), bool):
            raise RegistryError("%s: stage_semantics.couples_pitch_tempo must be bool" % name)
        if s.get("formant_policy") not in FORMANT_POLICIES:
            raise RegistryError("%s: bad formant_policy" % name)
        if s.get("length_policy") not in LENGTH_POLICIES:
            raise RegistryError("%s: bad length_policy" % name)
        ps = s.get("param_support") or {}
        if not (isinstance(ps.get("pitch_st"), list) and len(ps["pitch_st"]) == 2):
            raise RegistryError("%s: param_support.pitch_st must be [lo, hi]" % name)
        if not (isinstance(ps.get("tempo"), list) and len(ps["tempo"]) == 2):
            raise RegistryError("%s: param_support.tempo must be [lo, hi]" % name)
        cmd = s.get("command")
        if not isinstance(cmd, list) or not cmd or not all(isinstance(c, str) for c in cmd):
            raise RegistryError("%s: command must be a non-empty list of strings" % name)
        for tok in ("{in}", "{out}"):
            if not any(tok in c for c in cmd):
                raise RegistryError("%s: command template missing %s" % (name, tok))
        if not any(("{exe}" in c) or ("{cand_exe}" in c) or ("{r3_exe}" in c) for c in cmd):
            raise RegistryError("%s: command template needs {exe}, {cand_exe} or {r3_exe}" % name)
    return data


def format_pitch(pitch):
    p = float(pitch)
    return ("%+d" % int(round(p))) if abs(p - round(p)) < 1e-9 else ("%+.2f" % p)


def format_tempo(tempo):
    return "%.2f" % float(tempo)


def cell_id(item_id, pitch, tempo):
    return "%s__p%s__t%s" % (item_id, format_pitch(pitch), format_tempo(tempo))


def param_supported(system, pitch, tempo):
    ps = system["param_support"]
    lo, hi = ps["pitch_st"]
    tlo, thi = ps["tempo"]
    return (lo - 1e-9) <= float(pitch) <= (hi + 1e-9) and (tlo - 1e-9) <= float(tempo) <= (thi + 1e-9)


def uses_r3_exe(system):
    return any("{r3_exe}" in t for t in system["command"])


def expand_command(system, exe, in_path, out_path, pitch, tempo, cand_exe=None, r3_exe=None):
    if cand_exe is None and any("{cand_exe}" in t for t in system["command"]):
        raise RegistryError("command template uses {cand_exe} but no candidate exe was supplied")
    if r3_exe is None and uses_r3_exe(system):
        raise RegistryError("command template uses {r3_exe} but no legacy R3 exe was supplied")
    subs = {
        "{exe}": str(exe),
        "{cand_exe}": str(cand_exe) if cand_exe is not None else "",
        "{r3_exe}": str(r3_exe) if r3_exe is not None else "",
        "{in}": str(in_path),
        "{out}": str(out_path),
        "{pitch}": format_pitch(pitch),
        "{tempo}": format_tempo(tempo),
    }
    out = []
    for tok in system["command"]:
        for k, v in subs.items():
            tok = tok.replace(k, v)
        out.append(tok)
    return out


def sem_tuple(system, pitch, tempo):
    """Return (dur_scale, freq_scale) per spec 05 section 2.3.

    pitch-preserving: dur_scale = 1/beta, freq_scale = 2^(pitch/12)
    tape (coupled):   dur_scale = 1/(beta * 2^(pitch/12)), freq_scale = beta * 2^(pitch/12)
    """
    r_p = 2.0 ** (float(pitch) / 12.0)
    beta = float(tempo)
    if system["stage_semantics"]["couples_pitch_tempo"]:
        return 1.0 / (beta * r_p), beta * r_p
    return 1.0 / beta, r_p


def load_matrices(path):
    with open(path, "r", encoding="utf-8") as f:
        data = json.load(f)
    if data.get("schema_version") != 1:
        raise RegistryError("matrices.json: unsupported schema_version")
    return data

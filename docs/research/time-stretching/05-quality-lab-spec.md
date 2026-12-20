# Quality Lab Specification (05)

**Status:** design specification, 2026-12-19. Not implemented. No file other than this one was changed.
**Scope:** a local, deterministic, Python + existing Rust render CLI harness that *screens* candidate time-stretch/pitch-shift systems against the current Rubber Band R3 baseline and *reduces owner listening* to the cells that matter. It does not evaluate TSM quality by itself.
**Basis:** `01-fundamentals.md`, `02-codebases.md`, `03-evaluation.md`, `04-soundapp-current-state.md`, `scripts/audiotest/*`, and the current render CLI in `crates/soundapp/src/main.rs` / `audio.rs` (read 2026-12-19).

---

## 0. Purpose, non-goals, and the honesty rule

**What the lab does**

1. Renders a fixed, stratified corpus through a named system set (baselines + one candidate) over a fixed parameter matrix, with the existing `soundapp_r.exe --render` path or a candidate's adapter.
2. Computes deterministic, named diagnostic metrics on every render (duration, pitch, onset/smear/echo, modulation/phase proxies, stereo/mono, formant envelope, clicks/dropouts, loudness/true peak, CPU/RSS).
3. Compares each candidate metric with **R3's metric on the same item and parameter cell**, and raises *relative* flags when the candidate is worse beyond a provisional tolerance.
4. Emits JSON + CSV + a static HTML report, and builds **blind loudness-matched A/B bundles** (R3 vs candidate) for the owner to judge by ear. Only the flagged cells are bundled.
5. Records enough environment, binary, manifest and threshold provenance to reproduce a run byte-for-byte (except timestamps).

**What the lab must not do**

- It must **never produce a single composite quality score, grade, or pass/fail verdict on quality**. 03 §0, §4.7, §13.1, §14 establish that no validated TSM quality metric exists; PEAQ/PEMO-Q need time alignment and were never validated on TSM; TSM-OMOQ is a research predictor trained on one constant-ratio, mono, 44.1 kHz dataset. Every metric here is a *diagnostic* ([PROPOSED], 03 §4.8).
- It must not invent absolute quality thresholds. The **only** absolute numbers are (a) arithmetic/structural contract gates (§9.1) and (b) measurement-resolution floors. Everything else is a delta against R3 on the same cell (§9.2).
- It must not hide a failure. Missing render, non-finite output, silence, clipping, or an unalignable cell is a **fail**, never a zero or an omitted row.
- It must not attribute a difference to quality. A flag says "listen here", nothing more.

**Ratings semantics**

- SoundApp's `--tempo` is the **speed factor β** (2.0 = twice as fast, output half as long). Rubber Band's API `setTimeRatio` is the inverse α = 1/β (`04 §4.1`). The lab works in β and semitones only; no table in the lab compares α and β.
- `pitch_st` is semitones; frequency ratio `r_p = 2^(pitch_st/12)`.

---

## 1. Runtime, dependencies, environment constraints

Verified on the development machine (2026-12-19):

| Item | State | Consequence for the spec |
|---|---|---|
| Python | 3.13.7 | stdlib `wave`, `json`, `csv`, `html`, `hashlib`, `subprocess`, `ctypes`, `argparse`, `statistics` |
| numpy | 2.3.5 (present) | all array math |
| scipy | 1.16.3 (present) | `scipy.io.wavfile`, `scipy.signal` (STFT, resample_poly, sosfilt, find_peaks, correlate) |
| `soundfile`, `pyloudnorm`, `matplotlib` | **not installed** | WAV I/O via `scipy.io.wavfile`; BS.1770 implemented in numpy (§8.9); reports are hand-written HTML + inline SVG |
| FFmpeg | present under `.deps` (`.deps\ffmpeg\bin\ffmpeg.exe`, `.deps\ffmpeg-extract\...`) | used **only** by the one-time corpus `prepare` step; discovered from `SOUNDAPP_FFMPEG_BIN`, else `PATH`, else `.deps\**\ffmpeg.exe`; hard error if absent |
| `soundapp_r.exe` | `target\release\soundapp_r.exe` (6,191,616 bytes, 2026-12-06) | render entry point; its SHA-256 is recorded in every run |

Constraints:

- **Windows-first.** CPU time and RSS are read via `ctypes` (`kernel32.GetProcessTimes`, `psapi.GetProcessMemoryInfo` on the child handle). On non-Windows the fallback is `resource.getrusage(RUSAGE_CHILDREN)`; the report marks the fields `platform: "fallback"`.
- No services, no network at analysis time, no background daemons. One Python process; renders are sequential child processes (parallelism is optional and off by default so CPU/RSS numbers stay comparable).
- All generated artefacts live under `target/quality-lab/` (inside the git-ignored `target/` tree). Only `scripts/quality_lab/` code, `corpus/manifest.json`, and this document are tracked. Third-party audio stays out of git (see §4.4).
- The lab never launches the GUI, never takes focus, never writes to `target\release\user.json`.

---

## 2. Systems: roles, naming, registry, CLI adapter

### 2.1 Roles and ids

- **Baselines** — prefix `base_`. Required for any run:
  - `base_r3` — the current production PitchTime path: Rubber Band R3 via `soundapp_r.exe --render` with `--pitch` / `--tempo` and no `--formant`. Option bits actually set in `audio.rs:1184-1186`: `OptionProcessRealTime | OptionChannelsTogether | OptionEngineFiner`; pitch mode default (`PitchHighSpeed`), window default, threading auto (R3 is single-threaded), formant **shifted** (`04 §2.2`).
  - `base_r3_formant` — same with `--formant` (`OptionFormantPreserved`). Valid only when the stage is active; with `pitch=0 ∧ tempo=1` the CLI ignores the flag (`StageKind::of` tests only pitch and tempo, `audio.rs` ~1384-1394).
  - `base_tape` — Tape path with `--tape <pitch>` (+ `--tempo`). Offline render forces `hq = true` (Lanczos-4, `main.rs:9153`), whereas the live default is cubic (`sw_hq_mode: false` in `target\release\user.json`). `base_tape` is therefore the offline-Tape reference, not live Tape.
  - `base_pass` — neutral render (no pitch/tempo), i.e. FFmpeg decode + resample to 48 kHz float32 stereo. This is the *decode round-trip*, not the raw corpus WAV; source-referenced metrics always compare against the corpus WAV.
- **Candidates** — prefix `cand_<stretcher>_<variant>`, lowercase slug `^[a-z][a-z0-9_]{1,31}$` (e.g. `cand_tsrs_v0`, `cand_stretch_a1`).
- Reserved **item** ids: `^[a-z0-9]+(_[a-z0-9]+)*$`.

### 2.2 Cell and file naming grammar

- **Cell** (one item × one parameter point): `cell_id = "<item>__p<±N>__t<tempo:2dp>"` (e.g. `syn_clicks_250__p+5__t0.80`, `syn_sine_1k__p+0__t1.00`).
- **Parameter-tag**: `p<pitch>` (signed integer semitones, always with sign), `t<tempo>` two decimals.
- **Render file**: `<run_dir>/renders/<system>/<item>__p<±N>__t<tempo>.wav`.
- **Run id**: `<YYYYMMDD-HHMMSS>_<profile>_<sha1(run_config)[:6]>`. `run_config` = manifest snapshot + systems file + matrix + thresholds, canonical JSON; so the same configuration always has the same config hash.
- No system or candidate name ever appears in a blind-bundle filename (§11).

### 2.3 System registry (`scripts/quality_lab/systems.json`, tracked)

```json
{
  "schema_version": 1,
  "systems": {
    "base_r3": {
      "role": "baseline",
      "description": "Rubber Band R3 Finer, RT mode, channels-together, formant shifted (soundapp --render PitchTime)",
      "stage_semantics": { "couples_pitch_tempo": false },
      "formant_policy": "shifted",
      "length_policy": "rt_lead_tail",
      "param_support": { "pitch_st": [-12, 12], "tempo": [0.5, 2.0], "formant": false },
      "command": ["{exe}", "--render", "{in}", "--out", "{out}", "--pitch", "{pitch}", "--tempo", "{tempo}"]
    },
    "base_r3_formant": {
      "role": "baseline",
      "stage_semantics": { "couples_pitch_tempo": false },
      "formant_policy": "preserved",
      "length_policy": "rt_lead_tail",
      "param_support": { "pitch_st": [-12, 12], "tempo": [0.5, 2.0], "formant": true },
      "command": ["{exe}", "--render", "{in}", "--out", "{out}", "--pitch", "{pitch}", "--tempo", "{tempo}", "--formant"]
    },
    "base_tape": {
      "role": "baseline",
      "stage_semantics": { "couples_pitch_tempo": true },
      "formant_policy": "n/a",
      "length_policy": "rt_lead_tail",
      "param_support": { "pitch_st": [-12, 12], "tempo": [0.5, 2.0], "formant": false },
      "command": ["{exe}", "--render", "{in}", "--out", "{out}", "--tape", "{pitch}", "--tempo", "{tempo}"]
    },
    "cand_example_v0": {
      "role": "candidate",
      "stage_semantics": { "couples_pitch_tempo": false },
      "formant_policy": "shifted",
      "length_policy": "exact",
      "param_support": { "pitch_st": [-12, 12], "tempo": [0.5, 1.5], "formant": false },
      "command": ["{exe}", "--render", "{in}", "--out", "{out}", "--pitch", "{pitch}", "--tempo", "{tempo}", "--stretcher", "example_v0"]
    }
  }
}
```

Fields and what depends on them:

- `stage_semantics.couples_pitch_tempo`:
  - `false` (pitch-preserving stretcher): `dur_scale = 1/β`, `freq_scale = r_p`.
  - `true` (Tape; step = `tempo·2^(pitch/12)`): `dur_scale = 1/(β·r_p)`, `freq_scale = β·r_p`. Confirmed by the existing Tape sanity rows in `run_matrix.ps1` (tempo 0.5 → 500 Hz; `--tape 5`, tempo 1 → 1334.8 Hz). Without this, every Tape cell is scored against the wrong expected duration and pitch.
- `formant_policy`: `shifted` | `preserved` | `n/a`; selects the LTAS target envelope (§8.7).
- `length_policy`: `"exact"` — the system claims `frames_out == round(frames_in / dur_scale)`; violating it by > 1 sample is a contract fail (§9.1). `"rt_lead_tail"` — real-time lead/tail is permitted; length is measured and compared to R3 only. (R3's own renders are ~0.4–2.7 % long: `sine_p0_t0.5.wav` = 20.090 s vs 20.000 s expected.)
- `param_support`: a cell outside the range is skipped for that system and recorded in the report as `skipped (unsupported)`; never silently rendered.

### 2.4 CLI adapter contract (current gap)

- The only renderer today is `soundapp_r.exe --render <in> --out <out.wav> [--pitch st] [--tempo ratio] [--formant|--no-formant] [--tape st] [--limit s] [--trk-*]` (`main.rs:9002-9016`, dispatch `9139-9192`). It prints one line `[render] in=.. out=.. mode=.. pitch=.. tempo=.. -> path` and exits 0/1. Output is IEEE-float32, 2 channels, 48 000 Hz (`write_wav_f32`, `audio.rs:2668+`).
- **There is no engine/stretcher selector.** A candidate cannot be selected by flag until one is added (expected shape: `--stretcher <id>`, or a standalone render binary). The lab treats this as configuration only: a candidate is one new entry in `systems.json` with its own `command` template. **No Rust change is required for M0.**
- Every command must write the WAV to `{out}`, exit 0 on success, and keep stdout/stderr short (captured to `logs/<system>__<tag>.log`, tail 40 lines kept in JSON).
- The harness verifies the output header itself (rate = 48000, channels = 2, IEEE float or PCM16/24/32 accepted and converted to float64; anything else = fail). It does not trust the CLI's printed string; `out_secs` is recomputed from the file length.

---

## 3. Directory layout (exact)

```
soundApp_R/
  scripts/
    quality_lab/                       tracked code (new; scripts/audiotest/* stays untouched)
      lab.py                           single entry point (subcommands below)
      sysreg.py                        systems.json load/validate; command expansion
      manifest.py                      corpus manifest load/validate; prepare (excerpts)
      render.py                        child-process render, CPU/RSS capture, repeat handling
      wav.py                           load, header check, mono mix, envelopes, alignment helpers
      metrics/
        __init__.py                    registry: metric name -> (function, unit, applies-to predicate)
        length.py  pitch.py  onset.py  tonal.py  stereo.py  formant.py  defects.py  loudness.py  resources.py
      thresholds.json                  provisional relative-to-R3 flags (§9.2), editable without code
      systems.json                     §2.3
      report.py                        results.json, summary.csv, flags.csv, report.html
      ab.py                            blind bundle builder + key + answers parser
      tests/
        test_metrics.py                synthetic-signal unit tests (no audio files needed)
        test_wav.py test_manifest.py
    audiotest/                         existing; untouched (gen_signals.py reused for the synthetic corpus)
  corpus/
    manifest.json                      tracked; item definitions (§4)
    audio/                             prepared 48 kHz stereo float WAV excerpts (third-party audio git-ignored)
    .gitignore                         "audio/*" except "audio/synthetic/*.wav" (generated, deterministic)
  target/quality-lab/                  generated; git-ignored with target/
    runs/<run_id>/
      run.json                         config snapshot: manifest, systems, matrix, thresholds, exe sha256, host
      renders/<system>/<item>__p<p>__t<t>.wav
      logs/<system>__<item>__p<p>__t<t>.log
      results.json                     §10.1 full structured results
      summary.csv                      §10.2
      flags.csv                        §10.3
      report.html                      §10.4
      ab/
        bundle_<k>/
          bundle.json                  blind stimulus list (no system names)
          index.html                   offline player: <audio controls> + answer template
          <opaque>.wav                 loudness-matched excerpts
          instructions.txt
        key_<k>.json                   unblinded key + applied gains + triggering flags
        answers_<k>.json               owner replies (copied from the template, filled by hand)
```

`lab.py` subcommands: `prepare` (corpus excerpts), `run` (render matrix), `analyze` (metrics only, from existing renders), `report`, `bundle`, `score`, `selftest`.
`scripts/audiotest/gen_signals.py` is reused as-is to produce the synthetic core WAVs (1 kHz sine, sweep, 250 ms clicks, 10 s, 48 kHz stereo 16-bit). New synthetic items (§4.3) are generated by `manifest.py` using the same writer conventions.

---

## 4. Corpus manifest

### 4.1 Format (`corpus/manifest.json`, tracked)

```json
{
  "manifest_version": 1,
  "items": [
    {
      "id": "syn_clicks_250",
      "class": "synthetic.clicks",
      "tier": "core",
      "path": "synthetic/clicks_10s.wav",
      "sha256": "…64 hex…",
      "sample_rate": 48000,
      "channels": 2,
      "frames": 480000,
      "source": "scripts/audiotest/gen_signals.py",
      "license": "generated",
      "tags": ["impulsive", "click_train", "stereo_correlated"],
      "ground_truth": { "kind": "clicks", "period_s": 0.25, "first_s": 0.0, "amplitude": 0.9 },
      "probe_window": null,
      "notes": ""
    },
    {
      "id": "mus_piano_01",
      "class": "music.plucked_struck",
      "tier": "full",
      "path": "audio/mus_piano_01.wav",
      "sha256": "…",
      "sample_rate": 48000, "channels": 2, "frames": 480000,
      "source": "…origin file, start_s, end_s…",
      "license": "see provenance",
      "tags": ["piano", "transient", "harmonic", "decaying"],
      "ground_truth": null,
      "probe_window": [2.0, 6.0],
      "notes": ""
    }
  ]
}
```

Rules:

- `path` is relative to `corpus/`; `sha256` is over the file bytes and is verified on every load (mismatch = hard error — a silently changing corpus invalidates comparisons).
- Every item must be 48 000 Hz, stereo, ≤ 30 s. Synthetic items retain their defined levels. Real-world diverse excerpts receive one fixed, recorded linear gain to a sample peak of 0.5 (−6.02 dBFS) so hot masters cannot invalidate both engines through clipping; there is no time-varying gain or dynamics processing. Analysis uses the prepared source consistently, and only the A/B bundle gets additional loudness matching (§7.4).
- `tier`: `"core"` items are used by the `iter` profile; `"full"` adds the rest. A run always uses every item whose tier is in the profile.
- `ground_truth.kind`: `"clicks"` (`period_s` and/or explicit `times_s`), `"sine"` (`f0_hz`), `"harmonic"` (`f0_hz`, `harmonics` list or count), `"f0_track"` (`times_s`, `f0_hz` arrays sampled from the source, e.g. YIN on a sung note), or `null`. Ground truth is used only by the metrics that need it; all other metrics are reference-free or source-referenced.
- `probe_window` `[start_s, end_s]` in **source** time marks the steady region used by tonal/formant metrics (after alignment it maps to `t_out = t_in·dur_scale + lag`). Default: middle 2 s of the source mapped to output.

### 4.2 Content classes (stratification, from 03 §5.1)

`synthetic.sine`, `synthetic.clicks`, `synthetic.harmonic`, `synthetic.antiphase`, `synthetic.hardpan`, `synthetic.noise`,
`music.percussive`, `music.plucked_struck`, `music.sustained_harmonic`, `music.polyphonic`, `music.lowfreq_transient`, `music.noise_ambient`,
`voice.speech`, `voice.singing`, `edge.silence_fade`.

The manifest must have ≥ 1 item in each class for a `full` run and ≥ 1 item from the italicised core classes for `iter`: `synthetic.sine`, `synthetic.clicks`, `music.plucked_struck`, `music.polyphonic`, `voice.speech`, `synthetic.hardpan`.

### 4.3 Synthetic items (deterministic, generated by `manifest.py`)

| id | content | purpose |
|---|---|---|
| `syn_sine_1k` | 1 kHz sine, 0.5 amp, 10 s, dual-mono | pitch/cents, THD+N, AM, phase jitter |
| `syn_sweep` | log 20 Hz→20 kHz chirp, 10 s | phase-vocoder behaviour across frequency |
| `syn_clicks_250` | 1-sample impulses, period 250 ms, amp 0.9, 10 s | onset timing, smear, echoes, missed/extra |
| `syn_clicks_40` | impulses every 40 ms, 4 s | doubling/skipping at the spacing limit |
| `syn_harm_220` | 220 Hz harmonic complex, 12 harmonics 1/k, 8 s | harmonic fidelity, inharmonic residual |
| `syn_antiphase_1k` | L = +sin(1 kHz), R = −sin(1 kHz), 6 s | mono loss, channel coherence |
| `syn_hardpan` | 250 ms impulses on L only + steady 440 Hz sine on R, 6 s | image stability, per-channel drift |

### 4.4 Prepare step and licensing

`lab.py prepare` decodes each `source` (file + `start_s` + `dur_s`) to `corpus/audio/...wav` with the pinned FFmpeg (`-ss <start> -t <dur> -ac 2 -ar 48000 -c:a pcm_f32le`) and records the resulting `sha256`/`frames`. Third-party excerpts under `corpus/audio/` are **not committed**; only `corpus/manifest.json` (provenance + hashes) and the generated synthetic WAVs are tracked. Existing media available on this machine: `Y:\Test Files\Murr_01.mp3` and fallback `D:\Work\_GIT\SoundApp\_Material\mixer_media\Again\01.m4a` (`run_matrix.ps1`); both are SMB/local paths that another machine may not have — a missing source is a prepare-time error telling the user which items could not be built, never a silent skip.

---

## 5. Render matrix and profiles

The matrix is the Cartesian product **items(profile) × cells(profile) × systems(run)**. Everything is pre-registered in `run.json`; nothing is chosen adaptively.

### 5.1 Cells

| group | pitch_st | tempo β | iter | full | stress |
|---|---|---:|---:|---:|---:|
| identity control | 0 | 1.0 | ✔ | ✔ | ✔ |
| pure time | 0 | 0.5, 0.75, 0.8, 1.25, 1.5 | 0.5, 0.8, 1.25 | all 5 | + 0.25, 2.0 |
| near-unity | 0 | 0.99, 1.01 | — | ✔ | ✔ |
| pure pitch | −12, −7, −5, +5, +7, +12 | 1.0 | −7, +5 | all 6 | ✔ |
| combined | (−5, 0.8), (−5, 1.25), (+5, 0.8), (+5, 1.25) | | (+5, 0.8), (+5, 1.25) | all 4 | ✔ |
| extremes | (−12, 0.5), (+12, 1.5) | | — | — | ✔ |
| formant arm | +7, −7, +12 | 1.0 | — | on formant-capable items only | ✔ |

- `iter`: **8 cells** (control, 0/0.5, 0/0.8, 0/1.25, −7/1.0, +5/1.0, +5/0.8, +5/1.25) × **6 core items** × 2 systems = **96 renders**.
- `full`: **17 cells** × 22 items (6 synthetic + 16 natural) × 2 systems = **748 renders**; the formant arm adds 3 cells × 3 items × 2 systems = 18. Deliberately not the full Cartesian product (pitches × tempos): 03 §6.9's M3 sweep is reduced to pure-time, pure-pitch, combined-corner and near-unity groups so the run stays bounded.
- `stress`: adds 5 extreme cells; opt-in only, never part of a routine loop.
- The **inverse pair rule** (03 §6.1: slowing is harder than speeding up) is satisfied by having both 0.5 and 1.5 (full) / 0.5 and 1.25 (iter minimal pair) and both signs of pitch.
- The **direction rule**: 03 §6.1 — report both β and 1/β. `iter` contains 0.8 and 1.25 (exact inverse pair) and 0.5 without 2.0; `full` contains 0.5/1.5 and 0.75/1.25; 2.0 is only in `stress` because the UI caps tempo at 150 % (`04 §4.1`).

### 5.2 System sets per profile

- `iter` / `full`: `base_r3` + exactly one `cand_*`. (Optionally `base_tape` when the candidate claims Tape replacement; `base_pass` only for the identity control cell.)
- `formant` arm: `base_r3_formant` + a candidate whose registry `formant_policy == "preserved"`.
- A run with no candidate (baselines only) is legal: it produces the R3 reference table for the corpus.

### 5.3 Sizing rationale

Renders are sequential; R3 in RT mode at 48 kHz processes ~10 s of audio well under a second. `iter` is bounded to roughly one to two minutes of wall time including analysis (96 renders + 96 metric passes at ≤ 2 s each). `full` is ~12–20 min, acceptable for a nightly/manual gate once per candidate milestone, not per edit.

---

## 6. Render execution and capture

Per (system, cell):

1. Build the command from `systems.json`; `{exe}` = `target\release\soundapp_r.exe` (overridable with `--exe`), `{pitch}` = integer semitones, `{tempo}` = two-decimal speed factor.
2. Spawn with `subprocess.Popen(stdout=PIPE, stderr=PIPE)`; keep the Windows process handle open. While running, **sample** the process memory every 25 ms (see §8.10) as a fallback; after exit read `GetProcessTimes` (user+kernel) and `GetProcessMemoryInfo` (peak working set) before closing the handle.
3. Record `rc`, `wall_s`, `cpu_user_s`, `cpu_sys_s`, `peak_rss_mb`, stdout/stderr tail (last 40 lines to log; last 3 lines to JSON).
4. Validate the WAV header: RIFF/WAVE, `rate == 48000`, `channels == 2`, format tag 3 (IEEE float 32) or PCM 16/24/32; then load `L`, `R` as float64.
5. Compute all applicable metrics (§8). A metric that cannot apply (no ground truth, unalignable, unsupported) is `null` with a note string in `metric_notes` — never a placeholder number.
6. `--repeat N` (default 1 in `iter`, 3 in `full` for CPU/RSS only when `--bench` is passed): analysis runs once on the first render; resource numbers are the median across repeats.

Renders are cached by `(exe_sha256, system, command, input_sha256)`; a cache hit is recorded as `"cached": true` and excluded from CPU/RSS statistics unless `--bench` forces re-rendering.

---

## 7. WAV handling, alignment, and loudness normalisation rules

### 7.1 Common definitions

- `sr = 48000`, `x = [L, R]` float64, `frames = len(L)`, `m = (L+R)/2` (mono mix used **only** where a metric says "mono").
- `dur_scale`, `freq_scale` from the system's `stage_semantics` (§2.3): `dur_scale = 1/β` (pitch-preserving) or `1/(β·r_p)` (Tape); `freq_scale = r_p` or `β·r_p`.
- `expected_frames = frames_in · dur_scale`.
- Time in output seconds `t_out`; the nominal input time is `t_in = t_out / dur_scale`.

### 7.2 Global alignment (every reference-referenced metric depends on it)

The global lag `lag_ms` absorbs a system's start delay/lead. It is measured once per cell, on amplitude envelopes, and is **removed** before any event-timing error so a systematic delay is reported once as `lag_ms` rather than counted as a timing error.

1. `env_in(j)` = RMS of the source mono in 5 ms non-overlapping frames (200 Hz frame rate).
2. Warp it to the output timeline: `env_in_warped[j] = env_in(t_in = (j·0.005) / dur_scale)` via linear interpolation on the frame index.
3. `env_out(j)` = RMS of the output mono in 5 ms frames.
4. Search `λ ∈ [−150 ms, +150 ms]` in 5 ms steps for the maximum Pearson correlation `ρ(λ)` between `env_out[j]` and `env_in_warped[j − λ]` over frames where either envelope is above its own −50 dB floor; refine `λ*` to 1 ms with 1 ms envelopes in `[λ*−10 ms, λ*+10 ms]`.
5. Outputs: `lag_ms = λ*`, `lag_corr = ρ(λ*)`. If `lag_corr < 0.5`, set `alignment_confidence = "low"`, set the reference-referenced metrics to `null` with note `unaligned`, and raise the informational flag `ALIGN_LOW`. A low-confidence cell is not hidden: it is listed at the top of the report and is a candidate for listening (misalignment is itself a defect).
6. `drift_ms_per_s`: estimate `λ` independently over the first and second half (`λ1`, `λ2`); `drift = (λ2 − λ1) / (T_out/2 / 1000)` in ms/s. Ground-truth event metrics additionally report a fitted residual slope over onset times.

All mapped event times use `e_k = t_k / dur_scale + lag_ms/1000`.

### 7.3 What is never done to the analysis signal

- No gain change, no RMS normalisation, no DC removal, no resampling, no trimming (except the explicit analysis windows named by a metric).
- Loudness and level metrics are compared as measured; level-invariant metrics are written in normalised form (correlation, ratios in dB, RMS of shape differences).
- Mono downmix is forbidden inside stereo metrics; `m` is used only by mono metrics (pitch, THD, clicks, loudness uses L,R separately with channel weights 1.0).

### 7.4 Loudness normalisation — A/B bundle only

Applied **only** to the blind-bundle copies (§11); never to `renders/`.

- Measure each stimulus's `L_KG` (BS.1770 integrated, §8.9) and true peak `TP` (dBTP).
- Target `L_target = −23.0 LUFS` (EBU R128 reference convention — a project convention, not a TSM rule). Gain in dB: `g = min(L_target − L_KG, −1.0 − TP)`. Apply `g` as a single scalar to both channels.
- Record in `key_<k>.json`: `lufs_before`, `tp_before`, `gain_db`, `lufs_after`, `tp_after`. After gain, loudness is within 0.1 LU of the target unless the true-peak ceiling bound it; the report lists any pair whose post-gain loudness differs by > 0.5 LU.
- If `L_KG` is unmeasurable (silence below −70 LUFS), no gain is applied and the pair is marked `loudness_match: "failed"`.

---

## 8. Metric catalogue

All metrics are deterministic functions of (output WAV, source WAV, manifest item, system semantics). Units are in the key name. `sr` = 48000. Every metric has a `metric_notes` entry when `null`. "ref" cites `01`/`03` sections. `[PROPOSED]` unless marked.

| metric | applies to | ref |
|---|---|---|
| `len_ratio`, `len_error_ms`, `lag_ms`, `lag_corr`, `drift_ms_per_s` | all | 03 §4.8, §14 |
| `f0_cents`, `f0_mod_rms_cents`, `f0_max_dev_cents`, `octave_error_frac` | items with `f0_hz` / `f0_track` | 03 §4.8, §7.3 |
| `thdn_db`, `spur_count`, `spur_max_dbfs` | `sine` | existing `analyze_wav.py` |
| `inharm_db` | `harmonic` | 03 §7.4 |
| `click_onset_err_median_ms`, `click_onset_err_p95_ms`, `click_smear_ms`, `click_pre_smear_ms`, `click_post_smear_ms`, `click_echoes_median`, `click_missed`, `click_extra` | `clicks` | 03 §7.1 |
| `onset_err_median_ms`, `onset_err_p95_ms`, `onset_recall`, `extra_onset_rate` | natural items (full) | 03 §7.1 |
| `am_rms_db`, `phase_jitter_rad`, `vert_coherence`, `spectral_flux_median`, `noise_floor_db` | steady tonal (`steady` tag) | 03 §7.4; 01 §3.4–3.7 |
| `lr_corr`, `lr_corr_p05`, `mono_loss_db`, `ms_ratio_db`, `lr_lag_samples` (+ source values) | stereo | 03 §7.2 |
| `formant_dist_db`, `formant_centroid_err_st` | items with `probe_window` + natural/voice | 03 §7.3 |
| `disc_events`, `disc_max_dbfs`, `dropout_events`, `dropout_ms`, `lead_silence_ms`, `tail_silence_ms`, `clip_samples` | all | 03 §4.8, §9.3 |
| `lufs_integrated`, `true_peak_dbtp`, `rms_dbfs`, `rms_vs_src_db` | all | [STD] ITU-R BS.1770-5; 03 §4.8 |
| `rtf_cpu`, `rtf_wall`, `css_out` (CPU-s per output-s), `peak_rss_mb` | per render | 03 §11.1 |

### 8.1 Length / time map — `metrics/length.py`

- `len_ratio = frames_out / expected_frames`; `len_error_ms = (frames_out − expected_frames)/sr·1000`.
- `lag_ms`, `lag_corr`, `drift_ms_per_s` from §7.2.
- With ground-truth events (§8.4): residuals `r_k = t_det,k − e_k`; `time_map_slope = linear fit r_k vs e_k` in ms per second of output; `time_map_rms = sqrt(mean(r_k²))` in ms. For constant tempo the commanded slope is 0 (after the one global lag); a non-zero slope means the realised ratio differs from the commanded one.

### 8.2 Pitch / f0 — `metrics/pitch.py`

Expected frequency `f0_exp = f0_in · freq_scale` (from manifest `ground_truth.f0_hz`).
- **Global estimate**: take the aligned output segment mapping to the manifest probe window (default middle 2 s); multiply by Hann; zero-pad to 4× and take `rfft`; find the maximum magnitude bin in `[0.97·f0_exp, 1.03·f0_exp]`; refine by parabolic interpolation on log magnitude over the 3 bins around the peak. `f0_cents = 1200·log2(f_est / f0_exp)`.
- **Frame track**: STFT `N = 16384` (341 ms), hop `4096` (85 ms), Hann, over the same segment; per frame the same ±3 % peak search around `f0_exp`, parabolic refine → `f_m`. `f0_mod_rms_cents = sqrt(mean((1200·log2(f_m / f_med))²))`; `f0_max_dev_cents = max|1200·log2(f_m / f_med)|`; `octave_error_frac = fraction of frames with |1200·log2(f_m/f0_exp)| > 600`.
- For items with `f0_track` (time-varying f0, e.g. sung vibrato), compare per-frame against the mapped track `f0_track(t_in = t_out/dur_scale)` with the same ±3 % search; report median |cents| and p95 instead of the steady-tone figures; wobble metrics are not computed (vibrato is signal, not artefact).
- Purpose: R3's cents error on steady tones is ~0 (04 §9.2); any cents error is a pitch-preservation defect. `f0_mod_rms_cents` (pitch wobble) is the TSM failure mode of frequency-modulating stretch (01 §9 "amplitude modulation/beating").

### 8.3 Sine purity — `metrics/pitch.py` (exact continuity with `analyze_wav.py`)

Kept identical to the existing analyzer so old and new artefacts are comparable:
- Segment: middle third of the output, capped at 4 s; Hann; `rfft`.
- `thdn_db = 10·log10(max(Σ|X|² over bins ≥1 − p_sig, 1e-24) / p_sig)` where `p_sig` sums bins within `±max(0.5%·f_dom, 5·sr/wlen)` of the dominant bin.
- `spur_count` / `spur_max_dbfs`: peaks of `dbfs(k) = 20·log10(2|X(k)|/(wlen·0.5))` above −60 dBFS in 20 Hz–20 kHz outside the fundamental cluster; `find_peaks` on the dB curve.

Known caveat (04 §9.3): R3's sine THD+N ranges −19 to −83 dB and was **not** a music-quality verdict (Signalsmith won the sine metric and lost the listening test). The value is a diagnostic; only the delta vs R3 flags.

### 8.4 Harmonic distortion / inharmonic residual — `metrics/pitch.py`

For `harmonic` items (f0 known, `H = floor(16000 / f0_exp)`):
- STFT `N = 32768`, hop `16384` on the aligned probe segment; average power spectrum `P(k)`.
- Signal bins: for each harmonic `h = 1..H`, bins within `±max(0.5%·h·f0_exp, 2 bins)` of `h·f0_exp`.
- `inharm_db = 10·log10( (Σ_{k∉signal} P(k)) / (Σ_{k∈signal} P(k)) )` over 20 Hz–16 kHz. The same formula on the source gives `src_inharm_db`; delta vs R3 is the flag.

### 8.5 Clicks: onset, smear, echo — `metrics/onset.py`

Clip events: `ground_truth.times_s` if present, else `t_k = first_s + k·period_s` for `k` while `t_k < source_duration`. Expected output time `e_k = t_k/dur_scale + lag/1000`. Output envelope `env1` = 1 ms RMS of `m`. Half-spacing `H_k = 0.5·period_s/dur_scale` (capped at 100 ms; for explicit `times_s` = half the distance to the nearest neighbour, capped at 100 ms).

Per click `k`:
- `peak_k = max|m|` in `[e_k−20 ms, e_k+20 ms]`. If `peak_k < 1e-4` → `missed`, skip.
- `t_det,k` = first time in `[e_k−H_k, e_k+H_k]` where `env1 ≥ 0.1·peak_k`; `err_k = t_det,k − e_k`; no crossing → `missed`.
- **Smear**: first/last time in `[e_k−H_k, e_k+H_k]` where `env1 ≥ 0.05·peak_k` (−26 dB): `click_smear_ms = median(last − first)`, `click_pre_smear_ms = median(e_k − first)`, `click_post_smear_ms = median(last − e_k)`. Pre-smear is the phase-vocoder pre-echo exposure (01 §3.7, §4.1).
- **Echoes**: local maxima of `env1` in `[e_k−H_k, e_k+H_k]` with height `≥ 0.1·peak_k` and minimum spacing 2 ms (`find_peaks(distance=2)`); `echoes_k = max(0, n_peaks − 1)`; report median.
- **Extra**: peaks with height `≥ 0.1·max_k peak_k` that are not within `H_k` of any `e_k` — the transient-doubling/skipping exposure (WSOLA slows double transients; 01 §2.3, §9). Count `click_extra`; `click_missed` counts the expected clicks with no crossing.
- Aggregates: `click_onset_err_median_ms = median(err_k)`, `click_onset_err_p95_ms = percentile(|err_k|, 95)`.

**Natural items (full profile)** — source-derived onsets:
- Source STFT `N = 1024`, hop `256` (5.33 ms), Hann; log-magnitude `S(m,k) = log(1 + 1000·|X|)`; flux `F(m) = Σ_k max(0, S(m,k) − S(m−1,k))`; peak thresholds `median ± 3·MAD` of `F` over a ±0.5 s window; minimum distance 50 ms; cap the first 200 detected onsets (chronological) as `t_k`.
- Map `e_k = t_k/dur_scale + lag/1000`; run the same detector on the output over the whole stretch; a mapped onset matches an output onset within ±60 ms. `onset_recall = matched / K`; `onset_err_median_ms`/`p95` = error of matched pairs; `extra_onset_rate = (# output onsets not matched to any mapped source onset) / matched`.

### 8.6 Tonal modulation and phase proxies — `metrics/tonal.py`

Applies to steady tonal material (`steady` tag or `sine`/`harmonic` ground truth; skipped with a note otherwise, because for vibrato or real music the statistics are dominated by the signal). Segment: aligned probe window (default 2 s).

STFT `N = 4096` (85.3 ms), hop `512` (10.7 ms), Hann. Tracked partials: `probe_harmonics` from the manifest (default `[1, 2, 3]` for harmonic; `[1]` for sine). For each frame `m` and partial `h`, the tracked bin `k_h(m)` is the local maximum of `|X|` within ±3 bins of the nearest bin to `h·f0_exp`. Sequences `A_h(m) = |X(m,k_h(m))|`, `φ_h(m) = arg X(m,k_h(m))`.

- **Amplitude modulation**: `am_rms_db = 20·log10(std(A_h)/mean(A_h))`, median over `h`. A steady partial stretched without distortion has near-zero amplitude ripple; beating/phasiness shows as AM (01 §3.4, §3.7).
- **Phase jitter proxy**: `Δφ_h(m) = wrap(φ_h(m+1) − φ_h(m))` into `(−π, π]`; `d̄_h` = circular mean of `Δφ_h`; `J_h = sqrt(mean(wrap(Δφ_h(m) − d̄_h)²))`; `phase_jitter_rad = median_h J_h`. A perfectly stationary partial has constant phase increment, so `J` is zero; it rises when phase propagation loses coherence (the family the OMOQ "phase-progression" features target, 03 §4.2). This is a **proxy**, not a phasiness score.
- **Vertical coherence proxy**: for each tracked peak, region `R` = ±2 bins: `V_h(m) = |Σ_{k∈R} X(m,k)|² / (|R|·Σ_{k∈R}|X(m,k)|²)`; `vert_coherence = mean over m,h`. 1 = bins in the region are perfectly phase-aligned (one coherent sinusoid); loss of vertical coherence is the documented cause of "phasiness"/reverb (01 §3.4, §3.5). Computed for output and for the source's probe segment (`src` column); the flag uses the delta vs R3.
- **Spectral flux**: `F(m) = Σ_k max(0, |X(m,k)| − |X(m−1,k)|) / Σ_k |X(m,k)|` (bins 20 Hz–16 kHz); `spectral_flux_median` and p95. Steady input ⇒ near 0; roughness/haze raises it.
- **Noise floor / musical noise**: `noise_floor_db = 10·log10( (Σ_{k outside harmonic clusters} P(k)) / (Σ_k P(k)) )` on the average power spectrum of the probe segment, clusters as in §8.4 around `h·f0_exp` for the partials in `probe_harmonics`. A clean sine stretch is very negative; periodicised-noise artefacts raise it (01 §4.4, §7.5).

### 8.7 Formant / spectral envelope — `metrics/formant.py`

Steady segment of the output (probe window, 2 s) and the corresponding source segment (`t_in = t_out/dur_scale`, same length).

1. STFT `N = 2048` (42.7 ms), hop `512`, Hann → average power `P(f)`.
2. Third-octave bands centred `f_b = 100·2^(b/3) Hz`, `b = 0..18` (100 Hz–8 kHz); band power `B_b = Σ_{f∈band} P(f)`; level `E_b = 10·log10(B_b + 1e-30)`; shape `Ê_b = E_b − mean_b(E_b)` (over bands within 40 dB of the max band).
3. Target envelope according to the system's `formant_policy`:
   - `shifted`: `T_b = Ê_src( f_b / freq_scale )` — the envelope that moves with pitch (resampling behaviour, 01 §7). On the third-octave grid a shift of `log2(freq_scale)` octaves = `3·log2(freq_scale)` bands; linearly interpolate `Ê_src` between bands.
   - `preserved`: `T_b = Ê_src( f_b )` — the envelope that stays put.
4. `formant_dist_db = sqrt( mean_b (Ê_out,b − T_b)² )` over the valid bands; `formant_centroid_err_st = 12·log2( centroid_out / centroid_target )` with `centroid = Σ f_b·B_b / Σ B_b`.
5. Source's own `formant_dist_db` is 0 by construction; the flag compares candidate vs R3.

Note the policy dependence is decisive: a `shifted` system is expected to move formants by `freq_scale`, a `preserved` system is not (03 §7.3). `base_tape` has `formant_policy: "n/a"` and these metrics are null.

### 8.8 Stereo — `metrics/stereo.py`

Active frames: non-overlapping 250 ms frames where the mono RMS > −60 dBFS; all statistics use active samples only.
- `lr_corr` = Pearson correlation of `L,R` over active samples; `lr_corr_p05` = 5th percentile of per-frame correlations.
- `mono_loss_db = 10·log10( mean((L²+R²)/2) / max(mean(m²), 1e-20) )` (0 dB = identical channels; ~3 dB = uncorrelated; large = anti-phase energy that cancels in mono, 03 §7.2).
- `ms_ratio_db = 10·log10( max(mean(S²),1e-20) / max(mean(m²),1e-20) )`, `S = (L−R)/2`. Image movement shows as a change in `ms_ratio_db` or per-frame `ms_ratio`.
- `lr_lag_samples`: lag in `[−256, +256]` samples (DC removed) maximising the normalised correlation `Σ L(n)·R(n+lag)`; a non-zero lag means per-channel desynchronisation (Ravelli et al., 03 §7.2; `OptionChannelsTogether` is supposed to prevent it in R3).
- The four level/shape metrics are also computed on the source WAV: `src_lr_corr`, `src_mono_loss_db`, `src_ms_ratio_db`. Both the source delta and the R3 delta are reported.

Edge case: when the source itself is anti-phase or `hardpan`, the metrics are still valid — the comparison is always delta, so the source's own value is no baseline penalty.

### 8.9 Loudness, true peak, RMS — `metrics/loudness.py`

**Integrated loudness, ITU-R BS.1770-4/5** [STD], stereo (channel weights G = 1.0 each, no surround):
- K-weighting = high-shelf stage then high-pass stage at 48 kHz using the recommendation's 48 kHz biquad coefficients (the two biquads tabulated in BS.1770; **verify the exact coefficients against the standard text before coding** — they are not reproduced here). Filter `L` and `R` with `scipy.signal.sosfilt`.
- 400 ms blocks (19 200 samples), 100 ms hop (75 % overlap): `z_{i,j} = mean(y_i²)` per channel, `l_j = −0.691 + 10·log10(Σ_i z_{i,j})`.
- Absolute gate: keep blocks `l_j ≥ −70`; relative gate `Γ_r = −0.691 + 10·log10(mean of Σ_i z_{i,j} over the gate-1 blocks) − 10`; keep blocks `l_j ≥ Γ_r`; `lufs_integrated = −0.691 + 10·log10(mean of Σ_i z_{i,j} over the surviving blocks)`.
- **True peak**: 4× oversampling per channel via `scipy.signal.resample_poly(x, 4, 1)`; `true_peak_dbtp = 20·log10(max|y|)`. Approximation to the BS.1770-5 48-tap polyphase filter (state as `tp_method: "polyphase4x"` in `run.json`); treat values within 0.1 dB of a boundary as equal.
- `rms_dbfs = 20·log10(sqrt(mean(L²+R²)/2))`; `rms_vs_src_db = rms_dbfs(out) − rms_dbfs(source)` — a pitch-preserving TSM should not change level (03 §14 "no level change"); Tape changes it by design, so `base_tape` is compared to its own expected gain or excluded from the `LEVEL` flag (registry flag `level_reference: false`).
- `clip_samples` = count of samples with `|x| ≥ 0.999` (both channels).

### 8.10 Clicks/dropouts/edges — `metrics/defects.py`

- **Discontinuities** (continuity with `analyze_wav.py`): `d[n] = |m[n] − m[n−1]|`; global `med = median(d[d>0])`; `θ = max(25·med, 5e-3)`; flag `d[n] > θ`; exclude ±4 ms around ground-truth click times; collapse runs of adjacent flagged samples; report `disc_events` and `disc_max_dbfs = 20·log10(max flagged d)`. Known weakness: on dense music the global median threshold fires on ordinary transients (the old harness recorded ~269 events on one real clip, 04 §9.2) — hence **delta vs R3 only**, never an absolute cap.
- **Dropouts**: 10 ms RMS frames, hop 5 ms; local reference `ref(n) = median(frame RMS over ±500 ms)`; a frame is a dropout when `rms(n) < ref(n) − 40 dB` and `ref(n) > −50 dBFS`; merge adjacent frames; report `dropout_events`, `dropout_ms` (total), `longest_dropout_ms`. Detects over-aggressive transient gating/suppression.
- **Edges**: `lead_silence_ms` / `tail_silence_ms` = duration of leading/trailing 5 ms-RMS frames below −70 dBFS. R3 in RT mode emits a lead/tail that differs from exact-length systems; compare vs R3.
- **Contract**: `nonfinite` = count of NaN/±Inf samples (a metric precondition; any non-zero is a fail before metrics are computed).

### 8.11 CPU and RSS — `metrics/resources.py`, `render.py`

- `wall_s` wall-clock of the child; `cpu_user_s`, `cpu_sys_s` from `GetProcessTimes` (100 ns units); `cpu_total_s = user + sys`.
- `out_s = frames_out / sr` (**generated** output duration, 03 §11.1/§11.4 — never input duration, which biases slowing vs speeding).
- `rtf_cpu = cpu_total_s / out_s` (CPU-s per output-s); `rtf_wall = wall_s / out_s`; `css_out = cpu_total_s / out_s` (same as `rtf_cpu`, kept as an alias since 03 §11.1 calls it "CPU time per output second").
- `peak_rss_mb`: `PeakWorkingSetSize` from `GetProcessMemoryInfo` (ctypes `psapi`/`kernel32.K32GetProcessMemoryInfo`) on the retained process handle after exit; fallback = maximum of a 25 ms `WorkingSetSize` sampling loop; on non-Windows = `ru_maxrss` from `getrusage(RUSAGE_CHILDREN)` delta.
- Caveat recorded in `run.json`: `--render` includes FFmpeg decode and the process image, so CPU/RSS are whole-process numbers. Decode is identical across systems for a given input, so **deltas** are attributable; absolute `rtf_cpu` is not a stretcher-only figure. A future `--render` that prints its own stretch-only timing would supersede this; the field name and semantics are kept (`stretcher_cpu_s` optional, null until then).

### 8.12 Resource environment block (once per run)

`host`: CPU identifier (`platform.processor()` / `PROCESSOR_IDENTIFIER`), logical core count, RAM (`GlobalMemoryStatusEx`), OS build, Python/numpy/scipy versions, `soundapp_r.exe` path + sha256 + mtime, build profile (release from `target\release`), FFmpeg version string if the prepare step ran. Per 03 §11.2, three repeats with medians replace single values in `full --bench`.

---

## 9. Threshold model: contract gates and relative-to-R3 flags

### 9.1 Contract gates (the only absolute rules; arithmetic, not quality)

A cell that trips a gate is **`fail`**; its metrics are still recorded; it is excluded from A/B bundles (nothing to compare — it is broken) and listed at the top of the report.

| gate | rule |
|---|---|
| `G_RC` | render exit code ≠ 0, or output file missing |
| `G_HDR` | not RIFF/WAVE, `rate ≠ 48000`, `channels ≠ 2`, unsupported format |
| `G_FINITE` | any NaN/±Inf sample |
| `G_SILENT` | output RMS < −90 dBFS while source RMS > −60 dBFS |
| `G_SHORT` | `frames_out < 0.5 · expected_frames` |
| `G_CLIP` | `clip_samples > clip_samples(source)` (new clipping introduced) |
| `G_LEN_EXACT` | only if the registry says `length_policy: "exact"`: `|frames_out − round(expected_frames)| > 1` |
| `G_REF_MISSING` | manifest item file missing or sha256 mismatch (run-level fail) |

Also informational (not gates): `ALIGN_LOW` (`lag_corr < 0.5`), `SKIPPED` (parameter unsupported for this system).

### 9.2 Relative-to-R3 flags (the only quality-adjacent rules)

For each metric a direction is defined so that **positive `d_worse` means the candidate is worse than R3**:

- higher-is-worse metric: `d_worse = cand − r3`;
- higher-is-better metric (`lr_corr`, `vert_coherence`, `onset_recall`): `d_worse = r3 − cand`;
- distance-from-target metric (`|f0_cents|`, `|lag_samples|`, `|rms_vs_src_db|`): `d_worse = |cand| − |r3|`.

Rule: **flag if `d_worse > max(rel_k · |r3|, floor)`**. `rel_k` is relative to R3's own value; `floor` exists only for the resolution case (R3 ≈ 0, where a relative delta is undefined) and is set to one measurement resolution unit, not a quality standard. `flag_strength = d_worse / max(rel_k·|r3|, floor)` (dimensionless, used only for ordering listening priority — never summed into a score).

These values are **provisional v0** in `scripts/quality_lab/thresholds.json` (`"provisional": true`). They are relative deltas by construction; tune `rel_k`/`floor` from the first runs, never by importing the absolute "reference thresholds" of 03 §14.

| code | metric | `d_worse` | `rel_k` | `floor` | meaning (diagnostic) |
|---|---|---|---:|---:|---|
| `LEN_GROWTH` | `len_ratio` | `|cand_ratio−1| − |r3_ratio−1|` | 0 | 0.002 (0.2 %) | length error beyond R3's own lead/tail |
| `DRIFT` | `drift_ms_per_s` | `|cand| − |r3|` | 0.25 | 0.5 ms/s | cumulative time-map drift |
| `PITCH_OFF` | `f0_cents` | `|cand| − |r3|` | 0.25 | 1.0 cent | pitch accuracy on steady tones |
| `PITCH_WOBBLE` | `f0_mod_rms_cents` | `cand − r3` | 0.25 | 0.5 cent | pitch modulation |
| `HARM_DISTORT` | `thdn_db` | `cand − r3` | 0.25 | 3 dB | sine purity (diagnostic only) |
| `SPUR` | `spur_count` | `cand − r3` | 0.25 | 1 | spurious spectral peaks |
| `INHARM` | `inharm_db` | `cand − r3` | 0.25 | 3 dB | harmonic complex residual |
| `NOISE_FLOOR` | `noise_floor_db` | `cand − r3` | 0.25 | 3 dB | musical-noise / haze on steady tones |
| `AM` | `am_rms_db` | `cand − r3` | 0.25 | 1.5 dB | amplitude ripple (warble/beating) |
| `FLUX` | `spectral_flux_median` | `cand − r3` | 0.25 | 0.005 | frame-to-frame spectral instability |
| `PHASE_JITTER` | `phase_jitter_rad` | `cand − r3` | 0.25 | 0.05 rad | phase-progression instability proxy |
| `VERT_COH` | `vert_coherence` | `r3 − cand` | 0.25 | 0.01 | vertical phase coherence proxy |
| `ONSET_LATE` | `click_onset_err_median_ms` | `|cand| − |r3|` | 0.25 | 1 ms | event timing offset |
| `ONSET_SPREAD` | `click_onset_err_p95_ms` | `cand − r3` | 0.25 | 2 ms | event timing jitter |
| `SMEAR` | `click_smear_ms` | `cand − r3` | 0.25 | 2 ms | transient smear width |
| `PRE_SMEAR` | `click_pre_smear_ms` | `cand − r3` | 0.25 | 2 ms | pre-echo / pre-smear |
| `ECHO` | `click_echoes_median` | `cand − r3` | 0.5 | 0.5 | extra post-transient peaks |
| `CLICK_COUNT` | `click_missed + click_extra` | `cand − r3` | 0.25 | 1 | lost or doubled transients |
| `ONSET_RECALL` | `onset_recall` | `r3 − cand` | 0.25 | 0.02 | missed onsets on natural material |
| `EXTRA_ONSET` | `extra_onset_rate` | `cand − r3` | 0.25 | 0.02 | spurious onsets (doubling) |
| `STEREO_CORR` | `lr_corr` | `r3 − cand` | 0.25 | 0.02 | L/R correlation change |
| `MONO_LOSS` | `mono_loss_db` | `cand − r3` | 0.25 | 0.5 dB | mono fold-down loss |
| `IMAGE_SHIFT` | `ms_ratio_db` | `cand − r3` | 0.25 | 0.5 dB | stereo width change |
| `LR_DESYNC` | `lr_lag_samples` | `|cand| − |r3|` | 0.25 | 1 sample | per-channel time offset |
| `FORMANT_SHAPE` | `formant_dist_db` | `cand − r3` | 0.25 | 1 dB | spectral-envelope distance from policy target |
| `FORMANT_CENTROID` | `formant_centroid_err_st` | `cand − r3` | 0.25 | 0.1 semitone | envelope centre error |
| `DISC` | `disc_events` | `cand − r3` | 0.25 | 1 | discontinuity outliers (delta only) |
| `DROP` | `dropout_events` | `cand − r3` | 0.25 | 1 | dropout events |
| `EDGE` | `|lead_silence| + |tail_silence|` | `cand − r3` | 0.25 | 10 ms | start/tail padding difference |
| `LEVEL` | `rms_vs_src_db` | `|cand| − |r3|` | 0.25 | 0.5 dB | level preservation (skipped for `level_reference:false` systems) |
| `LOUDNESS` | `lufs_integrated − lufs(src)` | `|cand| − |r3|` | 0.25 | 0.5 LU | programme loudness preservation |
| `TRUE_PEAK` | `true_peak_dbtp` | `cand − r3` | 0.25 | 0.3 dB | new peak (informational; `G_CLIP` is the gate) |
| `CPU` | `rtf_cpu` | `cand − r3` | 0.25 | 0.02 | processing cost per output second |
| `RSS` | `peak_rss_mb` | `cand − r3` | 0.25 | 32 MB | peak memory |

The identical matrix applies on the formant arm; formant metrics use the system's own `formant_policy` target.

### 9.3 Aggregation (no composite)

- Per cell: list of `fail` gates and `flag` codes.
- Per code: count of flagged cells, the classes and parameter cells involved.
- Triage order for listening: cells sorted by `max(flag_strength)` desc, then by number of distinct flag codes; ties broken by `cell_id` for determinism.
- Explicitly forbidden: sum, mean, weighted score, letter grade, or a "candidate is X % better" statistic. The report states the counts and the direction.

---

## 10. Output schemas

### 10.1 `results.json`

```json
{
  "schema_version": 1,
  "run_id": "20261219-071200_iter_a1b2c3",
  "created_utc": "2026-12-19T07:12:00Z",
  "profile": "iter",
  "exe": { "path": "target\\release\\soundapp_r.exe", "sha256": "…", "mtime_utc": "…" },
  "host": { "cpu": "…", "cores": 16, "ram_mb": 65536, "os": "…", "python": "3.13.7", "numpy": "2.3.5", "scipy": "1.16.3" },
  "thresholds": { "version": "v0-provisional", "partial": false },
  "systems": ["base_r3", "cand_example_v0"],
  "cells": [
    {
      "cell_id": "syn_clicks_250__p+5__t0.80",
      "item": "syn_clicks_250", "class": "synthetic.clicks",
      "pitch_st": 5.0, "tempo": 0.8,
      "systems": {
        "base_r3": {
          "render": { "rc": 0, "cached": false, "frames": 600123, "out_s": 12.5026, "wall_s": 0.61,
                      "cpu_user_s": 0.55, "cpu_sys_s": 0.02, "peak_rss_mb": 74.2, "tp_method": "polyphase4x" },
          "metrics": { "len_ratio": 1.0042, "len_error_ms": 52.1, "lag_ms": 43.0, "lag_corr": 0.99,
                       "f0_cents": null, "click_smear_ms": 5.7, "click_echoes_median": 0, "…": null },
          "metric_notes": { "f0_cents": "no f0 ground truth" },
          "gates": [],
          "skipped": []
        },
        "cand_example_v0": { "…": "…" }
      },
      "deltas": { "cand_example_v0": { "click_smear_ms": { "cand": 9.1, "base": 5.7, "d_worse": 3.4 } } },
      "flags": [
        { "code": "SMEAR", "system": "cand_example_v0", "metric": "click_smear_ms",
          "cand": 9.1, "base": 5.7, "d_worse": 3.4, "threshold": 2.0, "strength": 1.7, "severity": "flag" }
      ]
    }
  ],
  "summary": {
    "renders": 96, "fails": 0, "flagged_cells": 7,
    "flags_by_code": { "SMEAR": 3, "ECHO": 2 },
    "flags_by_class": { "synthetic.clicks": 5 },
    "flags_by_tempo": { "0.80": 4, "1.25": 3 }
  }
}
```

Rules: keys sorted; floats rounded to 4 significant decimals (`len_ratio`, `rtf`, …) or 2 for dB/ms; `null` only with a `metric_notes` reason; `severity ∈ {fail, flag, info}`; timestamps are the only run-varying fields (excluded from the determinism check).

### 10.2 `summary.csv`

One row per cell × system, header fixed:
`run_id,cell_id,item,class,pitch_st,tempo,system,rc,len_ratio,len_error_ms,lag_ms,lag_corr,drift_ms_per_s,f0_cents,f0_mod_rms_cents,thdn_db,spur_count,inharm_db,click_onset_err_median_ms,click_onset_err_p95_ms,click_smear_ms,click_pre_smear_ms,click_post_smear_ms,click_echoes_median,click_missed,click_extra,onset_err_median_ms,onset_recall,extra_onset_rate,am_rms_db,phase_jitter_rad,vert_coherence,spectral_flux_median,noise_floor_db,lr_corr,mono_loss_db,ms_ratio_db,lr_lag_samples,formant_dist_db,formant_centroid_err_st,disc_events,dropout_events,dropout_ms,clip_samples,lufs_integrated,true_peak_dbtp,rms_vs_src_db,rtf_cpu,peak_rss_mb,n_flags,n_fails`
Empty = null/not applicable. UTF-8 without BOM, `\n` line endings, comma quoting via `csv` module.

### 10.3 `flags.csv`

`run_id,cell_id,item,class,pitch_st,tempo,system,severity,code,metric,cand,base,d_worse,threshold,strength`
Sorted by severity (`fail` first), then `strength` desc, then `cell_id`, `system`, `code`.

### 10.4 `report.html` — self-contained static page

Single file, inline CSS and inline SVG only; no scripts, no external fonts/images/links (fully offline, opens from disk). Sections in fixed order:

1. Header: run id, profile, UTC time, exe sha256 (short), host, threshold version; banner: **"Diagnostics only — no composite score. Only blind listening decides."**
2. Gates: every `fail`, with the rule violated and the render log tail.
3. Flag overview: table `code × count × classes × parameter cells`, plus the per-code description from §9.2.
4. Heatmap grid per flagged metric: rows = items (or classes), columns = cells (pitch × tempo), cell = `flag_strength` colour (diverging palette: green ≤ 0 improvement, grey unflagged, amber 0–1, red > 1) with the `d_worse` value printed; `null` cells hatched.
5. Per-cell tables (sorted by triage order): for every metric — cand, R3, delta, threshold, flag.
6. Collapsible `<details>` per cell with the complete metric set for all systems and `metric_notes`.
7. A/B bundles: links to `ab/bundle_<k>/index.html`, the cells in each, and where to put `answers_<k>.json`.
8. Provenance footer: manifest hash, systems hash, matrix hash.

### 10.5 `run.json`

Full reproducible input snapshot: manifest (ids + sha256 + ground truth), systems.json contents, matrix cells, thresholds.json contents, exe sha256, FFmpeg version (if prepare ran), command lines issued. `results.json` refers to it by `run_id`; the report embeds its hash. `lab.py run --from run.json` re-executes identically.

---

## 11. Blind A/B bundle format

**Input:** the `results.json` of a run. **Trigger:** cells with at least one `flag` (not `fail`), plus optional `--improved` cells where the candidate is better by the same threshold on some metric (worth confirming a win by ear). **Size:** ≤ 8 pairs per bundle (≈ 4 min of audio at ≤ 15 s per stimulus — session-length guidance 03 §3.5); one bundle per 8 pairs; bundles ordered by triage strength. One **null-control pair** per bundle (R3 vs R3, disclosed only in `key_<k>.json`) estimates the owner's self-consistency.

Directory per bundle:

```
ab/bundle_<k>/
  bundle.json
  index.html
  instructions.txt
  <slot>_<opaque>.wav      e.g. 01_a3f9c2d1.wav
ab/key_<k>.json
ab/answers_<k>.json
```

**`bundle.json`** (blind — contains no system/candidate names, no gains):

```json
{
  "bundle_schema_version": 1,
  "bundle": "bundle_1",
  "seed": "9f2c41d0b7e3",
  "rater": "owner",
  "pairs": [
    {
      "pair": 1,
      "item_label": "syn_clicks_250",
      "pitch_st": 5.0,
      "tempo": 0.8,
      "excerpt": { "start_s": 2.0, "end_s": 10.0 },
      "stimuli": [
        { "slot": "1", "file": "01_a3f9c2d1.wav" },
        { "slot": "2", "file": "02_71be04aa.wav" }
      ]
    }
  ]
}
```

**Stimulus construction**

- Audio = the system's render (same cell), optionally excerpted to ≤ 15 s. Excerpt rule: if the cell's flags are event-localised (onset/smear/echo/dropout codes), the window is `[t_event − 4 s, t_event + 4 s]` around the worst flagged event, clipped to the file and rounded to 0.5 s; otherwise the full output if ≤ 15 s, else the middle 12 s. **Both stimuli of a pair use the same window in item time**: slice starts are offset by each render's own `lag_ms` so the same musical content is compared.
- Loudness match by §7.4 (`−23 LUFS`, TP ceiling `−1 dBTP`), applied to the excerpt. Gains recorded only in `key_<k>.json`.
- Order: a deterministic seeded Fisher–Yates permutation balances candidate/base placement across each bundle (difference at most one), rather than independent coin flips; null-control slots are also randomized. Slot numbers and file names carry no system information. Slot numbers and file names carry no system information. `opaque = sha256(seed + ":" + slot_index)[:8]`.
- Pair label shows item label, pitch, tempo and the excerpt — never the metric values and never which flags fired (that would bias toward looking for the artefact).

**`index.html`**: one section per pair with two `<audio controls loop>` players (no autoplay), labels "Stimulus 1" / "Stimulus 2", and a plain-text answer template to copy into `answers_<k>.json`. WAVs are fetched into Blob URLs so seeking does not depend on HTTP range support. Inline JavaScript provides exclusive playback and carries the current position when switching within a pair; clips resume their own position when no same-pair sibling is active. Listening stimuli are canonical PCM16 WAVs; analysis renders remain float32. Serve the run over loopback HTTP because `file://` blocks local fetch. No external scripts or network.

**`key_<k>.json`** (read by `lab.py score`, not by the owner until answers are returned):

```json
{
  "key_schema_version": 1,
  "bundle": "bundle_1",
  "run_id": "20261219-071200_iter_a1b2c3",
  "pairs": [
    {
      "pair": 1,
      "cell_id": "syn_clicks_250__p+5__t0.80",
      "is_null_control": false,
      "stimuli": [
        { "slot": "1", "opaque": "a3f9c2d1", "system": "cand_example_v0",
          "gain_db": -1.24, "lufs_before": -21.76, "tp_before": -2.10, "lufs_after": -23.00, "tp_after": -3.34 },
        { "slot": "2", "opaque": "71be04aa", "system": "base_r3",
          "gain_db": -2.8, "lufs_before": -20.2, "tp_before": -1.4, "lufs_after": -23.0, "tp_after": -4.2 }
      ],
      "triggering_flags": [ { "code": "SMEAR", "metric": "click_smear_ms", "cand": 9.1, "base": 5.7, "d_worse": 3.4 } ]
    }
  ]
}
```

**`answers_<k>.json`** (template written with the bundle; the owner fills `preferred` per pair):

```json
{
  "bundle": "bundle_1", "rater": "owner",
  "ratings": [
    { "pair": 1, "preferred": "1|2|same", "confidence": "low|med|high", "note": "" }
  ]
}
```

`lab.py score` writes `ab/scored.json`: per pair the decoded preference (cand win / R3 win / same), null-control agreement rate, and the tally per flag code and class. A candidate "wins" a pair only when `preferred` names the candidate slot; `same` is not a win. The lab reports the tally; the decision (replace R3 or not) is the owner's.

---

## 12. Milestones and acceptance gates

### M0 — analyze existing WAVs, no new stretcher, no new render (the immediate deliverable)

Scope: `scripts/quality_lab/{wav.py,metrics/*,report.py,lab.py}` with the `analyze` subcommand only; a small `--adopt` mode that builds a transient manifest from the existing naming convention of `target/audiotest/out/*.wav` (`{sine|clk|real|tape}_p<pitch>_t<tempo>[_nf].wav`) and the matching sources `target/audiotest/{sine_1k_10s,clicks_10s,sweep_10s}.wav`.

- Metrics implemented in M0: `length`, `f0_cents` (sine/clicks), `thdn_db`/`spur_*`, `click_onset_err_*`, `click_smear_ms`, `click_pre/post_smear_ms`, `click_echoes_median`, `click_missed`, `click_extra`, `disc_events`, `dropout_events`, `clip_samples`, `lr_corr`, `mono_loss_db`, `ms_ratio_db`, `lufs_integrated`, `true_peak_dbtp`, `rms_vs_src_db`, `am_rms_db`, `spectral_flux_median`.
- Output: `target/quality-lab/runs/<run_id>/results.json`, `summary.csv`, `flags.csv`, `report.html` for the ≈ 40 existing R3/Tape renders plus the 3 source references.
- **Acceptance:**
  1. `python scripts/quality_lab/lab.py analyze --adopt target/audiotest` exits 0 and processes every existing `out/*.wav` (files whose name pattern is unrecognised are listed as `adopted: false`, not silently dropped).
  2. Two consecutive runs produce byte-identical `results.json` and `summary.csv` after stripping `created_utc`/`run_id`.
  3. `lab.py selftest` passes: synthetic test signals with known answers (measured duration, known censored click timing, known anti-phase mono loss = ∞, known −23 LUFS reference) — pure numpy/scipy, no audio files.
  4. The M0 numbers are cross-checked against the legacy `analyze_wav.py` on the same files: `cents`, `thdn_db`, `smear_ms`, `echoes` must agree within the tolerances implied by the differing definitions, and any disagreement is documented in the report's provenance section (the legacy discontinuity count uses a global median and is expected to differ; the legacy duration ratio is expected to match within one 5 ms envelope frame).
  5. `report.html` opens from disk with no network and renders the flag table and heatmap tables.
- Time box: one implementation session. **No Rust changes, no new render flags, no corpus audio downloads.**

### M1 — manifest, R3 baseline render, relative flags

Adds `manifest.py`, `sysreg.py`, `render.py`, `thresholds.json`. Renders `base_r3` over `iter` (or adopts existing renders), computes deltas/flags, writes the report. Acceptance: `iter` run completes; `flags.csv` non-empty on a deliberately degraded stand-in (e.g. `base_tape` cells compared to `base_r3`, which must flag `LEN_GROWTH`/`PITCH_OFF`-class codes); re-running from `run.json` reproduces the run.

### M2 — candidate adapter + `full` profile + resource capture

Adds a candidate entry to `systems.json` once a candidate stretcher exists (the Rust `--stretcher` flag or a standalone binary), CPU/RSS capture, `--bench` repeats, formant arm. Acceptance: `full` run completes within the budget; a candidate render is selectable purely by configuration.

### M3 — blind bundles

Adds `ab.py`: bundle building, loudness matching, opaque naming, `score`. Acceptance: opening `bundle_<k>/index.html` over loopback HTTP plays two loudness-matched PCM16 clips with valid nonzero durations; grep of the bundle directory finds no system name; `key_<k>.json` round-trips; a filled `answers_<k>.json` scores without touching the audio.

---

## 13. Discrepancies, unknowns, and risks found while reading the code and docs

1. **No engine selector in `--render`.** `main.rs:9002-9016` parses only pitch/tempo/formant/tape/limit/trk-*; the stage is chosen by `StageKind::of` (`audio.rs` ≈1384): neutral → Pass, `--tape` → Tape, otherwise R3. A candidate needs a new flag or binary before M2; M0/M1 do not.
2. **`--render` output is real-time-mode R3 with a lead/tail.** No `getPreferredStartPad`/`getStartDelay` trimming (`04 §2.3`); existing renders measure 0.4–2.7 % longer than `frames_in/tempo` (e.g. `sine_p0_t0.5.wav` = 20.090 s vs 20.000 s). Absolute length equality is therefore **not** a valid gate; `G_LEN_EXACT` applies only to systems that declare `length_policy: "exact"`. This also means source-referenced metrics must use envelope alignment (§7.2), not index arithmetic.
3. **`--formant` is ignored at neutral parameters.** `StageKind::of` inspects only `pitch_semitones` and `tempo_ratio`; a `--formant` render with pitch 0/tempo 1 is Pass. The formant arm must only use active cells (pitch ≠ 0 or tempo ≠ 1).
4. **Tape semantics differ from pitch-preserving systems.** `--tape N --tempo t` gives `f_out = f_in·t·2^(N/12)` and `frames_out = frames_in/(t·2^(N/12))` (step `tempo_ratio·2^(pitch/12)`, `04 §3.3`, `main.rs:9145-9162`; confirmed by the existing `run_matrix.ps1` Tape sanity rows). Also `--tape` overrides `--pitch`. The system registry must encode this (`couples_pitch_tempo: true`), or Tape cells are scored against the wrong expectation.
5. **Offline Tape ≠ live Tape.** `--render` hard-codes `hq = true` (Lanczos-4); the persisted live setting `sw_hq_mode` is `false` in `target\release\user.json` (cubic). `base_tape` is an offline reference only.
6. **CPU/RSS include decode and the whole process.** `render_offline` feeds decode and chain in one loop (`audio.rs:2846-2945`); there is no stretcher-only timer. Deltas vs R3 remain attributable (same input, same decoder); absolute numbers are not a stretcher cost. A future render that reports its own stage timing should be added as an optional field rather than changing the existing semantics.
7. **Old harness numbers are not a baseline set.** `target\audiotest\matrix_run_rb.txt` is UTF-16 from an older workspace, and `analyze_wav.py`'s discontinuity detector uses a global median (≈269 events on one real clip). The new definitions are deliberately more robust (delta-only for `DISC`); M0 must expect and document the numerical differences instead of forcing parity.
8. **Python environment.** Verified: Python 3.13.7, numpy 2.3.5, scipy 1.16.3; `soundfile`, `pyloudnorm`, `matplotlib` are **not** installed. The design uses only stdlib + numpy + scipy; BS.1770 and true peak are implemented in numpy/scipy; reports are hand-written HTML/SVG.
9. **BS.1770 coefficients and true-peak filter are not reproduced from the standard text here.** The 48 kHz biquad coefficients and the exact 48-tap true-peak filter must be checked against ITU-R BS.1770-4/5 before coding; the polyphase 4× approximation is documented as `tp_method: "polyphase4x"` and boundary comparisons use a 0.1 dB tolerance.
10. **FFmpeg path differs from `local-env.ps1`.** The script expects `.deps\release\ffmpeg`; this machine has `.deps\ffmpeg\bin\ffmpeg.exe` and `.deps\ffmpeg-extract\...`. The prepare step discovers FFmpeg from `SOUNDAPP_FFMPEG_BIN`, then `PATH`, then `.deps\**\ffmpeg.exe`, and fails loudly if none is found.
11. **Corpus audio availability.** `Y:\Test Files\Murr_01.mp3` is an SMB path; the fallback `D:\Work\_GIT\SoundApp\_Material\mixer_media\Again\01.m4a` is local. Manifest items must carry their own provenance and hashes; third-party excerpts stay out of git until licensing is decided (combining GPL Rubber Band already leaves project licensing undecided, `04 §12.2`).
12. **Existing synthetic WAVs are 16-bit PCM, renders are float32.** `scipy.io.wavfile` reads both; metrics convert to float64. The decode round-trip (`base_pass`) is not bit-exact against the corpus WAV (FFmpeg/swresample), so the "identity control" is the Pass render, and source comparisons use the corpus WAV as the ideal.
13. **No validated quality metric exists** (03 §0, §4.7, §13.1). The entire flag system is a screening heuristic; a candidate that flags nothing is *not* thereby proven equal to R3 — the absence of a flag only means "no pointer for listening".
14. **Owner listening is still the ground truth.** The lab can only order and shrink the listening set. A bundle that no owner scores leaves the candidate's status "unjudged".

---

## 14. Traceability to the knowledge base

| Lab element | Source |
|---|---|
| no universal score; listening is ground truth | 03 §0, §2.3, §4.7, §13.1, §14 |
| TSM-OMOQ, SER, D_M, PEAQ/PEMO-Q limits | 03 §4.2–4.4 |
| diagnostic metric set (duration, pitch, loudness, stereo, transients, formant, clicks) | 03 §4.8 |
| corpus classes, synthetic signals, stereo classes | 03 §5.1 |
| ratio grid, inverse pairs, near-unity, pitch ranges | 03 §6.1–6.2 |
| matrix M3/M4/M8 shape | 03 §6.5–6.6, §6.10 |
| dynamic range/duration, pitch, loudness, stereo, transient, boundary measurement list | 03 §7.1–7.6, §14 |
| misleading-fixture checklist (default engine, RT vs offline, option mismatch, semantics, loudness, block size, warm-up) | 03 §12.3 |
| fair comparison protocol | 03 §12.4 |
| CPU/RTF normalised by generated duration, p95, warm-up, memory | 03 §11.1–11.4 |
| MUSHRA/ABX and session-length context (bundles sized for listening) | 03 §3.1–3.6 |
| R3 options used by SoundApp, start delay, RT-mode lead/tail, Tape step, render CLI | 04 §2.2–2.4, §3.3, §11.1 |
| existing harness metrics and their known caveats | 04 §9.2–9.3, §11.2; `scripts/audiotest/analyze_wav.py` |
| phase coherence, pre-echo, transient doubling/skipping, musical noise, formant envelope | 01 §2.3, §3.4–3.7, §4, §7, §9 |
| artifact taxonomy per engine family | 01 §9 |

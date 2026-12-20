# Bungee Basic product-reuse screen

Date: 2026-12-19.
Status: **valid owner listening completed: six ties, one R3 win (audiobook 1.25×), zero Bungee wins; null control passed. Bungee is now SoundApp's default engine and Rubber Band has been removed from source/build (`19-bungee-default-r3-removal.md`). No release.**
Bungee Basic is MPL-2.0 (third-party, file-level copyleft), not an owned SoundApp engine.
This screen implements the bounded standalone Bungee Basic CLI and quality-lab comparison proposed
in `15-second-research-round.md`. Default SoundApp playback and the `soundapp-stretch` crate were not
modified.

## 1. Upstream pin and build

- Repository: `https://github.com/bungee-audio-stretch/bungee.git`, cloned locally into the ignored
  `.deps/bungee` (third-party source is **not** in git). No CI, no app integration.
- Pinned commit: **`f52feafedd8e7423982daba1a9a48f7ddfd76f85`** (upstream tag `v2.4.43`, 2026-12-06),
  exact commit available and checked out clean (no working-tree changes).
- Submodule gitlinks at that commit: `submodules/eigen` `c29c800126982c561e8d0b9255dc65474cd98de3`,
  `submodules/pffft` `02fe7715a5bf8bfd914681c53429600f94e0f536`, `submodules/cxxopts`
  `4bf61f08697b110d9e3991864650a405b3dd515d` (cxxopts is not compiled by this wrapper).
- Build driver: `scripts/quality_lab/bungee/build.ps1` verifies `HEAD == pin` and the submodule
  gitlinks, then builds `scripts/quality_lab/bungee/CMakeLists.txt` with CMake 4.3.1, the
  Visual Studio 17 2022 x64 generator, MSVC 19.44.35225.0, `Release`, static CRT (`/MT`).
  - Outputs: `target/quality-lab/bungee-build/` (ignored), copied to
    `target/release/bungee-render.exe`; exe SHA-256
    `3e6466c579ca084409ed9cdeb8fccfa42b42689306d2778971d700f3a503292f`.
  - Upstream sources are compiled unmodified; the wrapper has its own CMake file because the
    upstream CMake passes GCC/Clang-only flags (`-ffast-math -fno-finite-math-only -fno-exceptions`)
    to PFFFT unconditionally, which MSVC rejects.
  - Compile definitions/options: `BUNGEE_SELF_TEST=0`, `eigen_assert=BUNGEE_ASSERT1`,
    `EIGEN_DONT_PARALLELIZE=1`, `BUNGEE_VERSION="v2.4.43-f52feafedd8e7423982daba1a9a48f7ddfd76f85"`;
    PFFFT gets `_USE_MATH_DEFINES` and `/fp:fast`; wrapper gets `/W4 /EHsc`.
  - MSVC has no `-fwrapv` equivalent (upstream gates `-fwrapv` to GNU/Clang only). Bungee's
    fixed-point 16-bit phase relies on two's-complement wrap; x64 MSVC wraps in practice, but this
    is a build-configuration difference from the GCC/Clang build and is recorded as a limitation.
- Build wall-clock was on the order of minutes, far below the four-hour stop.

## 2. Wrapper CLI and exact semantics

Reproducible sources: `scripts/quality_lab/bungee/bungee_render.cpp` (wrapper, no Bungee code),
`CMakeLists.txt`, `build.ps1`, `verify.py`, `summarize_run.py`. `cand_bungee` is registered in
`scripts/quality_lab/systems.json` with command
`["{cand_exe}", "--in", "{in}", "--out", "{out}", "--pitch", "{pitch}", "--tempo", "{tempo}"]`.
No `lab.py` change was needed; the existing `--cand-exe` override selects the binary
(`--cand-exe target\release\bungee-render.exe`; default `{cand_exe}` remains `stretch-render.exe`).

```
bungee-render.exe --in <in.wav> --out <out.wav> [--pitch <semitones>] [--tempo <ratio>]
```

- **Input**: RIFF/WAVE PCM16 or IEEE float32, mono or stereo, 8–384 kHz. Mono is duplicated to
  2 channels; other formats/channel counts/rates are rejected with exit 1. Non-finite float samples
  are rejected. Malformed/truncated/duplicate-chunk WAVs and inconsistent headers fail loudly.
- **Output**: IEEE float32 stereo at the input sample rate; output samples are not clipped or
  limited (float32 output may exceed ±1.0 when the input does; no clamping is applied).
- **Bungee API**: `Bungee::Stretcher<Bungee::Basic>({rate, rate}, 2, 0)` (granular mode, default
  grain timing `log2SynthesisHopAdjust = 0`), `request.position = 0`, `request.speed = tempo`,
  `request.pitch = 2^(semitones/12)`, `request.reset = true`, default `resampleMode = autoOut`,
  then `preroll()`, and a `specifyGrain` / `analyseGrain` / `synthesiseGrain` / `next` loop.
  Stereo is linked inside the library: Bungee derives phase from the sum of channels and applies
  the same complex rotation to every channel, preserving inter-channel phase.
- **Pitch/tempo separation**: measured — `--pitch +5 --tempo 1.0` and `--pitch +5 --tempo 0.5`
  both shift a 1 kHz sine to 1334.86/1334.87 Hz (target 1334.84 Hz), so pitch is a frequency
  multiplier independent of tempo. `couples_pitch_tempo=false`. Pitch is achieved by Bungee's
  resampler, so formants shift (`formant_policy=shifted`).
- **Length/alignment handling (measured from API, not guessed)**:
  - target frames = `round(in_frames / tempo)` at equal input/output rate (`length_policy=exact`).
  - Lead: `preroll()` back-dates `request.position` by one input hop; the wrapper strips the lead
    from each output chunk using `request[0].position` exactly like upstream
    `Bungee::CommandLine::Processor::write` (`nPrerollOutput = round(max(0, -posBegin) *
    frameCount / |posEnd - posBegin|)`). Observed `lead_trim` is 512 frames at pitch 0/tempo 1.0
    and 383 frames at +5 st/tempo 1.25 (hop scales with resample ratio and tempo).
  - Tail: the loop stops once the target count is reached; excess frames of the final output chunk
    are discarded and counted explicitly in the stats line (`tail_trim`, e.g. 247 frames at
    +5 st/tempo 1.25). If the loop cannot produce the full target, the wrapper exits 1 with
    `incomplete drain` instead of padding or silently truncating.
  - Every run prints one stdout stats line:
    `edition=Basic version=v2.4.43-... in_frames=... out_frames=... target=... lead_trim=...
    tail_trim=... grains=... peak=... pitch=... tempo=...`.
- **Error handling**: unknown args/missing values/out-of-range tempo or pitch exit 2; malformed or
  unsupported input, non-finite input or output, empty input chunks, invalid Bungee output, and
  incomplete drain exit 1. Bungee's C API has no error/status return; "Bungee errors" are detected
  through these contract checks and `Bungee::Stretcher::edition() == "Basic"`.

## 3. Wrapper verification (23/23 passed)

Run: `python scripts\quality_lab\bungee\verify.py` (artefacts under
`target/quality-lab/bungee-verify/`, recorded in `verify.json`).

| Check | Measured result |
|---|---|
| Neutral pass, pitch 0 / tempo 1.0, 1 kHz sine PCM16 | lag 0 samples, waveform corr 1.00000, RMS −0.0002 dB, max abs diff 0.00128 (grain reconstruction, not bit-exact), peak 0.5013 |
| +5 st sine frequency, tempo 1.0 | peak 1334.86 Hz vs target 1334.84 Hz (+0.025 Hz), exact 192000 frames |
| +5 st sine frequency, tempo 0.5 | peak 1334.87 Hz (+0.027 Hz), exact 384000 frames |
| Tempo 0.50 exact duration / alignment | 576000 = round(288000/0.5) frames; envelope lag +0.00 ms in all four quarters, drift 0.00 ms |
| Tempo 1.25 exact duration / alignment | 230400 = round(288000/1.25) frames; envelope lag +0.00 ms in all four quarters, drift 0.00 ms |
| Stereo separation, +5 st / 1.25, L 440 Hz / R 700 Hz | L peak 587.5 Hz (exp 587.3), R peak 934.4 Hz (exp 934.4), L/R corr +0.000 |
| Antiphase 1 kHz stereo, tempo 0.8 | L/R corr −1.0000, both non-silent (std 0.240) — linked phase preserved |
| Mono PCM16 and mono float32 inputs | stereo output, `max|L-R| = 0` in both |
| Clipping / near-full-scale float32 | left 1.2 sine output peak 1.2031 (>1.0, no clamp), RMS 0.849→0.849 dB; right 0.99997 RMS 0.707→0.707 dB |
| Non-finite / infinite float32 input | exit 1, `malformed WAV: non-finite float sample ...`, no output file |
| Truncated WAV, PCM24, 3 channels | exit 1 with specific malformed/unsupported message |
| Missing `--out`, zero tempo | exit 2 with usage message |
| Repeated renders (A, B, A) | byte-identical SHA-256 for both A runs (`2065fd82e2f84b19...`), no cross-run state |

## 4. Diverse quality-lab screen

Command:

```
python scripts\quality_lab\lab.py run --profile diverse --systems base_r3,cand_bungee --cand-exe target\release\bungee-render.exe
```

Run ID: **`20261219-213951_diverse_456671`** (run directory
`target/quality-lab/runs/20261219-213951_diverse_456671/` with `results.json`, `report.html`,
`run.json`, renders and logs). 17 diverse items x 8 cells x 2 systems = **272 renders**.
The `base_r3` renders were cache hits from the same session/binary; all 136 `cand_bungee` renders
ran fresh.

- Hard failures / gates: **0** for both systems; skipped cells **0**; nonzero rc **0**.
- Relative flags (vs `base_r3`): candidate **69 flags across 48 of 136 cells**:
  `LOUDNESS=15`, `DRIFT=13`, `LEVEL=13`, `EXTRA_ONSET=10`, `DISC=8`, `FORMANT_CENTROID=6`,
  `EDGE=4`. No `CLIP`, length, pitch-frequency, or alignment gates fired.
- `align_low` informational: 37 candidate cells, 32 base_r3 cells (metric `lag_corr` low on both,
  typical of speech/reverb/ambience).

### Key metric comparison (median across 136 cells, candidate vs base_r3)

| Metric | base_r3 median | cand_bungee median | cells worse / better (thresholded) |
|---|---:|---:|---:|
| `len_error_ms` (|error|) | 91.425 | 0.000 | n/a (policy difference; 0 candidate errors) |
| `len_ratio` | 1.0071 | 1.0000 | 0 / 119 |
| `lag_ms` | −4.000 | 0.000 | n/a |
| `lag_corr` | 0.6325 | 0.6195 | n/a |
| `drift_ms_per_s` | 0.0000 | 0.0000 | 17 / 25 |
| `rms_vs_src_db` | −0.2900 | −0.3250 | 67 / 50 |
| `lufs_delta_src_db` | −0.1450 | −0.2400 | 55 / 71 |
| `true_peak_dbtp` | −4.1150 | −4.4000 | 66 / 67 |
| `clip_samples` | 0 | 0 | 0 / 0 |
| `onset_recall` | 0.8750 | 0.8182 | 40 / 17 |
| `disc_events` | 3.0000 | 2.0000 | 22 / 51 |
| `formant_centroid_err_st` | 0.0000 | −0.0000 | 10 / 43 |
| `lr_corr_p05` | 0.5798 | 0.6133 | n/a |
| `mono_loss_db` | 0.3600 | 0.3400 | 9 / 89 |
| `rtf_wall` | 0.0958 | 0.0113 | n/a |
| `rtf_cpu` | 0.0903 | 0.0104 | 17 / 119 |
| process peak RSS (median) | 33.66 MB | 18.36 MB | n/a |

Resources are whole-process numbers: `base_r3` includes FFmpeg decode and the soundapp image, while
`cand_bungee` decodes a PCM16 WAV and links Bungee statically; they are not stretcher-only costs.
Candidate wall time across cells: 0.103–0.334 s (median 0.1428 s); base_r3: 0.104–1.785 s
(median 1.1701 s). Latency/alignment measured by the lab: `cand_bungee` `lag_ms` median 0 ms,
max abs 16 ms, `len_error_ms` 0 for every cell; `base_r3` `lag_ms` median −4 ms, max abs 49 ms.

### Seven bundle cells (automated results only — not quality verdicts)

| Bundle pair | Cell | Candidate automated flags |
|---|---|---|
| 1 | `div_edward_shearmur_kpax__p+0__t0.50` (orchestral 0.5×) | FORMANT_CENTROID, LEVEL, LOUDNESS |
| 2 | `div_bruno_mars_24k_magic__p+0__t0.50` (polyphonic 0.5×) | LEVEL, LOUDNESS |
| 3 | `div_absolution_gap__p+0__t1.25` (audiobook 1.25×) | EDGE |
| 4 | `div_annie_lennox_thousand_things__p+5__t1.25` (vocal +5 st/1.25×) | DRIFT, EXTRA_ONSET |
| 5 | `div_frou_frou_flicks__p+0__t0.80` (electronic 0.8×) | none |
| 6 | `div_america_last_unicorn__p+0__t0.80` (acoustic 0.8×) | none |
| 7 | `div_atmo_marienplatz__p+0__t0.80` (ambience 0.8×) | none |

Automated outputs were judged sane enough to build a bundle: zero hard failures, exact length on
every cell, no clipping/pitch-frequency gate, and no 0.5× pitch/length failure. Level/loudness flags
at 0.5× and speech/ambience EDGE/DRIFT flags remain and are listening pointers, not verdicts.

## 5. Owner-listening bundle and scoring

- Path: `target\quality-lab\runs\20261219-213951_diverse_456671\ab\bundle_1\index.html`
- Answers template: `...\ab\answers_1.json` — 8 entries, each with `"worse"` (`1` | `2` | `same`),
  `"confidence"`, and `"note"` (the one-line artifact-note field for non-ties).
- Key: `...\ab\key_1.json` (do not open before scoring).
- Composition: 7 real `cand_bungee` vs `base_r3` pairs + 1 randomized null control (pair 8,
  `base_r3` vs `base_r3`; both exported WAVs SHA-256
  `1336aa7adb...fa74df4f`, byte-identical). Candidate placement is balanced 4/3
  (slot 1 in pairs 1, 2, 5, 7; slot 2 in pairs 3, 4, 6). All 16 PCM16 loudness-matched WAVs and the
  synchronized looped HTML page were generated by the existing `ab.py` bundle builder.
- The bundle was served over loopback HTTP on 2026-12-20; all 16 clips loaded successfully. The server was stopped after scoring.

## 6. Valid owner listening verdict

Owner votes: `1:same, 2:same, 3:2, 4:same, 5:same, 6:same, 7:same, 8:same`.
The scorer marked the round **VALID** (null control agreement 1/1).

- Pair 1, orchestral 0.5×: **same**.
- Pair 2, vocal +5 st / 1.25×: **same**.
- Pair 3, audiobook 1.25×: **R3 win** (stimulus 2 was worse).
- Pair 4, dense electronic 0.5×: **same**.
- Pair 5, acoustic 0.8×: **same**.
- Pair 6, atmosphere 0.8×: **same**.
- Pair 7, electronic/vocal 0.8×: **same**.
- Pair 8, R3-vs-R3 null: **same**, as required.

Result: **six ties, one R3 win, zero Bungee wins**. There is no catastrophic 0.5× failure and only one speech/acoustic loss. With exact length, acceptable resource measurements, and at most two R3 wins, Bungee cleared the predeclared gate for a live opt-in audition. It is now integrated as an opt-in live experiment (`18-bungee-live.md`).

## 7. Limitations and open items

- **Bungee ties R3 on six of seven cells but does not win any cell.** Metrics/flags remain diagnostics; this valid seven-cell verdict does not establish parity over longer listening, dynamic controls, seeks, every pitch/tempo ratio, or every genre. The audiobook 1.25× loss remains.
- **No release.** The screen itself added no Cargo dependency. The later live integration builds the same pinned upstream into `bungee_bridge.lib` behind an opt-in stage (`18-bungee-live.md`); R3 remains the default.
- **License**: Bungee Basic is MPL-2.0. This is a reuse evaluation, not license clearance; MPL-2.0
  file-level copyleft and distribution obligations need the owner's decision before any integration.
  The separate FFmpeg/other license items in `15-second-research-round.md` remain open.
- **Build/portability**: MSVC build has no `-fwrapv`; `BUNGEE_SELF_TEST=0`; PFFFT uses `/fp:fast`;
  only the Windows x64 static release build was validated. Wrapper supports only forward tempo
  `(0, 100]`, PCM16/float32 mono/stereo, 8–384 kHz, and same input/output rate.
- **Alignment**: synthetic burst probes show 0.00 ms lag/drift and exact `round(N/tempo)` length;
  real diverse material shows content-dependent `lag_ms` (median 0 ms, max abs 16 ms) and tail
  truncation of the final Bungee chunk (counted in `tail_trim`, e.g. 247 frames at +5 st/1.25×).
  This is the lab's shared `exact` length policy, not blind alignment faking.
- Neutral pitch/tempo is a Bungee grain reconstruction, not a bit-exact bypass (max sample differ
  0.00128 on the 0.5-amplitude sine).
- No discrepancy was found between the brief's required semantics and the public Bungee Basic API:
  `Stretcher<Basic>` supports linked multi-channel processing, resampled pitch, independent speed,
  and explicit preroll/position reporting. The only brief-vs-repo wrinkle was that upstream CMake
  flags are GCC/Clang-specific on Windows, handled without editing upstream sources.

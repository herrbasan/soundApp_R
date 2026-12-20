# Prototype Plan: `soundapp-stretch` — native Rust streaming time-stretch / pitch engine

Status: design proposal, 2026-12-19. No code written. This document is the implementing-agent brief
for a new, self-owned crate. It is **not** a commitment to replace Rubber Band R3; the owner's
listening verdict is the acceptance gate, exactly as it was for Signalsmith.

Evidence labels follow `01-fundamentals.md`: **[PUB]** published algorithm (cite), **[DER]** derivation
in this document, **[EST]** engineering estimate (must be measured), **[DEC]** design decision.

---

## 1. Decision summary

- **First E2E candidate (Prototype, "Stage P")** **[DEC]**: a single-resolution **phase vocoder
  with peak-based identity phase locking (β = 1)** + **transient detection with phase reset and a
  local 1:1 hop freeze** + **pitch via a post-stretch windowed-sinc resampler**.
  Sources: Laroche & Dolson 1999 (`01` S11), Puckette 1995 (S10), Driedger & Müller 2016 (S16 §4.2:
  freeze α = 1 at detected transients and compensate elsewhere), Driedger et al. 2014 (S17) as the
  Stage 2 target. It is implementable in **two DeepSeek worker passes** with zero new
  dependencies.
- **Staged path** after the prototype: Stage 1 → harmonic/percussive separation (HPS) hybrid with a
  short-frame time-domain percussive path; Stage 2 → multi-resolution STFT bands, scaled locking,
  better onset/kick handling, formant preservation; Stage 3 → adaptive/soft-mask extensions only if
  listening still demands them. See §9.
- **Crate**: `soundapp-stretch` at `crates/soundapp-stretch`, library + one offline CLI binary
  `stretch-render`. Fixed stereo, interleaved `f32`. Zero dependencies (own radix-2 real FFT); a
  one-file swap to `rustfft` is the fallback if profiling demands it (§6.7).
- **Reuse of existing Rust crates**: legally possible (MIT / Apache) for several of them, but **not
  appropriate** as the proposed engine — one was already rejected by listening, one has opaque
  reference-derived provenance, the rest are speech-oriented or tiny. They are baselines and
  reference reading only (§3).
- **Clean-room rule**: the implementing agent must not open `crates/soundapp/vendor/rubberband/**`
  for algorithm guidance; no R3 constant, window choice, classifier, or code shape is copied. All
  mechanisms below come from the published literature cited in `01`.
- **Measurable target for the prototype** **[EST]**: audible algorithmic delay ≈ 21 ms at 48 kHz
  stereo, typical CPU ≈ 1–3 % of one core, and click-train onset counts preserved at 0.5×/1.5× tempo.
  Whether that *sounds* close enough to R3 on music is decided by the owner, not by metrics.

---

## 2. Constraints inherited from SoundApp (from `04-soundapp-current-state.md`)

| Contract | Value |
|---|---|
| Input / output | interleaved stereo `f32`, lengths are sample counts (`frames = len / 2`) |
| Sample rate | device rate; observed/tested at 44.1 / 48 kHz; crate accepts 8–192 kHz |
| Live input chunks | arbitrary; ≤ 2048 frames live (`STRETCH_CHUNK`), ≤ 8192 offline (`CHUNK_FRAMES`) |
| Pitch | semitone offset, stage clamps −12…+12; frequency ratio `r_p = 2^(s/12)` |
| Tempo | `tempo_ratio` is a **speed multiplier** (2.0 = twice as fast); stage clamps 0.5…2.0; UI 0.5…1.5 |
| Formant | boolean flag exists (default shifted). Stage P ignores it; Stage 2 implements preserved (§9) |
| Parameter change | applied at the next chunk boundary, no flush/reload; real-output gates require the new parameter audible in < 400 ms (matrix < 500 ms) |
| Unity | PitchTime neutral params are a true zero-latency bypass at the app level (`StageKind::Pass`) |
| Reset | seek/load flushes source+output rings and calls `reset()`; no stale tail may cross a seek |
| Drain | EOF drains the stage tail **exactly once** per run; second drain emits nothing until reset |
| Latency reporting | `latency_frames(tempo)` = media frames held but not emitted; feeds `frames_played = base + media_consumed − latency_media − pending*eff` (display only) |
| Threading | dedicated stretcher thread; never inside the cpal callback; steady playback ≈ 4.7 % of one core total today |
| Buffering around the stage | 8 s raw source ring upstream; 80 ms (min 4096 frames) output ring downstream |
| Native sources | tracker/MIDI force `Pass`; the crate is only used on the FFmpeg shared-audio path |

Out of scope for the crate: sample-rate conversion, channel counts other than stereo, seek timestamps
(the engine has no clock; seek = `reset` + feed from the new position).

---

## 3. Reuse assessment of existing native Rust crates (references only)

Sources are `02-codebases.md` §4–§9 (exact revisions there).

| Crate / project | Licence | What it is | Reuse verdict |
|---|---|---|---|
| `timestretch` 0.17.0 (`robmorgan/timestretch-rs`) | MIT | Pure Rust + `rustfft`. Hybrid: 5-stage shared-reference PV + high-band pitch-mark grain synthesis + auxiliary spectral replacement + explicit transient state machine; host-driven `StreamSession` protocol; ~very large state machine; no formant; 44.1/48/96 kHz native only | **Not as the engine.** Legally usable, but (a) README calls kernels "reference-validated" against an *unidentified* reference and retains its concepts (sin-cubed flank table, pitch marks, aux spectral replacement, startup trim) — provenance/expression risk for an "own" engine; (b) adopting it is not building an own engine; (c) complexity far beyond a 1–2 pass prototype. **Reference only** for its source-demand/receipt accounting and time-map reporting ideas. |
| `audio-stretch` 0.1.0 (`neodsp`) | MIT (upstream Signalsmith MIT) | Faithful Rust port of Signalsmith Stretch 1.3.2 (fixtures agree to ~1e-13 f64) | **Not the plan.** Legally clean and technically mature, but the owner already A/B-tested Signalsmith in C++ on music and rejected it against R3 despite better sine THD; a Rust port is the same algorithm. Allowed only as an optional third baseline in later listening sessions. |
| `libsonic` 0.1.1 | Apache-2.0 (port) / Apache-2.0 (Sonic) | Safe Rust port of Sonic: pitch-synchronous time-domain speech stretcher + resampler, i16 internals, no spectral model | **Not suitable.** Speech-oriented; quality 0 only; no transient/phase model for polyphonic music. Reference for flush/expected-length semantics only. |
| `wsola` 0.3.0 (`pdcst`) | MIT in manifest/README, Apache-2.0 root LICENSE — **unresolved conflict** | Small pure-Rust WSOLA, interleaved f32, bit-identical streaming, no pitch shift/formant | **Not suitable as engine** (WSOLA warble/doubling on music; licence ambiguous). Reference for a clean push/pull surface. |
| `pitch_shift` 2.1.0 | MIT in Cargo.toml, **no LICENSE file** at inspected commit | `no_std`, fixed 1024 FFT, mono, bin-rescaling pitch shifter | **Not reusable.** Toy scope, licence artifact missing. |
| `tdpsola`, `kithara-stretch`, `rodio-wsola` | AGPL-3.0 / — / — | abandoned / alpha contracts / wrapper | **Avoid.** |
| Rubber Band R3 (`vendor/rubberband`) | GPL-2.0-or-later or commercial | current engine | **Do not read for expression; do not copy constants or structure.** Published descriptions (`02` §3) are knowledge; the source tree is off-limits to the implementing agent. |

**Conclusion** **[DEC]**: no external stretch crate becomes the proposed engine. The crate is written
from published algorithms; existing crates may appear in the evaluation harness later as baselines.

---

## 4. Chosen architecture for Stage P

```
media frames (device rate, stereo)
  │  push_interleaved()
  ▼
[input history ring] ──► analysis frame at centre a_m ──► Hann window ──► real FFT (per channel)
                              │                                              │
                              ▼                                              ▼
                     spectral-flux onset detect                     magnitudes + phases
                        │            │                                     │
                        │ no onset   │ onset → freeze hop (Δa = Δs)          ├─ peaks (A_ref)
                        │            │ + phase reset ψ = φ                  ├─ regions (midpoints)
                        ▼            ▼                                     ├─ peak IF from prev φ
                    time-map cursors (in_pos, out_pos, corr)                └─ identity phase lock (β=1)
                              │                                              │
                              ▼                                              ▼
                     synthesis frame at o_m ── IFFT ── × Hann ── OLA + norm (N-ring) ── divide norm
                                                                         │
                                                                         ▼  PV output u[n]
                                                          [resampler FIFO, K lookahead]
                                                                         │  y[n] = u(n·r_s)  (16-tap windowed sinc)
                                                                         ▼
                                                                   output FIFO → pull_interleaved()
```

**[DER] Parameter relations**

- `s` = pitch semitones; `r_p = 2^(s/12)` (resampler step, PV pitch is untouched).
- `β` = `tempo_ratio` (speed multiplier; final duration = input / β).
- PV time-scale factor `α = r_p / β` (output frames per input frame of the PV, i.e. duration
  ratio). Check: `PV_out = L·α`; resampler output `= PV_out / r_p = L / β`. ✔
- Range consequences: `r_p ∈ [0.5, 2.0]`, `β ∈ [0.5, 2.0]` → `α ∈ [0.25, 4.0]`.
- Pitch and tempo are independent by construction: tempo changes `α` (hops); pitch changes `r_p`
  (resampler step) and therefore also `α`. Pitch crossing 1.0 never switches a mode; the resampler
  is always engaged when active, so the R3 HighSpeed discontinuity trap does not exist here.

**[DEC] Chain order: PV first, resampler last.** The PV always consumes raw media frames at the
device rate, so analysis positions and hops depend only on `α` and never on resampling history; the
resampler can change its step per output frame without touching STFT state. The literature notes
that resample-before is preferable for downward pitch and resample-after for upward pitch
(`02` §3 R3 policy matrix); that order optimisation is deliberately deferred (§9 Stage 2).

---

## 5. Exact DSP specification

### 5.1 Geometry and windowing

| Symbol | Meaning | Default |
|---|---|---|
| `Fs` | sample rate | device rate (44.1 / 48 kHz typical) |
| `N` | FFT length (power of two) | `2048` if `Fs ≤ 55 000` else `4096` (config override; 256…8192) |
| `H` | maximum hop | `N / 4` (`512` at N = 2048 → 10.67 ms @ 48 kHz) |
| `w[n]` | analysis = synthesis window | `0.5 − 0.5·cos(2πn/N)`, `n = 0…N−1` (periodic Hann) |
| `K` | resampler half-length | `8` (16 taps) |
| `n_bins` | positive-frequency bins | `N/2 + 1` |

Frame index `m = 0, 1, 2, …`. Frame `m` has:

- analysis centre `a_m` (input-frame index, integer, **can be negative only for `m = 0`'s
  half-window pre-history, which is zero**),
- analysis window start `a_m − N/2`,
- synthesis window start `o_m` (output-frame index, integer, left-aligned), so its synthesis
  centre is `o_m + N/2`.

### 5.2 STFT, instantaneous frequency, synthesis (per channel c ∈ {L, R})

\[
X_c(m,k)=\sum_{n=0}^{N-1} x_c[a_m-N/2+n]\,w[n]\,e^{-j2\pi kn/N},\qquad k=0\ldots N/2
\tag{5.1}
\]

`A_c = |X_c|`, `φ_c = arg X_c` (principal value in (−π, π]). Combined magnitude used for peak
finding and the onset detector:

\[
A_{\mathrm{ref}}(m,k)=\sqrt{A_L(m,k)^2+A_R(m,k)^2}
\tag{5.2}
\]

Actual integer hops: `Δa_m = a_m − a_{m−1}`, `Δs_m = o_m − o_{m−1}`. Bin centre:
`Ω_k = 2πk/N`. With `wrap(x) = x − 2π·round(x/2π)`:

\[
\hat\omega(m,k)=\Omega_k+\frac{\mathrm{wrap}\big(\varphi_c(m,k)-\varphi_c(m-1,k)-\Omega_k\,\Delta a_m\big)}{\Delta a_m}
\tag{5.3}
\]

Because the analysis hop is always `≤ H = N/4`, the unwrap range `±π/Δa ≥ ±4π/N` covers the broad
main lobe of Hann (`01` §3.2, S10). The actual hop (not the nominal one) is used, so integer
rounding and freeze hops never bias the frequency estimate.

Synthesis spectrum for `k = 1…N/2−1`: `Ŷ_c(m,k) = A_c(m,k)·e^{jψ_c(m,k)}`; DC/Nyquist keep their
original real values `X_c(m,0)`, `X_c(m,N/2)` (no phase change).

\[
y_c(m,n)=\frac{1}{N}\sum_{k=0}^{N-1}\hat Y_c(m,k)\,e^{+j2\pi kn/N}\in\mathbb R,\qquad n=0\ldots N-1
\tag{5.4}
\]

Overlap-add with the **same Hann window** and a **per-sample normalizer** (Griffin–Lim / modified
STFT form, `01` Eq. (6)):

\[
\mathrm{ola}_c[(o_m+n)\bmod N]\mathrel{+}=w[n]\,y_c(m,n),\qquad
\mathrm{norm}[(o_m+n)\bmod N]\mathrel{+}=w[n]^2
\tag{5.5}
\]

Output sample `n_out` is **final** as soon as every frame covering it has been added. Frames are
left-aligned at `o_m` with hop `Δs_m ≥ 1`, so after adding frame `m`, all samples
`[emitted, o_{m+1})` are final (not touched by frame `m+1` or later):

\[
z_c[n]=\begin{cases}\mathrm{ola}_c[n\bmod N]/\mathrm{norm}[n\bmod N] & \mathrm{norm}\ge 10^{-4}\\[2pt] 0 & \text{otherwise}\end{cases}
\tag{5.6}
\]

then those slots of `ola` and `norm` are cleared. The dynamic normalizer makes the scheme exact for
any hop sequence `≤ H` (no constant-sum assumption; Hann at hop `N/4` gives `norm ≡ 1.5`, at smaller
hops it is larger, never near zero except at the very first/last samples of the stream where
equation (5.6)'s threshold applies).

### 5.3 Time map, hop schedule, and transient freeze

State (all `f64`): nominal analysis cursor `in_pos`, nominal synthesis cursor `out_pos`, debt
correction `corr` (input-frame offset from nominal), last integer values `a_prev`, `o_prev`.

Parameter smoothing **[DEC]** (one-pole, time constant `τ = 20 ms`, applied per frame count of output
frames): `r_s` and `α_s` chase `r_p` and `α`:
`r_s ← r_s + (1 − exp(−Δs_prev/(τ·Fs)))·(r_target − r_s)` (same for `α_s`). This turns UI steps into
~60 ms glides; measured change latency stays far under the 400 ms gate.

Per frame `m` (frame 0 is special-cased: `a_0 = 0`, `o_0 = 0`, phases reset):

```
(in_step, out_step) = if α_s >= 1 { (H / α_s, H) } else { (H, α_s · H) }

o_m       = round(out_pos)                  // synthesis window start
Δs_m      = max(1, o_m − o_prev)            // actual synthesis hop

in_nom    = in_pos                          // nominal analysis centre of THIS frame (in_pos starts 0)
a_try     = clamp(round(in_nom + corr), a_prev + 1, a_prev + H)   // (m>0)
analyse(a_try)                              // FFT, magnitudes, phases, spectral flux
onset     = flux > ONSET_ABS && flux > ONSET_REL · ema_flux()

if onset && freeze_enabled:
    a_m   = a_prev + Δs_m                   // local ratio α_local = Δs/Δa = 1
    if a_m != a_try { analyse(a_m) }        // re-analyse at the frozen position
    frozen = true
else:
    a_m   = a_try
    frozen = false

Δa_m  = max(1, a_m − a_prev)
corr  = (a_m − in_nom) as f64               // debt from freeze or clamping; 0 when nominal
```

After synthesis and state update:

```
in_pos  = in_nom + in_step                  // nominal centre baseline for the next frame
out_pos = out_pos + out_step
a_prev  = a_m ; o_prev = o_m
corr   *= exp(−Δs_m / (TAU_CORR · Fs))       // TAU_CORR = 0.15 s: debt repaid smoothly
```

**[DER] Why this is exact:** `in_pos` and `out_pos` advance by nominal steps whose ratio is `α_s`
(`in_step/out_step = 1/α_s` in both branches), so the long-term time map has zero drift; `corr`
only redistributes *when* input is consumed around a freeze and decays to zero. Because `Δa_m` and
`Δs_m` are the actual integers used in (5.3) and (5.7), phase math is always consistent with the
positions actually taken. Clamps `Δa ∈ [1, H]` and `Δs ∈ [1, H]` bound both hops.

**[DER] Freeze = local perfect reconstruction.** On an onset frame, `Δa = Δs` and phases are reset
to analysis phases (`ψ = φ`, §5.5), so the overlapping frames reconstruct the transient waveform
1:1 with no stretching, no pre-echo from the phase accumulator, and no doubling/skipping. The
consumed/owed input is repaid by the decaying `corr` over ~0.15 s (Driedger's "freeze and
compensate", `01` §4.2). `freeze_frames = 1` (one frame per detected onset).

### 5.4 Onset detector (spectral flux)

Computed in `analyse(a)` against the previous **synthesized** frame's magnitudes `A_ref(m−1,·)`
(stored before the frame is replaced):

\[
\mathrm{flux}(m)=\sum_{k=1}^{N/2-1}\max\!\big(0,\;A_{\mathrm{ref}}(m,k)-A_{\mathrm{ref}}(m-1,k)\big)
\tag{5.8}
\]

\[
\mathrm{ema}\leftarrow(1-\gamma)\,\mathrm{ema}+\gamma\,\mathrm{flux}(m),\qquad
\mathrm{onset}(m)\iff \mathrm{flux}(m)>\theta_{\mathrm{abs}}\ \land\ \mathrm{flux}(m)>\theta_{\mathrm{rel}}\cdot\mathrm{ema}
\tag{5.9}
\]

Initial values (`γ = 0.05`, `θ_rel = 2.5`, `θ_abs = 0.5`; magnitudes are unnormalised FFT sums, a
full-scale sinusoid peaks near `N/4 = 512`) are **starting heuristics to be tuned with the
click-train test (§10)**, not facts. `ema` is initialised to the first frame's flux. Compare before
updating `ema`. Frame 0 is never an onset (no previous frame). The detector is intentionally simple:
it triggers on broadband energy rise after a quiet/sustained frame, does not trigger on steady noise
(emu ≈ flux → ratio ≈ 1), and misses weak transients inside dense mixes — a known Stage 1 risk.

### 5.5 Phase model: identity phase locking with a shared reference

**Reset frames** (`m = 0` or `frozen`): `ψ_c(m,k) = φ_c(m,k)` for all `k` (no locking needed).

**Normal frames** (Laroche & Dolson 1999 peak-based locking, `01` Eqs. 9, S11/S16):

1. **Peaks** on `A_ref(m,·)`:
   `P_m = { k ∈ [1, N/2−1] : A_ref(k) > A_ref(k−1) ∧ A_ref(k) ≥ A_ref(k+1) ∧ A_ref(k) > 10⁻⁶·max_j A_ref(j) }`;
   if empty, `P_m = {argmax_k A_ref(k)}`.
2. **Regions of influence** (midpoint rule), peaks sorted `p_0 < p_1 < …`:
   `lo_i = 1` if `i = 0` else `floor((p_{i−1}+p_i)/2)+1`;
   `hi_i = N/2−1` if `i = |P_m|−1` else `floor((p_i+p_{i+1})/2)`.
3. **Reference channel** at peak `p`: `c*(p) = L` if `A_L(m,p) ≥ A_R(m,p)` else `R`.
4. **Peak instantaneous frequency** (5.3) for `c = c*(p)`:
   `ω̂_p = Ω_p + wrap(φ_{c*}(m,p) − φ_{c*}(m−1,p) − Ω_p·Δa_m) / Δa_m`.
5. **Peak synthesis phase** propagated from the previous frame's *output* phase of the same channel
   at the same bin index (`prev_syn[c*][p]`, whether or not `p` was a peak last frame):

\[
\psi_p=\mathrm{wrap}\big(\psi_{c^*}(m-1,p)+\hat\omega_p\,\Delta s_m\big)
\tag{5.10}
\]

6. **Lock every bin of the region to its peak** (identity locking, scaled hook `β` default 1.0):

\[
\psi_c(m,k)=\mathrm{wrap}\Big(\psi_p+\beta\,\big(\varphi_c(m,k)-\varphi_{c^*}(m,p)\big)\Big),\qquad k\in[\mathrm{lo}_i,\mathrm{hi}_i],\ c\in\{L,R\}
\tag{5.11}
\]

**[DER] Stereo property:** for any bin `k` locked to peak `p`, `ψ_L(m,k) − ψ_R(m,k) =
β·(φ_L(m,k) − φ_R(m,k))` — the reference terms cancel. At `β = 1` inter-channel phase difference is
preserved exactly at every bin, so the stereo image and mono sum are stable by construction
(stronger than independent per-channel locking; cf. `02` §4/§6 "sum of channels" idea, implemented
here from the published peak-lock equation). No mid/side transform is needed in Stage P.

**[DEC] `β` default 1.0.** Scaled locking (`β = α` for stretching) is reported to reduce phasiness
at 75 % overlap (S11), but risks roughness; it stays a config field for Stage 2 tuning against
listening, never a silent default.

### 5.6 Pitch resampler (post-stretch)

State: `rs_pos` (absolute PV-output frame position, `f64`, starts 0). Per final output frame `n`:

\[
m=\lfloor \mathrm{rs\_pos}\rfloor,\quad f=\mathrm{rs\_pos}-m,\quad
k=\min(1,\,1/r_s)
\]
\[
h(t)=w_{\text{rs}}(t)\cdot\mathrm{sinc}(k\,t),\qquad w_{\text{rs}}(t)=\tfrac12\big(1+\cos(\pi t/K)\big)\ \text{for } |t|<K,\ \ 0 \text{ otherwise}
\tag{5.12}
\]
\[
y_c[n]=\frac{\sum_{i=-K+1}^{K} u_c[m+i]\,h(i-f)}
              {\sum_{i=-K+1}^{K} h(i-f)},\qquad \mathrm{rs\_pos}\mathrel{+}=r_s
\tag{5.13}
\]

- `u_c` = PV output stream (equation 5.6). Out-of-range indices (before 0 or not yet produced) are
  zero, but the resampler may only run when PV output is available up to `m + K` (lookahead `K`).
- The kernel is symmetric around the read position → **zero group delay**; `K` is availability
  lookahead, not latency.
- `k < 1` when `r_s > 1` (pitch up = decimation) applies the anti-alias lowpass at `Fs/(2 r_s)`;
  `k = 1` when `r_s ≤ 1` (interpolation).
- Normalising by the tap sum guarantees DC gain 1.
- Exact-copy fast path: when `r_s == 1.0` and `f == 0.0` (integer tempo-only use) skip the kernel and
  copy `u[n]` — bit-exact and free.
- Implementation: two 1024-entry tables with linear interpolation — `SINC[j] = sinc(j·K/1024)` and
  `WIN[j] = 0.5(1+cos(π·j·K/1024))` — so per output sample there are 16 table reads per channel,
  no `sin`/`cos` calls. Tables are `const`/built once (no allocation at runtime).

### 5.7 Unity bypass

`bypass` is a **state**, not a per-block guess. Also selectable automatically via
`Config::auto_bypass = true` when `|pitch| < 1e-4 st && |tempo − 1| < 1e-4` **[DEC]**.

- While bypassed: `push` appends to the input ring, `pull` copies input to output frame-for-frame,
  **zero latency, bit-exact, no processing, no state**.
- **Entering** bypass: all in-flight PV/OLA/resampler/FIFO state is discarded (documented
  discontinuity; SoundApp's `PitchChain` already fades and resets on stage change).
- **Leaving** bypass: full reset of processing state; output is silent until the first frame is
  analysable (start delay, §5.8). Callers that need a clean transition fade or seek, as the app's
  stage switch does.
- `reset()` keeps `bypass`, config and parameters.

### 5.8 Latency, lookahead, and buffer model

Let `α = r_p/β` (constant-ratio steady state). From the centroid mapping `a_m ↦ o_m + N/2 = α·a_m + N/2`:

| Quantity | Formula (output frames unless noted) | Default N=2048, r_p=β=1, 48 kHz |
|---|---|---|
| **Signal alignment delay** `D_out` | `N / (2·r_p)` output frames | 1024 frames = **21.3 ms** |
| Alignment delay in **media** frames (what `latency_frames(tempo)` returns) | `N / (2·α)` = `D_out · β` | 1024 frames = 21.3 ms |
| Transient-freeze lookahead guard `L` | `H` input frames beyond the last centre | 512 frames = 10.7 ms |
| **Start delay** (input frames before first output) | `N/2 + L` media frames (+ up to `K·α` PV frames only if `K > H`, never at defaults) | 1536 frames = **32.0 ms** |
| Resampler lookahead | `K` PV-output frames | 8 frames = 0.17 ms |
| PV analysis window profile | `N` input frames (42.7 ms) | — |
| Input ring capacity | `≥ 2·N + 2·H + 64` media frames | 5184 frames |
| PV-output FIFO | `≥ 2·H + 2·K + 32` frames | 1072 frames |
| Output FIFO | `≥ 2·H + 2·K + 32` frames | 1072 frames |

- `D_out` is what A/V sync and position accounting use; `L` and `K` are causal buffering that
  delays *when* a frame can be computed (start delay) but does not shift the time map.
- Frame `m` may be synthesised when available input reaches `a_prev + H + N/2` (covers any frozen
  or clamped `a_m ≤ a_prev + H`).
- With `N = 4096` the alignment delay is 2048 frames = **42.7 ms**, identical to R3's documented
  start delay; this is the `--fft 4096` option for later comparison.
- Dynamic parameters: latency is reported from the *current* smoothed `r_s, α_s`
  (`latency_media_frames = round(N·β/(2·r_p))`) plus smoothing glides (~60 ms); parameter change
  latency is not only the algorithmic delay (changes take effect at the next frame, so add ≤ 1 hop
  + the 20 ms smoothing + the app's 85 ms output ring).
- **Offline exact length:** for `L` input frames at constant `β`: trim `D_out = round(N/(2 r_p))`
  frames after resampling, then truncate to `round(L/β)` frames (§6.8).

---

## 6. Crate design

### 6.1 Package and layout

```
crates/soundapp-stretch/
  Cargo.toml                 # name = "soundapp-stretch", edition 2021, publish = false, NO dependencies
  src/lib.rs                 # public API + StretchEngine (state, pump loop)
  src/fft.rs                 # own radix-2 real FFT (forward + inverse), precomputed twiddles
  src/window.rs              # Hann, sinc/win resampler tables, constants
  src/pv.rs                  # analysis, flux/onset, peak lock, synthesis, OLA (internal)
  src/resample.rs            # windowed-sinc fractional resampler
  src/wav.rs                 # minimal WAV read/write for the CLI only (PCM16/24/32-int, f32)
  src/bin/stretch-render.rs  # offline render CLI
  tests/*.rs                 # focused integration tests (§10)
```

Adding it as a workspace member means editing root `Cargo.toml` and `crates/soundapp/Cargo.toml`
only when integration starts — **not part of the prototype passes** unless the task says so.

### 6.2 Public streaming API

```rust
pub struct Config {
    pub sample_rate: u32,        // 8_000..=192_000
    pub fft_size: usize,         // 0 = auto (2048 if rate <= 55_000 else 4096); else pow2 in 256..=8192
    pub freeze_transients: bool, // default true
    pub phase_lock_beta: f32,    // default 1.0 (clamped 0.5..=2.0)
    pub auto_bypass: bool,       // default true
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params {
    pub pitch_semitones: f32,    // clamped to -12.0..=12.0
    pub tempo_ratio: f32,        // SPEED multiplier, clamped to 0.5..=2.0
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stats {               // for CLI/telemetry, cheap to read
    pub frames_pushed: u64,
    pub output_frames_emitted: u64,
    pub input_frames_processed: u64,   // last analysis centre
    pub frames_synthesised: u64,
    pub onsets_detected: u64,
}

pub enum PushError { Full }      // returned when the input ring cannot take more

pub struct StretchEngine { /* §6.4 state */ }

impl StretchEngine {
    pub fn new(config: Config) -> Self;          // validates config; allocates EVERYTHING here
    pub fn config(&self) -> Config;
    pub fn set_params(&mut self, p: Params);     // O(1), allocation-free; clamps
    pub fn params(&self) -> Params;
    pub fn set_bypass(&mut self, on: bool);      // state transition per §5.7
    pub fn is_bypassed(&self) -> bool;
    pub fn reset(&mut self);                     // §6.6; keeps config/params/bypass

    /// Append `input.len()/2` interleaved stereo f32 frames ([L,R,L,R,...]).
    /// `input.len()` must be even (assert). Returns Err(Full) if the ring lacks room;
    /// caller must pull first. Never allocates.
    pub fn push_interleaved(&mut self, input: &[f32]) -> Result<(), PushError>;

    /// Fill `out` with up to `out.len()/2` interleaved stereo frames; returns frames written.
    /// `out.len()` must be even. Runs internal frames as input allows. Never allocates.
    pub fn pull_interleaved(&mut self, out: &mut [f32]) -> usize;

    /// End of stream: subsequent pushes are rejected (assert), internal framing is flushed
    /// with zero padding through OLA and resampler. Idempotent. Then pull until 0.
    pub fn finish(&mut self);
    pub fn is_finished(&self) -> bool;           // finish() called and no output left

    /// Algorithmic signal-alignment delay in output frames at current parameters
    /// (= round(N / (2 * r_s))); 0 when bypassed.
    pub fn latency_output_frames(&self) -> usize;
    /// Media frames held but not emitted (for SoundApp position display):
    /// round(N * β_s / (2 * r_s)); 0 when bypassed or before first frame.
    pub fn latency_media_frames(&self) -> usize;
    pub fn stats(&self) -> Stats;
}
```

**[DEC] Push/pull, not `process(&[f32], &mut Vec<f32>)`.** The crate is pull-driven so the caller
controls output size and never gets an unbounded expansion; a thin adapter can implement the app's
`PitchStage` later (`process` = `push_interleaved` + loop `pull_interleaved`). `pull` never blocks
and may return 0 when more input is needed.

### 6.3 Data shape

- All public buffers: `&[f32]` **interleaved stereo**, `[L0, R0, L1, R1, …]`, length = `2 × frames`.
- Odd non-empty lengths panic (`assert!(len % 2 == 0)`); the crate is stereo-only by construction
  (`Config` has no channel field; a future mono mode would be a separate config, not silent
  guessing).
- Finite inputs produce finite outputs; no clipping/normalisation is applied by the engine (the app
  owns volume/fades).

### 6.4 State and buffers (all allocated in `new`, never resized)

| Field | Type / size (frames) | Purpose |
|---|---|---|
| `in_l, in_r` | `Vec<f32>` cap `2N + 2H + 64` each | input history; `in_base` absolute index, compacted via `copy_within` |
| `win` | `[f32; N]` | Hann |
| `fft` | twiddle tables `~N/2` complex ×2 + bit-reverse table `N` | own real FFT |
| `fr_re, fr_im` | `[f32; N]` (per channel, reused) | forward transform scratch |
| `mag_l, mag_r, mag_ref, prev_mag_ref` | `[f32; N/2+1]` | analysis magnitudes |
| `phi_l, phi_r, prev_phi_l, prev_phi_r` | `[f32; N/2+1]` | analysis phases (current / previous) |
| `syn_l, syn_r, prev_syn_l, prev_syn_r` | `[f32; N/2+1]` | synthesis phases (locked output; previous) |
| `peaks`, `reg_lo`, `reg_hi` | `Vec<u32>` cap `N/2+1` | peak list and region bounds |
| `ola_l, ola_r, norm` | `[f32; N]` ring | overlap-add accumulators (`ola` per channel + shared norm) |
| `pv_l, pv_r` | cap `2H + 2K + 32`, planar FIFO with `pv_base` | finalized PV output awaiting resampler |
| `out_fifo` | cap `2·(2H + 2K + 32)` `f32` interleaved ring | final output awaiting `pull` |
| cursors | `in_pos, out_pos, corr: f64`; `a_prev, o_prev, out_emitted: i64` | time map |
| params | `targets, r_s, α_s: f32`; `ema_flux: f32` | smoothing and detector |
| flags | `finishing, finished, bypass, frame_idx` | lifecycle |

Total at N = 2048: roughly 150–250 KB. No heap use inside `push`/`pull`/`set_params`/`reset`/
`finish` (tests assert this, §10 T13).

### 6.5 Real-time allocation and invariant rules

1. **No allocation, locking, blocking, I/O, or panics on data** after `new`. `push`/`pull` return
   normal values; the only `assert!`s are call-contract violations (odd length, push after finish).
2. All scratch lives in the struct. `reset()`/`finish()`/transitions use `fill(0.0)`/`copy_from_slice`,
   no `Vec::clear`+reallocation patterns. `set_params` writes fields only; resampler tables are
   `const` or built in `new`.
3. Capacity invariants: input ring never overflows (`PushError::Full` before overflow); PV FIFO and
   output FIFO capacities are ≥ 2× the maximum frames a single `pump` can append (bounded by
   `pump` only running one frame when FIFO free space is sufficient).
4. `push`/`pull` are O(chunk + frames × N log N); `pull` does bounded work per call (it pumps
   until either input guard or output-request satisfied).
5. Determinism: no randomness; identical inputs and call-independent chunking produce identical
   output (T12).

### 6.6 Dynamic pitch / tempo semantics

- `set_params` stores target `r_p = 2^(pitch/12)` and `α = r_p / tempo`; both `r_s` and `α_s` glide
  with `τ = 20 ms` (per-output-frame one-pole) toward targets. No state clear, no click; the phase
  math uses actual integer hops so a parameter step never breaks phase continuity.
- Pitch step: only `r_s` (resampler step and `k` cutoff) moves → continuous fractional read; the
  kernel normalisation keeps DC gain 1. Tempo step: only `α_s` moves → hop schedule changes while
  `in_pos`/`out_pos` continue → continuous time map (ratio changes immediately; the 20 ms glide
  prevents any discontinuity in per-frame hop).
- Pitch crossing 1.0: `r_s` passes through 1.0 continuously; there is no mode switch.
- Re-applying identical params is a no-op (compare bit-exact).
- The caller may call `set_params` every chunk (the app does); the glide makes this idempotent.

### 6.7 Seek, reset, drain semantics

- **Seek** is caller-side: `reset()` then push audio from the new position. The engine holds no
  timestamps. Document that the first output after reset reconstructs from a zero pre-history
  (frames before the first new input sample are silence, so the first `N/2` samples of output are
  built from the causal window ramp; with normalisation (5.6) the reconstruction is not faded for
  samples that have their window mass, only the missing pre-window is absent — expect a short
  onset shaping like R3's RT start).
- **`reset()`**: zero input history and all cursors (`in_pos = out_pos = corr = 0`, `a_prev = o_prev
  = out_emitted = 0`, `frame_idx = 0`), zero OLA/norm, clear FIFOs, zero previous spectra/phases,
  reset `r_s = r_target`, `α_s = α_target`, `ema_flux = 0`, clear `finishing/finished`, keep config,
  params, bypass. **Guarantee:** output after `reset()` is bit-identical to a fresh engine with the
  same config/params fed the same input (T10).
- **`finish()`**: set `finishing`; virtual zero input beyond `total_in` is allowed; frames continue
  while `a_prev − N/2 < total_in` (each analysis window must still touch real input), then one
  final frame is synthesised at `a_prev + Δs` to cover the last window, then finalize output through
  `o_last + N`, then flush the resampler with zero PV frames until `rs_pos` passes the PV output
  end; set `finished`. Second `finish()` is a no-op. `pull` after finished returns 0.
  Drain output is deterministic; total length ≈ `L/β + start/alignment tail` (the CLI's `--exact`
  removes the alignment delay and truncates to `round(L/β)`).
- **Lifecycle**: `Active → finish() → Finished`; `reset()` from any state returns to `Active`;
  `push` after `finish()` asserts (caller bug).

### 6.8 FFT: own vs `rustfft` — recommendation

| | Own radix-2 real FFT (recommended) | `rustfft` 6.x |
|---|---|---|
| Licence / supply chain | none (in-tree, ~180 lines) | MIT/Apache-2.0, accepted; pulls `num-complex`, `num-traits`, `strength_reduce`, `transpose`, `primal-check`, `version_check` |
| Performance (N = 2048) | real FFT ~2048·11 butterflies ≈ 15–30 µs per transform in optimised Rust **[EST]**; 4 transforms/frame → ≈ 0.75 % of a core at 94 frames/s, ≈ 3 % worst case (α = 0.25, 375 frames/s) | ~2–4× faster via SIMD, but the FFT is not the bottleneck at these sizes |
| Correctness / risk | must verify (round-trip test, orthogonality); simple to audit | mature, battle-tested |
| Effort for implementing agent | ~1.5–2 worker-hours for a radix-2 with precomputed twiddles + real-pack | near-zero |
| Future sizes / non-pow2 | power-of-two only (all our sizes are) | arbitrary sizes, plans |

**Recommendation [DEC]:** own radix-2 real FFT for the prototype, behind an internal
`trait RealFft { fn forward(&mut self, re: &mut [f32], im: &mut [f32]); fn inverse(...) }` so the
swap is one file. **Switch criterion:** if the implemented benchmark shows the FFT path exceeding
~5 % of one core at 48 kHz stereo (or p99 frame time over budget), replace `src/fft.rs` with
`rustfft` `FftPlanner<f32>` plans created in `new` (no runtime allocation thereafter). Rationale:
the project maxim is zero dependencies unless the dependency is genuinely outside our ability or is
needed for performance — here it is not yet needed, and the scope is a 200-line, standard transform.

### 6.9 Offline render CLI (`stretch-render`)

```
stretch-render --in <in.wav> --out <out.wav>
    [--pitch <semitones>]     # default 0; clamped -12..12
    [--tempo <ratio>]         # default 1.0; speed multiplier; clamped 0.5..2.0
    [--fft <N>]               # default auto
    [--chunk <frames>]        # default 4096; exercises streaming chunking (64..8192)
    [--no-freeze]             # disable transient freeze (A/B)
    [--beta <f32>]            # phase-lock beta (default 1.0)
    [--bypass]                # unity copy path
    [--raw]                   # emit raw stream (no delay trim / no truncation)
    [--stats]                 # print stats to stdout
```

- Input: PCM 16/24/32-bit int and IEEE float32 WAV, mono → duplicated to stereo, stereo kept.
  Reject other rates only if not 8–192 kHz. Output: IEEE float32 stereo WAV at the input rate.
- Loop: read all frames, push in `--chunk` blocks (pulling to the output accumulator after each),
  `finish()`, pull until 0. If not `--raw`: drop `round(N/(2·r_p))` output frames (alignment
  delay), then truncate/pad to `round(L / β)` frames (`--exact` semantics, for duration/quality
  comparison). If `--raw`: write the full stream including the ramp and drain tail.
- `--stats` line, e.g.:
  `in=480000 out=319992 expected=320000 trimmed=1024 frames=625 onsets=12 wall_ms=148 rtf=0.049 peak=0.71`
- **No dependency on the app crate, no FFmpeg, no network.** WAV I/O is ~120 lines in `wav.rs`.

---

## 7. Implementation pseudocode (for the worker agent)

Everything below is normative enough to implement directly; variable names match §6.4.

### 7.1 FFT (`fft.rs`)

```
/* Real FFT via N/2-point complex FFT is optional; a plain radix-2 complex FFT of length N
   with real input and a real-output inverse is simpler and fast enough for N<=4096. */
struct RealFft { n, bitrev: Vec<u32>, tw_re, tw_im: Vec<f32> }
new(n): precompute bitrev[n], tw[k] = exp(-2πi k/n), k<n/2
forward(re, im):  bit-reverse re/im (im starts all 0), stages len=2,4,...,n:
    for j in 0..len/2: w = tw[j * n/len]; butterfly
inverse(re, im):  conjugate input (im = -im), forward, conjugate output, scale by 1/n
/* forward is called with im zeroed; test: forward→inverse == identity within 1e-6 */
```

### 7.2 Engine pump loop (complete per-frame order)

```
fn pump(&mut self) {
    while !self.finished && self.can_make_frame() {
        let first = self.frame_idx == 0;

        // ---- hop schedule from smoothed params ----
        let alpha = self.alpha_s as f64;
        let (in_step, out_step) = if alpha >= 1.0 { (H as f64 / alpha, H as f64) }
                                  else            { (H as f64, H as f64 * alpha) };
        let o      = self.out_pos.round() as i64;
        let delta_s = if first { H as i64 } else { (o - self.o_prev).max(1) };

        // ---- choose analysis position ----
        let in_nom = self.in_pos;                         // nominal centre of THIS frame
        let (mut a, mut frozen) = if first {
            (0i64, false)
        } else {
            let a_try = (in_nom + self.corr).round() as i64;
            let a_try = a_try.clamp(self.a_prev + 1, self.a_prev + H as i64);
            self.analyse_at(a_try);
            let flux = self.flux_vs_prev();
            if self.cfg.freeze_transients && self.is_onset(flux) {
                let a2 = self.a_prev + delta_s;
                if a2 != a_try { self.analyse_at(a2); }
                (a2, true)
            } else {
                (a_try, false)
            }
        };
        if first { self.analyse_at(0); }
        let delta_a = if first { H as i64 } else { (a - self.a_prev).max(1) };

        // ---- phases ----
        if first || frozen {
            self.syn_l.copy_from_slice(&self.phi_l);
            self.syn_r.copy_from_slice(&self.phi_r);
        } else {
            self.phase_lock(delta_a, delta_s, self.cfg.phase_lock_beta);
        }

        // ---- synthesis (IFFT, window, OLA, norm) ----
        self.synth_into_ola(o);

        // ---- bookkeeping ----
        self.o_prev = o; self.a_prev = a; self.out_pos += out_step;
        let o_next = (self.out_pos).round() as i64;
        self.finalize_pv_until(o_next);                   // emits PV frames [out_emitted, o_next)
        self.in_pos = in_nom + in_step;
        self.corr = (a as f64 - in_nom);                  // frame 0: corr = 0
        self.corr *= (-(delta_s as f64) / (TAU_CORR * self.rate as f64)).exp();
        self.prev_mag_ref.copy_from_slice(&self.mag_ref);
        self.prev_phi_l.copy_from_slice(&self.phi_l);
        self.prev_phi_r.copy_from_slice(&self.phi_r);
        self.prev_syn_l.copy_from_slice(&self.syn_l);
        self.prev_syn_r.copy_from_slice(&self.syn_r);
        if !first { self.ema_flux = (1.0 - GAMMA) * self.ema_flux + GAMMA * self.flux_last; }
        else       { self.ema_flux = self.flux_last; }
        self.frame_idx += 1;
        self.smooth_params(delta_s);
        self.frames_synthesised += 1;
    }
    self.run_resampler();
}
```

- `can_make_frame()`: if not finishing: available real input `≥ self.a_prev + H + N/2 + 1` (the `+1`
  because `a_m` may clamp to `a_prev + H` and the window needs `a_m + N/2`). If finishing: true while
  `self.a_prev - N/2 < self.total_in` (windows touching real audio); when false, call
  `self.finish_tail()` once.
- `analyse_at(a)`: for n in 0..N: sample `x(chan, a - N/2 + n)` (0 if before 0 or ≥ total_in unless
  finishing, where 0 is the virtual pad); multiply `w[n]`; forward FFT; store `mag_*`, `phi_*`
  (atan2), `mag_ref`; compute `flux_last = Σ max(0, mag_ref[k] − prev_mag_ref[k])` over
  `k = 1..N/2−1` against `prev_mag_ref` (initialised to zeros, so frame 0's flux is its magnitude
  sum and becomes the initial `ema_flux`; frame 0 is never tested as an onset).
- `is_onset(flux)`: `flux > ONSET_ABS && flux > ONSET_REL * self.ema_flux` (only called for m > 0,
  before `ema_flux` is updated with the current flux).
- `phase_lock(Δa, Δs, β)`: §5.5 steps 1–6. `wrap(x) = x − TAU * (x / TAU).round()`.
- `synth_into_ola(o)`: per channel: build full conjugate-symmetric complex spectrum from `mag_*` and
  `syn_*` (bins 0 and N/2 from stored real `X` values or 0 if reset; keep original `Re` for DC/Nyq),
  inverse FFT, for n in 0..N: `slot = ((o + n) as usize) % N`; `ola_c[slot] += w[n] * y[n]`;
  `norm[slot] += w[n] * w[n]` (norm only once per frame — compute in channel L loop).
- `finalize_pv_until(o_next)`: for `abs` in `out_emitted .. o_next`: `slot = abs % N`;
  `z_l = if norm[slot] > 1e-4 { ola_l[slot]/norm[slot] } else { 0.0 }` (same R); push into PV FIFO
  (`pv_base`, `pv_len`); zero `ola_*[slot]`, `norm[slot]`; `out_emitted += 1`. Asserts PV FIFO
  capacity (pump only runs when FIFO has room: `pv_len + 2*H + 2 ≤ cap`).
- `run_resampler()`: while output FIFO free ≥ 1 frame:
  - if bypass: handled in `pull` directly (never reaches here);
  - `m = floor(rs_pos)`; if `pv_base + pv_len < m + K + 1` break (need lookahead; in finishing pad
    PV end with zeros until `rs_pos` passes end);
  - if `r_s == 1.0` and `rs_pos == m as f64`: copy `u[m]`;
  - else evaluate (5.12)/(5.13) for both channels using the tables; push interleaved to `out_fifo`;
  - `rs_pos += r_s as f64`; trim PV FIFO frames `< floor(rs_pos) − K` (keep `K` history for negative
    taps), updating `pv_base`.
- `finish()`: set `finishing = true`; `finished` becomes true inside `pump` after `finish_tail()`:
  synthesize zero frames until `a_prev - N/2 >= total_in`, then `finalize_pv_until(o_prev + N as i64)`,
  set `pv_end = o_prev + N`, then resampler runs with zero padding past `pv_end` until
  `rs_pos >= pv_end as f64 + 1.0` and FIFO empty; set `finished = true`.
- `pull_interleaved(out)`: if bypass: copy `min(out_frames, bypass_buffered)` from input ring (and
  drop same from ring). Else: `pump()`; copy up to `out_frames` from `out_fifo`; return count.
- `push_interleaved`: if bypass and output FIFO empty, data still goes through input ring; copy
  frames into `in_l/in_r` ring, `total_in += frames`, `frames_pushed += frames`. `Err(Full)` if
  capacity exceeded before copying anything.
- `reset()`: per §6.7; `r_s/α_s` set to targets (no glide after reset).

### 7.3 Bit-exactness expectations

- Unity processing path (bypass off, pitch 0, tempo 1, no onsets): output sample `n` equals input
  sample `n − N/2` to within FFT/atan2 round-trip error; expected SNR > 60 dB on tone/noise
  **[EST — gate in T2]**.
- Bypass path: bit-exact copy.

---

## 8. Worker pass plan (two DeepSeek passes)

**Global prohibitions for both passes:** do not open or read
`crates/soundapp/vendor/rubberband/**`; do not copy R3 constants/windows/classification logic; do
not add dependencies; do not edit `crates/soundapp/**` or any doc; do not tune against R3 renders;
report discrepancies rather than improvising.

### Pass 1 — scaffold, deterministic primitives, CLI shell (~half of the work)

1. Create `crates/soundapp-stretch` (lib + bin `stretch-render`) and add it to the workspace
   members only if the task explicitly allows workspace edits (otherwise leave the crate unlisted
   and build it with `--manifest-path`).
2. Implement `fft.rs` (forward/inverse real-capable radix-2, twiddles in `RealFft::new`),
   `window.rs` (Hann, sinc/win tables), `resample.rs`, `wav.rs`.
3. Implement `StretchEngine` with config, params, bypass, input/output rings, `push`/`pull`,
   `reset`, `finish` **as a bypass/passthrough engine first** (PV not yet wired), plus latency
   stubs returning 0 while bypassed.
4. CLI: parse flags, read WAV, drive engine, write WAV; `--bypass` works end to end.
5. Tests pass 1: FFT round-trip; Hann property; resampler DC gain & step 0.5/1.0/1.5 frequency check;
   WAV round-trip; bypass bit-exact; bypass chunk invariance.
6. Report: build/test output, timing of raw FFT at N = 2048 and 4096 (ns/transform), deviations.

### Pass 2 — phase vocoder, transient path, full semantics

1. Implement `pv.rs` and wire `pump` per §7.2: analysis, flux/onset, freeze + debt decay, peak lock,
   synthesis + OLA/norm, PV FIFO, `finalize`, resampler integration, `finish_tail`, param smoothing.
2. Implement `latency_output_frames`, `latency_media_frames`, `stats`, CLI `--exact`/`--raw`/`--stats`.
3. Implement all tests of §10 (T1–T16), including the allocation-counter test and a timing test.
4. Run: `cargo test -p soundapp-stretch --release` (or `--manifest-path`) and
   `cargo build --release --bin stretch-render`; render the synthetic signals from §10 via the CLI
   and run the existing `scripts/audiotest/analyze_wav.py` if its CLI accepts the produced WAV
   (report if not; do not edit that script).
5. Report: test results, measured RTF at 48 kHz stereo for β ∈ {0.5, 1.0, 2.0} with pitch 0 and
   ±7 st, measured `D_out` vs formula, any failing gate with numbers, and every place the brief was
   wrong.

**Stop rule:** if Pass 2 cannot make T1–T12 and T14–T16 pass, stop and report; do not start tuning
the onset thresholds by ear or adding HPS/multi-resolution in the same pass.

---

## 9. Staged path beyond Stage P

Each stage is triggered only by a listening verdict or a measured failure, never automatically.

**Stage 1 — HPS hybrid (published, strongest evidence for music with percussion).** Driedger et al.
2014 (`01` S17, S15): median-filter harmonic/percussive separation; harmonic component through a
long-window PV + IPL (the Stage P engine, pitch applied after the merge); percussive component
through a short-frame time-domain OLA/WSOLA path; sum. Adds one median filter (lookahead `ℓ_h`
frames) and a second processing path; needs mask quality and path alignment (latency equalisation)
tests. Entry criterion: Stage P sounds acceptable on sustained material but smears/doubles drums
and piano attacks. This is the first place the **time-domain transient path** enters.

**Stage 2 — resolution and detail.** (a) multi-resolution STFT: two or three window sizes with a
low/high band split chosen at a spectral valley (the SuperVP/NSGF idea, `01` §5) so bass keeps
frequency resolution and highs keep time resolution; (b) scaled phase locking `β` and cross-band
lock tuning; (c) onset detector upgrade (complex-domain/HFC features, low-frequency kick detector
with a one-frame pre-hold); (d) formant preservation via cepstral/LPC envelope scaling in the
STFT magnitude before synthesis (the `01` Eq. 12 pattern); (e) resampler-order optimisation
(resample-before for downward pitch); (f) exact-length offline mode and parameter-ramp smoothing
tuning.

**Stage 3 — adaptive models.** Nonstationary Gabor frames / adaptive phase gradient (`01` S20,
S21), soft STN masks (S24), noise-morphing resynthesis (S26). Only if earlier stages still fail
the owner's listening. Neural methods are explicitly out of scope (no streaming guarantee,
training cost, non-determinism, `01` §8).

**Exit criteria (any stage):** owner A/B listening against R3 on his own material at
β ∈ {0.5, 0.75, 1.25, 1.5} and pitch ∈ {−5, 0, +5, +12} st decides keep/replace; metrics guide
tuning only. If the verdict is negative after Stage 1, stop and keep R3 (the code is then a
research crate, never wired into `soundapp`).

---

## 10. Focused tests and gates for Stage P

All in `crates/soundapp-stretch/tests/` (or `#[cfg(test)]`), run in `--release` for timing ones.
Thresholds marked **[DEC]** are project conventions for this prototype, not standards.

| ID | Test | Pass criterion |
|---|---|---|
| T1 | FFT round-trip, random signal, N ∈ {256, 2048, 4096} | max abs error < 1e-5 (f32) |
| T2 | Unity processing (bypass off, s=0, β=1), 1 s 1 kHz sine and white noise, after trimming `latency_output_frames()` | output finite; SNR > 60 dB; length = input ± 2 frames |
| T3 | Bypass | bit-exact copy, zero latency, any chunking |
| T4 | Tempo duration accuracy, β ∈ {0.5, 0.75, 1.25, 1.5, 2.0}, `--raw` length minus exact trim | truncated output length = `round(L/β)` ± 1 frame; no drift over 10 s |
| T5 | Pitch accuracy: 440 Hz sine, +5 st (s=+5, β=1); 100 Hz sine, −5 st; 1 kHz, +12 st | dominant frequency within ±2 cents of `f·r_p`; energy at original frequency < −40 dB relative to peak; duration unchanged within ± N/2 frames |
| T6 | Dynamic step: β 0.5→1.5 and 1.5→0.5 mid-stream on 440 Hz; pitch 0→+7→−7 st at 1 s spacing | all finite; no sample-to-sample jump > 0.1 FS beyond the input's own max jump; time-map error after settling < 5 ms |
| T7 | Click train (10 clicks/s, 2 ms decay), β ∈ {0.5, 1.5}, `--no-freeze` vs freeze | freeze on: 10 onsets in, 10 detections out, no doubled/skipped click, onset-time error ≤ 15 ms; freeze off may fail — report both (tunes θ_rel/θ_abs) |
| T8 | Stereo: hard-panned L clicks / R clicks, correlated stereo 440 Hz, anti-phase 440 Hz | L/R output correlation matches input's phase relationship (anti-phase remains anti-phase, mono sum < −30 dBFS for anti-phase); no amplitude leakage > −40 dBFS into silent channel for hard pans |
| T9 | Impulse latency: single-frame impulse at input index `T0`, β=1, s=0 | output peak at `T0 + latency_output_frames()` ± 2 frames; reported value equals formula |
| T10 | Reset determinism: fresh run on `input[k..]` vs run 0..k → `reset()` → `push(input[k..])` | output streams bit-identical; also after `finish()` then `reset()` |
| T11 | Drain idempotence: `finish()` twice; `pull` until 0 | second finish no-op; second pull returns 0; `is_finished()` true; total length matches T4 expectation |
| T12 | Chunk invariance: same input pushed in 64, 333, 2048, 8192-frame chunks and pulled in 17/1024-frame requests | output bit-identical across all combinations |
| T13 | No allocation after `new` (test-binary `#[global_allocator]` counting wrapper): push/pull/set_params/reset/finish on preallocated slices | allocation count = 0 during the measured region |
| T14 | Finiteness / extremes: silence, DC 0.5, full-scale square, amplitude 0.99 random, s = ±12 with β = 0.5 and 2.0 | all finite; output peak ≤ 2 × input peak; no NaN/Inf; no panic |
| T15 | CPU timing (release, 10 s 48 kHz stereo noise at β = 1, 0.5, 2.0; pitch 0, +7, −7) | RTF (wall time / audio time) printed; gate: ≤ 0.25 (≥ 4× real time) on the dev machine; FFT share reported |
| T16 | CLI round-trip: `--in` synthetic WAV → `--out` (float32 WAV) | parseable, rate/channels preserved, `--exact` length correct, `--stats` line complete, `--chunk 64` identical output to default |

Not in the crate's tests (harness work for the evaluation phase, `03` M5–M8): R3 A/B renders,
MUSHRA/preference listening, LUFS matching, corpus runs.

---

## 11. Known quality risks and the metrics that expose them

| Risk (mechanism) | Exposed by metric | Test / harness |
|---|---|---|
| Phasiness / "reverb" / loss of presence (vertical coherence damage despite IPL; β=1 too rigid at large α) | no validated objective scalar (`03` §4.2); use blind A/B listening + diagnostic excess decay-tail energy and envelope correlation vs input | owner listening; T2/T5 for gross sanity |
| Transient smearing / pre-echo / doubling or skipping (detector misses, freeze slot too late, α_local ≠ 1) | click-train onset count and onset-time error; attack rise time (10–90 %) vs input; pre-onset energy in 20 ms before the attack | T7; analyze_wav click smear/echo metrics |
| Weak onset detection inside dense mixes (flux threshold adaptive lag, masked transients) | missed-onset count on annotated drum/piano attacks; smear metrics on those items | T7 + corpus renders; report detections vs ground truth |
| Low-frequency kick/bass smear (long window, phase model ignores group delay) | low-band (≤ 200 Hz) attack-time error and pre-onset energy on kick-containing tracks | corpus renders; Stage 2 kick handling |
| Pitch error / octave jumps / aliasing at high shifts | Goertzel cents error; residual at untransformed frequency; alias spur level for +7/+12 st on a 4 kHz+ sweep | T5; sweep test |
| Stereo image drift / mono cancellation (independent channel noise; resampler phase) | L/R correlation, inter-channel level difference, mono-sum loss in dB; side/mid ratio | T8 |
| Loudness/level change or clipping | BS.1770-4 integrated LUFS delta (target ±0.5 LU when matching for listening), true-peak, peak ratio | T14 + listening prep |
| Metallic ringing on sustained tones / large α | listening; roughness/modulation-sideband proxy; spectral-flatness change in noise-only gaps | owner listening; corpus |
| "Musical noise" on noise/texture | spectral flatness of noise-only excerpts; listening | corpus; Stage 1 masks |
| Dynamic-change artifacts (zipper, click, time-map drift or post-step duration error) | transition peak jump, HF flux around the step, change latency, measured time-map error after steps/ramps (`03` §8.4) | T6; later live latency gates (< 400 ms) |
| Start-of-stream behavior (zero pre-history, first half-window) | first 50–100 ms error vs steady state; onset shaping | T2/T10; compare with R3's accepted "swoosh" |
| CPU / latency regression vs current playback | RTF p50/p99, missed deadlines, measured algorithmic delay vs 42.7 ms R3 | T15, T9 |
| R3 comparison traps (engine/options/version/semantics; `03` §12.3) | record R3 option bitmask (`OptionProcessRealTime | OptionChannelsTogether | OptionEngineFiner`), v4.0.0 pin, exact SoundApp path, matched loudness, same sample rate/channels | evaluation harness |

**Metrics that do not decide:** sine THD+N was better for Signalsmith yet music listening rejected
it (`04` §9.3). SERSER/`D_M` are weak correlators (`03` §4.2). No numeric quality gate exists; the
tests above are gross-fault gates only.

---

## 12. What this plan does not claim

- No measurement has been run: latency, CPU, and SNR numbers are derived/estimated until the
  implementing passes report them.
- Stage P will not match R3's multi-resolution content-guided behaviour on complex mixes; its
  purpose is a fast, honest E2E candidate whose failure modes are measurable and whose improvements
  are staged.
- The prototype is not wired into `soundapp`; integration (adapter to `PitchStage`, stage selection,
  UI option) is a separate task after the first owner verdict.
- Thresholds (`θ_rel`, `θ_abs`, `τ`, `β`, `K`, `freeze_frames`) are tunable engineering choices,
  explicitly not derived from Rubber Band's source.

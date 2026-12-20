# Time-stretching and pitch-shifting codebases

**Knowledge acquisition only — no design recommendation, no implementation.**
Inspected on **2026-12-19** from source checkouts of the current repositories (not project pages alone). Commit permalinks below point at the exact trees read. No audio quality, listening, timing, or allocation benchmarks were run for this document; quality remarks are either quoted from project documentation or explained from the source structure.

The survey covers the requested projects — Rubber Band R2 and R3, Signalsmith Stretch, SoundTouch, Bungee, Sonic, and `timestretch-rs` — plus the native Rust implementations and C/C++ binding crates found on crates.io. “Rust native” means the DSP is compiled from Rust source; a crate that compiles or links an upstream C/C++ library is listed separately as a binding.

---

## 1. Inspected snapshots

| Project | Version / revision inspected | License (evidence) | Language / dependencies | Maintenance signal |
|---|---|---|---|---|
| Rubber Band R2 | tag `v2.0.2`, `c5f99d5f` (2022-01-26); R2 also inspected inside `v4.0.0` | GPL-2.0-or-later (`COPYING`; commercial licence offered in headers) | C++11; bundled KissFFT/Pommier/Speex or optional FFTW/IPP/libsamplerate | Active project; R2 remains the default engine in v4 |
| Rubber Band R3 | tags `v3.3.0` (`2be46b0d`, 2023-07-28) and `v4.0.0` (`1d95888b`, 2024-10-25) | GPL-2.0-or-later / commercial | C++11; same FFT/resampler choices | Active; R3 unchanged in v4 except new live shifter and fixes |
| Signalsmith Stretch | tag `1.4.0` (`a670068d`, 2026-09-25); `main` at `88061fd4` (2026-10-22) has identical header | MIT (`LICENSE.txt`) | C++11 header-only; Signalsmith Linear (`stft.h`/FFT) 0.6.6 dependency | Active; many wrappers/ports |
| SoundTouch | Codeberg `master` at `f738b113` (2026-04-19); header/CMake version **2.4.1** | LGPL-2.1 (`COPYING.TXT`); commercial licence offered | C++ with optional MMX/SSE; no external runtime libraries | Sporadic releases; repository moved GitLab → Codeberg |
| Bungee (Basic) | `main` at `f52fea...`, tag `v2.4.43` (2026-12-06) | MPL-2.0 (`LICENSE`, per-file SPDX headers) | C++20; Eigen and PFFFT submodules | Active; every commit auto-tagged; commercial Pro edition separate |
| Sonic | `master` at `b93885dc` (2026-03-14) | Apache-2.0 (`LICENSE`) | ANSI C; no external dependencies | Old algorithm (2010–2017); repository mostly dormant; fixes live in a fork |
| `timestretch` (`timestretch-rs`) | tag `v0.17.0`, `76ad53a6` (2026-11-22) | MIT (`LICENSE`, `Cargo.toml`) | Rust edition 2024, MSRV 1.85; core dependency `rustfft 6` | Very active; major 0.16 rewrite |
| `audio-stretch` | `main` at `d5c351df` (2026-12-02), 0.1.0 | MIT, copyright Signalsmith Audio; `NOTICE.md` states it is a port | Rust edition 2024; `rustfft`, `num-complex`, `num-traits` | New; directly tracks Signalsmith 1.3.2 |
| `libsonic` | `main` at `70e21b8b` (2026-12-16), 0.1.1 | Apache-2.0 (`LICENSE`, `Cargo.toml`) | Rust; no dependencies; `#![forbid(unsafe_code)]` | Active, narrow scope; port of `dengjen-sonic` fork |
| `wsola` (in `pdcst`) | `f9bd6744` (2026-12-07), crate 0.3.0 | Workspace declares MIT; repository `LICENSE` file is Apache-2.0 — **conflict** | Rust edition 2024; `thiserror` only | Active inside a podcast player; narrow tempo-only scope |
| `pitch_shift` | `84e7a4a7` (2026-04-20), 2.1.0 | Cargo `license = "MIT"`; no `LICENSE` file present | Rust `#![no_std]`; `microfft`, `micromath`, `bytemuck` | Minimal maintenance; small, single-author |
| `tdpsola` | 0.1.0 only, published 2020-09-20 | AGPL-3.0 (crates.io metadata) | Rust | Abandoned single-release experiment |
| `rubberband` crate | 0.1.7 (2026-12-13) | GPL-2.0-or-later | Rust FFI bindings (`rubberband-rs`) | Active wrapper; not inspected at source level |
| `soundtouch` crate | 0.5.4 (2026-03-23) | LGPL-2.1 | Rust wrapper around C++ SoundTouch | Maintained wrapper |
| `signalsmith-stretch` crate | 0.1.3 (2025-09-18); repo `92b8b438` (2026-06-12) | MIT | Rust wrapper + `wrapper.cpp`, `cc`/`bindgen` | Maintained wrapper; source inspected |
| `ssstretch` crate | 0.1.0 (2025-03-01) | MIT | Rust bindings for Signalsmith Stretch | Single release; low activity |
| `bungee-rs` / `bungee-sys` | 0.1.1 (2026-02-21) | MPL-2.0 | Rust FFI bindings for Bungee | Low-volume wrapper; source not audited |

---

## 2. Rubber Band R2

### Snapshot and licence

- Inspected R2 standalone: tag `v2.0.2` at [`c5f99d5f`](https://github.com/breakfastquay/rubberband/tree/c5f99d5ff2cba2f4f1def6c38c7843bbb9ac7a78).
- The same R2 engine is maintained as the “Faster” engine in current code; inspected in `v4.0.0` under [`src/faster/`](https://github.com/breakfastquay/rubberband/tree/1d95888bec3ae0a17c0c4af791810d5a63f6bc35/src/faster).
- `COPYING` is GPL v2 text; every public header states GPL v2-or-later **or** a commercial licence from the copyright holder. `OptionEngineFaster` is value `0`, so it is the default engine in v4 even though R3 exists.
- C++11 (`meson.build` sets `cpp_std=c++11`); optional bundled KissFFT/Pommier/Speex, optional FFTW/IPP/libsamplerate.

### Streaming API, buffering, latency

The public surface is [`RubberBandStretcher`](https://github.com/breakfastquay/rubberband/blob/1d95888bec3ae0a17c0c4af791810d5a63f6bc35/rubberband/RubberBandStretcher.h):

- Construct with sample rate, channel count, option bitmask, initial time ratio and pitch scale.
- **Offline**: two passes, `study(input, n, final)` then `process(input, n, final)`, with `retrieve(output, n)`. The study pass computes the global stretch profile; ratios are fixed once study begins (key-frame maps can pre-plan variable stretch).
- **Real-time**: one streaming pass through `process()` / `retrieve()`; ratios and some options can change at run time. `getSamplesRequired()` tells the caller how much input the current state can accept; `available()` returns output frames or `-1` at end of stream. `setMaxProcessSize()` avoids buffer reallocation.
- Internally each channel has an input ring (`inbuf`), output ring (`outbuf`) and an accumulator. `process()` consumes channel data in chunks (`consumeChannel`), then processes one synchronized chunk across all channels in real time (`processOneChunk`) or per-channel threads in offline/threaded mode. Output ring sizes get `×16` headroom in real time (and in threaded offline mode) to resist ratio changes.
- **Latency**: in real time, `getPreferredStartPad()` and `getStartDelay()` return half the analysis window (scaled by pitch if resampling precedes stretching). With the default 2048-point window at 44.1/48 kHz that is about 1024 input frames. Offline both functions return zero: the engine pre-fills the input with half a window and skips the corresponding output (`m_startSkip`, `process()`).
- Pitch changes are done by resampling in addition to the phase-vocoder stretch: `getEffectiveRatio() = timeRatio * pitchScale`. `resampleBeforeStretching()` chooses order: offline always after stretching; real time `OptionPitchHighSpeed` resamples before when pitching up (after when pitching down), `OptionPitchHighQuality` does the reverse, `OptionPitchHighConsistency` always after. The reordering changes both latency and which stage sees the resampled signal.

### Core algorithm and data flow

R2 is a **single-resolution STFT phase vocoder** with an adaptive output-hop scheduler ([`StretcherImpl.cpp`](https://github.com/breakfastquay/rubberband/blob/c5f99d5ff2cba2f4f1def6c38c7843bbb9ac7a78/src/StretcherImpl.cpp), [`StretcherProcess.cpp`](https://github.com/breakfastquay/rubberband/blob/c5f99d5ff2cba2f4f1def6c38c7843bbb9ac7a78/src/StretcherProcess.cpp)):

1. Default FFT/window size is 2048, scaled by `sampleRate/48000` and rounded up to a power of two, with short/long window options halving/doubling it. Default input increment is 256 samples; window/FFT/hop ratios are adjusted for the effective ratio (offline and real-time use different ratios; extreme ratios grow the window).
2. Each input chunk is windowed, FFT'd, converted to magnitude/phase. `modifyChunk()` performs phase propagation: phase error per bin is unwrapped relative to the previous frame, advanced by `outputIncrement`, and written back.
3. **Phase locking** (`OptionPhaseLaminar`, default) is “laminar”: when the phase-error instability rises in the same direction as the adjacent bin, a bin inherits the adjacent bin's advance with a weighted blend (distance cap and frequency-band-dependent `maxdist` of 0, 1, 3 or 8 bins around 600 Hz/1200 Hz/12 kHz). `OptionPhaseIndependent` skips the inheritance and advances every bin independently.
4. `OptionSmoothingOn` uses a window-presum FFT (analysis and synthesis windows twice the FFT size) and a time-domain interpolator for long stretches; it is an R2-only feature.
5. **Formants**: `OptionFormantPreserved` computes a cepstral envelope (lifter cutoff around `sampleRate/700`), removes it from the magnitude spectrum, resamples the envelope by the pitch factor, and reapplies it.
6. Synthesis windowing and overlap-add feed an accumulator; output increments are applied as the accumulator shifts. The final output goes through the optional output resampler.
7. **Stretch scheduling** is centralized in [`StretchCalculator`](https://github.com/breakfastquay/rubberband/blob/c5f99d5ff2cba2f4f1def6c38c7843bbb9ac7a78/src/StretchCalculator.cpp). Offline `calculate()` finds peaks in the phase-reset curve, maps them to target output sample positions, and distributes output increments within each region so peaks line up; a peak is marked “hard” and causes a **negative increment**, which signals a phase reset at the corresponding chunk. Real time uses the simpler `calculateSingle()` with a transient amnesty so impulses do not retrigger continuously.

### Transient handling

- A [`CompoundAudioCurve`](https://github.com/breakfastquay/rubberband/blob/c5f99d5ff2cba2f4f1def6c38c7843bbb9ac7a78/src/audiocurves/CompoundAudioCurve.cpp) produces a per-frame onset/reset value. `PercussiveDetector` uses the percussive (spectral-change) curve; `SoftDetector` uses a high-frequency curve with difference-of-moving-medians; `CompoundDetector` combines them (percussive > 0.35, or a filtered HF-derivative excess lasting more than three rising frames gives 0.5).
- The curve feeds `StretchCalculator` to decide *where* to place stretching and when to phase reset.
- `OptionTransientsCrisp` resets all bins; `OptionTransientsMixed` resets only outside an approximately 150–1000 Hz band; `OptionTransientsSmooth` never resets. On silence, a run of silent frames triggers a phase reset. A unity ratio also gradually resets above a decaying cutoff (`unityResetLow *= 0.9`).
- Transient decisions are frequency-global or single-band; the frame size itself is fixed per configuration, which is the main architectural contrast with R3.

### Multichannel and stereo phase

- Channels are processed through the same STFT pipeline. In real time the onset detector sums channel magnitudes (no complex cancellation) before running the curve; each channel then uses the same increments and phase-reset decisions, keeping chunk timing synchronized.
- `OptionChannelsTogether` for two channels performs **mid/side** preparation: input L/R is converted to `(L+R)/2`, `(L-R)/2` before processing and converted back in `retrieve()`. Otherwise channels are processed apart (`prepareChannelMS` / `retrieve`). There is no shared peak/phase-lock search across channels in R2.
- Output buffer retrieval checks channel balance; a shortfall lowers the returned count.

### Pitch and formant features

- Time and pitch are independent controls; pitch is implemented by the input/output resampler, not by a spectral pitch shifter. Formants are only preserved when `OptionFormantPreserved` is set; otherwise pitch shifting moves formants along with pitch.
- Key-frame maps provide offline piecewise stretch profiles.

### Key files and symbols

- Public API: [`rubberband/RubberBandStretcher.h`](https://github.com/breakfastquay/rubberband/blob/c5f99d5ff2cba2f4f1def6c38c7843bbb9ac7a78/rubberband/RubberBandStretcher.h); C API `rubberband-c.cpp`.
- Engine: `src/StretcherImpl.cpp` / `StretcherImpl.h`, `src/StretcherProcess.cpp` (`consumeChannel`, `processOneChunk`, `modifyChunk`, `formantShiftChunk`, `synthesiseChunk`, `writeChunk`), `src/StretcherChannelData.*`, `src/StretchCalculator.*`, `src/audiocurves/CompoundAudioCurve.*`.
- Current R2 equivalent: [`src/faster/R2Stretcher.cpp`](https://github.com/breakfastquay/rubberband/blob/1d95888bec3ae0a17c0c4af791810d5a63f6bc35/src/faster/R2Stretcher.cpp), [`StretcherProcess.cpp`](https://github.com/breakfastquay/rubberband/blob/1d95888bec3ae0a17c0c4af791810d5a63f6bc35/src/faster/StretcherProcess.cpp).

### Reusable implementation lessons

- Separating the **stretch profile** (which output hops to use around peaks) from the **phase update** makes the offline two-pass study cheap to reason about and lets real time use a simpler online policy.
- A negative increment encodes a phase reset without adding a second control channel through the chunk pipeline.
- Pitch-by-resampling makes pitch shifting share the same time-stretch kernel, but couples pitch to resampler order and therefore to latency; the code exposes three different ordering policies.
- Single-resolution phase locking and global broadband transient logic are simple and cheap, but cannot simultaneously give a long low-frequency window and a short transient window.

---

## 3. Rubber Band R3 (Finer engine)

### Snapshot and licence

- R3 was introduced in v3.0.0. Inspected `v3.3.0` at [`2be46b0d`](https://github.com/breakfastquay/rubberband/tree/2be46b0dffb13273a67396c77bc9278736bb03d2) and current `v4.0.0` at [`1d95888b`](https://github.com/breakfastquay/rubberband/tree/1d95888bec3ae0a17c0c4af791810d5a63f6bc35).
- Same GPL-2.0-or-later/commercial dual licence as R2.
- v4 changelog says R3 core is unchanged; v4 adds `RubberBandLiveShifter` and fixes (including an R2 stack-overflow fix). The detailed architecture below is from the v4.0.0 `src/finer` tree; `v3.3.0` has the same core files minus `R3LiveShifter`.
- R3 is opt-in via `OptionEngineFiner`; it compiles the same public API as R2. The header documents it as higher quality especially for complex mixes, vocals, soft onsets, smooth pitch changes and bass, at much higher CPU cost.

### API, buffering and latency

- Same `RubberBandStretcher` API as R2 (`study/process/retrieve`, `getSamplesRequired`, `available`, `setTimeRatio`, `setPitchScale`, `setKeyFrameMap`). R3 also implements `setFormantScale()` / `getFormantScale()` (R2 returns no effect/0) and supports `OptionWindowShort` / `OptionWindowLong` differently: `OptionWindowLong` is ignored; `OptionWindowShort` selects a single-window mode.
- `R3Stretcher` uses two ring buffers per channel, each `windowSourceSize * 16`, and an output-hop buffer. `windowSourceSize = max(longestFftSize, classificationFftSize + maxInhopWithReadahead)`. At 44.1/48 kHz in normal multi-window mode this is 4096, so real-time `getStartDelay()` is 2048 frames before resampling scales (same formula as `getPreferredStartPad()`). Offline pre-fills half a window, sets `m_startSkip = round(pad / pitchScale)`, and trims output to `round(inputDuration * timeRatio)`.
- R3 targets **outhop** rather than inhop: about 256 samples around ratio 1, moving 128–512 with ratio, and `inhop = outhop / effectiveRatio` (clamped to 1 … rate/32). Because the classification FFT is read one hop ahead, `m_useReadahead` is enabled when `inhop < rate/64`; the classification spectrum is reused from the previous frame's readahead where possible, avoiding extra FFT work.
- A `StretchCalculator` instance still supplies the integer output hop sequence. Ratio pnmapping uses the same `timeRatio * pitchScale` effective ratio and the same before/after resampling policies as R2: offline always after when pitch ≠ 1; real time HighConsistency always after, HighQuality resamples after when pitching up and before when down, HighSpeed the opposite.

### Architecture and data flow (why R3 is documented as higher quality)

R3 replaces R2's single STFT with a **content-guided, multi-resolution phase vocoder** spread across [`R3Stretcher.cpp`](https://github.com/breakfastquay/rubberband/blob/1d95888bec3ae0a17c0c4af791810d5a63f6bc35/src/finer/R3Stretcher.cpp), [`Guide.h`](https://github.com/breakfastquay/rubberband/blob/1d95888bec3ae0a17c0c4af791810d5a63f6bc35/src/finer/Guide.h), and [`PhaseAdvance.h`](https://github.com/breakfastquay/rubberband/blob/1d95888bec3ae0a17c0c4af791810d5a63f6bc35/src/finer/PhaseAdvance.h). Its pieces:

1. **Multi-resolution analysis.** `Guide` sets `classificationFftSize = roundUpPowerOfTwo(ceil(sampleRate/32))` (2048 at 44.1/48 kHz, 4096 at 96 kHz). Normal mode uses three FFT sizes: `longest = classification*2`, `classification`, `shortest = classification/2` (4096/2048/1024 at 44.1/48 kHz). Every input frame is windowed and FFT'd at all active sizes with aligned centres. `OptionWindowShort` instead uses one size (the classification size) with Hann analysis/synthesis windows everywhere. Normal mode uses Niemitalo forward/reverse windows for the 1024/2048 scales and a Hann analysis window with a shortened synthesis window for the 4096 scale.
2. **Content classification.** At the classification scale, [`BinClassifier`](https://github.com/breakfastquay/rubberband/blob/1d95888bec3ae0a17c0c4af791810d5a63f6bc35/src/finer/BinClassifier.h) computes, per bin, a 9-frame **horizontal** moving median over time (one filter per bin) and a 10-bin **vertical** moving median across frequency (lagged one frame by `horizontalFilterLag`). It labels each bin:
   - **Harmonic** if horizontal/vertical > 2,
   - **Percussive** if vertical/horizontal > 2,
   - **Residual** otherwise.
   [`BinSegmenter`](https://github.com/breakfastquay/rubberband/blob/1d95888bec3ae0a17c0c4af791810d5a63f6bc35/src/finer/BinSegmenter.h) applies an 18-bin modal filter to the labels and extracts `percussiveBelow`, `percussiveAbove` and `residualAbove` frequency boundaries. The classifier reads one hop ahead when possible, so it sees the near future and the segmenter can use `nextSegmentation` as well as `prevSegmentation`.
3. **Adaptive FFT band limits.** `Guide::updateGuidance()` chooses the frequency split between the three FFT sizes by descending to a spectral valley near 700 Hz (constrained 500–1100 Hz) and near 4800 Hz (constrained 4000–7000 Hz), with 4096 for the low band, 2048 for the wide middle/classification band, and 1024 for highs. When `outhop > 256`, the shortest FFT is dropped and the 2048 scale covers everything above the lower valley; `OptionWindowShort` has no dynamic bands. Thus low frequencies get frequency resolution and highs get time resolution.
4. **Guided phase advance.** `GuidedPhaseAdvance::advance()` first computes an unconstrained phase-vocoder result for every bin: `unlocked = prevOutPhase + (outhop/inhop) * (omega + phaseError)`. Then it decides each bin's final phase from the guidance:
   - **Phase-reset range** (`guidance.phaseReset`) and **kick range** (`guidance.kick`) use the current input phase (a reset of phase-vocoder history).
   - With two-channel mid/side (`OptionChannelsTogether`), a reset on the side channel also resets the mid channel at those frequencies.
   - `inhop == outhop` (no temporal stretch for this frame) and `highUnlocked` frequencies use the unlocked phase.
   - Otherwise the bin is **phase-locked to a spectral peak** inside its `phaseLockBand`. `Peak` searches the magnitude spectrum for the nearest/next peak within radius `p` (`p` = 1 at low frequencies, 2–5 at higher bands; `p` drops from 4 to 3 for the top band when `outhop > 256`). The peak's advance is propagated from its previous-frame peak (`peakNew = prevOutPhase[prevPeak] + peakAdvance`), and the bin gets
     `phase = peakNew + beta * (inputPhase[bin] - inputPhase[peak])`.
     `beta` is 1 at low frequencies and rises to `(2 + ratio)/3` above 10 kHz, so higher frequencies and longer stretches progressively unlock from the peak instead of moving rigidly with it. Bins are grouped into 3 phase-lock bands in single-window mode and 4 in normal mode, with boundaries tied to the adaptive FFT valleys.
   - This is identity phase locking generalized to multiple resolutions and per-band guidance: instead of one global phase-reset decision and a small fixed inheritance window (R2), each bin/partial keeps its local phase shape unless the guide identifies a transient/reset or an intentionally diffuse high-frequency region.
5. **Transient and low-end “kick” guidance.** `Guide::updateGuidance()` builds four special ranges:
   - **kick / preKick**: when the percussive boundary crosses 40 Hz and the sum of low bins (≤ 200 Hz) jumps by > 1.4× and exceeds 0.01, the low band is flagged. If the *next* segmentation predicts this jump, `preKick` is set one frame early. `R3Stretcher::adjustPreKick()` temporarily removes positive magnitude growth in the kick band and stores it in `pendingKick`; when the kick frame arrives, it adds `pendingKick` back. This delays the low-frequency attack to align it with the kick frame instead of spreading it over the stretch.
   - **phaseReset**: when a gap larger than 4 kHz opens between `percussiveAbove` and `residualAbove` (compared with the previous frame), the range between min percussive boundary and max residual boundary is phase-reset. If its bottom is below 200 Hz it is widened to DC.
   - **highUnlocked**: where `residualAbove > percussiveAbove`, the bins between them are unlocked. For effective ratios above 2, `channelLock` narrows (`600 Hz` minus 150 Hz per extra ratio unit, floor 100 Hz) and the unlocked range descends from 12 kHz (400 Hz per extra ratio unit), making very long stretches diffuse rather than metallic.
   - **silence/unity**: silence sets a full-band reset; a long unity-ratio run schedules a high-band reset whose lower edge decays by 0.9 per frame (and eventually moves to DC).
6. **Cross-channel phase locking.** `GuidedPhaseAdvance` computes `m_greatestChannel[i]` by magnitude for every bin. Where `channelLock` is active (0–600 Hz by default; full Nyquist if `OptionChannelsTogether`; narrowed for ratios > 2), if the other channel's current peak has the same previous peak as this channel's peak, the peak advance is shared from the higher-magnitude channel. Otherwise each channel advances independently. This keeps bass and centre-panned content coherent across channels without forcing high frequencies into a fixed relation.
   For `OptionChannelsTogether` on stereo, R3 converts to mid/side before analysis/processing and back on retrieval (`prepareInput`, `retrieve`, `useMidSide`). The v3.2 changelog records this as a new high-quality, fully mono-compatible method after an earlier less-complete attempt.
7. **Formant processing.** R3 has an explicit `FormantData` per channel. `analyseFormant()` computes an inverse-cepstral envelope at the classification FFT size with lifter cutoff `sampleRate/650`. `adjustFormant()` rescales the magnitude of every FFT scale so the envelope is preserved (or shifted by `setFormantScale`, defaulting to `1/pitchScale` under `OptionFormantPreserved`), with a ratio clamp of 1/60…60 and above-10 kHz bins left untouched.
8. **Resynthesis.** For each channel and each active scale, `synthesiseChannel()` applies the band's frequency-domain mask, scales by `outhop / windowScaleFactor`, converts magnitude + guided phase to rectangular, inverse-FFTs, windows, and adds into a long per-scale accumulator. The per-scale accumulators are summed and shifted by `outhop`; output is written to the ring buffer, optionally resampled after stretching, and trimmed to target duration offline.

Why this is documented as better: R3 lets bass/harmonics keep long-window frequency resolution and stable phase locking while cymbals/transients get short windows and local reset/unlock decisions; peak-level phase locking protects vertical phase structure across partials instead of resetting whole frames; the preKick alignment attacks a known low-end smearing problem; stereo channel locking addresses bass/centre stability; and the ratio-dependent unlock avoids metallic stretching. The cost is three FFTs/scales per frame plus peak search/classification/segmenter work, consistent with the documented CPU increase.

### Transient handling summary

- Classification separates harmonic, percussive and residual bins; segmentation produces frequency boundaries.
- `kick`/`preKick` handling delays low-frequency magnitude growth to the kick frame.
- `phaseReset` ranges reset only the identified frequency band.
- `highUnlocked` and long-ratio channel-unlock make high frequencies and very long stretches diffuse.
- `OptionTransients*` and `OptionDetector*` are explicitly **R2-only**; R3 ignores them. `OptionWindowShort` is a manual latency/CPU/quality trade that changes the window topology.

### Multichannel / stereo

- Arbitrary channel count in the API; all channels share the same inhop/outhop and phase-lock bands. Peak locking is per channel with cross-channel sharing in the low `channelLock` range.
- `OptionChannelsTogether` (stereo) uses mid/side for mono compatibility; `OptionWindowShort` uses fixed single-scale bands.
- Sample rates outside 8–192 kHz are clamped with a warning.

### Pitch and formant

- Time stretch: hop ratio in the multi-resolution phase vocoder.
- Pitch: separate resampler before or after the stretcher; `getEffectiveRatio = timeRatio * pitchScale`, same policy matrix as R2.
- Formants: R3-only `setFormantScale` plus `OptionFormantPreserved`; cepstral envelope at `rate/650`.
- v4 adds [`RubberBandLiveShifter`](https://github.com/breakfastquay/rubberband/blob/1d95888bec3ae0a17c0c4af791810d5a63f6bc35/rubberband/RubberBandLiveShifter.h) / [`R3LiveShifter.cpp`](https://github.com/breakfastquay/rubberband/blob/1d95888bec3ae0a17c0c4af791810d5a63f6bc35/src/finer/R3LiveShifter.cpp) as a simpler pitch-shift-only API; the header says the general `RubberBandStretcher` remains the full interface.

### Key files and symbols

- [`src/finer/R3Stretcher.h`](https://github.com/breakfastquay/rubberband/blob/1d95888bec3ae0a17c0c4af791810d5a63f6bc35/src/finer/R3Stretcher.h) — `Limits`, `ChannelData`, `ScaleData`, `FormantData`.
- [`R3Stretcher.cpp`](https://github.com/breakfastquay/rubberband/blob/1d95888bec3ae0a17c0c4af791810d5a63f6bc35/src/finer/R3Stretcher.cpp) — `initialise`, `calculateHop`, `consume`, `analyseChannel`, `analyseFormant`, `adjustFormant`, `adjustPreKick`, `synthesiseChannel`, `getStartDelay`.
- [`Guide.h`](https://github.com/breakfastquay/rubberband/blob/1d95888bec3ae0a17c0c4af791810d5a63f6bc35/src/finer/Guide.h) — `Configuration`, `Guidance`, `FftBand`, `PhaseLockBand`, `updateGuidance`, `checkPotentialKick`, `descendToValley`, `betaFor`.
- [`PhaseAdvance.h`](https://github.com/breakfastquay/rubberband/blob/1d95888bec3ae0a17c0c4af791810d5a63f6bc35/src/finer/PhaseAdvance.h) — `GuidedPhaseAdvance::advance`.
- [`BinClassifier.h`](https://github.com/breakfastquay/rubberband/blob/1d95888bec3ae0a17c0c4af791810d5a63f6bc35/src/finer/BinClassifier.h), [`BinSegmenter.h`](https://github.com/breakfastquay/rubberband/blob/1d95888bec3ae0a17c0c4af791810d5a63f6bc35/src/finer/BinSegmenter.h), [`Peak.h`](https://github.com/breakfastquay/rubberband/blob/1d95888bec3ae0a17c0c4af791810d5a63f6bc35/src/finer/Peak.h).
- Shared scheduler: [`src/common/StretchCalculator.cpp`](https://github.com/breakfastquay/rubberband/blob/1d95888bec3ae0a17c0c4af791810d5a63f6bc35/src/common/StretchCalculator.cpp); median helpers `src/common/MovingMedian.h`, `HistogramFilter.h`.

### Reusable implementation lessons

- Multi-resolution analysis is not just three independent stretch passes: the key is to classify the spectrum, choose band boundaries, then combine per-scale accumulators with one shared phase guide and hop schedule.
- Lookahead is used for *classification*, not just scheduling; one hop of readahead lets a transient be labelled before its frame is synthesized.
- Phase control can be expressed as a small set of frequency ranges (reset, kick, lock, unlock, channel lock) produced by an analysis layer; the phase-advance stage remains a compact, inspectable function.
- A delayed low-frequency attack (`preKick`/`pendingKick`) is a concrete solution to the common problem that phase-vocoder smearing is most audible on bass transients.
- Mid/side is used to make a stereo stereo-processing path mono-compatible while still using cross-channel peak sharing; the two mechanisms are controlled by the same `OptionChannelsTogether` flag.

---

## 4. Signalsmith Stretch

### Snapshot and licence

- Inspected tag `1.4.0` at [`a670068d`](https://github.com/Signalsmith-Audio/signalsmith-stretch/tree/a670068d9aeb64913331d5cc29337b19a457a7df) and `main` at [`88061fd4`](https://github.com/Signalsmith-Audio/signalsmith-stretch/tree/88061fd4eda56a2353c5d65c74aa3f4ccf76f9da). `main` differs from 1.4.0 only in `CMakeLists.txt` (Linear version pin); the header is identical. The header's own `version` constant still reads `{1, 3, 2}`.
- MIT (`LICENSE.txt`).
- C++11 header-only (`signalsmith-stretch.h`, 1060 lines); depends on Signalsmith Linear (`stft.h`, FFT), pinned to `0.6.6` in CMake. No C API in the main header; web/WASM and Python/Rust wrappers live elsewhere.

### Streaming API, buffering, latency

Entry point is `signalsmith::stretch::SignalsmithStretch<Sample>` in [`signalsmith-stretch.h`](https://github.com/Signalsmith-Audio/signalsmith-stretch/blob/a670068d9aeb64913331d5cc29337b19a457a7df/signalsmith-stretch.h):

- `presetDefault(channels, sampleRate, splitComputation=false)` configures block `0.12 * sampleRate`, interval `0.03 * sampleRate` (at 48 kHz: block 5760, interval 1440). `presetCheaper` uses `0.10 * sampleRate` block and `0.04 * sampleRate` interval.
- `configure(channels, blockSamples, intervalSamples, splitComputation)` sets the STFT block and hop directly; `process(input, inputSamples, output, outputSamples)` accepts arbitrary input/output buffer sizes and performs as many spectral blocks as needed. The buffer types are user-supplied objects with `buffer[channel][index]`; no internal interleaved format is required.
- `seek(inputs, inputSamples, playbackRate)` pre-rolls input history without computing output; `outputSeek(inputs, inputLength)` resets, pre-rolls and computes output so the next `process()` starts at the sound's beginning; `flush(outputs, outputSamples)` drains the tail; `exact()` performs an exact-length render.
- **Latency is split**: `inputLatency() = stft.analysisLatency()` ≈ half the block (2880 at 48 kHz default); `outputLatency() = stft.synthesisLatency() + splitComputation * interval` ≈ half block (+ 1440 if split computation). The documentation tells the host to feed input `inputLatency()` ahead of the processing time and read output `outputLatency()` behind it.
- `splitComputation` spreads each spectrum's stages over the output interval, using a saved input/output STFT state and one extra interval of output latency; this avoids one large computation burst per block.
- `silenceCounter` bypasses processing after two blocks of silence, copying input to output directly and resetting band state; this reduces CPU and avoids feeding silence through the phase model.

### Algorithm and data flow

There is no separate phase-vocoder setup / resampler / pitch stage; the whole processor is an STFT with **band-level spectral remapping and multi-neighbour phase prediction**:

1. **Block scheduling.** Every `interval` output samples, `processSpectrum()` runs. The input position is chosen by `inputOffset = round(outputIndex * inputSamples / outputSamples)`; the actual input interval controls `timeFactor = interval / inputInterval`. If the interval differs from the STFT default by more than one sample, the previous spectrum is re-analysed (`reanalysePrev`). When the input has not advanced (`inputInterval == 0`), no new spectrum is analysed.
2. **Band state.** Each channel has `Band { input, prevInput, output, inputEnergy }`. The STFT is a `DynamicSTFT` with a Kaiser window; `setInterval` derives the analysis/synthesis windows for the requested interval.
3. **Pitch/frequency map.** When pitch shifting (or a custom map) is active:
   - `smoothEnergy()` sums energy across channels, then runs two passes of a bidirectional slew-limited smoothing across frequency. `findPeaks()` finds contiguous regions where raw energy exceeds smoothed energy; each region's energy-weighted average band becomes a peak and is mapped by `mapFreq()` (linear multiplier up to a tonality limit, additive beyond it, or a user-supplied monotonic map).
   - `updateOutputMap()` interpolates between mapped peaks using a cubic smoothstep and computes `freqGrad` as the local stretch of the frequency axis. `inputEnergy` of each output band is scaled by `freqGrad` so energy is conserved when the map expands or contracts.
4. **Phase prediction.** For each output band and channel:
   - A **preliminary phase-vocoder prediction** takes the fractional input spectrum at the mapped input bin and twists the previous output by the input phase change (`prevInput` vs `input`), then normalizes to the predicted energy (`Prediction::makeOutput`).
   - The **main prediction** chooses the channel with highest energy for that band and sums up to four phase-twisted neighbour predictions: `b-1`, `b - longVerticalStep`, `b+1`, `b + longVerticalStep`. `longVerticalStep` is `round(fftSamples / interval)`, i.e. one interval's worth of bins. This is a 2-D phase-locking kernel: it locks both nearby bins and bins separated by a time-step's frequency displacement.
   - All other channels are locked to the chosen channel's output phase using the complex ratio between their input and the reference channel's input, preserving inter-channel phase relationships.
   - For `timeFactor > 2` (and bounded by `MAX_CLEAN_STRETCH = 2` at the low end), each neighbour's time step is randomized over `[4 - timeFactor, timeFactor]`, dispersing phase coherence in extreme stretching to avoid metallic ringing.
5. **Formant processing.** `setFormantFactor()`/`setFormantSemitones()` and `setFormantBase()` configure `updateFormants()`. `formantMetric` is the energy sum across channels; if no base frequency is given, `estimateFrequency()` makes a very rough estimate from the three highest smoothed peaks and modulo relationships. A decay/grow smoothing forms an envelope; each band's energy is multiplied by `targetEnvelope / inputEnvelope` (with optional compensation for the pitch map). The README calls this not as sharp as monophonic PSOLA and asks for a rough fundamental estimate.
6. **Resynthesis.** The modified band spectra replace `prevInput` and `output`; the inverse STFT overlap-adds into the output. `flush()` zero-pads the input for more than one interval, finishes the output, subtracts a reflected copy of the tail to cancel the overlap discontinuity, then clears phase-vocoder state.

### Transient handling

- No dedicated onset/transient detector is present in `signalsmith-stretch.h`.
- Transients are handled implicitly by: per-block spectral peak mapping (`findPeaks`/`updateOutputMap`), the short vertical neighbour terms in the main phase prediction (which preserve broadband phase relations across adjacent bins), the strongest-channel phase reference, silence bypass, and randomized per-bin time steps for extreme stretches. The documentation emphasizes pitch shifts over multiple octaves, while recommending modest time-stretch ratios (about 0.75×–1.5×).

### Multichannel and stereo phase

- Channels are stored in a planar `band * channels` table; energy is summed across channels for peak/formant detection.
- For each band the highest-energy channel supplies the main predicted phase; other channels get `outputPhase = referenceOutput * (channelInput / referenceInput)` (a complex phase twist). Thus inter-channel phase differences are preserved rather than phase-locking each channel independently.
- There is no mid/side mode and no explicit channel limit in the header.

### Pitch and formant features

- Pitch: arbitrary frequency multiplier, non-linear “tonality limit” (linear below the limit, additive above it) or custom monotonic frequency map. Pitch shifting is spectral remapping, not resampling; it works over multiple octaves.
- Time: arbitrary input/output buffer sizes; no maximum block size. The ratio is inferred from the buffer lengths supplied to `process()`.
- Formant: shift/compensation factor and rough base-frequency estimate; implemented as spectral-envelope energy scaling.

### Key files and symbols

- Single implementation: [`signalsmith-stretch.h`](https://github.com/Signalsmith-Audio/signalsmith-stretch/blob/a670068d9aeb64913331d5cc29337b19a457a7df/signalsmith-stretch.h).
- Key methods: `configure`, `process`, `processSpectrum`, `smoothEnergy`, `findPeaks`, `updateOutputMap`, `updateFormants`, `estimateFrequency`, `Prediction::makeOutput`, `seek`, `outputSeek`, `flush`, `exact`.
- Build/dependency: [`CMakeLists.txt`](https://github.com/Signalsmith-Audio/signalsmith-stretch/blob/a670068d9aeb64913331d5cc29337b19a457a7df/CMakeLists.txt).

### Reusable implementation lessons

- A single STFT with a **frequency-axis remapping** can do pitch shift and time stretch in one structural model; no separate resampler is needed for pitch.
- Dividing synthesis into a cheap preliminary prediction plus a shared multi-neighbour prediction is the core quality/CPU lever; the four-neighbour sum explicitly locks phase both along frequency and along the time-step diagonal.
- Choosing the strongest channel per band and applying its phase twist to the other channels is a compact multichannel phase-coherence mechanism.
- Exposing split computation and separate input/output latency gives the host control over callback bursts without changing the DSP.
- Randomizing the phase time step only above a threshold is a targeted way to avoid metallic artifacts in extreme stretches.

---

## 5. SoundTouch

### Snapshot and licence

- Inspected Codeberg `master` at [`f738b1132ec1fd56efc90367898244cf52d9e6a5`](https://codeberg.org/soundtouch/soundtouch/src/commit/f738b1132ec1fd56efc90367898244cf52d9e6a5) (2026-04-19). The public header [`include/SoundTouch.h`](https://codeberg.org/soundtouch/soundtouch/src/commit/f738b1132ec1fd56efc90367898244cf52d9e6a5/include/SoundTouch.h) and `CMakeLists.txt` declare **2.4.1**; `configure.ac` still says `2.4.0`.
- LGPL-2.1 (`COPYING.TXT`), commercial licence advertised in `readme.md`.
- C++ (optional MMX/SSE optimized files), no external audio dependencies. Compile-time `SAMPLETYPE` is 16-bit `short` or 32-bit `float` (`include/STTypes.h`); `SOUNDTOUCH_MAX_CHANNELS` is 32. The GitLab repository's master head is now only a pointer to the Codeberg move, so Codeberg is the live source.

### Streaming API, buffering, latency

[`SoundTouch.h`](https://codeberg.org/soundtouch/soundtouch/src/commit/f738b1132ec1fd56efc90367898244cf52d9e6a5/include/SoundTouch.h) defines a FIFO pipeline:

- Configure `setSampleRate`, `setChannels`, then `setTempo`, `setPitch`/`setPitchOctaves`/`setPitchSemiTones`, `setRate`/`setRateChange`/`setTempoChange`, `setVolume`. `putSamples()` appends and processes; `receiveSamples()` drains; `flush()` pushes silence through to extract the tail; `clear()` resets; `numUnprocessedSamples()` reports input backlog.
- Internally two classes are chained: `TDStretch` (tempo change) and `RateTransposer` (resampling / pitch+rate change). `calcEffectiveRateAndTempo()` computes `tempo = virtualTempo / virtualPitch` and `rate = virtualPitch * virtualRate`. When `rate <= 1`, data flows RateTransposer → TDStretch (down-rate then stretch); when `rate > 1`, TDStretch → RateTransposer. The pipeline's output pointer is switched when the effective rate crosses 1.
- `TDStretch` buffers input in `inputBuffer`, produces `seekWindowLength - overlapLength` samples per batch, and writes to `outputBuffer`. `sampleReq = max(intskip + overlapLength, seekWindowLength) + seekLength`; the class exposes `getInputSampleReq()`, `getOutputBatchSize()`, and `getLatency()` (= `sampleReq`).
- `RateTransposer` has input/mid/output FIFOs. `getLatency()` = interpolation latency (1 sample for cubic) + half the anti-alias FIR length. `SoundTouch::getSetting(SETTING_INITIAL_LATENCY)` combines TDStretch and transposer latency, scaling by `rate` depending on pipeline order; `SETTING_NOMINAL_INPUT_SEQUENCE` and `SETTING_NOMINAL_OUTPUT_SEQUENCE` expose batch sizes. The header's worked example for `tempo=+5%` gives initial latency 5509 samples, input sequence 4167, output sequence 3969, and defines average streaming latency as `INITIAL_LATENCY - OUTPUT_SEQUENCE/2`.
- There is no lock-free/RT guarantee in the API; the documentation warns that control parameters are not protected by semaphores.

### Core algorithm and data flow

**Time stretch — WSOLA-like, time domain** ([`TDStretch.h`](https://codeberg.org/soundtouch/soundtouch/src/commit/f738b1132ec1fd56efc90367898244cf52d9e6a5/source/SoundTouch/TDStretch.h), [`TDStretch.cpp`](https://codeberg.org/soundtouch/soundtouch/src/commit/f738b1132ec1fd56efc90367898244cf52d9e6a5/source/SoundTouch/TDStretch.cpp)):

- Geometry is in milliseconds: `sequenceMs` (analysis frame length), `seekWindowMs` (similarity-search range), `overlapMs` (crossfade length, default 8 ms). With automatic settings, `calcSeqParameters()` interpolates sequence from **90 ms at 0.5× tempo to 40 ms at 2×** and seek window from **20 ms to 15 ms**; values are clamped. `seekWindowLength = sampleRate * sequenceMs / 1000` (minimum `2 * overlapLength`); `seekLength = sampleRate * seekWindowMs / 1000`; `nominalSkip = tempo * (seekWindowLength - overlapLength)`; `sampleReq = max(round(nominalSkip) + overlapLength, seekWindowLength) + seekLength`.
- `processSamples()` finds the next overlap position by maximizing normalized cross-correlation between the stored `pMidBuffer` tail and candidate positions in the input (`seekBestOverlapPositionFull` or `seekBestOverlapPositionQuick`, a two-stage 16-step/8-window scan). It biases slightly toward the centre of the search range. It crossfades linearly over `overlapLength`, copies the remaining `seekWindowLength - 2*overlapLength` samples, stores a new `pMidBuffer`, and advances input by an integer `ovlSkip` derived from a fractional `skipFract` accumulator so the average tempo is exact.
- Quick seek uses a coarse 16-sample step, refines around the two best candidates with ±8 window; comments cite ~99% average match quality and ~90% exact best-match rate versus full search.
- Overlap works on interleaved channels (`overlapMono`, `overlapStereo`, `overlapMulti`), with optional MMX/SSE integer paths and OpenMP over the search loop.

**Pitch / rate — resampling** ([`RateTransposer.cpp`](https://codeberg.org/soundtouch/soundtouch/src/commit/f738b1132ec1fd56efc90367898244cf52d9e6a5/source/SoundTouch/RateTransposer.cpp)):

- `TransposerBase` implements linear, cubic (default), and Shannon interpolation; `TransposerBase::algorithm` is a global static setting. `RateTransposer` applies a Hamming-windowed sinc FIR anti-alias filter (`AAFilter`, 64 taps in the constructor, configurable 8…128): for `rate > 1`, filter first then transpose; for `rate < 1`, transpose first then filter. An internal FIR is used, not IIR.
- `pitch` is achieved by lowering the TDStretch tempo (`tempo = virtualTempo / virtualPitch`) and raising the resampling rate (`rate = virtualPitch * virtualRate`), so time is preserved while pitch changes via resampling.

### Transient handling

- No dedicated transient detector or phase-reset mechanism exists. WSOLA's overlap correlation chooses joins that best match waveform shape, which can preserve periodic/voiced material, but fixed 40–90 ms sequences (at auto tempo) and 8 ms crossfades inherently smear fast transients. Quick seek trades match accuracy for CPU.

### Multichannel and stereo

- Up to 32 channels. `calcCrossCorr`/`calcCrossCorrAccumulate` loop over `channels * overlapLength` interleaved samples, so the same correlation offset is chosen jointly from all channels; this keeps channels aligned. `overlapStereo`/`overlapMulti` apply the same linear crossfade weights per channel. There is no spectral phase model, mid/side mode, or cross-channel phase locking beyond the shared time-domain offset.

### Pitch and formant features

- Pitch shift via rate transposer changes formants with pitch; there is no formant-preservation option. `setPitch`/semitones accept roughly ±1 octave per API comments; `setPitch` is an exponential multiplier around 1.0.

### Key files and symbols

- Public API: [`include/SoundTouch.h`](https://codeberg.org/soundtouch/soundtouch/src/commit/f738b1132ec1fd56efc90367898244cf52d9e6a5/include/SoundTouch.h), [`include/FIFOSamplePipe.h`](https://codeberg.org/soundtouch/soundtouch/src/commit/f738b1132ec1fd56efc90367898244cf52d9e6a5/include/FIFOSamplePipe.h), [`include/FIFOSampleBuffer.h`](https://codeberg.org/soundtouch/soundtouch/src/commit/f738b1132ec1fd56efc90367898244cf52d9e6a5/include/FIFOSampleBuffer.h), [`include/STTypes.h`](https://codeberg.org/soundtouch/soundtouch/src/commit/f738b1132ec1fd56efc90367898244cf52d9e6a5/include/STTypes.h).
- Implementation: [`SoundTouch.cpp`](https://codeberg.org/soundtouch/soundtouch/src/commit/f738b1132ec1fd56efc90367898244cf52d9e6a5/source/SoundTouch/SoundTouch.cpp), `TDStretch.cpp/.h`, `RateTransposer.cpp/.h`, `AAFilter.cpp/.h`, `InterpolateLinear/Cubic/Shannon.*`, `FIRFilter.*`, `mmx_optimized.cpp`, `sse_optimized.cpp`.

### Reusable implementation lessons

- Tempo-dependent WSOLA geometry (longer windows when slowing down, shorter when speeding up) is a simple, explicit quality/CPU trade.
- Fractional skip accumulation (`skipFract`) keeps the long-term tempo exact even though each operation skips a whole number of samples.
- Pipeline order (`RateTransposer` before vs after `TDStretch`) affects both latency and how the anti-alias filter sees the signal; SoundTouch changes it dynamically at rate 1.0.
- WSOLA is cheap and easy to stream, but without transient analysis its fixed crossfades smooth attacks; this is the contrast with the STFT-based libraries.

---

## 6. Bungee (Basic / open-source edition)

### Snapshot and licence

- Inspected `main` at [`f52feafedd8e7423982daba1a9a48f7ddfd76f85`](https://github.com/bungee-audio-stretch/bungee/tree/f52feafedd8e7423982daba1a9a48f7ddfd76f85) (2026-12-06), tagged `v2.4.43`. The tag is an auto-tag per commit; `CMakeLists.txt` has `BUNGEE_VERSION` default `0.0.0`.
- MPL-2.0 (`LICENSE`, and `SPDX-License-Identifier: MPL-2.0` in every source file). README calls it permissively licensed; MPL is file-level copyleft, not MIT/Apache.
- C++20 (`CMAKE_CXX_STANDARD 20`), uses Eigen and PFFFT (git submodules; PFFFT is pointed at the `bungee-audio-stretch` mirror). `Bungee::Pro` is a separate commercial edition; the open repository implements `Bungee::Basic`.

### Streaming and granular APIs, buffering, latency

Two equivalent front ends in [`bungee/Bungee.h`](https://github.com/bungee-audio-stretch/bungee/blob/f52feafedd8e7423982daba1a9a48f7ddfd76f85/bungee/Bungee.h) and [`bungee/Stream.h`](https://github.com/bungee-audio-stretch/bungee/blob/f52feafedd8e7423982daba1a9a48f7ddfd76f85/bungee/Stream.h):

- **Granular mode**: caller owns a loop. For each grain, set `Request { position, speed, pitch, reset, resampleMode }`; call `specifyGrain(request, bufferStartPosition)` to get an `InputChunk { begin, end }` (centred on the grain position, sized for transform length plus resampling margin); supply the input frames to `analyseGrain(data, channelStride, muteHead, muteTail)`; call `synthesiseGrain(OutputChunk&)`; then `next(request)` advances the position according to speed. `preroll(request)` back-dates the position by one input hop and sets `reset` so the pipeline is warm before the requested start. Output chunks are contiguous and non-overlapping, with `request[begin/end]` timestamps; input chunks overlap and may be supplied with muted head/tail.
- This mode supports arbitrary tempo (including zero and negative/reverse), seeking, scrubbing, and position-based rendering; the caller controls input audio storage and the grain loop.
- **Streaming mode**: `Bungee::Stream<Implementation>` wraps a `Stretcher` with an internal input FIFO sized `maxInputFrameCount + maxInputFrameCount`. `process(inputPointers, outputPointers, inputFrameCount, outputFrameCountIdeal, pitch)` appends input, converts the requested output count into `speed = inputFrames / outputFrames`, loops grains, and returns either floor or ceil of the ideal output count. `inputPosition()`, `outputPosition()`, and `latency()` (`inputPosition - outputPosition`, in input frames) are exposed; latency is `NaN` until the first output frame. There is no fixed exported latency constant: it depends on the pipeline and grain state.
- Grain timing (`Timing.cpp`): `log2SynthesisHop = floor(log2(inputSampleRate)) - 6 + log2SynthesisHopAdjust`. At 44.1/48 kHz `floor(log2)` is 15, so hop is **512 samples** (about 86–94 grains/s); `log2TransformLength = log2SynthesisHop + 3` → **4096-point transform**. `log2SynthesisHopAdjust` may be -1 (double grain rate, lower latency, may help weak transients) or +1 (half grain rate); other values are unsupported. A `Stretcher` holds four `Grain` objects (`grains(4)`) and rotates them per grain. Pitch range is ±2 octaves (`maxPitchOctaves = 2`), reflected in `maxInputFrameCount`/`maxOutputFrameCount`.
- Resampling is separate from grain timing: `Resample::Operations::setup()` computes `resampleRatio = pitch * inputRate / outputRate`; `input.ratio = 1/resampleRatio`, `output.ratio = resampleRatio`. Modes (`bungee/Modes.h`) are `autoOut`, `autoIn`, `autoInOut`, `forceOut`, `forceIn`; the chosen side uses bilinear interpolation and can resample at a varying ratio across a block.

### Core algorithm and data flow

Bungee is a **grain-based STFT phase vocoder with partial-based phase locking** ([`Stretcher.cpp`](https://github.com/bungee-audio-stretch/bungee/blob/f52feafedd8e7423982daba1a9a48f7ddfd76f85/src/Stretcher.cpp), [`Grain.cpp`](https://github.com/bungee-audio-stretch/bungee/blob/f52feafedd8e7423982daba1a9a48f7ddfd76f85/src/Grain.cpp), [`Synthesis.cpp`](https://github.com/bungee-audio-stretch/bungee/blob/f52feafedd8e7423982daba1a9a48f7ddfd76f85/src/Synthesis.cpp)):

1. `Grain::specify()` computes the requested input hop (`request.position - previous.position`), applies input resampling ratio, rounds the actual analysis hop while carrying the fractional `positionError` forward, and records `analysis.speed = hopIdeal / synthesisHop`. It returns the centered `InputChunk`. A pass-through flag is set when `|speed| == 1` and continuity is intact.
2. `analyseGrain()` maps/copies the chunk (handling head/tail mutes), resamples the input if configured, applies an analysis window synthesized from frequency-domain coefficients (`Input.cpp`; window gain `(3π)/(3π+8)`, coefficients `{1, 0.5}`), runs a forward real FFT at `log2TransformLength = log2SynthesisHop + 3`, and derives per-bin energy and phase from the **sum of all channels' complex spectra** (`transformed.row(i).sum()`). `validBinCount` is limited by output resampling ratio. It then builds the partial list and, for continuous grains, suppresses transient partials.
3. `Partials::enumerate()` walks the energy curve: a partial starts where energy rises to a peak (`energy[m] < energy[m+1]`, advance while rising) and extends until the energy stops falling (`!(energy[m] < energy[m+1])`). Each `Partial` is `{ peak, end }`; the final partial is forced to end at `validBinCount`.
4. `Partials::suppressTransientPartials()` finds the strongest partial and, for every other partial whose peak energy exceeds `1.5 ×` the previous grain's energy at that bin, merges its end with the previous partial (`suppressPartial`). The `1.5` constant is documented as a fudge: lower helps transients, higher helps tones. The strongest partial is never suppressed, so an attack retains its own phase track.
5. `Synthesis::synthesise()`:
   - `Stretch::Frequency(speed)` builds a per-bin phase rotation from adjacent-bin phase differences and the speed (integer phase arithmetic; multiplier ≈ `-256/speed`, clamped).
   - For partial peaks, `Stretch::Time<reverse,reversePrevious>` computes the phase delta needed to map the previous grain's analysis hop onto this grain's synthesis hop. `delta[i]` is derived from the peak's previous/current phase and the previous rotation; the resulting delta is applied to **every bin in the partial** (`while (++n < partial.end) rotation[n] += delta[i]`), locking each partial's internal phase shape to its peak. When not continuous, peaks simply reset (`delta = -rotation[peak]`).
   - `Stretcher::synthesiseGrain()` converts the per-bin rotation to a complex exponential and multiplies every channel's complex spectrum by the same factor (conjugating for reverse grains), inverse FFTs, windows and adds into a 4-quadrant lapped synthesis buffer (`Output.cpp`), then resamples the output if configured.
6. `Phase.h` stores phase as signed 16-bit “revolutions” with wrapping integer arithmetic and a documented `-fwrapv` expectation; `Stretch.h` uses fixed-point multipliers for the per-grain time and frequency stretch. This is a deliberate low-overhead phase implementation.
7. `Output.cpp` maintains a lapped synthesis buffer of `8 × synthesisHop` with window quadrants rotated per hop; the 2048-point synthesis window (`log2SynthesisHop + 2`) is built in the frequency domain from coefficients `{1, 0.5}` with gain 0.25.

### Transient handling

- Partial enumeration and phase locking are the transient machinery: each partial gets one peak phase track, preserving the internal phase waveform of partials.
- `suppressTransientPartials()` merges lower-ranked partials whose energy jumps more than 1.5× in one grain, reducing interference from partials that appear at an attack while leaving the strongest partial untouched.
- `preroll()` is specifically documented to avoid weak first milliseconds or lost initial transients; `log2SynthesisHopAdjust = -1` doubles grain frequency at the cost of stability and is noted as a possible help for weak transients.
- There is no separate broad-band transient detector or explicit phase-reset range.

### Multichannel and stereo

- Energy and phase are computed from the **sum of channels** for each bin, so partial detection and phase rotation are shared across channels. The same complex rotation is applied to each channel's spectrum, preserving inter-channel phase differences and stereo image. README says any practical channel count is supported; processing is float32 in `-1..+1` with no clipping.
- `Grain::inputChunkMap` checks that overlapping inputs from consecutive grains agree where they overlap (instrumentation logs discrepancies). Overlap/mute handling is per-grain and per-channel.

### Pitch and formant features

- Pitch is achieved by resampling (bilinear), not by frequency-domain pitch shifting; `pitch` is a frequency multiplier and resampling ratio includes `pitch * inputRate / outputRate`. `resampleMode` chooses input-side or output-side resampling (auto selection based on down/up sampling). No formant preservation or formant control exists.
- Speed can be arbitrary (including negative and zero) because the caller chooses `Request.position`; `next()` advances by input hop derived from `speed * unitHop`.

### Key files and symbols

- Public: [`bungee/Bungee.h`](https://github.com/bungee-audio-stretch/bungee/blob/f52feafedd8e7423982daba1a9a48f7ddfd76f85/bungee/Bungee.h), [`bungee/Stream.h`](https://github.com/bungee-audio-stretch/bungee/blob/f52feafedd8e7423982daba1a9a48f7ddfd76f85/bungee/Stream.h), [`bungee/Modes.h`](https://github.com/bungee-audio-stretch/bungee/blob/f52feafedd8e7423982daba1a9a48f7ddfd76f85/bungee/Modes.h).
- Core: [`Stretcher.cpp`](https://github.com/bungee-audio-stretch/bungee/blob/f52feafedd8e7423982daba1a9a48f7ddfd76f85/src/Stretcher.cpp), [`Grain.cpp`](https://github.com/bungee-audio-stretch/bungee/blob/f52feafedd8e7423982daba1a9a48f7ddfd76f85/src/Grain.cpp), [`Synthesis.cpp`](https://github.com/bungee-audio-stretch/bungee/blob/f52feafedd8e7423982daba1a9a48f7ddfd76f85/src/Synthesis.cpp), [`Stretch.h`](https://github.com/bungee-audio-stretch/bungee/blob/f52feafedd8e7423982daba1a9a48f7ddfd76f85/src/Stretch.h), [`Partials.cpp`](https://github.com/bungee-audio-stretch/bungee/blob/f52feafedd8e7423982daba1a9a48f7ddfd76f85/src/Partials.cpp), [`Phase.h`](https://github.com/bungee-audio-stretch/bungee/blob/f52feafedd8e7423982daba1a9a48f7ddfd76f85/src/Phase.h), [`Input.cpp`](https://github.com/bungee-audio-stretch/bungee/blob/f52feafedd8e7423982daba1a9a48f7ddfd76f85/src/Input.cpp), [`Output.cpp`](https://github.com/bungee-audio-stretch/bungee/blob/f52feafedd8e7423982daba1a9a48f7ddfd76f85/src/Output.cpp), [`Timing.cpp`](https://github.com/bungee-audio-stretch/bungee/blob/f52feafedd8e7423982daba1a9a48f7ddfd76f85/src/Timing.cpp), [`Resample.h`](https://github.com/bungee-audio-stretch/bungee/blob/f52feafedd8e7423982daba1a9a48f7ddfd76f85/src/Resample.h).

### Reusable implementation lessons

- The granular API is the primitive; FIFO streaming is a thin adapter over it. This cleanly supports zero/negative speed, seeking and scrub, while the streaming wrapper constrains itself to forward playback.
- Tracking spectral **partials**, not all bins equally, gives an explicit unit for phase locking and transient suppression. The strongest partial is protected from transient merging.
- Fixed-point 16-bit phase and integer stretch multipliers are a concrete low-overhead alternative to floating-point phase vectors.
- Grain scheduling (`positionError` carry) and resampling side selection are independent knobs; this avoids the fixed before/after decision of simpler designs.
- `preroll` is an explicit solution to the cold-start transient problem in a grain pipeline.

---

## 7. Sonic

### Snapshot and licence

- Inspected `waywardgeek/sonic` `master` at [`b93885dcb70aae50c6f76b0fe4e0868f029a077e`](https://github.com/waywardgeek/sonic/tree/b93885dcb70aae50c6f76b0fe4e0868f029a077e) (2026-03-14). README says algorithm by Bill Cox, copyright 2010–2011, Apache 2.0. `LICENSE` is the Apache 2.0 text. The head commit is a 2026 merge of a small build patch; the substantive implementation dates from the 2010–2017 period, and `TODO` lists security hardening/fuzzing and unit tests as still needed.
- A maintained fork, `ZirekHQ/dengjen-sonic`, exists (default branch `develop` at `decd846f`), carrying overflow, clamping, pitch-position and flush-duration fixes. `libsonic-rs` targets that fork; CI compares against both the fork and upstream.
- ANSI C, no external dependencies. Also contains `sonic_lite.c/h` (mono speed-only, fixed static buffers, 8 kHz MCU target) and `sonic_experimental.c/h` (a stripped experimental variant); `Sonic.java` is a native Java port. `speedy/` is a shim for reusing internal APIs.

### Streaming API, buffering, latency

[`sonic.h`](https://github.com/waywardgeek/sonic/blob/b93885dcb70aae50c6f76b0fe4e0868f029a077e/sonic.h):

- `sonicCreateStream(sampleRate, numChannels)`, `sonicDestroyStream`.
- `sonicWriteFloatToStream` / `WriteShort` / `WriteUnsignedChar`; `sonicReadFloatFromStream` / `ReadShort` / `ReadUnsignedChar`; `sonicFlushStream`; `sonicSamplesAvailable`; volume; speed/pitch/rate; deprecated `sonicSetChordPitch` (stored but ignored); `sonicSetQuality` (0 fast, 1 full-rate AMDF).
- Sample rate 1000–500000 Hz; channels 1–32; speed/pitch/rate each 0.05–20.0; pitch search range 65–400 Hz (`SONIC_MIN_PITCH`/`MAX_PITCH`); volume 0.01–100.
- **Buffering**: `maxRequired = 2 * maxPeriod = 2 * sampleRate / SONIC_MIN_PITCH` (about 1357 samples, 30.8 ms, at 44.1 kHz). Input, output and pitch buffers are allocated `1.25 × maxRequired`; `changeSpeed()` only processes when `numInputSamples >= maxRequired`. There is no public latency function; the inherent buffering is roughly one `maxRequired` block plus pitch-buffer state. `sonicFlushStream()` computes expected output count, appends `2 * maxRequired` zero samples, processes, truncates to the expected count, and clears the state. `sonicSamplesAvailable()` reports output frames.
- Output buffering is a FIFO `outputBuffer`, plus a `pitchBuffer` used when `adjustRate` resamples (it moves newly generated samples into the pitch buffer, then resamples via a 12-point sinc FIR; see `adjustRate`/`processStreamInput`).

### Core algorithm and data flow

Sonic is a **pitch-synchronous, time-domain speech stretcher** plus a resampler ([`sonic.c`](https://github.com/waywardgeek/sonic/blob/b93885dcb70aae50c6f76b0fe4e0868f029a077e/sonic.c)):

- The header documents the intended formulas: for speed ≥ 2, overlap-add `newSamples = period/(speed-1)` samples of the current period with the next period; for 1 < speed < 2, double one pitch period then copy a computed length of unmodified input (PICOLA); for 0.5 < speed < 1, insert a period twice then copy input; below 0.5, use a speed-dependent overlap-add.
- `processStreamInput()` computes `localSpeed = inputSamples * samplePeriod / inputPlayTime` (where `inputPlayTime` is incremented using `speed / pitch`) and `rate = stream->rate * stream->pitch`. It calls `changeSpeed(localSpeed)` if the local speed differs from 1, otherwise copies input directly; then `adjustRate(rate)` if rate ≠ 1; then volume scaling.
- `findPitchPeriod()` uses **AMDF** (`Average Magnitude Difference Function`) over 65–400 Hz. `computeSkip()` downsamples by `sampleRate / 4000` when `quality == 0` and `sampleRate > 4000`; `findPitchPeriodInRange()` first searches the downsampled signal, then refines the full-rate signal in a window around the coarse period (`± 4*skip`). `prevPeriodBetter()` favors the previous period when current differences are not clearly better (stability heuristic). The downsampler averages across all channels (`downSampleInput` sums `channels * skip` samples), so the period estimate is shared by all channels.
- `skipPitchPeriod()` (speed > 1) calls `overlapAdd()` with the current samples and `samples + period*channels`; for speed ≥ 2 the overlap length is `period/(speed-1)`, otherwise one full period. `insertPitchPeriod()` (speed < 1) copies one period and overlap-adds it with the previous/next period. `copyUnmodifiedSamples()` implements the PICOLA copy segment and updates `timeError`; `changeSpeed()` uses `timeError` sign to switch between PICOLA copying and period insertion/deletion.
- `overlapAdd()` is a linear ramp `(rampDown*(n-t) + rampUp*t)/n` per channel (optional sine ramp when `SONIC_USE_SIN` is defined). All channels share the same overlap region and ramp, preserving relative channel alignment.
- **Pitch shifting** is resampling: requested `pitch` divides the local speed (so the signal is stretched/compressed by `1/pitch` more) and multiplies the rate (`rate = rate * pitch`), which is applied by `adjustRate()` using a 12-point windowed-sinc FIR (`interpolate()` on `i16` samples with overflow clipping), followed by integer rate-position bookkeeping. Requested `rate` alone changes both speed and pitch (no time correction).
- The signal path is i16 internally (`short` buffers); float input is converted to i16 on write and back on read. `sonic_lite` is a much smaller mono speed-only variant; `sonic_experimental` is unrelated to the main build.

### Transient handling

- No explicit transient detector, phase reset, or spectral model. Transients are handled only by the pitch-period alignment and linear overlap-add; the algorithm is optimized for speech, not complex music. The README/header report speedups over 2× as the primary design target; quality is explicitly speech-oriented.

### Multichannel and stereo phase

- Up to 32 channels; AMDF runs on a channel-summed/downsampled signal, so one pitch period is shared by all channels. Overlap-add and resampling are per-channel with the same offset/ramp; there is no phase-vocoder phase relationship to maintain. `quality` 0 skips AMDF samples (faster, lower pitch precision); quality 1 uses full-rate AMDF.

### Pitch and formant features

- Speed (tempo), pitch, rate, volume. Pitch and rate both use the 12-point sinc resampler; there is no formant preservation. `sonicSetChordPitch` is deprecated and is a no-op getter/setter in the inspected source.

### Key files and symbols

- [`sonic.h`](https://github.com/waywardgeek/sonic/blob/b93885dcb70aae50c6f76b0fe4e0868f029a077e/sonic.h), [`sonic.c`](https://github.com/waywardgeek/sonic/blob/b93885dcb70aae50c6f76b0fe4e0868f029a077e/sonic.c).
- Functions: `findPitchPeriod`, `findPitchPeriodInRange`, `prevPeriodBetter`, `overlapAdd`, `skipPitchPeriod`, `insertPitchPeriod`, `copyUnmodifiedSamples`, `changeSpeed`, `processStreamInput`, `adjustRate`, `interpolate`, `sonicFlushStream`.
- Variants: [`sonic_lite.h`](https://github.com/waywardgeek/sonic/blob/b93885dcb70aae50c6f76b0fe4e0868f029a077e/sonic_lite.h), [`sonic_experimental.h`](https://github.com/waywardgeek/sonic/blob/b93885dcb70aae50c6f76b0fe4e0868f029a077e/sonic_experimental.h), [`Sonic.java`](https://github.com/waywardgeek/sonic/blob/b93885dcb70aae50c6f76b0fe4e0868f029a077e/Sonic.java).

### Reusable implementation lessons

- Pitch-synchronous period overlap-add with explicit PICOLA copy segments gives a very small, fast speech stretcher that works at high speedups without an STFT.
- Downsampling the AMDF search to ~4 kHz and refining is a concrete CPU/pitch-accuracy trade (`quality` flag).
- A single `maxRequired` buffer threshold and explicit flush-to-expected-length logic are enough for a bounded streaming protocol, but there is no latency reporting beyond `samplesAvailable`.
- Because pitch analysis is summed across channels while processing is per-channel, Sonic is cheap for multichannel speech but does not adapt phase per channel; quality limits on music are inherent.

---

## 8. `timestretch` (`timestretch-rs`)

### Snapshot and licence

- Inspected tag `v0.17.0` at [`76ad53a6abb76fc57871376ec2f124b876996a85`](https://github.com/robmorgan/timestretch-rs/tree/76ad53a6abb76fc57871376ec2f124b876996a85) (2026-11-22).
- MIT (`LICENSE`, workspace and crate `Cargo.toml`). README/module docs say “mostly safe Rust”; `#![forbid(unsafe_code)]` appears on the facade crate, and `timestretch-accelerate` isolates macOS unsafe bindings.
- Rust 2024 edition, MSRV 1.85. The DSP crate `timestretch-core` depends only on `rustfft 6` (optional `serde_json` only under QA). The facade `timestretch` depends on `timestretch-core`; optional `timestretch-analysis` is independent and is not a DSP input. Workspace also contains `timestretch-accelerate`, CLI, desktop app, and `timestretch-wasm` (unpublished).
- README documents an intentional engine rewrite in 0.16 (“timestretch is the sole processor”; old profiles/engines removed). The source calls its kernels “reference-validated” and the session docs repeatedly refer to the “reference”; the repository does not contain or identify that reference implementation. CHANGELOG 0.15 mentions blind A/B reference rendering with élastique Pro via scripts; that is a QA comparison, not a linked DSP dependency.

### Public API, streaming protocol, buffering/latency

The sole adapter is `StreamSession` ([`src/session.rs`](https://github.com/robmorgan/timestretch-rs/blob/76ad53a6abb76fc57871376ec2f124b876996a85/src/session.rs), [`docs/SESSION_CONTRACT.md`](https://github.com/robmorgan/timestretch-rs/blob/76ad53a6abb76fc57871376ec2f124b876996a85/docs/SESSION_CONTRACT.md)):

- Build `SessionConfig { source_sample_rate, output_sample_rate, channels, backend, rate_policy, source_access, source_frames, parameters, max_inflight_frames, max_commands }`; `PreparedSession::new` validates and allocates; `activate` transfers ownership without allocation.
- Host loop: `source_request()` returns an epoch and an absolute source span; supply any nonempty prefix (even one-frame fragments); `advance(quota)` runs a bounded number of resumable stages until the quota or a dependency stops it; `read_output()` returns an `OutputStamp` and planar frames; `acknowledge(OutputConsumption)` records actual playback consumption. Collection does not advance position. Status values distinguish `Priming`, `Progress`, `NeedSource`, `NeedOutput`, `NeedAcknowledgement`, `Paused`, `Rendered`, `Finished`, `Fault`.
- Controls: `schedule(id, output_frame, parameters)` targets the output domain; `next_applied` reports requested/actual position and achieved ratios. Pause preserves DSP/queues/parameters; seek changes epoch, cancels superseded controls, resets and primes; loop regions are `[start, end)` and wrap without resetting DSP history; backend replacement is a prepared replacement transaction.
- Offline `render(input, config)` drives the same `StreamSession`. The CLI and desktop use the same adapter; host owns threads, queues and device scheduling.
- **Rates/layout**: mono or stereo only; native 44.1/48/96 kHz; `AllowConversion` supports 32–192 kHz source/output through a 48 kHz core with explicit bandlimited conversion; `NativeOnly` rejects conversion. FFT size is **4096** at 44.1/48 kHz and **8192** at 96 kHz; base hop is `n/8` (`Base::new`). Formant preservation and coherent multichannel processing are explicitly outside scope.
- **Ratios**: tempo 1/32–4, pitch 0.25–4 (plus/minus 24 semitones), duration 0.25–32, with `pitch/tempo` in 0.25–32. `Parameters::keylock(tempo)` leaves pitch at 1; `Parameters::linked(tempo)` sets pitch = tempo; `RatioConstraint::PreservePitch` (default) keeps pitch and lets duration absorb hop quantization, `PreserveDuration` does the reverse. `AppliedParameters` reports achieved stretch/pitch and apply position.
- **Timing/latency** (`TimingInfo` in [`src/session_types.rs`](https://github.com/robmorgan/timestretch-rs/blob/76ad53a6abb76fc57871376ec2f124b876996a85/src/session_types.rs)): `startup_source_frames`, `source_converter_lookahead_frames`, `output_converter_lookahead_native_frames`, `source_lookahead_frames` (computed as `ceil(2 * block_size * source_rate / native_rate) + 128`), `seek_history_frames`, `output_alignment_delay_frames` (0 after startup trim), `control_quantum_frames` (max output block between control boundaries), `pending_output_frames`, `unacknowledged_output_frames`. `NativeProcessor::prefill_frames()` returns the startup demand; startup is a bounded but indivisible reference prefill/restart operation. Processing is allocation-free and lock-free after preparation; quotas count stages, not microseconds.
- **Memory**: `owned_memory()` separates adapter and native buffer bytes from opaque FFT plans; `max_inflight_frames` default 131072 (allowed 65536–1048576), `max_commands` default 64 (allowed 1–4096).

### Core algorithm and data flow

The DSP is a **hybrid of high-band pitch-mark grain synthesis and a five-stage shared-reference stereo phase vocoder with auxiliary spectral replacement**. The schedule is documented at the top of [`scheduling.rs`](https://github.com/robmorgan/timestretch-rs/blob/76ad53a6abb76fc57871376ec2f124b876996a85/crates/timestretch-core/src/processor/scheduling.rs) as `Direct → HybridCore → Direct → SpectralCore → Direct`:

1. **`Direct`** wraps each core with input/output buffering, startup/trim, ratio/target accounting, and calls `Base` (`combined`, `pitch`, `real_pitch`, `inv_pitch`, `span_in`, `span_out`, `initial_hi`, `time_adjust`, `bypass`). `Base` quantizes hops (`quantize` picks `hi = n >> shift`, `ho = ratio * hi`) and tracks a `real_factor` correction to keep actual pitch/time near target. The inner `SpectralCore` is used for full-band phase-vocoder processing and resampling.
2. **`Splitter`** ([`splitter.rs`](https://github.com/robmorgan/timestretch-rs/blob/76ad53a6abb76fc57871376ec2f124b876996a85/crates/timestretch-core/src/processor/splitter.rs), size `n/4`, Hann window, 50% hop) produces two equally sized streams: **A = full band** and **B = high-pass** above roughly `1500 Hz` (cutoff `size * 1500 / sampleRate`), both with a half-frame initial delay and overlapping spectrum. A feeds the full-band spectral core; B feeds pitch-mark analysis and grain synthesis.
3. **`MarkAnalysis`** ([`analysis.rs`](https://github.com/robmorgan/timestretch-rs/blob/76ad53a6abb76fc57871376ec2f124b876996a85/crates/timestretch-core/src/processor/analysis.rs)) receives B, sums channels without averaging, and generates **pitch marks** using local waveform correlation (an FFT autocorrelation over a `base_window` 256–2048, refined around a predicted lag). It carries `candidate_interval`, `previous_interval`, `predicted_lag`, and `previous_maxima`. For each interval it applies:
   - an FIR high-pass difference (`0.5 * x[n] - 0.5 * x[n-1]`) and an IIR low-pass (`(1 - 0.9) * x[n] + 0.9 * y[n-1] + 1e-24`) to measure rise scores via `tanh` of normalized change;
   - `transient = max(fir_rise, iir_rise)`, with suppression on consecutive transients;
   - tonality metadata (`12.0` if IIR maximum ≥ 0.02 else 0) and mean-square energy.
   Each `PitchMark` stores `position`, `energy`, `transient`, `tonality`, `onset`, `estimated_period`; synthesis uses only adjacent absolute positions for its period. Marks are fixed-capacity (2048) and pruned in batches.
4. **`GrainSynthesis`** ([`synthesis.rs`](https://github.com/robmorgan/timestretch-rs/blob/76ad53a6abb76fc57871376ec2f124b876996a85/crates/timestretch-core/src/processor/synthesis.rs)) processes the high band B using the shared marks. It maintains a 16,384-entry **sin-cubed flank table**, advances an `input_time` cursor (fused double arithmetic), picks the closest mark, chooses the next mark if the same mark would repeat with `transient > 0.7`, computes the required source lookahead, and overlap-adds grains at the output boundary. It is ordinary high-band grain stretching, no sinc/transient-copy branches in the current code.
5. **`PhaseVocoder`** ([`phase_vocoder.rs`](https://github.com/robmorgan/timestretch-rs/blob/76ad53a6abb76fc57871376ec2f124b876996a85/crates/timestretch-core/src/processor/phase_vocoder.rs)) processes full-band A at size 4096/8192. It is documented as a “stateful five-stage, shared-reference stereo vocoder with auxiliary spectral replacement inside synthesis. No extra output STFT or per-channel tracker.” Its stages are resumable (the scheduler executes individual steps), and its `Selector` ([`selector.rs`](https://github.com/robmorgan/timestretch-rs/blob/76ad53a6abb76fc57871376ec2f124b876996a85/crates/timestretch-core/src/processor/selector.rs)) finds reference bins from phase/magnitude behaviour, maps bins to references, and builds phase-lock regions. The transient classifier ([`transient.rs`](https://github.com/robmorgan/timestretch-rs/blob/76ad53a6abb76fc57871376ec2f124b876996a85/crates/timestretch-core/src/processor/transient.rs)) uses magnitude change, phase-lock `location` (from `time_cross`), onset/hold/compression classes (internal states 0–3), `alignment_offset`, and a `transient_counter/target` sync counter to rewrite states and select phase-reset/bypass behaviour. `original_spectrum_bypass` lets a unity-stretch transient pass the original spectrum through.
6. **Auxiliary spectral replacement**: during HybridCore processing, grain-synthesized high-band B is queued as `aux` alongside main full-band A (`queue_aux`). In synthesis, above a `crossover` (set to 1500 Hz in a bypass switch), bins with low phase-lock location are replaced by the auxiliary windowed spectrum; if too few bins qualify, the whole high band is replaced. This injects transient-preserving high-band grain output into the phase-vocoder result.
7. **Output**: HybridCore resamples output with a Hermite resampler using `real_pitch`; `SpectralCore` also resamples after its phase vocoder. `Direct` handles final buffering. The `scramble`/`descramble` pair before/after spectral processing transforms stereo L/R into `(0.6L + 0.4R, 0.6L - 0.4R)` and back (a mid/side-like shared-reference transform).

### Transient handling

- Mark analysis produces per-mark transient strength from FIR/IIR rise detectors; grain synthesis avoids repeating a mark with `transient > 0.7` and carries transient metadata.
- The phase vocoder has an explicit transient state machine: it compares current vs older magnitudes, computes a signed phase-lock location, tracks onset/hold/compression classes, aligns the strongest sample within the window, and syncs a `transient_counter`/`transient_target` across frames. `rewrite_states(1,2)`, `rewrite_states(2,1)`, `rewrite_states(0,3)` move bins between hold/onset/compression behaviour; at unity stretch it enables `original_spectrum_bypass`.
- Auxiliary high-band spectral replacement feeds grain-synthesized transients into the phase-vocoder synthesis; `Splitter` keeps that high band separate until this merge.

### Multichannel / stereo phase

- Mono/stereo only. Stereo is converted by `scramble` to a shared-reference mid/side-like pair before the spectral core and transformed back by `descramble` after; the phase vocoder is documented as shared-reference stereo (channel 0's reference bins/rotations applied across channels). Pitch marks and grain synthesis use shared marks and time for both channels; splitter/filters operate per channel. No more than two channels; coherent multichannel processing is explicitly out of scope.

### Pitch and formant features

- Pitch is handled by Hermite resampling plus the phase-vocoder time stretch; `Base::real_factor` and `quantize` coordinate target/actual ratios and hop quantization; `RatioConstraint` decides whether achieved pitch or duration absorbs the quantization. `PitchRatio` is 0.25–4.
- Formant preservation: **not provided**; README says formant preservation is outside this processor's scope and the 0.16 migration removed formant/envelope presets.

### Key files and symbols

- Facade/protocol: [`src/lib.rs`](https://github.com/robmorgan/timestretch-rs/blob/76ad53a6abb76fc57871376ec2f124b876996a85/src/lib.rs), [`src/session.rs`](https://github.com/robmorgan/timestretch-rs/blob/76ad53a6abb76fc57871376ec2f124b876996a85/src/session.rs), [`src/session_types.rs`](https://github.com/robmorgan/timestretch-rs/blob/76ad53a6abb76fc57871376ec2f124b876996a85/src/session_types.rs), [`src/render.rs`](https://github.com/robmorgan/timestretch-rs/blob/76ad53a6abb76fc57871376ec2f124b876996a85/src/render.rs).
- Contracts: [`docs/CORE_ARCHITECTURE.md`](https://github.com/robmorgan/timestretch-rs/blob/76ad53a6abb76fc57871376ec2f124b876996a85/docs/CORE_ARCHITECTURE.md), [`docs/SESSION_CONTRACT.md`](https://github.com/robmorgan/timestretch-rs/blob/76ad53a6abb76fc57871376ec2f124b876996a85/docs/SESSION_CONTRACT.md).
- Core: [`processor/scheduling.rs`](https://github.com/robmorgan/timestretch-rs/blob/76ad53a6abb76fc57871376ec2f124b876996a85/crates/timestretch-core/src/processor/scheduling.rs), `phase_vocoder.rs`, `transient.rs`, `splitter.rs`, `analysis.rs`, `synthesis.rs`, `marks.rs`, `selector.rs`, `resample.rs`.

### Reusable implementation lessons

- A host-driven source-demand/receipt protocol cleanly separates “audio rendered”, “audio collected”, and “audio consumed”; offline rendering reuses the exact live adapter.
- A hybrid high-band grain synthesizer plus full-band phase vocoder is a concrete way to keep transient/high-frequency detail while using spectral processing for the rest; the splitter and auxiliary replacement are explicit.
- A resumable stage scheduler with a work quota makes a heavy multi-stage DSP process fit a callback budget without threads inside the library, at the cost of a much larger state machine.
- Pitch-mark analysis, grain synthesis and phase-vocoder synthesis each have their own transient signals; the source must keep their timing/alignment consistent (`Base`, `Direct`, mark retention, `transient_counter`).
- Explicitly declaring unsupported dimensions (multichannel, formant preservation, non-native rates without conversion) keeps the kernel smaller but also limits comparative scope.

---

## 9. Native Rust crates

“Native” here means the DSP itself is Rust code. Bindings that compile or link an upstream C/C++ library are in §10.

### 9.1 `timestretch` 0.17.0 — most substantial native implementation

- Inspected in §8; pure Rust + `rustfft`; MIT; active.
- Scope: mono/stereo, 44.1/48/96 kHz native, tempo 1/32–4, pitch 0.25–4, no formant, no multichannel; host-driven session and resumable scheduler; deterministic numeric boundary; `#![forbid(unsafe_code)]` outside isolated Accelerate crate.
- Technology lineage: the README describes “reference-validated kernels” and the DSP retains reference-specific concepts (pitch marks, sin-cubed flank table, auxiliary spectral replacement, startup trim); the reference itself is not in the repository. Treat it as an independent maintained Rust implementation whose exact provenance is undocumented here, not as a binding.
- Main relevance: the only native Rust crate inspected that combines multi-rate scheduling, pitch marks/grain synthesis, a phase vocoder, aux replacement and a production host protocol.

### 9.2 `audio-stretch` 0.1.0 — native port of Signalsmith Stretch 1.3.2

- [`README.md`](https://github.com/neodsp/audio-stretch/blob/d5c351dfd7c31c5cd34e6790fbda04637cc4c91e/README.md) and [`NOTICE.md`](https://github.com/neodsp/audio-stretch/blob/d5c351dfd7c31c5cd34e6790fbda04637cc4c91e/NOTICE.md) explicitly state it is a native Rust port of **Signalsmith Stretch 1.3.2**, upstream revision `88061fd4...` (the same `main` commit inspected in §4). The original MIT copyright (Geraint Luff / Signalsmith Audio Ltd.) is retained; it is not an independent algorithm.
- Rust edition 2024, MSRV 1.85; dependencies `rustfft 6.4`, `num-complex 0.4`, `num-traits 0.2`; optional `rtsan-standalone` for real-time safety annotations. No C/C++ linked.
- **Features mirror Signalsmith**: `Stretch`/`AudioStretch<T>` (f32/f64), `preset_default`/`preset_cheaper`, manual `configure`, planar and interleaved process, `set_transpose_*`, custom freq map, `set_formant_*`/`set_formant_base`, `seek`/`output_seek`/`flush`/`exact`/`reset`, deterministic seeds, split computation. Default at 48 kHz yields block 5760, interval 1440, input/output latency 2880 each (asserted in `src/lib.rs`).
- Source files: [`src/stretch.rs`](https://github.com/neodsp/audio-stretch/blob/d5c351dfd7c31c5cd34e6790fbda04637cc4c91e/src/stretch.rs) (structure/arithmetic intentionally follows reference C++), `src/stft.rs`, `src/fft.rs`, `src/sample.rs`, `src/lib.rs`, and retained reference C++ under `reference/` for fixture generation.
- Validation: checked-in PCM fixtures generated by the C++ implementation; README says f64 agrees to about `1e-13` max abs error, most f32 better than `1e-4`; not bit-for-bit because Signalsmith Linear's FFT vs RustFFT rounding. RTSan annotations cover process/seek/flush/exact/reset.
- Maintenance: new (Dec 2026), 0.1.0, single maintainer; benchmark table shows rough Rust/C++ parity. Because it is a faithful port, its algorithm, transient/formant/stereo behaviour are those described in §4; its value is identical capability without a C++ toolchain.

### 9.3 `libsonic` 0.1.1 — safe Rust port of Sonic (fork)

- [`README.md`](https://github.com/ZirekHQ/libsonic-rs/blob/70e21b8b488f999aa078ee5f45301e6427b7bad0/README.md): safe Rust port of Sonic, no `unsafe`, no dependencies; `SonicStream::new(sample_rate, channels)`, `set_speed`, `set_pitch`, `set_volume`, `write_f32`, `read_f32`, `flush`, `available_frames`.
- Scope: sample rate 1000–500000, channels 1–32; float I/O; **quality 0 only, chord pitch off, rate 1.0 only**; not ported: chord pitch, quality mode, short/uchar entry points, spectrograms, MCU variants. Internally converts f32 to i16 and follows `sonic.c` arithmetic; `src/lib.rs` has `find_pitch_period_in_range`, `change_speed`, `overlap_add`, `interpolate`.
- It targets `ZirekHQ/dengjen-sonic` (the maintained fork with overflow/clamp/pitch-position/flush fixes), not the stale upstream; CI compares golden output against the fork and requires upstream byte equality at speed 1/pitch 1 with bounded length otherwise.
- Maintenance: active (0.1.1 Dec 2026; recent CI commits). Algorithm/transient/stereo limitations are Sonic's (§7); this crate is the maintained native Rust route to Sonic behaviour.

### 9.4 `wsola` 0.3.0 — pure-Rust WSOLA inside `pdcst`

- Repository [`jhheider/pdcst`](https://github.com/jhheider/pdcst/tree/f9bd674428a629101158a3707dc0d9dd84ca4662), crate [`crates/wsola/src/lib.rs`](https://github.com/jhheider/pdcst/blob/f9bd674428a629101158a3707dc0d9dd84ca4662/crates/wsola/src/lib.rs).
- Pure Rust, one dependency (`thiserror`), no C toolchain. `TimeStretch::new(sample_rate, channels)` / `with_config`; interleaved `f32` frames; `push`, `pull(&mut out)`, `set_draining`, `reset`, `set_tempo` (0.25–4.0), `min_output_buff_size`, `buffered`; one-shot `stretch()`.
- Geometry: default `Config { hop_ms: 15.0, search_ms: 12.0 }` → hop ~15 ms, Hann frame 30 ms, search ±12 ms. It uses a periodic Hann window at 50% overlap; for each step it searches candidate source positions around `ideal` by normalized cross-correlation over one hop of interleaved samples (all channels jointly), then overlap-adds first half onto the open tail and keeps the second half as the next tail. `ideal` advances by `hop * tempo`; `compact()` drops old input.
- Streaming equality: unless draining, it waits for the full window/search range so streamed output is bit-identical to one-shot processing; `pull` requires output length a multiple of `hop * channels`. No pitch shift, no formant handling, no explicit transient detector; README warns larger hops smear transients. `buffered()` is the only backlog metric; no latency constant. README examples (`pull(1024)`, `flush()`) are stale relative to the current slice-based API (`pull(&mut [f32])`, `set_draining`).
- License evidence conflict: workspace `Cargo.toml` and README say MIT; the repository root [`LICENSE`](https://github.com/jhheider/pdcst/blob/f9bd674428a629101158a3707dc0d9dd84ca4662/LICENSE) is Apache 2.0 text. Treat licensing as unresolved until clarified.
- Maintenance: active within an actively developed podcast player; crate published 0.3.0 (Oct 2026), 28k downloads.

### 9.5 `pitch_shift` 2.1.0 — small `no_std` phase vocoder

- [`src/lib.rs`](https://github.com/NathanRoyer/pitch_shift/blob/84e7a4a7fa1671c68fc7f854d08632ba3acc0594/src/lib.rs); Cargo license MIT, but no `LICENSE` file at the inspected commit. README says initially a port of `cpuimage/pitchshift`.
- `#![no_std]`; dependencies `microfft` (1024-point RFFT/IFFT), `micromath`, `num-complex`, `bytemuck`. Fixed 1024-sample FFT, fixed input hop 128; `Shifter::shift(input128, shift_semitones, out_samples, sample_rate)` returns `out_samples` output samples. Pitch shift is frequency-bin rescaling/interpolation of magnitude and instantaneous frequency with phase accumulation; `out_samples` different from 128 also changes tempo. Mono only; fixed latency documented as `1024 - out_samples`; Hamming analysis/synthesis windows; no transient detector, no formant support, no multichannel/stereo.
- Maintenance: last commit Apr 2026 (adds time-stretching via `out_samples`), 20.8k downloads; functionally a compact fixed-geometry phase-vocoder utility rather than a full library.

### 9.6 Abandoned or wrapper/alpha experiments

- **`tdpsola` 0.1.0** (published 2020-09-20, `codeberg.org/PieterPenninckx/tdpsola`, AGPL-3.0) — implemented TD-PSOLA formant-preserving time/pitch shifting; a single release, no evidence of continued maintenance in crate metadata. Not cloned/inspected at source level; treat as an abandoned experiment.
- **`kithara-stretch` 0.0.1-alpha5** (2026-09-25) — “Time-stretch DSP contracts and backend adapters”, not an implementation; alpha.
- **`rodio-wsola` 0.2.0** (2026-07-20) — a WSOLA implementation wrapped as a rodio source; wrapper/derivative, not surveyed as an independent algorithm.
- `soundtouch-sys` 1.0.0 (2018) is stale; `sonic-rs` on crates.io is an unrelated JSON library (not audio).

---

## 10. C/C++ binding crates (separate from native Rust)

These crates expose or compile upstream C/C++ code; their audio quality and algorithms are those of the upstream projects, not independent Rust implementations.

| Crate | Latest / date | Licence (crates.io / repo) | What was verified | Status |
|---|---|---|---|---|
| `rubberband` + `rubberband-sys` | 0.1.7 / 0.1.6, 2026-12-13 | GPL-2.0-or-later | crates.io metadata: “Rust bindings for Rubber Band Library”, repo `jefflongo/rubberband-rs`; source not audited | Active wrapper |
| `soundtouch` | 0.5.4, 2026-03-23 | LGPL-2.1 | crates.io metadata: “utility wrapper around the SoundTouch C++ audio library”, repo `Cyanistic/soundtouch`; source not audited | Maintained wrapper (~59k downloads) |
| `soundtouch-sys` | 1.0.0, 2018-06-02 | — | crates.io metadata only | Stale sys bindings |
| `signalsmith-stretch` | 0.1.3, 2025-09-18; repo commit `92b8b438` (2026-06-12) | MIT | Inspected repo: [`Cargo.toml`](https://github.com/colinmarc/signalsmith-stretch-rs/blob/92b8b438c313a727de704c6cf7cabce213e10593/Cargo.toml) uses `cc`/`bindgen`; [`src/wrapper.cpp`](https://github.com/colinmarc/signalsmith-stretch-rs/blob/92b8b438c313a727de704c6cf7cabce213e10593/src/wrapper.cpp) is C++ | Maintained wrapper; ~248k downloads; it is a binding, **not** the `audio-stretch` native port |
| `ssstretch` | 0.1.0, 2025-03-01 | MIT | crates.io metadata: Rust bindings for Signalsmith Stretch, repo `bmisiak/ssstretch`; source not audited | Single release; low activity (~10k downloads) |
| `bungee-rs` / `bungee-sys` | 0.1.1, 2026-02-21 | MPL-2.0 | crates.io metadata: high/low-level FFI bindings for Bungee, repo `emuell/bungee-rs`; source not audited | Low-volume wrapper (~2.4k/5k downloads) |

No native Rust port of Rubber Band or SoundTouch was found in the crates.io results; their Rust presence is through bindings. `signalsmith-stretch` (the crate named exactly like the upstream project) is a binding, while `audio-stretch` is the native Rust port.

---

## 11. Comparative observations (factual, not a recommendation)

| Project | Core method | Pitch mechanism | Transient mechanism | Stereo/multichannel strategy | Formant support |
|---|---|---|---|---|---|
| Rubber Band R2 | single-resolution STFT phase vocoder | resampler before/after stretch | broadband/band-limited phase reset via onset curve + stretch calculator | per-channel; optional mid/side for stereo; summed-magnitude onset detection | cepstral envelope (`OptionFormantPreserved`) |
| Rubber Band R3 | multi-resolution STFT + bin classification/segmentation + guided phase locking | resampler before/after stretch | content classification, `phaseReset` ranges, `preKick`/`kick`, `highUnlocked`, long-ratio unlock | cross-channel peak sharing below `channelLock`; optional mid/side; multi-resolution scales | cepstral envelope + `setFormantScale` |
| Signalsmith Stretch | single STFT with frequency-axis remapping and multi-neighbour phase prediction | spectral frequency map | no dedicated detector; vertical phase locking, peak map, random time step >2× | strongest-channel reference phase, other channels phase-twisted to it | spectral-envelope scaling/compensation |
| SoundTouch | time-domain WSOLA | resampler (linear/cubic/Shannon) + anti-alias FIR | none dedicated (overlap correlation only) | joint correlation across interleaved channels; shared ramp | none |
| Bungee | grain-based STFT, partial phase locking | resampling at input or output | partial tracking, transient partial suppression (1.5× rule), strongest partial protected; preroll | channel-summed analysis; shared complex rotation across channels | none |
| Sonic | pitch-synchronous AMDF + PICOLA/period overlap-add | 12-point windowed-sinc resampler | none dedicated (pitch-period alignment) | shared pitch period from channel mix; per-channel overlap/resample | none |
| `timestretch` | hybrid high-band grain synthesis + five-stage shared-reference phase vocoder + aux spectral replacement | Hermite resampler + ratio/hop correction | pitch-mark FIR/IIR rise, transient state machine, alignment/sync, original-spectrum bypass, aux high-band replacement | mono/stereo only; mid/side-like `scramble`, shared references | none |

Maintenance contrast: Rubber Band, Signalsmith, Bungee, and `timestretch` are actively developed; SoundTouch is maintained sporadically; Sonic’s upstream is mostly dormant with fixes in a fork; among native Rust crates only `timestretch`, `audio-stretch`, `libsonic`, `wsola`, and `pitch_shift` have recent releases, and the first three are the only ones covering pitch+time (with `audio-stretch` being a port of Signalsmith rather than an independent algorithm).

---

## 12. Unresolved questions

1. **No listening/benchmark evidence collected here.** Quality rankings (e.g. R3 vs R2, Bungee vs Rubber Band) are project claims and source-structure reasoning, not measured in this session.
2. **`timestretch` reference provenance.** The repository calls kernels “reference-validated” and references a “reference” startup trim, and CHANGELOG mentions élastique Pro blind A/B rendering, but no reference implementation or exact provenance statement was found. Whether the kernels are a clean-room implementation, a port, or a behavioural clone is unresolved.
3. **License conflict in `pdcst`/`wsola`.** `Cargo.toml` + README say MIT; root `LICENSE` is Apache-2.0. The actual licence for `crates/wsola` needs clarification from the author.
4. **`pitch_shift` license file.** Cargo declares MIT but no `LICENSE` file exists at the inspected commit.
5. **Signalsmith version metadata.** Tag `1.4.0`/main header still reports internal `version[3] = {1, 3, 2}`; whether this is intentional is unclear.
6. **SoundTouch version metadata.** Header and CMake say `2.4.1`; `configure.ac` still says `2.4.0`.
7. **Exact latency values across products are not directly comparable.** Rubber Band/ Signalsmith expose explicit latency/pad functions; Bungee reports latency dynamically through `Stream`; SoundTouch exposes nominal batch/latency settings; Sonic and WSOLA only expose buffering; `timestretch` exposes timing components. Measuring end-to-end output alignment for each would require per-project harnesses.
8. **Binding crates were not source-audited** except `signalsmith-stretch-rs`; Rubber Band, SoundTouch, `ssstretch`, and Bungee binding internals/threading/licensing details remain unchecked.
9. **Bungee’s tag scheme.** Every commit is auto-tagged (`v2.4.43` at the inspected commit); the `BUNGEE_VERSION` CMake default is `0.0.0`. The semantic meaning of the tag beyond the commit is not documented in the inspected tree.
10. **Sonic upstream vs fork.** The maintained `dengjen-sonic` fork carries fixes absent upstream; this survey inspected upstream `waywardgeek/sonic` plus the fork’s refs/description via `libsonic-rs`, not the fork’s full source.
11. **R3 phase-locking parameter tuning.** The `betaFor`, peak radius `p`, band limits, and transient thresholds are empirically tuned constants; their exact perceptual effect was not independently measured here.
12. **`audio-stretch` maturity.** It is a new 0.1.0 port with strong fixture comparisons, but no long-term field record; benchmark numbers in its README are local to the author’s machine.
13. **`tdpsola`** was classified as an abandoned experiment from crates.io metadata only; its source was not inspected.
14. **Real-time safety claims** (Rubber Band normal RT mode, `timestretch` allocation/lock-free processing, `audio-stretch` RTSan annotations) are documentation/source assertions, not verified with allocator/sanitizer runs in this session.

---

## 13. Bibliography (primary sources at inspected commits)

### Rubber Band

- v4.0.0 tree: <https://github.com/breakfastquay/rubberband/tree/1d95888bec3ae0a17c0c4af791810d5a63f6bc35>
- v3.3.0 tree: <https://github.com/breakfastquay/rubberband/tree/2be46b0dffb13273a67396c77bc9278736bb03d2>
- v2.0.2 tree: <https://github.com/breakfastquay/rubberband/tree/c5f99d5ff2cba2f4f1def6c38c7843bbb9ac7a78>
- Public API: <https://github.com/breakfastquay/rubberband/blob/1d95888bec3ae0a17c0c4af791810d5a63f6bc35/rubberband/RubberBandStretcher.h>
- R3: <https://github.com/breakfastquay/rubberband/blob/1d95888bec3ae0a17c0c4af791810d5a63f6bc35/src/finer/R3Stretcher.cpp>, `R3Stretcher.h`, `Guide.h`, `PhaseAdvance.h`, `BinClassifier.h`, `BinSegmenter.h`, `Peak.h`, `R3LiveShifter.cpp`
- R2: <https://github.com/breakfastquay/rubberband/blob/1d95888bec3ae0a17c0c4af791810d5a63f6bc35/src/faster/R2Stretcher.cpp>, `StretcherProcess.cpp`, `CompoundAudioCurve.cpp`; common `src/common/StretchCalculator.cpp`
- R2 v2: <https://github.com/breakfastquay/rubberband/blob/c5f99d5ff2cba2f4f1def6c38c7843bbb9ac7a78/src/StretcherImpl.cpp>, `StretcherProcess.cpp`, `StretchCalculator.cpp`, `src/audiocurves/CompoundAudioCurve.cpp`

### Signalsmith Stretch

- Tag 1.4.0 tree: <https://github.com/Signalsmith-Audio/signalsmith-stretch/tree/a670068d9aeb64913331d5cc29337b19a457a7df>
- Main inspected: <https://github.com/Signalsmith-Audio/signalsmith-stretch/tree/88061fd4eda56a2353c5d65c74aa3f4ccf76f9da>
- Header: <https://github.com/Signalsmith-Audio/signalsmith-stretch/blob/a670068d9aeb64913331d5cc29337b19a457a7df/signalsmith-stretch.h>
- README / license / CMake: same tree `README.md`, `LICENSE.txt`, `CMakeLists.txt`

### SoundTouch

- Tree at inspected commit: <https://codeberg.org/soundtouch/soundtouch/src/commit/f738b1132ec1fd56efc90367898244cf52d9e6a5>
- API: <https://codeberg.org/soundtouch/soundtouch/src/commit/f738b1132ec1fd56efc90367898244cf52d9e6a5/include/SoundTouch.h>
- Core: `source/SoundTouch/SoundTouch.cpp`, `TDStretch.cpp`, `RateTransposer.cpp`, `AAFilter.cpp` in the same commit; `include/FIFOSamplePipe.h`, `include/FIFOSampleBuffer.h`, `include/STTypes.h`; `COPYING.TXT`, `readme.md`

### Bungee

- Tree at inspected commit: <https://github.com/bungee-audio-stretch/bungee/tree/f52feafedd8e7423982daba1a9a48f7ddfd76f85>
- Public API: `bungee/Bungee.h`, `bungee/Stream.h`, `bungee/Modes.h` in that tree
- Core: `src/Stretcher.cpp`, `src/Grain.cpp`, `src/Synthesis.cpp`, `src/Stretch.h`, `src/Stretch.cpp`, `src/Partials.cpp`, `src/Phase.h`, `src/Input.cpp`, `src/Output.cpp`, `src/Timing.cpp`, `src/Resample.h`; `LICENSE`, `README.md`, `CMakeLists.txt`

### Sonic

- Upstream tree at inspected commit: <https://github.com/waywardgeek/sonic/tree/b93885dcb70aae50c6f76b0fe4e0868f029a077e> (`sonic.c`, `sonic.h`, `README`, `LICENSE`, `sonic_lite.*`, `sonic_experimental.*`, `TODO`)
- Maintained fork referenced by `libsonic-rs`: <https://github.com/ZirekHQ/dengjen-sonic> (`develop` at `decd846f76334a97430247eb2906f6b36107e31f`)

### `timestretch-rs`

- Tree at v0.17.0: <https://github.com/robmorgan/timestretch-rs/tree/76ad53a6abb76fc57871376ec2f124b876996a85>
- Docs: `README.md`, `docs/CORE_ARCHITECTURE.md`, `docs/SESSION_CONTRACT.md`, `docs/MIGRATION_0_16.md` in that tree
- Core: `crates/timestretch-core/src/processor/scheduling.rs`, `phase_vocoder.rs`, `transient.rs`, `splitter.rs`, `analysis.rs`, `synthesis.rs`, `marks.rs`, `selector.rs`, `resample.rs`; facade `src/session.rs`, `src/session_types.rs`

### Native Rust crates

- `audio-stretch`: <https://github.com/neodsp/audio-stretch/tree/d5c351dfd7c31c5cd34e6790fbda04637cc4c91e> (`README.md`, `NOTICE.md`, `Cargo.toml`, `src/stretch.rs`, `src/stft.rs`, `src/lib.rs`)
- `wsola` in `pdcst`: <https://github.com/jhheider/pdcst/tree/f9bd674428a629101158a3707dc0d9dd84ca4662> (`crates/wsola/src/lib.rs`, `crates/wsola/Cargo.toml`, `Cargo.toml`, `LICENSE`, `crates/wsola/README.md`)
- `libsonic`: <https://github.com/ZirekHQ/libsonic-rs/tree/70e21b8b488f999aa078ee5f45301e6427b7bad0> (`README.md`, `src/lib.rs`, `Cargo.toml`, `NOTICE`)
- `pitch_shift`: <https://github.com/NathanRoyer/pitch_shift/tree/84e7a4a7fa1671c68fc7f854d08632ba3acc0594> (`README.md`, `Cargo.toml`, `src/lib.rs`)
- `tdpsola`: <https://codeberg.org/PieterPenninckx/tdpsola> (crates.io metadata only)

### Binding and wrapper crates

- `signalsmith-stretch` wrapper: <https://github.com/colinmarc/signalsmith-stretch-rs/tree/92b8b438c313a727de704c6cf7cabce213e10593> (`Cargo.toml`, `build.rs`, `src/wrapper.cpp`, `src/wrapper.h`)
- `rubberband`: <https://crates.io/crates/rubberband>; repository <https://github.com/jefflongo/rubberband-rs>
- `soundtouch`: <https://crates.io/crates/soundtouch>; repository <https://github.com/Cyanistic/soundtouch>
- `soundtouch-sys`: <https://crates.io/crates/soundtouch-sys>
- `ssstretch`: <https://crates.io/crates/ssstretch>; repository <https://github.com/bmisiak/ssstretch>
- `bungee-rs` / `bungee-sys`: <https://crates.io/crates/bungee-rs>, <https://crates.io/crates/bungee-sys>; repository <https://github.com/emuell/bungee-rs>

### Project documentation consulted (for claims attributed to projects)

- Rubber Band v4.0.0 `README.md`, `CHANGELOG`, `COMPILING.md`
- Signalsmith Stretch `README.md`
- SoundTouch `readme.md`
- Bungee `README.md`
- Sonic `README`, `TODO`, `sonic.h`
- `timestretch-rs` `README.md`, `CHANGELOG.md`, docs above
- `audio-stretch` `README.md`, `NOTICE.md`

---

*End of survey. No files other than this document were modified for the research content.*

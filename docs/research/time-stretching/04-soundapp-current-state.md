# SoundApp_R — Current Time-Stretching State

Status: knowledge-base snapshot, 2026-12-19. Inspection only; no code changed.

Scope: the main player's audible-edge pitch/time stage, its FFmpeg input path, Tape resampling, native MIDI/tracker bypass, offline harnesses, and the constraints that any replacement stage inherits. The independent Multi-Track Mixer is a separate output graph and is noted only where it shares the FFmpeg stream wrapper.

## 1. Executive map

```text
Main player, FFmpeg source
  decode thread                  stretcher thread                 cpal callback
  FFmpegDecoder (raw float32) -> 8 s rtrb source ring -> PitchChain -> 80 ms/min-4096-frame rtrb output ring -> fade / volume / DSP tap
                                                         ├─ Pass (PitchTime neutral)
                                                         ├─ Tape (Rust resampler)
                                                         └─ R3 (Rubber Band 4.0.0)
  native sources
  libopenmpt / FluidSynth -> same source ring, capped at 100 ms -> Pass -> output ring -> callback
```

- The movable pitch/tempo stage is downstream of the large decode ring, not inside FFmpeg and not inside the callback (`crates/soundapp/src/audio.rs:1-31`, `crates/soundapp/src/audio.rs:2164-2310`).
- The live player uses Rubber Band **R3**, not R2. The FFmpeg C++ rubberband filter graph is retained but is not called by the Rust live/offline path (§3).
- Tape is a separate Rust fractional resampler, not Rubber Band (`crates/soundapp/src/audio.rs:1294-1378`).
- Tracker and MIDI sources bypass the shared pitch/tempo chain completely and use engine-native controls (`crates/soundapp/src/audio.rs:234-269`, `crates/soundapp/src/audio.rs:249-259`).
- Current docs contain some stale statements: `audio.rs`'s module header still says MIDI is parked and that the downstream chain works identically on every source (`audio.rs:1-22`), while the code forces native sources to passthrough; the top-level README still describes bare "8-tap Lanczos resampling" (`README.md:11`), although that interpolator is now the Tape HQ path only.

## 2. Rubber Band version, engine, and options

### 2.1 Version and provenance

- Vendored source is **Rubber Band Library v4.0.0**, exact-tag tarball from `breakfastquay/rubberband` (`crates/soundapp/vendor/rubberband/LICENSE-shim.md:3-5`; `crates/soundapp/vendor/rubberband/meson.build:1-5` reports `version: '4.0.0'`, `license: 'GPL-2.0-or-later'`).
- `crates/soundapp/vendor/rubberband/shim.cpp` is project-authored C ABI glue, not upstream (`LICENSE-shim.md:29-31`). It wraps `RubberBandStretcher` and passes options through unchanged (`shim.cpp:1-74`).
- The dependency-free build compiles the upstream R2/R3 TUs with builtin FFT and BQ resampler; no external FFT/resampler library and no Rust binding crate (`crates/soundapp/build.rs:29-65`, `crates/soundapp/build.rs:29-75`, `crates/soundapp/build.rs:299-364`).

### 2.2 Engine and option bits actually used

`RubberBandStage::new` constructs one stereo engine at the output sample rate with exactly these options (`crates/soundapp/src/audio.rs:1183-1193`):

| Option | Bit | Effect |
|---|---:|---|
| `OptionProcessRealTime` | `0x0000_0001` | Single-pass streaming; no study pass; ratios can change during operation |
| `OptionChannelsTogether` | `0x1000_0000` | Stereo pair processed for centre clarity/mono compatibility |
| `OptionEngineFiner` | `0x2000_0000` | **R3** ("Finer") engine |

- The option constants are declared in `crates/soundapp/src/audio.rs:1047-1052` and match upstream `RubberBandStretcher.h:395-433`.
- `OptionEngineFaster` / R2 is the default upstream engine bit (`0x0`), but SoundApp never selects it in `RubberBandStage` (`RubberBandStretcher.h:167-177`; `audio.rs:1185-1187`). R2 object code is still linked because `build.rs` compiles the whole upstream source list, including `R2Stretcher.cpp` and `StretcherProcess.cpp` (`build.rs:33-58`).
- No `OptionPitchHighConsistency`, `OptionPitchHighQuality`, `OptionWindowShort`, `OptionThreadingNever`, transient/detector/phase/smoothing option is set. The upstream defaults therefore apply: `OptionPitchHighSpeed` (`0x0`), standard window, `OptionThreadingAuto` (`0x0`), laminar phase, crisp transients, compound detector (`RubberBandStretcher.h:169-190`, `RubberBandStretcher.h:323-393`, `RubberBandStretcher.h:395-433`). The upstream header says `OptionPitchHighSpeed` is not intended for arbitrarily time-varying pitch shifts and recommends `OptionPitchHighConsistency` for that use (`RubberBandStretcher.h:341-357`); SoundApp nevertheless changes pitch live without setting that bit.
- R3 currently has no multi-threaded mode; `OptionThreadingAuto` is documented as one thread for realtime and R3 has no multithread implementation (`RubberBandStretcher.h:255-272`). This is consistent with the 2026-11-08 threading audit in `docs/handover_2026-11-08.md:71-79`.
- `OptionFormantPreserved` / `OptionFormantShifted` are switched at runtime through `RubberBandStretcher::setFormantOption` (`crates/soundapp/vendor/rubberband/shim.cpp:54-58`; `crates/soundapp/src/audio.rs:1162-1165`, `1238-1244`). Shifted is the default (`RubberBandStretcher.h:323-336`; UI default `main.rs:144-157`).

### 2.3 Start pad / delay behavior

- Rubber Band real-time mode performs no automatic start padding or delay compensation; upstream documents `getPreferredStartPad()` + `getStartDelay()` for callers that want linear input/output alignment (`RubberBandStretcher.h:660-716`).
- SoundApp deliberately does **not** call preferred-start-pad or trim output. The shim exports `rb_get_preferred_start_pad` (`shim.cpp:60-62`), but Rust does not bind it. `RubberBandStage` comments that RT mode skips the pad/trim protocol and accepts the library's "start with a swoosh" behavior (`crates/soundapp/src/audio.rs:1162-1165`).
- `getStartDelay()` is used only for progress-display correction: `latency_frames` multiplies it by the current tempo (clamped at 0.1) and rounds (`crates/soundapp/src/audio.rs:1260-1264`). Upstream documents `getStartDelay` as output-domain delay and requiring ratios to be set first (`RubberBandStretcher.h:690-714`; `R3Stretcher.cpp:529-544`).
- The recorded R3 start delay is **42.7 ms at 48 kHz** (`docs/development_plan.md:75-76`). The quality test logs it at pitch +5 with tempo 1 and tempo 0.5 (`audio.rs:2982-3000`), but the exact current numbers are not stored in the repository docs.

### 2.4 Stage loop and streaming shape

- `RubberBandStage` owns scratch buffers; `process` deinterleaves interleaved stereo into `in_l`/`in_r`, calls `engine.process(..., false)`, then `pull` retrieves everything currently available in chunks of at most `RB_RETRIEVE = 8192` frames and re-interleaves (`audio.rs:1167-1236`). `pull` stops when `available() <= 0` or `retrieve` returns 0 (`audio.rs:1195-1223`).
- `set_pitch` clamps to `-12..=12` semitones and sets scale `2^(st/12)` (`audio.rs:1238-1242`). `set_tempo` clamps to `0.5..=2.0` and sets library time ratio `1.0 / tempo` (`audio.rs:1244-1249`).
- `reset` calls library `reset()`, clears the one-shot drain latch and interleave scratch (`audio.rs:1254-1259`).
- `drain` latches `drained`, sends a final empty block with `final_=true`, and pulls (`audio.rs:1267-1278`). The latch is tested: a second drain emits nothing until reset (`audio.rs:3156-3181`).
- `setMaxProcessSize` is not called, even though upstream documents it for tuning input-buffer sizing (`RubberBandStretcher.h:815-852`). Input blocks therefore arrive as the caller's current chunk (`<= 2048` live, `8192` offline).

## 3. FFmpeg bridge, retained filter graph, and Tape path

### 3.1 C bridge and FFmpeg decoder contract

- `ffmpeg_bridge.cpp` includes the vendored `decoder.cpp` directly into one C++ translation unit and exposes a flat POD C ABI (`ffmpeg_bridge.cpp:1-13`, `54-76`). `decoder.h` declares the C++ API (`decoder.h:48-96`).
- The bridge opens `FFmpegDecoder` with `out_sample_rate` and **`threads = 1`** (`ffmpeg_bridge.cpp:80-84`; `decoder.cpp:99-100`). The FFmpeg decoder converts decoded audio through `libswresample` to **interleaved float32 (`AV_SAMPLE_FMT_FLT`) stereo** at the requested output rate (`decoder.cpp:127-167`; `decoder.cpp:144`; `decoder.h:64-65`).
- `sa_ffmpeg_read` returns a count of float samples in the interleaved stereo buffer (`ffmpeg_bridge.cpp:92-95`; `decoder.cpp:362-389`); Rust allocates `8192 * 2` samples and treats `n / 2` as frames (`audio.rs:1688-1691`, `1935-1953`, `2751-2764`).
- The FFmpeg seek uses `av_seek_frame(..., AVSEEK_FLAG_BACKWARD)`, flushes codec buffers, closes and re-initialises `SwrContext`, clears the sample buffer, resets `filterPts`, and clears EOF/drain flags (`decoder.cpp:195-231`). There is no timestamp-based sample-accurate trim after the keyframe seek in this code.
- `read` stops and returns a short count or `0` when `decodeNextFrame` returns `<= 0`; decode errors and EOF are not distinguishable at this boundary (`decoder.cpp:362-389`; `decoder.cpp:235-360`).
- Metadata and cover extraction work from the already-open handle (`sa_ffmpeg_read_handle_metadata`; `ffmpeg_bridge.cpp:180-263`). Not part of time stretching, but it explains why the decoder handle stays decoder-thread-owned.

### 3.2 Retained FFmpeg filter graph (currently dormant in normal playback)

- `FFmpegDecoder::initFilters` builds an `abuffer` → optional `rubberband` filter → `abuffersink` graph only when `timeStretch != 1.0 || pitchShift != 0.0` (`decoder.cpp:592-680`, condition at `626`). The rubberband argument is `tempo=%f:pitch=%f`, where pitch ratio is `2^(pitchShift/12)` (`decoder.cpp:627-638`). If creating/linking the rubberband filter fails, it falls back to `atempo` clamped to `0.5..2.0` (`decoder.cpp:644-667`).
- The bridge interposes `snprintf` for that one format string to append `:formant=preserved` or `:formant=shifted` from a process-global `g_formant_preserve` (`ffmpeg_bridge.cpp:7-42`). `sa_ffmpeg_set_formant` changes the global and re-initialises the current handle's graph by calling `setPitchShift(getPitchShift())` (`ffmpeg_bridge.cpp:120-132`).
- Bridge setters exist for pitch (`clamp -12..+12`), tempo (`clamp 0.25..4.0`), and formant (`ffmpeg_bridge.cpp:110-132`; `decoder.cpp:707-770`). **Rust does not declare or call these setters**: the extern block in `audio.rs` only declares open/close/read/seek/duration/metadata (`audio.rs:74-89`), and a repository search finds no call to `sa_ffmpeg_set_*` anywhere under `crates/soundapp/src`.
- Consequence: in the normal live path and `render_offline`, FFmpegDecoder is opened with pitch `0` and tempo `1`, so `initFilters` never creates a graph; the Rust `PitchChain` is the only audible shaper. The FFmpeg rubberband/atempo path remains compiled and linked because `ffmpeg_bridge.cpp` includes `decoder.cpp` (`ffmpeg_bridge.cpp:37`; `build.rs:207-233`).
- Historical/context: the reference Electron app used Rubber Band R2 through FFmpeg's `rubberband` filter; the Rust player moved the audible stage to the Rust-side R3 engine (`LICENSE-shim.md:26-31`; `docs/development_plan.md:173-175`). `docs/development_plan.md:175` also records "never call `sa_ffmpeg_set_*` for slider changes" because each call re-inits the graph and flushes ~1 s of decoded audio.
- `FFmpegDecoder::seek` does not flush or re-initialise an active filter graph; it only resets `filterPts` and codec/resampler state (`decoder.cpp:195-231`). If the dormant filter path were ever re-enabled, its graph would need separate seek handling; this is not currently reachable from Rust.

### 3.3 Tape path (Rust, audible edge)

- `TapeResampler` is an interleaved-stereo fractional-index resampler with a history buffer and fractional play head (`audio.rs:1294-1320`). Step in media frames per output frame is `tempo_ratio * 2^(pitch_semitones/12)` (`audio.rs:1315-1317`, `2583-2589`).
- Output stops when fewer than `LOOKAHEAD + 1` frames remain ahead of the head (`LOOKAHEAD = 4`; `audio.rs:605-607`, `1322-1348`). It uses 8-tap windowed sinc / **Lanczos-4** (`sinc8`) when `hq` is true, otherwise Catmull-Rom cubic (`audio.rs:1329-1342`, `2600-2665`).
- `set_pitch` clamps to `-12..=12`; `set_tempo` clamps to `0.5..=2.0`; `set_formant` is a no-op; `reset` clears history and position; `latency_frames` reports un-emitted history frames; `drain` runs an empty process to emit the interpolatable tail (`audio.rs:1351-1375`).
- UI Tape mode maps whole semitones directly into `tempo_ratio = 2^(st/12)` and sets `pitch_semitones = 0` (`main.rs:102-108`, `167-186`). Therefore Tape's resampled pitch and speed are coupled exactly as `+12 st` = 2× frequency and 2× speed (`main.rs:106-108`; tests `main.rs:9560-9572`).
- Offline `--render --tape N` is different from the UI: `main.rs` sets `mode_tape=true`, `pitch_semitones=N`, and keeps `tempo_ratio` from `--tempo` (`main.rs:9145-9162`). In that harness the Tape step is `--tempo * 2^(N/12)`. `--tape` overrides `--pitch` because the value is selected with `render_tape.unwrap_or(render_pitch)` (`main.rs:9151`).
- `hq` comes from `PlaybackParams.hq`. In the UI it is the persisted Settings `sw_hq_mode`, default **false** (`config.rs:30-42`; `main.rs:7759-7760`, `main.rs:3935-3940`). `PlaybackParams::default()` has `hq: true` (`audio.rs:260-269`), and `--render` hardcodes `hq: true` (`main.rs:9153`). Thus live default Tape uses cubic; offline render uses Lanczos-4; tests that use `PlaybackParams::default()` use `hq=true`.
- Tape never touches Rubber Band and works in all source states if called; the effective-parameter gate forces native tracker/MIDI sources to `StageKind::Pass` before the chain (`audio.rs:249-259`, `1521-1528`).

## 4. Pitch / tempo semantics and ranges

### 4.1 Shared audio (FFmpeg) parameter state

- `ParamState` holds separate stored values for the dimmed engine cards; only the active card's values are sent (`main.rs:98-195`, `2624-2790`, `6465-6504`). Defaults: Tape active, tape speed 0, pitch 0, stretch 1.0, formant off (`main.rs:144-158`).
- Param units:
  - Tape speed: whole semitones, `-12..=+12`; mapping `2^(st/12)` into `tempo_ratio` (`main.rs:102-108`, `167-168`, `2648-2664`).
  - Pitch/Time pitch: whole semitones, `-12..=+12`; mapping to Rubber Band scale `2^(st/12)` (`main.rs:109-111`, `2719-2725`; `audio.rs:1238-1242`).
  - Pitch/Time time stretch: displayed and applied as whole percent, **50%..150%** (`0.50..=1.50` speed ratio), slider represented as bias `-0.5..+0.5` around 100% (`main.rs:111-113`, `259-263`, `2748-2765`). The lower-level `RubberBandStage` and `TapeResampler` accept `0.5..=2.0` (`audio.rs:1244-1249`, `1356-1359`), but the UI cannot reach 151–200%.
  - Formant-preserve: boolean, Pitch/Time card only, default false (`main.rs:114-115`, `144-157`, `2772-2777`).
- Slider rounding reproduces JavaScript `Math.round` (halves toward +∞; `-2.5 -> -2`), including `-0.0` normalization (`main.rs:225-269`). Wheel detents move exactly one displayed unit (`main.rs:274-290`, tests `main.rs:9668-9735`).
- New-track and Parameters-close resets return transient audio/tracker/MIDI parameters to defaults unless `chk_locked` ("Lock Settings") is set; seek/restart of the current track does not reset. Explicit loads, next/previous and auto-advance share the same rule (`main.rs:4061-4077`, `5879-5895`; tests `main.rs:9750-10020`).
- `PlaybackParams::tempo_ratio` is a **speed multiplier** (2.0 = twice as fast, output half as long), not Rubber Band's time ratio. The Rubber Band stage converts to time ratio `1/tempo` (`audio.rs:1244-1249`). `pitch_semitones` is frequency ratio `2^(st/12)` (`audio.rs:1238-1242`).
- `RubberBandStage::set_time_ratio` is called on every processed chunk; `set_pitch`, `set_tempo`, `set_formant` are likewise re-applied at each chunk boundary by `PitchChain::process` (`audio.rs:1442-1461`). Parameter delivery is coalesced to the latest `Cmd::SetParams` in the decoder thread and published to the stretcher through `params` + `params_gen` (`audio.rs:1720-1755`, `2191-2209`).

### 4.2 Native tracker controls

- Engine range: pitch `±24` semitones (factor `2^(st/12)` via `play.pitch_factor`), tempo ratio `0.25..=4.0` (`play.tempo_factor`), separation `0..=200%`, interpolation filter choices (`tracker.rs:274-292`, `592-630`, `838-842`).
- UI range: pitch **±12 st**, tempo **50..150%**, separation **0..200%**, interpolation select `Default/None/Linear/Cubic/Sinc 8` (`main.rs:110-122`, `2799-2885`, `3020-3065`; labels `main.rs:2793-2799`).
- Tracker pitch is event/mixer-domain: samples transpose, event stream speed does not; tempo changes both speed and output-timeline duration (`tracker.rs:17-31`, `590-626`, `680-686`). Seek converts from seconds on the scaled timeline without re-scaling again because libopenmpt's clock already includes `tempo_factor` (`tracker.rs:28-31`, `688-706`; `docs/handover_2026-10-24.md:62-69`).
- Tracker renders directly at the output rate; accepted range is `8000..=192000` Hz (`tracker.rs:415-423`).

### 4.3 Native MIDI controls

- Engine: transpose applied at note-on/off hook (skips percussion channel 9), absolute BPM override clamped `5..=300`, metronome; `all_sounds_off` on parameter changes (`midi.rs:247-269`, `1145-1207`).
- UI: transpose **±12 st**, BPM **40..240** (slider; override becomes active only when moved; `midi_bpm_override` can be cleared by Reset), metronome (`main.rs:124-139`, `3067-3195`).
- BPM override updates the tempo map and reported duration/position; native BPM is displayed from the file's tempo map (`midi.rs:1180-1216`).

## 5. Sample formats, channel counts, sample rates

| Stage | Format | Channels | Rate |
|---|---|---|---|
| cpal output request | `f32` samples | device default `config.channels()` | device default `config.sample_rate()` |
| FFmpegDecoder output | interleaved float32 (`AV_SAMPLE_FMT_FLT`) | fixed stereo (`OUTPUT_CHANNELS = 2`) | bridge `outSampleRate`, supplied as device rate (offline: 48 kHz) |
| 8 s source ring | interleaved `f32` (`rtrb`) | allocated using `out_ch` | device rate |
| Rubber Band R3 stage | de-interleaved `f32` L/R | fixed 2 | device rate; upstream documented 8 k–192 k, best 44.1/48 k |
| TapeResampler | interleaved `f32` stereo | fixed 2 | device rate |
| output ring | interleaved `f32` | allocated using `out_ch` | device rate |
| Tracker engine | interleaved `f32` stereo | stereo | device rate, validated 8 k–192 k |
| MIDI engine | de-interleaved `f32` L/R, re-interleaved in decoder | stereo | `synth.sample-rate = out_rate` |
| Mixer | interleaved `f32` | stereo per-stem ring | device rate |
| offline WAV | IEEE float32 stereo | 2 | CLI fixed 48 kHz |

References:
- Output target: `audio.rs:638-667`; `start_with` reads `rate`/`out_ch` from `config` (`audio.rs:659-667`). The stream is built with a closure typed `&mut [f32]` (`audio.rs:763`). Existing test/field artifacts show `48000 Hz, 2 ch, F32, buffer 480` (`target/audiotest/tape_result.txt`, `target/audiotest/probe_out.txt`).
- FFmpeg stereo/f32 conversion: `decoder.cpp:127-167`; fixed constants `decoder.h:64-65`; output rate passed at `ffmpeg_bridge.cpp:80-84` / `audio.rs:2365-2384`.
- Rubber Band documented rate range/best rates: `RubberBandStretcher.h:474-494`. SoundApp passes the output rate unchecked (`audio.rs:1183-1188`).
- Tracker validation: `tracker.rs:415-423`. MIDI rate setting: `midi.rs:863-873`, `907-909`; handover notes FluidSynth caps at 96 kHz and only at synth creation (`docs/handover_2026-10-28.md:155-169`).
- Offline `render_offline` writes IEEE-float WAV at its `rate` argument (`audio.rs:2668-2709`); the CLI passes `48_000` (`main.rs:9166-9173`).

Important structural assumption: despite `out_ch` being used for ring capacity and interleaving in the decoder, the stretcher pops **two samples per frame** (`want_samples = free * 2`, `frames = scratch.len()/2`) and both Rubber Band and Tape are fixed stereo (`audio.rs:2232-2246`, `1322-1348`, `1188`). The process is therefore stereo-shaped end to end. Behavior on mono or >2-channel output device configurations is not verified and would invalidate the source-ring frame layout. This is an unresolved constraint, not a tested feature.

## 6. Rings, buffers, and placement rationale

Constants in `crates/soundapp/src/audio.rs:592-607`:

| Constant | Value | Role |
|---|---:|---|
| `RING_SECONDS` | 8 | Source-ring capacity = `rate * out_ch * 8` |
| `NATIVE_HIGH_WATER_SECS` | 0.100 | Maximum occupancy for Openmpt/Midi producers (FFmpeg exempt) |
| `OUT_RING_SECONDS` | 0.08 | Output-ring target |
| `CHUNK_FRAMES` | 8192 | Decoder/offline chunk cap |
| `STRETCH_CHUNK` | 2048 | Max source frames pulled by stretcher per cycle |
| `LOOKAHEAD` | 4 | Extra media frames kept for Tape interpolation |

### 6.1 Geometry

- Source ring capacity: `cap = rate as usize * out_ch * RING_SECONDS` samples (`audio.rs:721`), allocated as `rtrb::RingBuffer::<f32>` (`audio.rs:721-722`). The decoder asserts the live capacity equals `out_rate * RING_SECONDS` frames (`audio.rs:1677-1683`).
- Output ring capacity: `((rate as f64 * 0.08) as usize).max(4096) * out_ch` samples (`audio.rs:726`). It is **not exactly 80 ms** at low rates: the 4096-frame floor is 85.33 ms at 48 kHz and 92.88 ms at 44.1 kHz. The 48 kHz artifacts/logs show 75–85 ms buffered ahead (`target/audiotest/tape_result.txt`). At 96 kHz the 0.08 term wins (80 ms).
- Decoder avoids filling the source ring beyond native high-water:
  - `native_high_water = (out_rate * 0.100) as usize` frames (`audio.rs:1684-1686`).
  - Only Openmpt/Midi are gated; FFmpeg can fill the whole 8 s ring (`audio.rs:1905-1925`; `audio.rs:1684-1686`; handover `docs/handover_2026-10-24.md:94-102`). Gate uses live occupancy `capacity - free`, not a cached counter (`audio.rs:1910-1923`).
- Stretcher pulls up to `STRETCH_CHUNK` (2048) frames only when output-ring space exists (`audio.rs:2227-2248`). Stage expansion beyond output-ring free space is retained in `carry` and pushed first on subsequent cycles (`audio.rs:2182-2185`, `2206-2208`, `2228-2251`).
- `RB_RETRIEVE = 8192` bounds each retrieve call (`audio.rs:1181`, `1195-1223`).
- Callback bulk-pops the output ring with `pop_partial_slice`; a missing tail is zero-filled, and if `stage_eof` is set and looping is off, that dry buffer is what latches `track_ended` (`audio.rs:792-824`).

### 6.2 Why this placement exists

These are stated by the code/comments and handover, not inferred design goals:

1. **Raw source ring, audible-edge shaping.** Decoder always writes raw media frames; Tape/RB run after the 8 s ring. Tape therefore no longer needs to drain the ring on a pitch change, and switching Tape ↔ PitchTime cannot re-process already-shaped buffered audio (`audio.rs:1-22`, `1290-1293`, `2080-2084`; `docs/handover_2026-10-24.md:33-47`).
2. **Bounded control latency.** The output ring is the only audio between the stage and callback; `OUT_RING_SECONDS` is the intended parameter-change latency ceiling after stage latency (`audio.rs:601-602`, `2151-2162`). The observed 85 ms diagnostic reflects the 4096-frame floor plus stage work.
3. **Native high-water.** Tracker/MIDI controls are applied upstream of the source ring, so buffered frames are already past the parameter change; the 100 ms cap keeps those controls bounded while FFmpeg keeps 8 s for disk/SMB decode stalls (`audio.rs:594-600`, `1905-1925`; `docs/handover_2026-10-24.md:94-102`).
4. **Threading isolation.** Rubber Band R3 does non-trivial per-block compute/heap work, so it runs on its own thread and the 80 ms ring absorbs scheduling hiccups instead of running inside the cpal callback (`audio.rs:2151-2162`).
5. **DSP tap is post-stretch and post-fader.** Callback pushes final volume/fade-shaped stereo frames into `DspTap` only when Monitoring requests it; `try_lock` avoids blocking the audio thread (`audio.rs:840-887`; `DspTap` at `audio.rs:414-449`).

## 7. Thread ownership and control flow

| Owner | Owns | Never touches |
|---|---|---|
| UI thread / `Audio` handle | cpal stream `Arc`, command sender (`Cmd::Seek/Load/SetParams/SetSoundfont/SetTrackerMutes`), shared atomic/mutex state, metadata generation, DSP tap reader | decoder engine handles, ring ends, Rubber Band handle |
| `decode` thread | `Cmd` receiver, `Engine` (`Ffmpeg` raw handle, `Openmpt`, `Midi`), FFmpeg open/read/seek/metadata, source-ring producer | output ring, pitch stage |
| `stretch` thread | source-ring consumer, output-ring producer, single `PitchChain` (one Rubber Band handle + one Tape history), `frames_played` position accounting | FFmpeg/MIDI/tracker engines |
| cpal real-time callback | output-ring consumer, fade state, volume smoother, DSP tap | source ring, any stage |
| `engine-power` thread | shared `Arc<cpal::Stream>`; `Stream::pause`/`play` after fade/flush quiescence | stage/decoder |
| Mixer stem worker | own `FFmpegStream` and 4 s stereo ring; no `PitchChain` | main-player state |

References: `Audio` handle fields and command methods `audio.rs:414-557`; thread spawns `audio.rs:728-746`; callback `audio.rs:748-893`; engine-power monitor `audio.rs:895-1020`; decoder ownership and commands `audio.rs:1506-1550`, `1662-2150`; stretcher ownership `audio.rs:2164-2310`; Mixer separate path `mixer.rs:16-20`, `272-280`, `793-895`.

- `Audio::set_params` sends `Cmd::SetParams`; the decoder drains all pending commands non-blocking and keeps only the latest of each kind (`audio.rs:1720-1738`). On `SetParams` it stores `requested_params`, publishes the effective set for the current engine, and applies tracker/MIDI native params directly (`audio.rs:1739-1785`). The stretcher polls `params_gen` and takes a copy of `PlaybackParams` at the top of its loop (`audio.rs:2191-2209`).
- `effective_params_for_engine` returns `params.for_native_source()` only for `Openmpt`/`Midi`; `FFmpeg` keeps requested shared audio params (`audio.rs:1521-1528`). `for_native_source` sets Tape off, pitch 0, tempo 1, formant false while retaining `hq`, tracker and MIDI sets (`audio.rs:249-259`).
- `open_*` calls `publish_decoder_params` after constructing each engine, so a locked audio parameter is neutralised for native playback and restored when loading FFmpeg again (`audio.rs:1796-1814`, `2400-2410`, `2478-2496`, `2573-2598`; test `audio.rs:4055-4099`). The UI's `playback_params` also applies `for_native_source` when the current file is tracker/MIDI (`main.rs:3935-3974`).
- FFmpeg engine has no `SetParams` application in the decoder loop; live FFmpeg audio parameters affect only the downstream PitchChain.

## 8. Seek, reset, flush, EOF, and loop behavior

### 8.1 Load / flush handshake

- `pre_load`:
  - if previously playing and already started, sleeps **13 ms** so the callback's 12 ms cosine fade-out can complete;
  - sets `flushing`, increments `flush_gen`, clears `decoder_eof`, `stage_eof`, `track_ended` before blocking engine open (explicitly to avoid stale EOF flags killing a new load);
  - returns target generation (`audio.rs:1545-1569`).
- Decoder-side flush:
  - callback sees `flush_gen != local_flush`, drains the entire output ring with one `read_chunk`/`commit_all`, and stores `flush_ack` (`audio.rs:774-780`).
  - stretcher sees `flush_gen != seen_flush`, drains the entire source ring, resets both Rubber Band and Tape, forces `StageKind::Pass`, clears scratch/carry, rebases `base` to `seek_target`, resets `media_consumed`, sets `out_produced = out_played`, clears `eof_seen`/`stage_eof`, publishes `frames_played = base`, and stores `stage_ack` (`audio.rs:2210-2225`).
  - `wait_flush_ack` waits for both acknowledgements with a **30 ms deadline**, polling every 1 ms; timeout is not reported or retried (`audio.rs:1571-1582`).
- `post_load` waits for the acks, installs `total_frames`, resets position to 0, clears EOF/track-ended, clears fade/flushing, sets `playing=true`, bumps `transport_gen`, clears `load_in_flight`, wakes threads (`audio.rs:1584-1603`). On engine open failure, `load_failed` is set and total is 0 (`audio.rs:2380-2398`, `2506-2516`, `2604-2614`).
- `Audio::load_file` marks `load_in_flight`, bumps `transport_gen`, clears metadata and sets `current` to the new path immediately on the UI thread, then sends `Cmd::Load` (`audio.rs:522-532`).

### 8.2 Seek

- `Audio::seek` sends `Cmd::Seek(max(0))` and wakes all idle threads (`audio.rs:515-518`). `play()` after a finished non-loop track first calls `seek(0.0)` if `position >= duration - 0.05` (`audio.rs:476-490`).
- For FFmpeg seek in the decoder thread: stores `seek_target = seconds * out_rate`, runs `pre_load`, clears `decoder_eof`/`track_ended`, calls `sa_ffmpeg_seek`, clears local `in_buf`/`read_pos`/`eof`, waits for acks, clears fade/flushing, bumps `transport_gen` (`audio.rs:1821-1844`). The return value of `sa_ffmpeg_seek` is explicitly ignored (`let _ = ok`).
- Tracker/MIDI seek follows the same `seek_target` + `pre_load` + engine seek + wait + unfreeze sequence (`audio.rs:1845-1882`). Tracker clamps/returns its post-seek time; MIDI clamps to 0..duration and resets EOF internally (`tracker.rs:688-706`; `midi.rs:1104-1138`).
- Because `pre_load` sets `flushing`, the engine-power monitor will not stop the stream until the callback has acknowledged the flush even if paused (`audio.rs:971-1018`).
- Source-ring and output-ring content are discarded on every seek/load flush; staged engines are reset before new audio flows.

### 8.3 EOF and drain

- FFmpeg decoder EOF does not stop playback. When `eof && produced == 0`, the decoder sets `decoder_eof` and idles; the 8 s ring may still contain up to eight seconds of audio (`audio.rs:1993-2001`, comments `1994-1998`).
- Stretcher EOF path runs only when no work was done, carry is empty, `decoder_eof` is set, source ring is empty, and `eof_seen` is false:
  - `chain.drain(params, &mut post)` emits the active stage tail into `carry`;
  - pushes what fits into the output ring;
  - sets `stage_eof` only when `carry` is empty (`audio.rs:2253-2265`).
- Rubber Band drain is one-shot via `drained` (`audio.rs:1267-1278`); Tape drain processes an empty input for its interpolatable tail (`audio.rs:1373-1376`). Since `eof_seen` is set only after carry empties, the stretcher may call `chain.drain` on repeated cycles while carry is still draining; RB ignores repeats, Tape's empty process emits nothing further after its tail.
- Callback end-of-track: when `pull` is true and the output ring is dry, it zero-fills the missing tail; if non-loop and `stage_eof` is armed, it clears `stage_eof`, sets `playing=false`, and latches `track_ended=true`. Buffered audio is therefore never cut by decoder EOF (`audio.rs:792-824`).
- `take_track_ended` is one-shot for the UI (`audio.rs:508-510`). With loop enabled, the callback never latches track-ended (`audio.rs:804-811`).
- FFmpeg loop wraps in the decoder: at decoder EOF (or already `eof`) with loop on, it seeks to 0, trims trailing near-silence up to 2048 frames (5e-4 threshold), reads a new chunk, skips leading encoder-delay silence, and applies a 64-frame loop-seam crossfade (`audio.rs:1605-1660`, `1938-1986`). Tracker/MIDI loop natively and rewind explicitly if loop is toggled after EOF (`audio.rs:2010-2037`, `2048-2070`; native engines `tracker.rs:661-677`, `midi.rs:1139-1148`).
- `eof_seen` while playing remains on timed idle waits (3 ms) because loop-mode refill has no transport wake; when not playing the stretcher deep-parks. This was the 2026-11-08 post-track busy-spin fix (`audio.rs:2258-2281`; `docs/handover_2026-11-08.md:15-36`).

### 8.4 Position accounting

- Stretcher publishes `frames_played` (media frames) as:
  - `base + media_consumed - stage_latency_media - pending * eff`
  - clamped to `>= base` (`audio.rs:2284-2294`).
- `pending` = `out_produced - out_played + carry_frames`; `eff` = Tape step `tempo * 2^(pitch/12)` or PitchTime `tempo` (`audio.rs:2284-2291`).
- Stage latency:
  - Pass = 0;
  - Tape = un-emitted `hist` frames after `pos.floor()`;
  - R3 = `getStartDelay() * tempo.max(0.1)` (`audio.rs:1260-1264`, `1369-1371`, `1465-1472`).
- `Audio::position_secs` converts `frames_played / rate`, modulo duration when looping (`audio.rs:451-459`). Callback `out_played` is the played output-frame anchor used by latency tests and `Audio::out_played_frames` (`audio.rs:464-471`, `829-833`).

## 9. Measured latency, quality, and Signalsmith history

### 9.1 Latency findings

| Path / event | Recorded result | Source |
|---|---|---|
| R3 start delay @ 48 kHz | ~42.7 ms (reported in development plan) | `docs/development_plan.md:75-76` |
| Tape engage 0→+5 st | **105 ms** (was 2192 ms pre-fix, up to ring depth) | `target/audiotest/tape_result.txt`; `docs/handover_2026-10-24.md:44-47`; test `audio.rs:3897-4045` |
| Tape retune +5→−5 st | **97 ms** | same |
| Tape→PitchTime switch | 0/656 windows outside ±6% of target +5 st band | `target/audiotest/tape_result.txt` |
| Pitch/Time engage & retune | roughly **116–175 ms** (real output; handover) | `docs/handover_2026-10-24.md:44-47` |
| Pitch/Time old matrix artifact | engage 93 ms, retune 175 ms, post-seek 134 ms, staircase 79–176 ms (pre-tape-fix build) | `target/audiotest/matrix_test_out.txt:44-77` |
| Native tracker control | ~220 ms (budget 500 ms) | `docs/handover_2026-10-24.md:94-105`; test `audio.rs:5035-5085` |
| Native MIDI transpose | ~280–300 ms (budget 500 ms) | same; test `audio.rs:5001-5032` |
| Steady playback CPU | 4.7% of one core post-fix (pre 7.8%); post-end 5.1% (pre 98.2%) | `docs/handover_2026-11-08.md:49-68` |
| `--latency-probe` logged value | 75–85 ms "processed audio buffered ahead" | `target/audiotest/tape_result.txt`, `probe_out.txt`; log site `audio.rs:2197-2205` |

Caveats recorded by the project itself:
- The early 85 ms `--latency-probe` claim measured buffered processed audio at parameter application, not when output actually changed; it missed the old upstream Tape delay (`docs/handover_2026-10-24.md:39-41`). The current `--latency-probe` still only prints buffered-ahead and position logs (`main.rs:9194-9265`; `audio.rs:2197-2205`).
- The authoritative latency gates measure the post-callback `DspTap` or a real-time-paced drain, detect frequency transition, and assert `lat1/lat2 < 400 ms` or each matrix event `< 500 ms` (`audio.rs:3430-3609`, `3616-3744`, `3750-3894`, `3897-4045`). They do not measure click/zipper amplitude, only transition time.
- The 80 ms output ring floor is 4096 frames (85.3 ms at 48 kHz), which explains the 85 ms diagnostic (`audio.rs:726`).

### 9.2 R3 quality artifacts

- The project reports: 15 SoundApp tests and release build passed at R3 landing; 45-render harness had zero failures and no sine discontinuities; R3 sine THD+N varied from roughly **−19 to −83 dB**; A/B music renders were kept in `target/audiotest/ab/` (`docs/development_plan.md:75-77`; `docs/handover_2026-10-24.md:24-31`).
- `target/audiotest/matrix_run_rb.txt` (UTF-16, old workspace path) shows R3 matrix rows: 1 kHz sine frequency at target within 0 cents; THD+N about −18.7 to −83.5 dB; zero discontinuity count for sine; output duration ratio ~1.004–1.027; click-train smear from ~5.7 to 47.9 ms with 0–5 echoes; real-clip disc counts nonzero (~269 on the one visible row). These are prior harness artifacts, not a fresh 2026-12-19 run.
- The stage test `r3_stage_pitch_quality_gate` generates 3 s of 440 Hz at −9 dBFS, shifts +5 st with formant shifted, and asserts: all samples finite; output frames > input; RMS > −16 dBFS; Goertzel energy at expected 587.3 Hz > 0.12; energy at original 440 Hz < 0.005 (`audio.rs:2970-3058`).
- `pitch_stage_is_neutral_at_unity_and_preserves_length` checks unity PitchTime output is finite, nonempty, and within 16,384 frames of input length (`audio.rs:3120-3155`).

### 9.3 Signalsmith findings

- An earlier Signalsmith Stretch implementation was compiled, A/B tested, and removed before R3 was vendored (`docs/handover_2026-10-24.md:24-31`; `docs/development_plan.md:75-77`; `LICENSE-shim.md:26-31`).
- Recorded verdict: David found Signalsmith **significantly worse on music** despite **better sine metrics**; Rubber Band was substantially better. Listening, not the sine benchmark, was the acceptance check (`docs/handover_2026-10-24.md:30-31`). The handover also notes R3's varying sine THD+N as evidence that sine THD is not a musical-quality verdict (`docs/development_plan.md:76`).
- No Signalsmith numeric table, option set, exact commit, or A/B WAV files are retained in the tracked docs; `target/audiotest/ab/` contains only `ab_rb3_*` renders. Stale `signalsmith_stretch.obj` files remain in old `target/*/build/.../out/` directories but are not referenced by current `build.rs`.

## 10. FFmpeg-only vs MIDI/tracker paths

- **FFmpeg audio**: shares Tape and Pitch/Time controls through `PitchChain`. FFmpeg is also the only path that accepts source rings up to 8 s (`audio.rs:592-600`, `1905-1925`).
- **Tracker (libopenmpt)** and **MIDI (FluidSynth)**: `effective_params_for_engine` and `for_native_source` force shared post stage to `Pass` (Tape off, pitch 0, tempo 1, formant false), while preserving native parameter structs (`audio.rs:234-269`, `1521-1528`). The decoder applies tracker params directly to `TrackerEngine` and MIDI params directly to `MidiEngine` (`audio.rs:1746-1789`). The UI hides the shared audio cards on tracker/MIDI pages and shows native cards only (`main.rs:6399-6514`; `docs/handover_2026-10-24.md:66-92`).
- The source ring is still shared; for native engines its fill is capped at 100 ms because native parameters affect audio upstream of the ring (`audio.rs:594-600`, `1905-1925`). They still pass through `PitchChain` as `StageKind::Pass`, so no Rubber Band/Tape operation occurs (`audio.rs:1382-1408`, `1428-1464`).
- Offline render follows the same split: `render_offline` detects tracker/MIDI, calls `for_native_source`, applies only native params, and returns raw decoded/rendered audio through Pass (`audio.rs:2846-2945`; tests `audio.rs:4196-4312`, `4406-4503`).
- Source switches publish effective params at open and after load, so locked shared audio settings do not leak into tracker/MIDI and are restored on the next FFmpeg load (`audio.rs:1529-1533`, `1796-1814`; test `audio.rs:4055-4099`).

## 11. Offline render and audiotest harnesses

### 11.1 `soundapp_r.exe --render`

- CLI flags: `--render <in>`, `--out <out.wav>`, `--pitch <st>`, `--tempo <ratio>`, `--formant`/`--no-formant`, `--tape <st>`, `--limit <s>`, `--trk-pitch`, `--trk-tempo`, `--trk-separation`, `--trk-interp` (`main.rs:8972-9016`).
- Constructs `PlaybackParams` with `mode_tape = render_tape.is_some()`, `pitch_semitones = render_tape.unwrap_or(render_pitch)`, `tempo_ratio = render_tempo`, `hq = true`, formant from flag, tracker params from flags, MIDI params default (`main.rs:9145-9165`).
- Calls `audio::render_offline(..., rate = 48_000, default SoundFont)` and exits (`main.rs:9166-9192`).
- `render_offline`:
  - picks OfflineDecoder variant (`Ffmpeg` / `Openmpt` / `Midi`), applies `for_native_source` for the latter two;
  - feeds chunks of `CHUNK_FRAMES = 8192` through the same `PitchChain::new(rate)` as live playback, no ring, no device, no fades/volume;
  - calls `chain.drain` once the source ends when the active stage is not Pass;
  - writes interleaved float32 stereo WAV (`audio.rs:2846-2945`, `2668-2709`).
- `--limit` semantics differ: FFmpeg limits by input frames; tracker checks `position_secs() >= limit`; MIDI accumulates rendered seconds excluding reverb tail (`audio.rs:2736-2841`).
- No real-time pacing, fades, volume, seek, loop or device resampling occurs in `render_offline`.

### 11.2 Scripts

- `scripts/audiotest/gen_signals.py`: writes 48 kHz stereo 16-bit WAVs for a 1 kHz sine, log sweep, and click train, all 10 s (`gen_signals.py:1-44`). It does **not** generate the 60 s `sine_1k_60s.wav` that live latency tests require; that file exists in `target/audiotest/` but has no generator in the tracked tree.
- `scripts/audiotest/run_matrix.ps1`: renders a pitch × tempo matrix for sine, click train, real clip, and a Tape sanity pair through `--render`, then calls `analyze_wav.py`; fails on render/analyze failure (`run_matrix.ps1:1-95`).
- `scripts/audiotest/analyze_wav.py`: measures duration ratio vs `in_dur/tempo`, dominant frequency/cents, THD+N around the fundamental cluster, spurious peaks > −60 dBFS, discontinuity outliers, RMS, and click-train smear/echo count (`analyze_wav.py:1-206`).
- `--latency-probe` is a separate diagnostic: loads the startup/default track, waits 4 s, sends pitch +5, prints buffered-ahead and position every 0.5 s, seeks 30 s, sends pitch +6/tempo 1.25, then exits (`main.rs:9194-9265`). It does not measure post-callback audio content.

## 12. Build, dependency, and license implications

### 12.1 Build

- Workspace has `crates/soundapp` and `crates/soundapp-setup`; crate version `0.2.10`; Rust deps are `nui`, `nui-shell`, `soundapp-setup`, `winit 0.30`, `cpal 0.18`, `rtrb 0.4` (`Cargo.toml:1-18`; `crates/soundapp/Cargo.toml:1-20`). No Rubber Band Rust crate is present.
- `build.rs` generates a batch file run through MSVC `vcvars64.bat`/`cl.exe`:
  - compiles `src/ffmpeg_bridge.cpp` with `/std:c++17 /O2 /MD`;
  - compiles 22 Rubber Band upstream `.cpp` files plus `vendor/rubberband/shim.cpp` with `/D_WIN32 /DNOMINMAX /D_USE_MATH_DEFINES /DUSE_BUILTIN_FFT /DUSE_BQRESAMPLER /DLACK_SINCOS`;
  - archives all into `ffmpeg_bridge.lib` (`build.rs:29-75`, `299-364`).
- Default FFmpeg include/lib/bin paths point at the reference tree; local builds override them via `SOUNDAPP_FFMPEG_INCLUDE/LIB/BIN` from pinned `.deps/release/ffmpeg` (`build.rs:15-17`; `scripts/local-env.ps1:1-25`). `scripts/prepare-ci-deps.ps1` downloads pinned `soundapp-r-deps-v1.zip` with SHA-256 check (`prepare-ci-deps.ps1:1-22`).
- Build stages FFmpeg runtime DLLs (`avformat-62`, `avcodec-62`, `avutil-60`, `swresample-6`, `avfilter-11`, `avdevice-62`, `swscale-9`) and FluidSynth DLLs (`libfluidsynth-3`, `sndfile`) next to every built binary and test harness (`build.rs:203-219`, `405-438`).
- libopenmpt 0.8.9 and Rubber Band are statically archived into the executable; FluidSynth is dynamically linked via vendored import lib/DLL (`build.rs:385-405`; `scripts/make-dist.ps1:17`, `95-101`).
- Release profile is `opt-level = 3`, LTO, one codegen unit, stripped (`Cargo.toml:14-18`). FFmpeg decoder opens with `thread_count = 1` (`ffmpeg_bridge.cpp:80-84`); libopenmpt/FluidSynth are single-instance engines in this configuration (`docs/handover_2026-11-08.md:71-79`).

### 12.2 Licenses

- **Rubber Band Library v4.0.0**: GPL-2.0-or-later or commercial license from Particular Programs Ltd (`vendor/rubberband/COPYING`; `LICENSE-shim.md:8-14`). Linking it statically into `soundapp_r` makes the combined work GPL-2.0-or-later unless a commercial license is obtained (`LICENSE-shim.md:11-14`). `make-dist.ps1` ships `Rubber-Band-COPYING-GPL-2.0.txt`, `LICENSE-shim.md`, and a NOTICES entry stating combined works must comply and project licensing remains undecided (`scripts/make-dist.ps1:95-125`). No repository-root project LICENSE was found during this inspection.
- **FFmpeg runtime**: current pinned `.deps/release/ffmpeg` DLL names match the FFmpeg 62/60/11/9 set (`build.rs:203-211`). The extracted bundle directory is `ffmpeg-N-128100-gceb466cbcd-win64-gpl-shared` and its `LICENSE.txt` is GPLv3, while `make-dist.ps1` NOTICES and header comment describe the DLLs as LGPL-2.1-or-later (`scripts/make-dist.ps1:8-10`, `104-108`; `.deps/ffmpeg-extract/.../LICENSE.txt:1-4`). This is a documentation inconsistency that needs resolution before distribution.
- **FluidSynth 2.6.1**: vendored official prebuilt x64 DLL, LGPL-2.1, dynamically linked without source modification (`vendor/fluidsynth/README.md:1-16`).
- **libopenmpt 0.8.9**: BSD-3-Clause, statically linked (`vendor/libopenmpt/LICENSE:1-12`; `vendor/libopenmpt/README.md`).
- **ffmpeg-napi-interface decoder**: MIT (`vendor/ffmpeg-decoder/LICENSE`, packaged by `make-dist.ps1:100`).
- **Signalsmith Stretch** (removed): MIT upstream license; no Signalsmith source remains in the current build. See `02-codebases.md` §4 for the inspected upstream revision and license permalink.

## 13. Behavioral contract any replacement stage inherits

These are the interfaces, semantics, and gates the current callers/tests rely on. They are stated as current requirements, not as an architecture recommendation.

### 13.1 Interface and streaming shape

- The audible stage is reached through `PitchStage: Send` with `process(&[f32], &mut Vec<f32>)`, `set_pitch(semitones)`, `set_tempo(ratio)`, `set_formant(bool)`, `reset()`, `latency_frames(tempo) -> usize`, `drain(&mut Vec<f32>)` (`audio.rs:1487-1503`). `PitchChain` dispatches among Pass / Tape / R3 and is shared by live and offline paths (`audio.rs:1410-1478`).
- Input and output are interleaved stereo `f32`; lengths are sample counts (`out.len()/2` frames). `process` may be called with arbitrary positive frame counts up to 2048 live and 8192 offline, may internally buffer, and must append output to `out` without relying on a fixed block size (`audio.rs:1294-1348`, `2164-2248`, `2846-2945`).
- Output must be real-time-safe enough to run on the dedicated stretcher thread without blocking the cpal callback; the callback must remain copy/fade/volume only (`audio.rs:748-893`, `2151-2162`).
- `latency_frames(tempo)` must report media frames currently held but not yet emitted, in the same units used by `frames_played = base + media_consumed - latency_media - pending*eff` (`audio.rs:1260-1264`, `1369-1371`, `2284-2294`). This correction is display-only; it does not alter audio alignment.
- Fixed stereo is assumed throughout: R3 is constructed with 2 channels, Tape is stereo interleaved, and the stretcher pops 2 samples/frame. A replacement that accepts a different channel count would also require pipeline changes outside the stage; the current contract is stereo only (`audio.rs:1188`, `1322-1348`, `2232-2246`).
- No dependence on FFmpeg decode-side filter graph is acceptable for live parameter changes; the current path deliberately never calls `sa_ffmpeg_set_*` (`audio.rs:74-89`; `docs/development_plan.md:175`).

### 13.2 Parameter mapping

- Pitch: semitone offset `s` maps to frequency ratio `2^(s/12)`; live/UI stage accepts `-12..=12` whole semitones (`audio.rs:1238-1242`, `1351-1354`).
- Tempo: `tempo_ratio` is speed multiplier; R3 time ratio = `1/tempo_ratio`; accepted stage range `0.5..=2.0` (UI reachable range 0.50..1.50) (`audio.rs:1244-1249`; `main.rs:111-113`).
- Formant preservation: boolean toggles R3's `OptionFormantPreserved` vs `OptionFormantShifted`; default shifted; formant changes must not restart the track (`audio.rs:1238-1252`, `1447-1451`).
- Tape: coupled resample step `tempo_ratio * 2^(pitch/12)` media frames per output frame; UI maps Tape semitones into `tempo_ratio` with pitch zero, offline can specify both; HQ uses Lanczos-4 8-tap, non-HQ uses Catmull-Rom cubic (`audio.rs:1315-1348`, `main.rs:167-186`, `9145-9162`).
- Mid-stream parameter changes must take effect at the next chunk boundary without a source-ring flush, fade, or reload; output returned after the change must correspond to the new parameter set (`audio.rs:2151-2162`, `2191-2247`; tests `3430-3744`, `3897-4045`).

### 13.3 State transitions and failure modes

- `reset()` must discard all buffered/spectral/interpolation state; after seek/load flush the next output must be from the new source position, with no previous-stage tail (`audio.rs:2210-2225`).
- Entering Tape or R3 from another stage resets that stage; Pass is a zero-state bypass for PitchTime neutral parameters (`audio.rs:1410-1464`; `StageKind::of` at `1391-1403`). Switching Tape ↔ PitchTime must not double-apply the old mode; the 2026-10-24 Tape fix and test check exactly that (`audio.rs:125-131`, `4016-4045`).
- Native tracker/MIDI sources must remain raw Passthrough; shared audio params must not alter them, and returning to FFmpeg must restore the stored requested shared params (`audio.rs:249-259`, `1521-1533`, `1796-1814`; tests `4055-4099`, `4196-4312`, `4406-4503`).
- EOF must be drained completely and exactly once per source run: `drain` emits the remaining tail, then stays idle until `reset()`. `stage_eof` is armed only after carry empties; the callback latches `track_ended` only when the output ring is dry (`audio.rs:1267-1278`, `2253-2265`, `792-824`; tests `3157-3181`, `3183-3289`).
- `Seek`/`Load` flush must be served by both callback (`flush_ack`) and stretcher (`stage_ack`); current code waits at most 30 ms without error escalation (`audio.rs:1571-1582`, `774-780`, `2210-2225`).
- Loop mode: FFmpeg rewinds decoder-side with silence trim/seam crossfade; tracker/MIDI loop engine-side; the callback does not latch track-ended when loop is on (`audio.rs:1938-2070`, `804-811`).
- Unity PitchTime is a true bypass: no stage latency, no level change, and output must remain finite (`audio.rs:1394-1408`, test `3120-3155`).

### 13.4 Quality and performance gates in the current tree

- `r3_stage_pitch_quality_gate`: finite output; RMS > −16 dBFS; energy at +5 st target > 0.12; residual at original pitch < 0.005 (`audio.rs:2970-3058`).
- Neutral unity length: output frames within 16,384 of input frames (`audio.rs:3120-3155`).
- Drain one-shot until reset (`audio.rs:3157-3181`); active-engine EOF reaches `stage_eof` (`audio.rs:3183-3289`).
- Real-output latency gates: activation/retune < 400 ms for PitchTime real pipeline and Tape; matrix events < 500 ms; native MIDI/tracker < 500 ms (`audio.rs:3430-3609`, `3616-3744`, `3750-3894`, `3897-4045`, `5001-5085`).
- Native source ring must settle near the 100 ms high-water mark and refill after drain (`audio.rs:4954-4998`).
- Offline native renders must ignore shared Tape params and preserve native timeline/BPM behavior (`audio.rs:4196-4312`, `4406-4503`).
- Existing project acceptance is listening-based: Signalsmith was rejected on music listening despite better sine metrics; the docs call hearing the acceptance check (`docs/handover_2026-10-24.md:24-31`). No bit-exact R3 output baseline is asserted.

### 13.5 Build/runtime constraints

- Current implementation is statically archived C++ source built by `build.rs` with MSVC C++17; there is no Rust crate binding and no extra runtime DLL for Rubber Band (`build.rs:29-75`, `299-364`; `make-dist.ps1:17`).
- An alternative that changes the license footprint must account for the current GPL-2.0-or-later/commercial Rubber Band obligation and the existing static link (`LICENSE-shim.md:8-14`; `make-dist.ps1:95-125`).
- Stage work must remain off the cpal callback and must not introduce per-frame UI-thread work; current playback CPU budget is observed at ~4.7% of one core overall (`docs/handover_2026-11-08.md:49-79`).

## 14. Missing measurements and unresolved unknowns

1. **No fresh 2026-12-19 audio measurement run.** Quality and latency figures above are from October development-plan/handover records and `target/audiotest/` artifacts whose paths/date (2026-10-24) predate later audio fixes. A current run of the full `run_matrix.ps1` and all real-device latency tests would confirm the numbers still hold.
2. **`--latency-probe` is not an audible-latency probe.** It prints buffered processed audio and position only (`main.rs:9194-9265`), and its old 85 ms claim was already shown to miss the Tape bug (`docs/handover_2026-10-24.md:39-41`). There is no harness that captures the true speaker output for arbitrary CLI parameter changes without the test-only DspTap flow.
3. **R3 option tradeoffs unmeasured.** No measurements exist for `OptionPitchHighConsistency` (not set), `OptionWindowShort`, R2 vs R3 CPU/quality, or `OptionChannelsApart` vs `OptionChannelsTogether` on this pipeline. The code uses defaults plus the three bits in §2.2; `OptionPitchHighConsistency` is documented upstream for dynamic pitch but untested here (`RubberBandStretcher.h:341-357`).
4. **Formant preservation has no numeric gate.** A/B WAVs exist only as `ab_rb3_*_formant-ON/off`; no retained THD/smear/level table or objective check covers true formant preservation. The quality gate explicitly excludes formant-preserved mode.
5. **No click/zipper amplitude metric for live changes.** Real-output tests detect frequency transitions and absence of dropout windows, not transient amplitude at the slider step (`audio.rs:3430-3609`, `3750-3944`). No test sweeps tempo/pitch continuously at UI frame rate for clicks.
6. **No coverage for non-stereo / non-F32 / non-48 kHz output devices.** The callback closure is `f32` (`audio.rs:763`), the stretcher assumes two samples/frame (`audio.rs:2232-2246`), Rubber Band is constructed stereo at the device rate, and recorded measurements are 48 kHz stereo. Behavior on mono, >2 channels, non-F32 default formats, and rates outside 44.1/48 kHz (or Rubber Band's 8–192 k window) is unknown.
7. **Exact start-of-track behavior with R3 RT mode is unmeasured.** No start pad/trim is applied (`audio.rs:1162-1165`); the onset "swoosh"/attenuation described by the library is accepted by design but has no onset distortion metric. Unity length tolerance is wide (16,384 frames; `audio.rs:3148-3151`).
8. **R3 start-delay/position-correction accuracy unknown.** `latency_frames` multiplies output-domain `getStartDelay()` by tempo (`audio.rs:1260-1264`); no test compares the displayed `frames_played` against an independent source-position ground truth under live ratio changes.
9. **Seek precision is codec-dependent and untested for exact sample offset.** FFmpeg uses `AVSEEK_FLAG_BACKWARD` without a post-seek sample trim (`decoder.cpp:195-231`), and the Rust seek path ignores the boolean return (`audio.rs:1832-1834`). No test asserts sample-accurate landing or behavior on seek failure.
10. **Flush timeout edge is unmeasured.** `wait_flush_ack` silently proceeds after 30 ms (`audio.rs:1571-1582`); there is no test of a slow/blocked callback or stale-ring behavior after timeout, and no error surfaced to UI if seek/open races.
11. **Dormant FFmpeg filter graph path has no live integration test.** `sa_ffmpeg_set_pitch_semitones`/`set_tempo`/`set_formant` are only bridge exports (`ffmpeg_bridge.cpp:110-132`); no Rust caller exists and no test exercises a non-neutral decode-side filter graph. Its `seek()` does not flush an active graph (`decoder.cpp:195-231`), and `g_formant_preserve` is process-global (`ffmpeg_bridge.cpp:23-28`), both unexercised in the current path.
12. **Signalsmith evidence is not retained.** Only the qualitative "better sine metrics, significantly worse on music" finding is documented; exact version, configuration, track list, metric values, and A/B files are absent.
13. **`sine_1k_60s.wav` has no tracked generator.** Live latency tests require it and panic if missing (`audio.rs:3619-3624`, `3753-3758`, `3900-3905`), but `gen_signals.py` only writes 10 s signals (`gen_signals.py:6-10`, `26-38`). Reproducing the latency suite from a clean target directory currently needs an untracked extra step.
14. **No measurement of memory/allocation behavior of R3 R3 live stage.** Comments state non-trivial compute/heap use (`audio.rs:2151-2155`) and handover flags slower-hardware underrun watch item (`docs/handover_2026-11-08.md:71-79`), but no allocation count or RSS measurement is recorded.
15. **License documentation conflict.** FFmpeg pinned bundle is named `win64-gpl-shared` with GPLv3 `LICENSE.txt`, while `make-dist.ps1` notice says LGPL-2.1-or-later (`make-dist.ps1:8-10`, `104-108`; `.deps/ffmpeg-extract/.../LICENSE.txt:1-4`). Project-level licensing is still undecided per `make-dist.ps1:118-122` and `docs/handover_2026-10-24.md:107-109`.
16. **Stale comments/docs to account for when reading this state.** `audio.rs:1-22` still describes MIDI as parked and the downstream chain as universal; `audio.rs:655-680` has stale "tape step applied" / "decode/render → tape resample" comments; `README.md:11` describes 8-tap Lanczos as if it were the decode path; `docs/development_plan.md:174-175` advertises PitchTime tempo `0.5..2.0x` while the UI caps at 1.5. The code paths and tests above are the current behavior.

## 15. Files inspected

Primary code:
- `crates/soundapp/src/audio.rs`
- `crates/soundapp/src/ffmpeg_bridge.cpp`
- `crates/soundapp/vendor/ffmpeg-decoder/decoder.cpp`, `decoder.h`
- `crates/soundapp/vendor/rubberband/shim.cpp`, `LICENSE-shim.md`, `rubberband/RubberBandStretcher.h`, `src/RubberBandStretcher.cpp`, `src/finer/R3Stretcher.cpp`, `COPYING`, `meson.build`
- `crates/soundapp/src/main.rs`
- `crates/soundapp/src/config.rs`
- `crates/soundapp/src/tracker.rs`
- `crates/soundapp/src/midi.rs`
- `crates/soundapp/src/mixer.rs`
- `crates/soundapp/build.rs`, `crates/soundapp/Cargo.toml`
- `Cargo.toml`

Scripts and annotations:
- `scripts/audiotest/gen_signals.py`, `analyze_wav.py`, `run_matrix.ps1`
- `scripts/build-local.ps1`, `local-env.ps1`, `prepare-ci-deps.ps1`, `make-dist.ps1`

Docs and records:
- `Agents.md`
- `docs/handover_2026-10-24.md`
- `docs/handover_2026-10-28.md` (§6 output-rate findings)
- `docs/handover_2026-11-02.md`
- `docs/handover_2026-11-08.md`
- `docs/handover_2026-11-10.md`
- `docs/development_plan.md`
- `docs/rust-rewrite-assessment.md`
- `target/audiotest/tape_result.txt`, `probe_out.txt`, `probe_live.txt`, `matrix_test_out.txt`, `matrix_run_rb.txt` (artifact inspection)
- Temporary Signalsmith Stretch source checkout (README inspection; removed after research).

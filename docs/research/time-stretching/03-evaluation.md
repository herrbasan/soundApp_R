# Evaluation of Audio Time-Scale Modification and Pitch Shifting — Knowledge Base

**Status:** Knowledge acquisition / reference research only. This document does **not** select an algorithm, does **not** define SoundApp requirements, and does **not** recommend an implementation. Every threshold or matrix below is reference knowledge; the status labels say whether it is standardized, empirically studied, emerging, or merely proposed.

**Compiled:** 2026-12-19
**Scope:** Rigorous evaluation of duration modification (time-scale modification, TSM) and pitch shifting of audio: listening tests, objective metrics, corpora, parameter matrices, edge cases, dynamic parameter changes, seek/reset behavior, streaming latency, CPU/memory benchmarking, and comparison against Rubber Band R2/R3 and other baselines.
**Primary sources:** 65 numbered sources at the end; every factual claim that could be checked is tied to a source. Where a claim is an inference, a synthesis, or a proposed test design, it is labelled as such.

---

## Evidence labels used in this document

| Label | Meaning |
|---|---|
| **[STD]** | A published ITU / EBU recommendation or standard document. Note that applicability still has to be checked — a codec standard is not automatically a TSM standard. |
| **[STUDY]** | Peer-reviewed or preprint empirical study with a described method and data. Results are specific to the corpus, algorithm versions, and listener pool of that study. |
| **[EMERGING]** | Recent work (preprint or new standard revision) with limited independent replication. Useful as methodological evidence, not settled practice. |
| **[MEASURED]** | A concrete number or behaviour reported by a library's own documentation or author benchmark. Author-reported; not independent validation. |
| **[PROPOSED]** | A test design, diagnostic, or threshold created for this knowledge base (or suggested by a review). Not validated as a standard. |
| **[WITHDRAWN]** | A standard that is no longer in force. |

---

## 0. Executive summary (what is actually established)

1. **Formal listening tests are the ground truth for TSM/pitch-shift quality.** There is still no validated objective metric that reliably substitutes for them; even the best published TSM-specific predictor is calibrated to one dataset and one constant-ratio, mono, 44.1 kHz regime [S21][S22][S24][S25].
2. **MUSHRA (ITU-R BS.1534-3)** is the main standardized method for intermediate-quality audio systems [S1]. **ITU-R BS.1116-3** (triple-stimulus with hidden reference) is for small impairments [S2]; **ABX** measures audibility of a difference, not preference or quality [S16].
3. **MUSHRA scores are relative, not absolute.** Stimulus spacing / range-equalising bias can shift scores by up to ~22% of the scale [S14]. Reference-matching bias and judgment ambiguity are documented on large speech-test datasets [S13]. MUSHRA-1S and variants are proposed mitigations [S12][S13].
4. **Standard PEAQ and PEMO-Q are full-reference, time-aligned codec quality models.** They cannot be applied raw to time-scaled audio because the reference and test no longer share a time base [S4][S22][S32]. Alignment plus retraining produced a research predictor (PCC ≈ 0.865, RMSE ≈ 0.487 on its own dataset) [S22], but it is not a standard and is untested for stereo, dynamic ratios, pitch-only use, or seek/reset.
5. **Classic TSM metrics are weak indicators.** SERSER and `D_M` correlated with listener MOS at only 0.37 and 0.16 in the dataset study [S21][S22]; the tonal/transient/noise energy regression likewise could not replace listening tests [S24].
6. **Rubber Band R2 and R3 are different engines.** R2 is the default in the API (`OptionEngineFaster = 0`) and in the `rubberband` CLI unless R3 is explicitly selected [S39][S42]. R3 typically sounds better but used roughly 3× the CPU of R2 in the author's 3.0-era benchmark [S44]. Defaults, version, backend, and options must be pinned for any fair comparison [S40][S43].
7. **Dynamic ratio/pitch changes, seek/reset, and streaming latency have no standardized TSM evaluation.** What exists is library documentation [S39][S40], one recent real-time/variable-rate study [S26], and the standard's general guidance. Test protocols for these areas in this document are **[PROPOSED]**.
8. **There is no single standard TSM benchmark.** The largest public labelled TSM dataset is the Roberts & Paliwal dataset (JASA 2020; 42,529 ratings) [S21][S23], but it is mono, 44.1 kHz, 16-bit, constant-ratio, and its source excerpts average ~3.7 s. Other corpora (MUSDB18, MTG-Jamendo, FMA, MAESTRO, LibriSpeech, VCTK, FSD50K, EBU SQAM, ITU-T P.501) are building blocks, not a ready-made TSM benchmark [S17][S50]–[S58].

---

## 1. Conventions, terminology, and ratio semantics

Ratio confusion is the single easiest way to produce a misleading TSM evaluation. Always state the direction and verify it by measuring output duration and pitch.

Let:

- **`α` = duration factor = `T_out / T_in`.** `α > 1` means the audio gets **longer** (slower); `α < 1` means **shorter** (faster).
- **`β` = speed factor = `T_in / T_out = 1/α`.** `β > 1` means **faster**; `β < 1` means **slower**.
- **`r_p` = pitch factor = `f_out / f_in`.** In semitones, `s = 12·log2(r_p)`; `r_p = 2^(s/12)`.

The TSM dataset paper uses exactly this convention: `β = 1/α` is playback speed and `α` is the change in signal duration [S21].

| Tool / API | Parameter | Semantics | Equivalent |
|---|---|---|---|
| Rubber Band CLI | `--time X` | Stretch to **X times original duration** | `α = X` [S42] |
| Rubber Band CLI | `--tempo X` | Change tempo by multiple X | `β = X`, same as `--time 1/X` [S42] |
| Rubber Band CLI | `--pitch X` | Raise pitch by X semitones | `s = X` [S42] |
| Rubber Band CLI | `--frequency X` | Change frequency by multiplier X | `r_p = X` [S42] |
| Rubber Band API | `setTimeRatio(X)` | Time ratio; matches `--time` semantics | `α = X` [S39][S42] |
| Rubber Band API | `setPitchScale(X)` | Pitch scaling ratio | `r_p = X` [S39] |
| librosa | `time_stretch(y, rate=X)` | If `rate > 1`, signal is **sped up**; output length ≈ `round(n/rate)` | `β = X` [S48] |
| SoundTouch | `tempo` | Tempo multiplier; 1.0 = normal, 2.0 = double tempo (shorter) | `β = X` [S46] |
| SoundTouch | `rate` | Playback rate (tempo + pitch together, vinyl-style) | changes both [S46] |
| SoundTouch | `pitch` | Pitch multiplier keeping tempo | `r_p = X` [S46] |
| TSM dataset / Roberts | `β` | Playback speed | `β = 1/α` [S21] |

Other terms:

- **Time-stretch only:** change duration, preserve local pitch/timbre.
- **Pitch shift only:** change pitch, preserve duration. In Rubber Band (R2 technical notes) this is implemented as resampling plus a compensating time stretch [S41]; the same general technique (time-scale, then resample, or resample then inverse-time-scale) is standard [S29][S42].
- **Identity / transparent point:** `α = 1`, `r_p = 1`. A unity setting is a useful control: output should equal input (or be documented as non-bit-exact because of internal buffering/resampling) and must not switch engines/artefact modes unexpectedly.
- **Reference expectation:** There is no unique "ideal" stretched waveform. The TSM dataset paper argues ideal TSM is content-dependent — e.g. a pianist cannot physically lengthen a note decay, so "ideal" stretched piano may preserve decay and shift note onsets, while a violin sustain should be extended [S21]. Moliner et al. likewise note there is no ideal reference signal and the task is shaped by listener expectations [S25].
- **Artefact vocabulary** used below: *phasiness*, *reverberation / loss of presence*, *transient smearing*, *transient doubling* (slowing) / *transient skipping* (speeding), *musical/metallic noise*, *roughness*, *buzziness*, *formant/timbre shift*, *stereo image shift*, *click/boundary artefact*, *pitch/duration error* [S18][S21][S25].

---

## 2. What is being evaluated

### 2.1 Perceptual dimensions and known failure modes

The review literature identifies these recurring artefacts [S18][S21][S25][S27][S31]:

| Dimension | Observable / cause (per literature) | Typical material that exposes it |
|---|---|---|
| Phase coherence / phasiness | Loss of vertical phase coherence in STFT-based methods; perceived as reverberation, loss of definition, "smearing"; phase-locking, phase-gradient integration, and phase reset at transients are responses [S18][S27][S31] | Sustained chords, dense polyphony, noise-like textures, reverberant recordings |
| Transient preservation | Phase-vocoder transient smearing; time-domain transient doubling when slowing or skipping when speeding; HPSS/transient-detection/hybrid methods target this [S18][S19][S21][S25] | Drums, piano, plucked strings, speech plosives |
| Tonal / harmonic fidelity | Pitch stability, vibrato, harmonic relationships; phase-vocoder methods handle complex harmonics but can add roughness/metallic noise when phase-locking goes wrong [S18][S21] | Polyphonic music, choir, sustained instruments, vibrato |
| Noise / stochastic texture | Sines-only STFT models periodicise noise bins, producing musical/metallic noise; noise-aware methods (e.g. Noise Morphing) explicitly address this [S21][S25] | Breath, bow/pluck noise, ambience, rain, synthetic noise |
| Timbre / formant | Pitch shifting via pure resampling moves formants ("chipmunk" effect); formant-preserving options exist; formant envelope fidelity is distinct from pitch accuracy [S40][S42][S49] | Vocals, speech, acoustic instruments |
| Stereo / multichannel | Independent channel processing or mismatched transient detection destroys inter-channel phase; sound can move or collapse in mono [S28][S43] | Hard-panned transients, wide stereo, out-of-phase content, mono-sum playback |
| Temporal accuracy | Output duration, time-map accuracy, change-latency; usually easy to measure exactly, but rounding/blocking matters in real-time mode [S39][S40] | All material; dynamic ratio changes |
| Boundaries | Startup/tail padding, clicks at seek/reset, truncation, final drain [S39][S40] | Seek, loop, pause/resume, stream end |

### 2.2 Documented asymmetries and material dependence

The largest public TSM listening study gives several concrete result patterns; these are observations from that dataset, not universal laws [S21]:

- **Slowing is harder than speeding up.** For inverse ratios (e.g. `β = 0.5` vs `β = 2.0`), the slower version scored lower in quality. The dataset authors note this is more pronounced in their study than in earlier work.
- **Preference can reverse with ratio.** For `β < 1`, the plain phase vocoder was preferred over WSOLA; for `β > 1`, the ordering reversed. The authors hypothesise transient doubling (WSOLA when slowing) is more objectionable than phasiness/smearing (PV), while transient skipping (WSOLA when speeding) is less objectionable than PV artefacts.
- **Hardest and easiest source classes.** In music: files with uncorrelated high-frequency content rated poorly; clean, harmonically simple excerpts rated highly. In solo instruments: synth bass with low-frequency transients was worst; monophonic harmonic instruments such as ocarina were best. In voice: lowest-rated files were male voices; the highest were female and child voices.
- **Method quality is not uniform across source classes.** For example, WSOLA was preferred for voice at `β > 1`, while uTVS was preferred for music and solo instruments (excluding a known bug near `β ≈ 1`), with small average differences in many cases.
- **The corpus in that dataset was downmixed to mono** to avoid multi-channel handling as a confound [S21]. Its results therefore say nothing about stereo evaluation.

### 2.3 Evaluation hierarchy

1. **Formal listening tests** with controlled protocol, hidden reference(s), anchors, randomization, and documented statistics: the only validated ground truth for perceptual quality [S1][S2][S3][S21][S25][S26].
2. **Diagnostic in-domain measurements** (pitch accuracy, duration, loudness, stereo coherence, transient timing, clicks): useful to explain *why* something fails and to catch gross errors, but not validated as overall quality predictors [PROPOSED].
3. **Objective quality models** (PEAQ, PEMO-Q, ViSQOL, FAD, CDPAM, SERSER, `D_M`, TSM OMOQ): proxies only. If used, align them to a validated study; never treat them as pass/fail gates for TSM without independent validation [S21][S22][S24][S32].

---

## 3. Listening tests

### 3.1 MUSHRA — ITU-R BS.1534-3 (in force, 10/2015) [STD] [S1]

**What it is.** "Method for the subjective assessment of intermediate quality level of audio systems" [S1]. Listeners see/hear a known open reference and multiple stimuli (test systems, a hidden copy of the reference, and hidden anchors), can switch between them freely, and rate each on a continuous 0–100 quality scale. This simultaneous, reference-visible context is why MUSHRA is more sensitive to intermediate-quality differences than absolute-category rating.

**Standard structure (as documented in the recommendation and its professional summaries):**

- Up to **12 stimuli** in a test; **ideally 7** for lab-based tests (stated in MUSHRA-1S [S12]). Crowdsourced variants often use 5–6 to avoid fatigue [S12].
- One stimulus is the **hidden reference** (full-band original, unlabelled).
- One or more **anchors** bound the scale; the conventional low anchor is a **3.5 kHz low-pass-filtered** version of the reference (an optional mid anchor at 7 kHz is also used). These are bandwidth anchors, not TSM-artefact anchors.
- Quality labels on the 0–100 scale are typically Bad (20), Poor (40), Fair (60), Good (80), Excellent (100) [S13].
- Commonly cited post-screening rule (verify against the actual BS.1534-3 text before reliance): a listener who scores the hidden reference below 90 on more than 15% of items is excluded. A mid-anchor over-score rule is also commonly quoted.
- A common analysis normalisation rescales each listener so hidden reference = 100 and low anchor = 0; other normalisations (e.g. BS.1284-style z-score normalisation) are used too [S21].
- **Statistics:** Schneider, Liebetrau & Sporer argue that in MUSHRA each listener is implicitly both ranking and performing pairwise "better/worse" comparisons, so simple parametric analysis of scores alone may be inappropriate and rank/pairwise-aware statistics should be considered [S15]. Report medians, interquartile ranges, confidence intervals and effect sizes; do not report a bare mean [PROPOSED reporting practice].

**Documented MUSHRA biases and limits:**

- **Range equalisation / stimulus spacing bias.** Zielinski et al. (AES, 2007) showed experimentally that changing the distribution of stimuli shifts MUSHRA scores by up to **22% of the scale** — enough to move a stimulus across a 20-point verbal label [S14]. The scores are *relative to the set of stimuli and anchors in the session*, not absolute.
- **Reference-matching bias and judgment ambiguity.** Varadhan et al. (2024/2025; 246,000+ ratings across Hindi and Tamil TTS) identified that raters over-reward closeness to the reference and that vague guidelines cause inconsistent judgments [S13]. This matters strongly for pitch shifting and extreme time stretching, where a good output may deliberately differ from the reference's pitch/timing.
- **Context and anchor quality matter.** MUSHRA-1S results show that a higher-quality anchor changes sensitivity and absolute scores [S12]; changing the set of conditions between sessions can change scores [S12][S14].
- **Fatigue and session length.** Large-scale TTS work and the TSM dataset both cap session length to control fatigue; the TSM dataset capped sessions at about 20 minutes and reduced session file counts after piloting [S13][S21].

**Validated adaptations and variants:**

- **MUSHRA-1S** (Lechler & Balić, Cisco, arXiv 2025): one system at a time against a fixed anchor and reference. It closely matched standard MUSHRA in their speech-codec experiments, was better than ACR in the high-quality regime, and is designed for scalability and reduced range-equalising bias [S12]. It is a proposed/emerging variant, not an ITU standard.
- **MUSHRA-NMR / MUSHRA-DG** (Varadhan et al.): hide the identity of the reference ("no matching reference") and/or give a detailed scoring guideline with fine-grained criteria. Both reduced variance/bias in their TTS study [S13]. Again emerging, not standardized.
- **ACR / MOS** (ITU-T P.800, P.808) is the widely used alternative for speech, but is coarser, context-sensitive, and saturates at high quality; it is not equivalent to MUSHRA [S6][S7][S12].

**MUSHRA checklist for TSM/pitch-shift studies [PROPOSED, built from STD/STUDY guidance]:**

1. State the exact recommendation version, number of stimuli, anchors, scale labels, playback environment, headphones, training, randomisation, and whether replay/looping was allowed.
2. Include hidden reference and anchors; keep anchors identical across conditions and sessions.
3. Loudness-match stimuli (see §3.5).
4. Treat the anchor as a diagnostic of bandwidth, not of TSM artefacts; consider a TSM-specific anchor such as a fixed basic algorithm at the same ratio, and report that deviation from the conventional anchor.
5. For pitch-shifted material, decide explicitly whether the question is *quality of the transformation* or *similarity to the original reference*, and word the instructions accordingly [S13][S25].
6. Screen listeners and report screening outcomes; report per-item ratings, median/IQR, CIs, significance, and effect sizes.
7. Report the full stimulus set distribution because of range-equalisation bias [S14].

### 3.2 Small-impairment methods and ABX

- **ITU-R BS.1116-3 (in force, 02/2015)** — "Methods for the subjective assessment of small impairments in audio systems" [S2]. It uses a triple stimulus with hidden reference (commonly called ABC/HR): the listener has the known reference A and two stimuli B/C (one is the hidden reference, one is the impaired item), and rates impairment on a 5-level scale. It is designed for near-transparent codecs, not for large TSM artefacts; it is applicable only when the TSM variant is expected to be nearly transparent (e.g. unity ratio, or subtle real-time mode changes) [S2].
- **ABX** — the listener hears A and B (or is told which is which) and a sequence X, and must say whether X is A or B. It is a **discrimination** test: it tells you whether a difference is audible, not whether one system is preferable or better [S16].
  - **Statistics:** Boley & Lester (AES 127th, 2009) recommend signal-detection-theory analysis of ABX results to separate sensitivity from response bias, rather than simply reporting percentage correct [S16]. Report per-listener results and avoid pooling across listeners into a false sense of significance [S16].
  - With a simple forced-choice binomial model under the null of guessing (`p = 0.5`), small trial counts have low power: e.g. a one-sided exact binomial at `n = 20` needs **15/20** correct for `p < 0.05` (15/20 gives `p ≈ 0.0207`; 14/20 gives `p ≈ 0.0577`, not significant) [derived from the binomial distribution; PROPOSED reference calculation]. Using SDT avoids discarding trial-level structure but does not create sensitivity from too few trials [S16].
  - Practical use for TSM: ABX is suitable for "is this variant audibly different from that one?" (e.g. R3 short-window vs R3 normal, or a fast approximation vs exact), and for near-unity settings. It is not suitable for ranking several audible-but-different qualities [S16].

### 3.3 Speech-specific methods and recommendations

- **ITU-T P.800 (in force, 08/1996)** — methods for subjective determination of transmission quality; the familiar ACR (1–5 MOS), DCR, comparison, and category scales [S6].
- **ITU-T P.808 (06/2021)** — subjective evaluation of speech quality with a crowdsourcing approach; specifies qualification, gold questions, catch trials, and reliability checks [S7]. MUSHRA-1S used P.808-style ACR as its comparison arm, with two gold questions and two catch trials per 20 ratings [S12].
- **ITU-T P.501 (07/2026)** — test signals for telephony and other speech-based applications; includes electronic attachments of speech/noise test sequences [S9].
- **ITU-T P.835 (07/2026)** — subjective test methodology specifically for speech systems with noise suppression. It is **not a TSM standard**, and its SIG/BAK/OVL style ratings are not automatically appropriate for time-stretched speech; it is relevant only if a TSM evaluation is combined with noise processing or background-noise reproduction [S8].
- **Speech-specific dimensions:** quality/naturalness, intelligibility, speaker identity, prosody/cadence, and formant preservation are distinct. ACR/MOS captures an overall impression; intelligibility is better tested by word/sentence recall or objective intelligibility proxies; MUSHRA can target quality but reference-matching bias affects speech where "natural but different prosody" may be acceptable [S13][S21].
- The TSM dataset's voice results suggest material balancing must include male, female and child speakers, not just one speaker; its lowest-rated voice files were male voices and highest were female/child [S21].

### 3.4 Preference / win-rate protocols [EMERGING]

A 2026 real-time TSM paper used a pairwise protocol with three responses: **System A / Sounds the Same / Baseline**, with win rate

`win_rate = (N_A + 0.5·N_same) / (N_A + N_same + N_baseline)`

and a one-sample t-test against 0 on votes coded +1 / 0 / −1 [S26].

- The protocol is intuitive for "is the approximation indistinguishable from the exact system?" and for A/B variants.
- It is not an ITU standard; it combines preference and indistinguishability and needs careful instruction to avoid confusing "same" with "equally bad".
- Their study: 24 in-person participants, 1,114 ratings, same hardware/headphones, same physical environment, 15 s GTZAN excerpts, fixed random stretch factor in `[0.5, 2]` sampled log-uniformly [S26].

### 3.5 Practical listening-test controls

- **Loudness and level.** Randomised, level-matched listening is essential; level differences are a known confound. Measure programme loudness with **ITU-R BS.1770-5 (11/2023)** and true peak [S5]. For listening, gain-match each stimulus using measured loudness and report the gains; for objective analysis, keep the processing gain fixed unless level change is the object of study. Avoid clipping [S5].
- **Playback environment.** Headphones and quiet room; disclose device/environment. Remote vs lab: the TSM dataset found no reason to reject either modality — PCC was equivalent and RMSE equivalent only after widening the equivalence interval to ±8.14%; its design used paired reference/processed presentation [S21]. In-person control was explicitly used by Lubis et al. to hold hardware/headphones constant [S26].
- **Listeners.** MUSHRA/BS.1116 conventions expect trained listeners and a controlled listening room [S1][S2]; the TSM dataset found expert and non-expert listeners statistically equivalent for its reference-paired 1–5 rating task, likely because the task was explicitly reference-based [S21]. That equivalence result should not be assumed for free-form preference or for subtle pitch-shift judgements.
- **Training and familiarisation.** Give examples of artefacts before scoring, as the TSM dataset did [S21]; state what quality dimension is being rated.
- **Presentation.** Randomise stimulus order and labels; allow free replay (optionally require at least one full play of each); do not force a time limit; balance incomplete-block designs; randomise sessions.
- **Session length.** The TSM dataset used about 18 minutes of audio per session, later reduced to ~60 files in remote sessions, with break recommendations [S21]. Large TTS studies report listener fatigue as a major factor [S13].
- **Item length.** Short excerpts reduce fatigue and allow more conditions/ratings but can miss slow artefacts (drift, long-term phasiness, delayed transients); longer excerpts better expose dynamic ratio changes and loops. The TSM dataset used a mean of 3.7 s per source (SD 1.6 s) specifically to limit stretched duration across 5,280 files [S21]. Typical MUSHRA guidance and TSM evaluations use roughly 10–30 s excerpts [S1][S26]; select by pilot [PROPOSED].
- **Number of ratings/listeners.** No universal rule. In the TSM dataset, standard deviation converged at about **7 ratings per file** (min 7 enforced); 42,529 ratings came from 263 participants in 633 sessions [S21]. MUSHRA-1S saw mean-score stabilisation at ~6 responses/file, with ~15 responses/file desirable for tighter confidence intervals [S12]. A formal power analysis based on a pilot is preferable [PROPOSED].
- **Normalisation.** The TSM dataset used BS.1284 normalisation per session and removed 45 outlier sessions (4.94% of ratings) using RMSE/PCC > 3 scaled MAD from the median; after normalisation mean session RMSE/PCC improved from 0.771/0.791 to 0.682/0.799 and inter-rater reliability (G(q,k)) from 0.871 to 0.909 [S21]. Report both raw and normalised results where possible.

### 3.6 Anchor choice for TSM specifically [PROPOSED]

The standard MUSHRA anchors (3.5 kHz and 7 kHz low-pass) bound the scale with spectral-bandwidth degradation. TSM artefacts are different: phasiness, transient smear, musical noise, stereo image collapse. Therefore:

- Keep the standard anchors if comparability with BS.1534-3 matters.
- Additionally or alternatively, use one or more **TSM anchors** that bracket the artefact space at the same ratio (e.g. a deliberately simple time-domain method and a deliberately plain phase vocoder). This is a deviation from the standard and must be declared [S1][S14].
- Check the anchor scores: if anchors are ordered wrongly or receive similar scores to test systems, the session has low discrimination [S14].
- Do not compare absolute MUSHRA scores across studies that used different anchors, condition sets, or instructions [S12][S14].

---

## 4. Objective metrics and what they miss

### 4.1 Why standard full-reference audio metrics do not transfer directly

- **Length mismatch.** TSM output has a different number of samples than the reference. Sample-by-sample difference metrics, and metrics built on frame-by-frame comparisons, are undefined or meaningless unless the signals are aligned first [S21][S22].
- **Time-warping is unknown or time-varying.** Even for constant ratio, the algorithm may shift local events (transients, anchor points), and for variable ratio the mapping is a curve, not a scalar. Roberts & Paliwal's OMOQ explicitly assumes a **constant** time-scale ratio and tested six alignment approaches; the best was interpolating the reference magnitude spectrum to the test length, which still necessarily smears time-localised features [S22].
- **No ideal reference in perception.** The TSM goal is perceptual plausibility, not waveform reproduction; two different, physically plausible results (e.g. extending a piano decay vs shifting note onsets) can both be defensible [S21][S25].
- **Reference-free metrics lose locality.** Distribution metrics (e.g. FAD) can compare a generated set to a reference distribution but cannot tell you that one transient at 3.2 s was smeared, or isolate a click at a seek boundary [S34].

### 4.2 TSM-specific and classic metrics

| Metric | What it measures | Evidence / limitation | Status |
|---|---|---|---|
| **SERSER** (Roucos & Wilgus, as reported in [S22]) | Signal-to-error ratio between successive STFT magnitude spectra of reference and test | In the TSM dataset, mean absolute correlation with MOS was **0.3707** across `β`; magnitude-only, ignores phase | [STUDY] weak [S22] |
| **`D_M`** (Laroche & Dolson synthesis consistency) | Difference between output magnitude and reconstructed magnitude | Mean absolute correlation with MOS **0.1574**; original authors themselves note it is not a clear indicator of phasiness [S21][S22][S27] | [STUDY] weak [S22] |
| **Tonal/transient/noise energy conservation** (Fierro & Välimäki) | Fuzzy time-frequency decomposition energy curves for tone/transient/noise components; linear regression to listening MOS | Regression using two stretch factors predicted better than one, but accuracy remained insufficient to replace listening tests [S24] | [STUDY] research; not validated general metric |
| **TSM OMOQ** (Roberts & Paliwal) | PEAQ Basic+Advanced features adapted for TSM + 9 TSM-specific features (including phase-progression "phasiness" features, bandwidth, SER) → fully connected network predicting normalised SMOS | Mean RMSE **0.487**, mean PCC **0.865** (equivalent to 98th / 82nd percentiles of subjective sessions); trained and evaluated on the dataset's constant-ratio, mono, 44.1 kHz files; assumes constant stretch; no outer validation reported; code public [S22][S63] | [STUDY]/[EMERGING] research predictor |

### 4.3 PEAQ — ITU-R BS.1387-2 (in force, 05/2023) [STD] [S4]

- **What it is:** "Method for objective measurements of perceived audio quality." It has a Basic model (FFT-based peripheral ear model, 11 model output variables, small neural network) and an Advanced model (filter-bank ear model, 5 MOVs), producing a Distortion Index / Objective Difference Grade (ODG) [S4][S22].
- **Validated domain:** codec-like impairments on time-aligned reference/test signals, historically at 48 kHz [S22]. The standard's 2001 edition had known errors/omissions later clarified by Kabal et al., and multiple implementations exist with conformance issues (reported in [S22]).
- **Why not directly applicable to TSM:** the test signal no longer aligns with the reference in time. The TSM dataset paper explicitly states direct application is not possible due to lost alignment; a modified PEAQ aligned by magnitude-spectrum interpolation gave correlations with MOS similar to SERSER/`D_M` (i.e. weak) until retrained, with 10% validation and final OMOQ results above [S22].
- **Use as reference knowledge:** PEAQ is a validated codec-quality standard, not a validated TSM-quality standard. Using its features as inputs to a TSM-trained model is a research method [S22], not a standard measurement.

### 4.4 PEMO-Q (Huber & Kollmeier, 2006) [STUDY] [S32]

- **What it is:** a model-based objective audio quality method built on a psychoacoustically validated peripheral auditory model (Dau et al.), expanding earlier speech-quality work; it computes a Perceptual Similarity Measure (PSM) from internal representations and maps it to an ODG-like scale [S32].
- **Reported performance:** on the authors' codec-type evaluation data, linear correlation between predicted and mean subjective ratings was **0.90**, versus **0.87** for advanced PEAQ [S32].
- **Applicability to TSM:** PEMO-Q is intrusive/full-reference and assumes a common time base between reference and test. No primary-source validation on time-scaled signals was found in this review; its internal modulation-domain comparison would require explicit time-base warping/alignment before it could even be computed, and any such adaptation would need independent validation against listening MOS. **Do not treat PEMO-Q as an applicable TSM metric without that validation.**
- **What it misses for TSM (by construction):** it was validated for codec-type distortions, not for time-varying stretch artefacts, transient relocation, stereo image changes, or dynamic parameter changes. Those are outside its validated scope.

### 4.5 Speech quality and intelligibility metrics

- **ITU-T P.863 (POLQA, 03/2018 + Amd. 2020)** is the in-force perceptual objective listening-quality prediction standard for speech [S11]. It is designed for speech transmission/codec distortions and includes alignment handling for some delay/time-scaling effects, but it outputs a speech-quality MOS estimate, not a general music/TSM quality score.
- **ITU-T P.862 (PESQ)** is **withdrawn/out of date** (deleted 5 January 2024; ITU page directs users to P.863) [S10]. It is still seen in research code and legacy toolchains; this should be noted whenever it appears in a comparison.
- **STOI** (Taal et al., 2011) predicts speech intelligibility from time-frequency envelopes [S36]. It is an intelligibility proxy for additive noise/processing, not a quality metric, and it is not validated for time-stretched music or pitch-shifted speech.
- **Speech metric caveats for TSM:** they require time alignment and clean reference speech; they say nothing about music, phasiness, transient smear, stereo, or formant naturalness; high intelligibility can coexist with poor quality (e.g. audible artefacts) [S36][S11].

### 4.6 Learned and distribution-based metrics

| Metric | Type | What it is / reported evidence | Relevance and limits for TSM |
|---|---|---|---|
| **ViSQOL / ViSQOLAudio v3** [S33] | Full-reference, learned/spectrogram patch similarity | Open-source C++ library, production-ready speech (ViSQOL) and audio/music (ViSQOLAudio); benchmarked against real-world data by Google teams; QoMEX 2020 | Full-reference and time-aligned; designed for codec-like distortions; not validated for TSM. Time alignment/time-warping is a prerequisite and may remove the very transient timing differences one wants to measure [S33][PROPOSED caveat]. |
| **Fréchet Audio Distance (FAD)** [S34] | Reference-free distribution distance | Adapts FID; validated on music-enhancement distortions; correlation with human perception **0.52**, vs SDR 0.39, cosine −0.15, magnitude L2 −0.01 | Corpus-level, requires an embedding model and reference distribution; can be sensitive to dataset/embedding choices and to distribution shift rather than local artefacts; not validated for TSM [S34]. |
| **CDPAM** [S35] | Learned full-reference perceptual audio metric | Contrastive/DPAM-based, trained on human triplet judgments; authors report correlation across nine varied datasets, mainly speech synthesis/enhancement perturbations | Domain mismatch to music/TSM; not validated for TSM; "correlates across datasets" is not the same as a TSM quality standard [S35]. |

### 4.7 What objective metrics still miss — summary

1. **Temporal structure and transient timing.** Aligning a reference to a stretched output either smears transients (spectral interpolation) or requires an explicit time map; metrics can be blind to pre-echo/doubling/skipping [S22].
2. **Phase-related artefacts.** Phasiness, reverberation and metallic noise are poorly captured by magnitude-only metrics; SER/D_M are weak indicators [S22][S27].
3. **Stereo/multichannel coherence.** A mono-downmixed objective score cannot detect image movement or mono-sum cancellation [S21][S28].
4. **Formant and timbre naturalness.** Pitch accuracy metrics do not distinguish formant-preserved from chipmunk-shifted output [S40][S42].
5. **Dynamic parameters.** Constant-ratio assumptions break for ramps, steps, and automation; change-latency and transition clicks are not measured by standard metrics [S22][S26][S40].
6. **Content dependence.** Correlations are computed across a corpus and a method set; a metric can rank algorithms in one dataset and invert elsewhere; the OMOQ was trained on the same dataset it is evaluated on, with no external validation reported [S22].
7. **No calibrated pass/fail.** There is no ITU objective grade for TSM quality; any numeric threshold is a research or project convention, not a standard [S4][S22][S24].

### 4.8 Diagnostic component measurements [PROPOSED unless noted]

These do not replace listening tests; they help localise faults and catch gross errors.

- **Duration / time-map accuracy:** compare actual output sample count to the commanded map (for constant ratio: `round(T_in / β)`; for streams: integrate the ratio curve). Report error in samples and ms.
- **Pitch accuracy:** estimate `f0` on steady tones/sweeps and voiced speech/singing; report median absolute cents error, octave-error rate, and time-varying `f0` error during pitch ramps. (No single validated threshold for complex music; see §14.)
- **Loudness and peak:** integrated loudness (BS.1770-5) and true peak before/after; level drift over time [S5].
- **Stereo metrics:** L/R correlation, inter-channel phase/level difference, mid/side energy ratio, mono-sum loss, and image movement over time; compare against reference.
- **Transient metrics:** onset-time error for annotated or detected onsets; attack slope/high-frequency energy smearing; spectral flux around onsets.
- **Formant metric:** distance between smoothed spectral envelopes or LPC envelopes of reference and pitch-shifted test, conditioned on the intended formant policy (preserved vs shifted).
- **Click/boundary metric:** peak discontinuity, high-frequency spectral flux, and short-window energy relative to local steady state around source boundaries, seeks, and dynamic changes.
- **Phase/diagnostic:** phase-coherence or phase-gradient deviation on aligned segments (research diagnostics; not a quality scalar) [S27][S31].

---

## 5. Test corpus design

### 5.1 What a corpus must cover

BS.1534-3 and BS.1284-2 expect **critical** programme material chosen to reveal differences, not an arbitrary playlist [S1][S3]. The EBU SQAM collection (EBU Tech 3253) exists specifically to provide recommended programme signals for subjective tests across impairments [S17]. ITU-T P.501 provides standardized speech and noise test signals [S9].

For TSM/pitch-shift evaluation, a corpus should be **stratified by content, difficulty, ratio, and channels** rather than selected by convenience.

**Content classes (music and general audio):**

1. **Percussive/drum-forward:** snare/bass drum/hi-hat patterns, breakbeats, complex mixed percussion, cymbals.
2. **Harmonic solo, sustained:** bowed strings, wind, voice-like sustained tones, organ; includes vibrato and steady sustains.
3. **Harmonic solo, plucked/struck:** piano, guitar, harp, mallet instruments (transient + decay).
4. **Polyphonic music:** classical/ensemble, rock/pop, jazz, electronic (include dense mixes, sparse mixes, distorted guitars, synth pads, bass-heavy tracks).
5. **Low-frequency with transients:** synth bass, kick + bass, pipe organ pedals, tuba.
6. **Noise-like / ambient / foley:** bow noise, breath, rain, applause, textures, unpitched percussion.
7. **Sound effects / impulses:** clicks, gunshots, door slams, glass, crisp transients.
8. **Edge material:** files with digital silence, fades, DC-offset or low-level tails, clipped/near-clipped material, mono-compatible and wide stereo.

**Speech classes:**

1. Male, female, and child speakers; multiple languages/accents if generality is claimed.
2. Careful/read speech and conversational/spontaneous speech.
3. Phonetic coverage: voiced/unvoiced contrasts, plosives (silence closure + burst), fricatives/sibilants, nasals, diphthongs, rapid speech and slow speech.
4. Singing vs spoken voice, if the application includes music with vocals.
5. Quiet and loud speaking levels; speech over background; breaths and pauses.

**Stereo classes:**

1. Dual-mono / mono-compatible programme.
2. Hard-panned transients (e.g. one channel only).
3. Correlated stereo music with central vocal and wide instruments.
4. Wide/out-of-phase synth or reverb; anti-phase test signal.
5. Mid/side constructed signals and stereo ambience.

**Synthetic and semantic test signals (diagnostics, not quality substitutes):**

- Unit impulses and click trains at multiple spacings (transient preservation/doubling/skipping), including impulses in one channel only.
- Sines at several frequencies (pitch/duration accuracy, harmonic distortion, modulation artefacts), including 1 kHz and low/high extremes.
- Sine sweeps/chirps (phase-vocoder behaviour across frequency, time-varying transients).
- Harmonic complexes with controlled vibrato, missing fundamental, and inharmonic overtones.
- White/pink noise, amplitude-modulated noise, noise bursts + silence (noise handling, musical noise).
- Known FM/AM signals and tones with onset/offset envelopes.
- Known MIDI-aligned material for pitch accuracy (e.g. MAESTRO piano with aligned MIDI) [S53].

### 5.2 Existing corpora and resources (with primary URLs)

| Resource | Content / scale | Useful for | Licence / access notes | Source |
|---|---|---|---|---|
| **TSM Dataset with Subjective Quality Labels** (Roberts & Paliwal, JASA 2020) | 88 training source files + 20 test/eval source files; 5,280 training files (6 methods × 10 ratios); 240 test files (3 methods × 4 ratios); 5,200-file evaluation set (20 ratios); 42,529 ratings; speech/solo instruments/music/sound effects; mono 44.1 kHz 16-bit; mean 3.7 s; ratios in training 0.3838–1.924, test 0.25–2, eval 0.22–2.2 | Only large public labelled TSM listening dataset; calibration/training of objective measures; reproducibility reference | CC BY 4.0; IEEE DataPort DOI 10.21227/ny9p-rv41 [S23]; paper DOI 10.1121/10.0001567 [S21]; code [S63] | [S21][S23] |
| **TSM Toolbox** (Driedger & Müller, DAFx 2014) | MATLAB implementations of OLA, WSOLA, PV, HPTSM etc. | Baseline algorithms and reference parameters | Author-hosted paper/PDF [S20] | [S20] |
| **PyTSMod** (ISMIR 2020 LBD) | Python implementations of OLA, WSOLA, PV, TD-PSOLA, HP-TSM | Python baseline generation | GitHub GPL-3.0 [S30] | [S30] |
| **EBU SQAM** (Tech 3253) | Recommended sound quality assessment material (single instruments, speech, orchestra, technical signals) | Standard subjective test material | EBU technical document; FLAC distribution via EBU QC [S17] | [S17] |
| **ITU-T P.501** | Standardised speech and noise test signals, including electronic attachment | Speech quality/subjective/objective tests | ITU-T recommendation (07/2026 in force) [S9] | [S9] |
| **MUSDB18** | 150 full-length music tracks (~10 h), stereo 44.1 kHz, with isolated drums/bass/vocals/other stems; 100 train/50 test | Polyphonic music, stem-specific evaluation, stereo | Academic-use access request; tracks from DSD100/MedleyDB/etc. [S50] | [S50] |
| **MTG-Jamendo** | Large music collection with metadata, scripts, baselines | Genre/style diversity, large-scale or subset selection | Repository Apache-2.0; track licences vary [S51] | [S51] |
| **FMA** | Free Music Archive dataset | Genre/duration diversity | Dataset code/README [S52] | [S52] |
| **MAESTRO v3** | ~200 h virtuosic piano performances with aligned MIDI (~3 ms), 44.1–48 kHz 16-bit stereo | Piano transients/harmonics; pitch/time alignment ground truth | Dataset page with licence/citation [S53] | [S53] |
| **LibriSpeech** | 1,000 h read English speech, 16 kHz | Speech corpus (resampling needed; not full-band) | CC BY 4.0 [S54] | [S54] |
| **VCTK (v0.92)** | 110 English speakers with accents; ~400 sentences each; 48 kHz (version dependent) | Multi-speaker speech, formant/speaker variety | University of Edinburgh DataShare DOI 10.7488/ds/2645 [S55] | [S55] |
| **TIMIT** | Read American English speech, multiple speakers | Classic phonetically labelled speech | LDC licence; catalogue page [S56] | [S56] |
| **Mozilla Common Voice** | Crowdsourced multilingual speech | Accent/language diversity | CC0 for dataset; site [S57] | [S57] |
| **FSD50K** | 51,197 Freesound clips, 200 classes | Sound effects, transients, noise-like content | CC licences per clip; Zenodo [S58] | [S58] |
| **GTZAN** | 10 genres × 100 clips × 30 s | Convenient music subset; used by e.g. [S26] for runtime/listening | Original 2002 dataset [S59]; **known faults**: 50 exact repetitions, 21 suspected recording repetitions, mislabels, distortions detected by Sturm [S60]. Use with knowledge of those faults or exclude problem tracks. | [S59][S60] |

### 5.3 Corpus design cautions

- **Mono downmix destroys stereo evidence.** The TSM dataset intentionally converted to mono, removing multi-channel handling as a confound [S21]. Any stereo claim needs a stereo corpus, including hard-panned and anti-phase items [S28].
- **Sample rate.** The TSM dataset is 44.1 kHz; LibriSpeech is 16 kHz. TSM/pitch algorithms often resample internally and Rubber Band is tuned for 44.1/48 kHz [S40]; mixing rates makes CPU and quality comparisons non-comparable. Evaluate at least 44.1 and 48 kHz if both are target formats.
- **Excerpt duration.** Short excerpts (3–5 s) can miss slow drift, long phasiness, and the tail of stretched decays; long excerpts increase fatigue and render time. A balanced design uses both short items for breadth and longer items for dynamic/seek tests [PROPOSED].
- **Loudness and clipping.** Normalising every source by peak changes the relative level of files; normalise by loudness for listening and keep analysis input unclipped [S5]. Record whether input is 16-bit PCM, 24-bit, or float; avoid conversion confounds.
- **Reference boundary choices.** Cutting before onsets/decays hides transient artefacts; cutting mid-note creates artificial discontinuities. Include items with clean starts, abrupt starts, fades, and silence gaps.
- **Dataset leakage and metric training.** If an objective metric is trained on the TSM dataset, evaluating it on the same dataset is in-sample (the OMOQ paper is explicit that it trains on the dataset and evaluates on held-out/subset data from it) [S22]; external validation on a different corpus is required before trusting it [PROPOSED].
- **Licensing and reproducibility.** Pin the exact subset (track IDs, start/end samples, checksums), document licences, and include the source licensing constraints for click/traffic audio.
- **GTZAN caution.** Its repetitions/mislabels make it unsuitable as a sole evidence base for genre- or content-general claims [S60]; its use in [S26] is as a convenient excerpt source for listening/runtime, not as a music-quality gold standard.
- **Statistical design.** Stratify sources across categories and ratios rather than letting one difficult file dominate. Use pilot variance to estimate items × listeners [PROPOSED]; report per-category results, not only pooled means (the TSM dataset shows category- and speaker-dependent effects [S21]).

---

## 6. Parameter ranges and concrete test matrices

All matrices in this section are **reference test designs** built from the literature and standards. They are not SoundApp acceptance criteria and not recommendations for a product. Their status is **[PROPOSED]** unless a cell is explicitly tied to a **[STD]**, **[STUDY]**, or **[MEASURED]** source.

### 6.1 Ratio ranges

| Range | Values (speed `β`; duration `α = 1/β`) | Evidence / rationale | Status |
|---|---|---|---|
| Typical musical use | `β ∈ {0.5, 0.67, 0.75, 0.9, 1.0, 1.1, 1.25, 1.5, 2.0}` (`α ∈ [0.5, 2.0]`) | Most formal TSM evaluations historically restricted to `0.5 ≤ β ≤ 2`; the TSM dataset test set uses bands within `0.25 ≤ β ≤ 2`; training values 0.3838–1.924 [S21] | [STUDY] coverage, [PROPOSED] exact grid |
| Extended range in labelled data | `β ∈ [0.22, 2.2]` (`α ∈ [0.4545, 4.545]`) | TSM evaluation set spans `0.22 < β < 2.2`, 20 ratios [S21][S22] | [STUDY] |
| Extreme stretching / DAW modes | `α` up to ~4 or 8; Rubber Band author benchmark included slowing to just under 1/3 speed and speeding to **8×** | [S44] | [MEASURED] benchmark range; [PROPOSED] grid |
| Near-unity / identity | `β ∈ {0.95, 0.99, 0.999, 1.0, 1.001, 1.01, 1.05}` | Exposes mode switching, resampler bypass, latency changes, and non-transparent unity handling; Rubber Band notes discontinuities when pitch-crossing 1.0 with a non-consistent pitch mode [S40][S44] | [PROPOSED] diagnostic |
| Direction pairs | Always test both `β` and `1/β` (e.g. `0.5` and `2.0`, `0.75` and `1.333`, `0.25` and `4.0`) | Quality is asymmetric: slower was rated lower than faster for inverse pairs; PV vs WSOLA preference reversed around 1.0 [S21] | [STUDY] + [PROPOSED] |

**Ratio conventions to record for every test:** which factor is stored (`α` or `β`), whether values are linear or log-spaced, exact values in floating point, and measured output duration. For listening, sample ratios on a **log scale** to balance perceptual distance (Lubis et al. sampled runtime/listening ratios log-uniformly on `[0.5, 2]` [S26]).

### 6.2 Pitch ranges

| Axis | Values | Rationale | Status |
|---|---|---|---|
| Pitch-only semitones | `{0, ±1, ±2, ±3, ±5, ±7, ±12, ±24}` | Covers small correction (±1–2 st), musical intervals (±3, ±5, ±7), octave (±12), extreme (±24); Rubber Band author benchmark swept pitch up and down to ±2 octaves [S44] | [PROPOSED] grid; [MEASURED] extremes |
| Pitch factors | `r_p = 2^(s/12)`; e.g. +12 st = 2.0, −12 st = 0.5 | Pitch accuracy should be reported in cents, not only semitones | [PROPOSED] |
| Pitch + time combined | `s ∈ {−7, 0, +7}` × `β ∈ {0.75, 1.0, 1.25}`; and `s ∈ {−12, +12}` × `β ∈ {0.5, 2.0}` | Pitch shift is often implemented as resample + stretch; interactions include stretching artefacts plus resampling artefacts; upward pitch costs more CPU under `OptionPitchHighConsistency` [S41][S44] | [PROPOSED] |
| Formant policy | Shifted (default resample) vs formant-preserved (`OptionFormantPreserved`, `setFormantScale`); voice and acoustic instruments | Formant preservation changes timbre perception; pitch accuracy alone misses it; Rubber Band docs recommend formant preservation for vocals/mixes [S39][S40][S42] | [PROPOSED] factor; [MEASURED] option exists |
| Duration invariance for pitch-only | Output length must equal input length (plus documented delay/block rounding) | A pitch shift that changes duration is a different operation; verify by measurement, not by option naming | [PROPOSED] sanity gate |
| Pitch accuracy reference | Measure `f0` in cents on steady tones and voiced segments; report median/p95 absolute error and octave-error rate | No standardized TSM pitch-quality threshold found; thresholds in §14 are reference only | [PROPOSED] |

**Pitch-shift-specific material:** sustained vowels (formant-rich), sibilant/plosive speech, singing with vibrato, solo acoustic instruments (oboe, violin, guitar), piano chords, synthetic harmonic complexes, and sine tones for accuracy. Include downward and upward shifts because implementations may resample before vs after time-stretch and CPU/artefacts are not symmetric [S41][S44].

### 6.3 Matrix M1 — Main listening quality matrix (MUSHRA-style) [PROPOSED]

| Factor | Levels | Notes |
|---|---|---|
| Content classes | 8: speech (male), speech (female), speech (child or second speaker), singing/voice, piano (percussive-harmonic), drum/percussive loop, polyphonic music, noise/ambience | Balanced; use at least 2–3 items per class across sessions; include at least one "difficult" item and one "easy" item per class [S21] |
| Ratio `β` | 4 per item-session, e.g. `{0.5, 0.75, 1.25, 1.5}` or `{0.25, 0.67, 1.5, 2.0}` | Each listening item is a fixed ratio; do not mix ratios within one MUSHRA item; use inverse pairs across the matrix [S21] |
| Systems | Up to 6 test systems per session + hidden reference + low anchor (+ optional mid anchor) = ≤ 9–10 stimuli | BS.1534-3: at most 12, ideally 7 [S1][S12] |
| Listeners | Pilot-powered; commonly ~15–20 valid listeners after screening | Recruitment should account for post-screening attrition [S1][S12] |
| Items per session | ~6–12 items; session ≤ 20 min of audio | Based on TSM dataset session design and MUSHRA practice [S13][S21] |
| Outputs | Per-item, per-system MUSHRA scores; median, IQR, 95% CI; rank and pairwise tests; anchor order check; hidden-reference screen result | Report pooled and per content class [S15] |

**Notes:** If standard low-pass anchors are used, also consider a TSM-specific anchor (same-ratio plain phase vocoder or WSOLA) as an additional declared condition [PROPOSED]. For pitch shifting, use instructions about transformation quality and consider a pairwise preference arm in addition to MUSHRA (§3.4), because reference-matching bias applies [S13][S25].

### 6.4 Matrix M2 — Pitch-shift listening matrix [PROPOSED]

| Factor | Levels | Notes |
|---|---|---|
| Content | Speech (male/female), singing, piano, guitar/strings, polyphonic mix, synthetic harmonic tone | Same corpus across all pitch levels |
| Pitch shift | `0, ±2, ±7, ±12` st; ±24 st only as stress | At 0 st, verify identity/transparency |
| Formant policy | Default/shifted vs formant-preserved (where available) | Voice is the critical case [S40][S42] |
| Time ratio | 1.0 for pitch-only; a second arm with `β = 0.5` or `2.0` combined | Detect interaction effects |
| Systems | Up to 6 systems + hidden reference + anchor | Hidden reference is pitch 0 and original duration |
| Outputs | MUSHRA/preference scores; diagnostic `f0` error (cents), duration error, formant-envelope distance, spectral artefacts | [PROPOSED] |

### 6.5 Matrix M3 — Diagnostic objective sweep (no listeners) [PROPOSED]

| Factor | Levels |
|---|---|
| Signals | Synthetic: impulses/click trains, sines (including 1 kHz), chirps, harmonic complexes, white/pink noise, AM noise, silence+gated tone; Natural: 8 content classes × 3 excerpts each |
| Ratio `β` | `{0.25, 0.5, 0.75, 0.9, 0.999, 1.0, 1.001, 1.1, 1.25, 1.5, 2.0, 4.0}` |
| Pitch shift | `{0, ±1, ±2, ±5, ±7, ±12}` st, at `β = 1.0` and at `0.5`/`2.0` |
| Channels | Mono; stereo correlated; stereo hard-panned; stereo anti-phase |
| Sample rate | 44.1 kHz and 48 kHz (plus 16 kHz for speech if relevant) |
| Measurements | Actual duration error; pitch error (cents); loudness change (LUFS) and true peak; onset timing error; spectral/phase diagnostics; L/R correlation and mono-sum loss; click energy; numerical range/NaN/Inf checks |

### 6.6 Matrix M4 — Artefact stress matrix [PROPOSED]

| Case | Stimulus construction | Exposure | Partly supported by |
|---|---|---|---|
| Transient smearing / doubling / skipping | Click trains with spacings from 20 ms to 1 s; drum loop; piano attacks; plosive consonants; low-frequency kick + bass | Phase vocoder vs time-domain behaviour; ratio both directions | [S18][S19][S21][S25][S45] |
| Stereo phase coherence | Hard-panned clicks and percussion; anti-phase tone; wide pad; mono-compatible mix | Independent vs linked channel processing; mono fold-down | [S28][S40][S43] |
| Formant / timbre | Vowels /a/, /i/, /u/; singing; oboe/violin; vowel-like synthetic formant filters | Pitch up/down with and without formant preservation | [S40][S42][S49] |
| Tonal / harmonic / polyphony | Major/minor chords; choir; dense mix; vibrato-laden voices/instruments; high-register melody | Phasiness, roughness, pitch drift | [S18][S27][S31] |
| Noise / stochastic | White/pink noise; breath; bow noise; rain/ambience; noise bursts with silence | Musical noise, roughness, noise modulation | [S21][S25] |
| Low-frequency transient | Synth bass with sharp attack; kick drum; low piano notes | Hardest solo-instrument class in the dataset study | [S21] |
| Uncorrelated high-frequency content | Cymbals, hiss, dense HF textures | Rated poorly in the dataset study | [S21] |
| Edges | Digital silence, fades, DC offset, near-full-scale peaks, clipped input | Gain handling, clicks, normalisation bugs | [S5][S42] |

### 6.7 Matrix M5 — Dynamic parameter changes [PROPOSED]

See §8 for full discussion. Factors:

| Factor | Levels |
|---|---|
| Mode | Offline pre-planned map (e.g. key-frame map) vs real-time streaming automation |
| Trajectory | Step (`0.5→1.0`, `1.0→2.0`, `2.0→0.5`); ramp (`0.5→2.0` over 0.5, 2, 10 s); sinusoid around 1.0 (`0.95↔1.05`); rapid toggle at block boundaries; pitch step/ramp (`0→+7→−7` st) |
| Timing of change | At a transient; in a sustained passage; in silence; at a block boundary vs mid-block |
| Material | Speech, piano, drums, sustained pad, sine sweep |
| Ratio/pitch options | Pitch consistency modes, formant policy, window/engine options |
| Measurements | Output length vs integral of ratio command; change latency vs commanded time; discontinuity/click energy at change; `f0` trajectory accuracy; listening pairwise preference or MUSHRA across trajectories |

### 6.8 Matrix M6 — Seek / reset / determinism [PROPOSED]

| Factor | Levels |
|---|---|
| Operation | Random seek during playback; seek while paused; reset then play from same or different offset; loop wrap; pause/resume; stop and restart |
| Position | Start, mid-transient, mid-sustain, near end, last sample |
| Mode | Offline file processing with random access vs real-time streaming with internal state |
| Measurements | Bit/sample equality of reset-run vs fresh-instance-run; boundary click (peak jump, HF spectral flux); first-N-ms error; seek latency; output length; option/ratio persistence; repeated-seek drift; memory stability |

See §9 for protocol details.

### 6.9 Matrix M7 — Streaming latency, CPU, memory [PROPOSED]

| Factor | Levels |
|---|---|
| Sample rate | 44.1, 48 kHz (plus 16 kHz for speech-only deployments) |
| Channels | 1, 2, multichannel if supported |
| Block size | 64, 128, 256, 512, 1024, 2048 frames |
| Ratio `β` | `{0.25, 0.5, 0.75, 1.0, 1.25, 2.0, 4.0, 8.0}` |
| Pitch shift | `{−24, −12, 0, +7, +12, +24}` st |
| Trajectory | Static vs dynamic (step/ramp from M5) |
| Warm-up | Cold first call, primed, steady state |
| Measurements | Input-to-output latency (samples/ms), startup delay, per-block time p50/p95/p99/max, deadline misses, sustained RTF, CPU time per output second, peak/steady RSS, allocation events, thread scaling |

### 6.10 Matrix M8 — Baseline comparison harness [PROPOSED]

| Field | Required record |
|---|---|
| System and version | Library name, exact version/commit, build flags, compiler, platform |
| Engine / quality mode | e.g. Rubber Band `OptionEngineFaster` vs `OptionEngineFiner`, window size, formant, transients, phase, channels, threading |
| Resampler / FFT backend | Built-in vs external (e.g. libsamplerate, SpeexDSP, FFTW, IPP, vDSP, SLEEF) [S40][S44] |
| Processing mode | Offline two-pass/study vs real-time stream; padding/delay compensation |
| Ratio/pitch semantics | Stored parameter names and measured duration/pitch to confirm the conversion |
| Latency | Reported and measured input-to-output delay |
| RTF / CPU | Median and p99 per block, normalized per output second, hardware details |
| Memory | Peak RSS, steady RSS, per-second state/lookup tables |
| Quality | Listening results (MUSHRA/preference) and diagnostic metrics |
| Corpus | Pinned item IDs, durations, sample rate, channels, loudness normalisation, checksums |

---

## 7. Evaluating specific artefact classes

### 7.1 Transients

**What fails:** phase-vocoder transient smearing (loss of temporal localisation); time-domain transient doubling when slowing or skipping when speeding; transient detection errors in hybrid methods; pre-echo from long windows or phase reset misplacement [S18][S19][S21][S25][S27][S31].

**Material and measurement:**

- Click trains with controlled gaps: timing error of each click's onset; count clicks (detect doubling/skipping); energy smearing before/after the click.
- Percussive loops and solo piano: onset-time error, attack sharpness (rise time, high-frequency energy at onset), spectral flux peak width.
- Speech plosives: closure-to-burst timing and burst spectral definition.
- Listening: short, paired excerpts around attacks; A/B or MUSHRA; explicitly instruct listeners to attend to attack crispness and rhythmic timing [PROPOSED].
- Reference evidence: HPSS improvement over WSOLA/IPL individually with formal listening evaluation [S19]; transient management was a core motivation for enhanced WSOLA [S64]; Noise Morphing's ablation showed transient decomposition matters on transient-heavy material [S25]; the TSM dataset notes transient-heavy files rated lower [S21].

### 7.2 Stereo and multichannel

**What fails:** independent per-channel time-scaling can desynchronise onsets and phases between channels; strongly panned transients can "move"; mono fold-down can cancel; a phase vocoder processing channels apart can lose inter-channel phase coherence [S28][S40].

**Evidence:**

- Ravelli, Sandler & Bello (DAFx 2005) documented that applying transient detection separately per channel or on strongly panned signals destroys inter-channel phase coherence, causing the sound to "move"; their proposed stereo recombination reduced measured inter-channel incoherence and removed the artefact in informal listening [S28].
- Rubber Band exposes `OptionChannelsApart` (default) vs `OptionChannelsTogether`; the 3.2 changelog states that R3 gained a new high-quality method for mono-compatible stereo output when `OptionChannelsTogether` is used, and recommends it where mono compatibility matters [S40][S43]. Integration notes recommend `OptionEngineFiner | OptionChannelsTogether` for quality when CPU allows [S40].
- The TSM dataset was downmixed to mono, so its results cannot support stereo claims [S21].

**Measurements [PROPOSED]:** per-channel duration equality; sample alignment drift between L/R; L/R correlation over time; inter-channel level/phase difference; mid/side energy ratio; mono-sum loss (especially around transients); image-movement metric on panned events; subjective listening in stereo and mono fold-down.

### 7.3 Formants and voice timbre

**What fails:** pitch shifting by resampling moves formant frequencies, producing the "chipmunk" effect; pitch-shifting methods may preserve formants or not; formant-preserving processing can itself introduce artefacts [S40][S42][S49].

**Evaluation practice:**

- Use sung and spoken vowels, voiced fricatives, and acoustic instruments with stable formant structure.
- Compare conditions: pitch shift with formant shifting (natural resample behaviour) vs formant preservation, where the algorithm offers a choice. Rubber Band: `OptionFormantPreserved` enables formant preservation during pitch shifting, and `setFormantScale` sets a vocal formant envelope scale separately; CLI `-F/--formant` [S39][S40][S42].
- Measurements: `f0` accuracy (cents); smoothed spectral-envelope distance between reference and output relative to the intended target (for formant-preserved, envelope should stay close to reference; for natural formant-shifted, it should track the pitch shift); vowel identity/listener naturalness; no standardized formant-preservation metric found [PROPOSED].
- Pitch-only tests must verify duration invariance; a pitch-shift test that also stretches time confounds formant evaluation [PROPOSED].
- Commercial tools such as zplane ELASTIQUE PRO advertise formant-preserved pitch shifting for monophonic and polyphonic material; such claims are vendor descriptions, not independent evaluations [S49].

### 7.4 Tonal, harmonic, and polyphonic material

- Evaluate chords, sustained pads, choir, vibrato instruments, and dense mixes for phasiness, loss of presence, roughness/metallic noise, and pitch drift [S18][S21][S27].
- The phase vocoder preserves horizontal phase coherence but can lose vertical phase coherence; phase locking, phase-gradient integration and multi-resolution approaches target this [S18][S27][S31].
- Ratio extremes amplify artefacts; the TSM dataset's lowest-rated music files had uncorrelated high-frequency content, and the simplest harmonic material rated highest [S21].
- Diagnostic metrics: aligned spectral difference, modulation/roughness measures, phase-coherence/phase-gradient deviation, listening MUSHRA. No validated scalar for phasiness exists; `D_M` and SER are only high-level indicators [S22][S27].

### 7.5 Noise and stochastic content

- Noise-like components are a first-class TSM problem: a phase vocoder model of summed sinusoids periodicises noise bins, producing "musical noise" or metallic roughness [S21][S25].
- Noise Morphing (2024) treats noise explicitly: it separates sines, transients, and noise (STN), then morphs interpolated noise magnitude spectra with a white-noise excitation. In its subjective experiment (13 participants, 0–100 rating of how well the output met expectations for a time-stretched version of the reference plus overall quality), it scored highest in mean opinion across examples/factors except one; removing transient decomposition degraded performance on transient-rich examples [S25].
- Test material: white/pink noise, noise bursts, breath, rain, applause, bowed/plucked noise, synthetic AM noise; evaluate with listening and with noise modulation/spectral-flatness diagnostics [PROPOSED].

### 7.6 Extreme ratios and cross-ratio behaviour

- At very large stretch factors, artefacts become obvious and CPU grows. The TSM dataset's evaluation set extends to `β = 0.22–2.2` [S22]; the Rubber Band author benchmark runs to 8× speed-up and ~3× slowdown [S44].
- Phase vocoder and phase-gradient variants claim robustness at extreme stretch [S31]; "Noise Morphing" claims particular advantage at extreme stretching [S25]. These are author claims in their test sets.
- Always check duration accuracy, memory growth, and CPU at the extremes separately from mid-range quality; do not extrapolate from `0.8–1.2` results [PROPOSED].

---

## 8. Dynamic parameter changes

### 8.1 Offline vs real-time, pre-planned vs reactive

- **Pre-planned offline time maps.** Driedger & Müller describe non-linear TSM as a strictly monotonic time-stretch function defined by anchor points [S18]. Rubber Band offline mode supports `setKeyFrameMap` and a `--timemap` file; however, in offline mode ratios are fixed once the study pass begins, and the total duration must be given [S39][S42]. A `--pitchmap` implies real-time mode and high-consistency pitch shifting, and the overall duration is then not exact [S42].
- **Real-time dynamic changes.** Rubber Band real-time mode allows `setTimeRatio`/`setPitchScale` at any time; the change applies to the next input processed but is **heard after the stretcher's start delay**, so scheduled changes must be issued early by `getStartDelay()` [S39][S40]. Its CLI `--pitchmap`/`--freqmap` imply real-time mode [S42].
- **Variable-rate playback.** Lubis et al. (2026) define a setting where the recording is known in advance but playback rate must change continuously in response to a live performer; their HPS-TSM processes a dynamically varying `α_t` per frame in real time [S26]. This is a useful conceptual distinction: *known input, unknown output schedule*.

### 8.2 Known artefacts and documented behaviours

- **Pitch ratio crossing 1.0.** Rubber Band's author reports that with `OptionPitchHighSpeed`, CPU is flatter but there are audible discontinuities whenever the pitch ratio reaches or crosses 1.0; `OptionPitchHighConsistency` keeps the resampler engaged to avoid them [S40][S44]. Dynamic pitch changes therefore need the consistency mode, and the evaluation must include crossings of 1.0.
- **Engine CPU behaviour.** R3 switches between modes according to how many processing increments are needed per output block; R2's processing time becomes variable and high when speeding up above about 3× [S44]. Real-time evaluation must measure worst-case block time, not average.
- **Time ratio changes are immediate to input but delayed to output** by the algorithmic start delay; after a scheduled change the output is misaligned unless the change was scheduled early [S40].
- **Offline ratio changes** are not allowed after the study pass begins, but pre-planned variable stretch via key-frame maps is possible [S39].
- **Interactive sliders are a trap in listening tests.** Lubis et al. found that when participants were given a live slider, most stopped using it after the first few minutes and rated at the default `α = 1`, which produces no modification — making their ratings misleading [S26]. For dynamic-parameter listening tests, use pre-programmed trajectories, fixed change points, and verify the participant actually experienced the variation.

### 8.3 Why standard metrics do not cover this

- Constant-ratio alignment/OMOQ assumptions break for a time-varying map [S22].
- MUSHRA anchors and items assume fixed stimuli; a moving parameter is not a static stimulus [S1][S12].
- Standard objective audio metrics expect aligned reference and test; a time-varying ratio requires a known or estimated monotonic time map to align [S22][PROPOSED].

### 8.4 Proposed evaluation protocol for dynamic changes [PROPOSED]

1. **Define the command trajectory explicitly** (piecewise constant steps, linear ramps, exponential ramps, sinusoidal modulation, or key frames) in both `α(t)`/`β(t)` and pitch semitones, with exact sample times and update rate (per block vs per sample).
2. **Measure the executed time map.** Compare output sample positions against the integral of the commanded ratio. Report maximum and RMS time-map error in ms, plus output-length error. For a step, report the measured transition time from input command to output crossing.
3. **Artifact checks at transitions.** Compute short-time energy/spectral flux/peak jump in ±50 ms around each change point; measure `f0` trajectory during pitch ramps; check for silence, duplicate frames, or drift. Mark transition instants in listening excerpts (or place changes at musically meaningful points).
4. **Listening design.** Use pairwise preference/win-rate (System vs Baseline with "same" option [S26]) or MUSHRA with fixed trajectories as "systems". Include 2–4 trajectories per item; keep sessions short; randomise; verify listener exposure to the trajectory (e.g. require full playback and log position) [S26].
5. **Stress axes.** Change at a transient vs sustain; change in silence vs active audio; fast repeated toggling around 1.0; pitch crossing 1.0; large jumps (0.5↔2.0); offline pre-planned vs online reactive implementation.
6. **Report separately** from static-ratio results; do not average dynamic and static scores into one number without justification.

---

## 9. Seek and reset behavior

### 9.1 Why it matters

Music players and editors seek, loop, pause, and restart streams. Stateful TSM algorithms (STFT phase accumulators, overlap buffers, transient detectors, resampler history, pitch phase) may produce different output when started mid-stream rather than from the beginning. A seek that leaves stale state can cause clicks, wrong phase, transient artefacts, or incorrect ratio/pitch until buffers refill. A seek that discards state may cause a discontinuity at the join.

### 9.2 What documentation establishes (Rubber Band example)

- `reset()` is documented as "Reset the stretcher's internal buffers" [S39]. The docs do **not** guarantee that reset followed by processing at sample N equals a fresh instance starting at N, nor how quickly useful output resumes; that must be measured.
- **Offline mode** performs automatic padding and delay compensation so the stretched result has an exact start and duration [S39][S40]. Two-pass `study()` then `process()` computes a stretch profile; ratios are fixed once study begins [S39].
- **Real-time mode** performs no automatic padding or delay compensation; the application must pad input by `getPreferredStartPad()` and drop `getStartDelay()` samples of output; the final output is rounded up to the next internal block and must be truncated to the expected length [S40].
- **Ratio changes** apply to the next input but appear after the start delay [S40].
- The API gives `getSamplesRequired()`, `available()`, `getProcessSizeLimit()`, and `setMaxProcessSize()`; correct integration is a pull model, not a fixed input-block assumption [S39][S40].

### 9.3 Proposed seek/reset test suite [PROPOSED — no standardized method found]

For each algorithm/mode under test, on a fixed corpus (speech, piano, drums, sustained synth, stereo mix):

| Test | Procedure | Measurements | Reference interpretation |
|---|---|---|---|
| **S1 Fresh-vs-reset equivalence** | Start a fresh instance at source offset N; separately run from 0, call `reset()`, then start at N with identical settings. Compare outputs sample-by-sample. | Max absolute difference, RMS difference, first differing sample; length equality | Exact equality is the ideal deterministic-reset expectation; any difference documents state dependence (not necessarily a bug if documented) |
| **S2 Boundary click** | Seek/reset into active audio; inspect ±20–50 ms around the join. Compare peak sample-to-sample jump, high-frequency energy, and spectral flux against the local steady-state distribution. | Peak discontinuity (linear/dBFS), HF energy ratio, click audibility | A click test should use the same material with and without the join to avoid content bias |
| **S3 Seek latency** | Issue seek/reset and measure wall-clock time to first non-silent/valid output sample and to steady-state output. | p50/p95/p99/max latency in ms | Report separately from algorithmic start delay |
| **S4 Warm-up/pre-roll behaviour** | Compare first 50–200 ms after reset/seek with the corresponding steady-state segment from a long run. | Error/RMS in first N ms; number of discarded/silent samples | Documents whether pre-roll is needed |
| **S5 Determinism** | Perform 100 random seeks in one session and repeat in fresh sessions; compare outputs at each position. | Hash/equality rate; drift in sample positions; memory/RSS | Same build, same settings, same machine |
| **S6 State leakage across content** | Play content A, seek to content B, compare to fresh-on-B. | S1-style difference; transient artefacts at start of B | Detects stale buffers/detectors |
| **S7 Option/ratio persistence** | Set ratio/pitch/options, reset, then process; check whether settings persist and take effect immediately. | Measured duration/pitch after reset; option state | Per API documentation |
| **S8 End-of-stream drain** | Process to end with final flag; compare expected vs actual output length; inspect tail for zeros/truncation/artefacts. | Length error (samples), tail content | Real-time mode rounds up to block; truncation expected [S40] |
| **S9 Loop wrap** | Loop a segment multiple times; inspect wrap boundary. | Click metrics; timing drift; accumulated state effects | Relevant to looping players |

No published pass/fail thresholds for clicks or state bleed were found; any numeric limits in §14 are proposed reference values only.

---

## 10. Streaming latency

### 10.1 Latency components to distinguish

1. **Algorithmic look-ahead / start delay** — internal window/hop, multi-window buffers, resampler latency. These determine the minimum delay before the algorithm can emit valid output and are independent of CPU speed once faster than real time.
2. **Application buffering** — audio device buffer size, driver, callback period, any extra ring buffer. These add to the total end-to-end latency.
3. **Output-rate variability** — a time stretcher does not emit a fixed number of samples per input block; algorithms may locally vary the ratio around transients [S40]. A pull-based API must query available output and required input.
4. **CPU/scheduling latency** — processing time per block and jitter; if a block overruns its callback deadline, audio glitches regardless of nominal algorithmic latency.
5. **Change latency** — time from commanding a ratio/pitch change to hearing its effect. It includes algorithmic start delay; Rubber Band explicitly warns that changes apply to the next input but appear after `getStartDelay()`, and should be scheduled early by that amount [S40].

**Critical distinction:** reducing per-block computation time (faster CPU implementation) does **not** reduce algorithmic latency. Lubis et al. make this explicit: in a streaming implementation, latency is governed by block size and look-ahead, not per-block compute time; faster runtime raises real-time headroom rather than shortening latency [S26].

### 10.2 Documented Rubber Band real-time start delay [MEASURED]

From the Rubber Band integration notes, at typical 44.1/48 kHz configurations [S40]:

| Engine | Window setting | Reported delay (samples) | Milliseconds @ 44.1 kHz | Milliseconds @ 48 kHz |
|---|---|---|---|---|
| R2 | Short | 512 | ≈ 11.6 | ≈ 10.7 |
| R2 | Default | 1024 | ≈ 23.2 | ≈ 21.3 |
| R2 | Long | 2048 | ≈ 46.4 | ≈ 42.7 |
| R3 | Short | 1280 | ≈ 29.0 | ≈ 26.7 |
| R3 | Default | 2048 | ≈ 46.4 | ≈ 42.7 |

Notes from the same documentation [S40]:

- Real-time mode does not auto-pad or auto-compensate. Integration requires padding input with `getPreferredStartPad()` samples and dropping `getStartDelay()` from the output.
- Offline mode performs padding and delay compensation automatically.
- Ratio changes take effect audibly after the start delay; schedule them early by that amount.
- Real-time output is rounded up to the next internal processing block; truncate to the expected number of samples.
- The first realtime processing calls (and the final call with `final=true`) can take longer because internal buffers are primed/drained; handling these outside the real-time callback is advised.
- Delay depends on engine, window setting, sample rate, and other parameters; the table is a typical configuration, not a universal guarantee [S40].

### 10.3 Real-time integration constraints that affect evaluation

- **Pull model.** For real-time use, Rubber Band recommends a pull configuration: an output request asks how many samples are `available()`, then queries `getSamplesRequired()`, obtains that many input frames, calls `process()`, and retrieves output; the effective ratio may vary locally, so fixed push assumptions fail [S40].
- **Real-time safety.** Rubber Band documents that real-time mode with normal parameters performs no allocation, locking, or blocking after initialisation, with exceptions including error states, extremely rapid changes between extreme ratios, and supplying more frames than `getSamplesRequired()`/`setMaxProcessSize()` allows (which may reallocate). Offline mode is never RT-safe [S39]. Any evaluation of "real-time suitability" should check for allocations/locks empirically.
- **Thread safety.** Multiple instances can run in separate threads; one instance may not process concurrently or be re-parameterised during a `process()` call without synchronisation; changing ratios from another thread requires a mutex [S39].
- **Engine-specific delay.** R3 has longer internal processing buffers and different delay; comparing R2 and R3 in a real-time integration requires compensating their different delays before any listening or alignment test [S40].

### 10.4 Latency measurement method [PROPOSED]

- **Marker/impulse method:** place a single-sample impulse or short click at a known input sample in a silent or steady segment; record output; cross-correlate or locate the corresponding peak and report delay in samples/ms. Repeat across ratios, pitch values, block sizes, and cold/primed states; verify whether delay varies with ratio (transient-dependent local rate may shift apparent delay) [S40].
- **Steady-state sine phase method:** measure phase lag of a steady sine (for pitch-preserving unity ratio) at known frequency to estimate fractional delay when the algorithm preserves it.
- **Change-latency method:** schedule a ratio or pitch step at a known input sample; detect the output crossing/time-map break; report difference from commanded time. For Rubber Band, the expected change latency is approximately `getStartDelay()` [S40].
- **Block deadline measurement:** timestamp per-callback processing duration against the callback period; report p50/p95/p99/max and missed deadlines; measure with cold start, after priming, during dynamic ratio sweeps, and during stream end.
- **Report total end-to-end latency** = device/driver buffer + application queue + algorithmic start delay + processing jitter, not just the algorithm's number.

### 10.5 Reference latency ranges (not SoundApp targets) [PROPOSED]

- **Documented baseline:** Rubber Band real-time start delays in §10.2 range from 512 to 2048 samples (≈ 10.7–46.4 ms at 44.1/48 kHz depending on engine/window) [S40].
- **Interactive instrument/accompaniment:** total end-to-end latency budgets are usually single-digit to low-tens of milliseconds to feel immediate; the exact threshold depends on instrument, monitoring, and user. No TSM-specific standard found [PROPOSED].
- **Playback/streaming:** tens to hundreds of milliseconds of algorithmic latency may be acceptable; pre-buffering/seek responsiveness may matter more [PROPOSED].
- Never compare latency figures without stating whether they include device buffers, delay compensation, and block size.

---

## 11. CPU and memory benchmarking

### 11.1 Metrics and definitions

| Metric | Definition | Notes |
|---|---|---|
| **Real-time factor (RTF)** | Processing time / generated audio duration | RTF < 1 is faster than real time; report as speed-up `1/RTF` or × real-time. Normalise to **generated** output duration when ratio varies, because stretching generates more audio per input second than speeding up [S26]. |
| **CPU time per output second** | CPU seconds (user + system) per generated audio second | Separates CPU use from wall-clock pauses; still report wall time and core usage [PROPOSED]. |
| **Per-block time** | Wall time of each `process()`/callback; report p50, p95, p99, max | For real-time, worst-case matters, not only average [S44]. |
| **Deadline misses** | Blocks whose processing time exceeds the callback period | Direct predictor of audio dropouts [PROPOSED]. |
| **Sustained throughput** | Frames/sec over long fixed-ratio runs | Used in author benchmark [S44]. |
| **Startup/pre-roll cost** | Time for construction, first call, `study()` pass, table precomputation | Separate from steady-state [S39][S44][S26]. |
| **Memory** | Peak RSS, steady RSS, allocations, per-second state/lookup memory | Long-run growth matters for streaming; offline two-pass may hold profiles [S39]. |
| **Precomputation cost** | e.g. FFTs per second of audio, setup time | Lubis et al. report table: precomputation, runtime, memory, quality tradeoff [S26]. |
| **Thread scaling** | CPU time vs wall time with 1..N threads | Record `OptionThreading*` or equivalent; do not mix threaded and unthreaded runs [S39]. |

### 11.2 Benchmark harness methodology

- **Record the environment:** CPU model, core/thread count, clock/power plan, RAM, OS build, compiler version and flags, build type (release/debug), library version/commit, SIMD/FFT/resampler backends, affinity/pinning, background load [PROPOSED].
- **Warm up and prime.** The first call/priming is not steady state; Rubber Band's author benchmark primes with an initial pad before timing cycles [S44]. Lubis et al. rely on Numba/Python implementations where JIT/precomputation is a real startup cost; report separately [S26].
- **Repeat and randomise.** Run multiple trials and interleave configurations to avoid thermal/frequency drift; report medians and dispersion. Kalibera & Jones (ISMM 2013) argue for statistically rigorous benchmarking in reasonable time: account for variation, use confidence intervals, avoid single measurements and naive mean comparisons, and choose designs that control for environment noise [S37].
- **Normalise by generated duration.** When comparing across ratios, measure cost per second of output audio rather than per second of input; otherwise slowing vs speeding comparisons are biased [S26].
- **Test both static and dynamic parameters.** Dynamic ratio/pitch can hit different internal paths (mode hopping, transient detection, resampler engagement) than fixed ratios [S44].
- **Test cold and primed separately.** Report construction time, first-block time, pre-roll prime, steady state, and final drain [S40][S44].
- **Report memory separately from quality.** Memory per second of lookup tables (e.g. in [S26]) and long-run RSS are distinct; offline algorithms may allocate stretch profiles or hold two passes [S39].

### 11.3 What exists in the literature and documentation

**Rubber Band author benchmark (Cannam, 2022, version 3.1) [MEASURED] [S44]:**

- Two throughput views: sustained frames per second at fixed stretch factors, and per-callback time for a real-time-style test.
- The callback test emits a fixed **512 sample frames** per processing cycle, uses `OptionProcessRealTime | OptionPitchHighConsistency | OptionFormantPreserved`, primes with an initial pad, and varies time/pitch across four phases: pitch up to +2 octaves and back; pitch down to −2 octaves and back; tempo slowed to just under 1/3 and back; tempo sped up to 8× and back.
- Reported observations: R2 typically about **3× faster** than R3 at common fixed stretch factors; R3's long buffers/mode-hopping produce step-like cost behaviour; R2's per-cycle time becomes variable and high when speeding up above about 3×; R3 is more predictable there; both use more CPU at higher upward pitch when `OptionPitchHighConsistency` is on; internal resampler (libsamplerate) is faster and smoother than built-in; `OptionPitchHighSpeed` removes pitch-cost dependence but introduces audible discontinuities at pitch ratio crossings of 1.0; `OptionWindowShort` in R3 brings speed near R2 with some loss of percussive clarity and low-end stability.
- These are the author's measurements on one test file/hardware; they are not an independent benchmark [S44].

**Lubis et al. (2026) real-time Python HPS-TSM benchmark [STUDY/EMERGING] [S26]:**

- 50 GTZAN recordings, fixed random TSM factor between 0.5 and 2 sampled log-uniformly; runtime normalised by generated output duration; mean and SD across recordings; PV and OLA components measured separately.
- Hardware: Intel Xeon 2.40 GHz server and 2019 MacBook Pro (2.6 GHz i7); 22.05 kHz mono; FFT size 2048, synthesis hop N/4.
- Findings: PV dominates runtime (~93%); table-lookup approximations halve PV runtime (~45–50% total); all variants run ~150× faster than real time on that hardware in Python/Numba; memory cost is per second of source audio for lookup tables; approximations add precomputation; authors caution that stereo/higher sample rates will be slower.
- They explicitly caution these are not comprehensive runtime evaluations but a proof of concept.

**Rubber Band API documentation [MEASURED] [S39][S40]:**

- `getInputIncrement()`, `getOutputIncrements()`, `getExactTimePoints()`, `getPhaseResetCurve()` expose internal block increments/detection curves in offline mode after `calculateStretch()` — useful to explain CPU spikes and transient decisions [S39].
- `setMaxProcessSize()` lets the host pre-allocate and avoid reallocation; exceeding the required input can trigger allocation and is not RT-safe [S39].
- Option flags for threading, window size, engine, resampler-affecting pitch mode, channels together/apart, formant, transients/phases affect CPU and output; record all of them [S39][S40].

### 11.4 Benchmark pitfalls

- **First-call domination** — priming/first call far slower; exclude from steady-state or report separately [S44].
- **Averaging across ratios without normalization** — output-length differences distort per-input-second costs [S26].
- **Single run / single ratio / single block size** — hides mode switching and worst-case behaviour [S44].
- **Debug builds, unoptimised compilers, different FFT/resampler backends, different SIMD** [S40][S44].
- **Threaded vs unthreaded, turbo/thermal variation, background load, laptop power plans** [S37].
- **Counting I/O or file decoding in processing time** — separate decode/encode from stretch/pitch [PROPOSED].
- **Confusing faster with lower latency** — runtime reductions do not shorten block/look-ahead latency [S26].
- **Ignoring output truncation/rounding and discarded pre-roll** — must account for generated samples and final drain [S40].
- **Garbage collection/JIT warm-up** in managed/Python implementations [S26].
- **Not measuring memory over time** — leaks, growth, or repeated allocation in callbacks are invisible in a short run [PROPOSED].
- **Reporting CPU% without core count/utilisation** — 100% of one core vs all cores is ambiguous [PROPOSED].

---

## 12. Comparing against Rubber Band R2/R3 and other baselines

### 12.1 Rubber Band: what R2 and R3 are, and what must be pinned

From the official documentation, changelog, and author's benchmark [S38][S39][S40][S41][S42][S43][S44][S45]:

- **Engines:** R2 ("Faster", `OptionEngineFaster = 0x0`) and R3 ("Finer", `OptionEngineFiner = 0x20000000`). Both support offline and real-time modes and are API-identical [S39].
- **Defaults:** API `DefaultOptions = 0`, so the **default engine is R2**, and the default process mode is offline (`OptionProcessOffline = 0`) [S39]. The CLI `rubberband` defaults to R2 for backward compatibility; R3 is selected with `-3` or by invoking as `rubberband-r3` [S42]. A benchmark that uses defaults therefore measures **R2**, not R3.
- **History:** R3 was introduced in version 3.0 (2022); 3.1 added R3 `OptionWindowShort` and `OptionPitchHighSpeed` for R3 plus SLEEF/SpeexDSP support; 3.2 fixed R3 stereo mono-compatibility with `OptionChannelsTogether` and corrected start delay in resample-before modes; 3.3 was bug fixes; 4.0 (Oct 2024) added `RubberBandLiveShifter` for pitch-only use and left `RubberBandStretcher` API unchanged/binary compatible [S43][S45].
- **Quality claims:** the project states R3 typically sounds much better than R2, while using more CPU; the author reports R2 around 3× faster for common fixed factors [S38][S44]. These are author claims/measurements; **no independent peer-reviewed listening test comparing R2 and R3 was found in this review**.
- **R2 technical notes:** block-based phase vocoder with phase resets on percussive transients, adaptive stretch ratio between phase resets, and "lamination" for vertical phase coherence; it "does not implement any single complete published method", and some methods are not published [S41]. Results apply to the configured version/flags, not to a theoretical generic "Rubber Band algorithm".
- **Options that change output or CPU materially:** engine, process mode (offline/realtime), `OptionWindowShort`/`Long`, transients (crisp/mixed/smooth), detector (compound/percussive/soft), phase (laminar/independent), smoothing, formant (shifted/preserved), pitch mode (high speed/high quality/high consistency), channels (apart/together), threading (auto/never/always) [S39]. Integration notes give rules of thumb for 3.2+: add `OptionEngineFiner | OptionChannelsTogether` when CPU is not limiting; for limited CPU + percussive use R2; for limited CPU + vocals/speech/acoustic use R3 + short window + channels together; for dynamic pitch changes use `OptionPitchHighConsistency`; for fixed-ratio high-quality pitch use `OptionPitchHighQuality`; for vocals add `OptionFormantPreserved` [S40].
- **Pitch-shift mechanism:** resampling plus time stretch; if pitch shifting with dynamic ratios, `OptionPitchHighConsistency` keeps the resampler engaged to avoid discontinuities at 1.0 [S41][S40][S44].
- **Offline vs realtime:** offline supports two-pass `study()`/`process()` and exact duration/delay compensation; ratios fixed after study begins; `setKeyFrameMap` for pre-planned variable stretch. Realtime supports dynamic ratios, no automatic padding/compensation, RT-safe under normal parameters, output rounded to internal blocks [S39][S40].
- **CLI side effects:** default output clipping handling may restart processing with reduced gain; `--ignore-clipping` disables that. `--pitchmap` implies realtime mode and high-consistency pitch, and overall duration is not exact [S42]. These can silently change fixtures.
- **Latency:** engine/window-dependent start delay table in §10.2 [S40].

### 12.2 Other baselines

| Baseline | Type / algorithm | What to know before comparing | Source |
|---|---|---|---|
| **Rubber Band R2** | Block-based phase vocoder with transient phase resets; C++ | Default API/CLI engine; lower CPU, less quality than R3 per author | [S39][S41][S42][S44] |
| **Rubber Band R3** | Newer multi-window/analysis engine; C++ | Must be explicitly selected; more CPU; `OptionWindowShort` changes trade-off; version 3.0–3.3+ differences; default delay 2048 samples | [S39][S40][S43][S44] |
| **SoundTouch** | "WSOLA-like" time-stretch (per [S26]); tempo/pitch/rate controls; C++ | Independent tempo, pitch, rate; widely used; no multi-window "quality engine" choice like R2/R3; appropriate as a common/open baseline. Pin version (upstream moved to Codeberg) | [S46][S26] |
| **Sonic** | Simple speech speed/pitch library; C | Designed for speech (GitHub describes "speed up or slow down speech"); may be poor on polyphonic music; useful as a speech-specific or lightweight baseline | [S47] |
| **librosa phase vocoder** (`effects.time_stretch`) | Offline STFT phase vocoder; Python | `rate > 1` speeds up (opposite convention to Rubber Band time ratio); fixed rate only; no pitch shift parameter; frame/window choices affect output; not state-of-the-art quality | [S48] |
| **PyTSMod** | OLA, WSOLA, PV, TD-PSOLA, HP-TSM; Python | Research reference implementations; TD-PSOLA needs external pitch tracker; offline; GPL-3.0 | [S30] |
| **TSM Toolbox** | MATLAB reference implementations (OLA, WSOLA, PV, HPTSM, etc.) | The reference used to generate the TSM dataset for WSOLA/HPTSM/Elastique defaults | [S20][S21] |
| **zplane ÉLASTIQUE** | Commercial closed-source: PRO, EFFICIENT, TUNE; real-time; formant-preserving pitch | Used as a state-of-the-art/commercial comparison in the TSM dataset (Elastique). The TSM dataset paper calls it "currently state-of-the-art"; algorithm is closed; exact version/settings matter and are not fully controllable | [S49][S21] |
| **Signalsmith Stretch** | C++ polyphonic pitch/time library; MIT | Open source; included in third-party `timepitch-bench`; not peer-reviewed here | [S65][S61] |
| **Naive resampling** | Changes speed and pitch together (vinyl/tape) | Not TSM; use only as a semantic artifact-control or for rate-mode comparison | [S46][S42] |

### 12.3 Misleading-fixture checklist (each item has bitten or can bite real comparisons)

| Trap | Why it misleads | Control |
|---|---|---|
| **Default engine** | Rubber Band API default is R2 (`DefaultOptions=0`, `OptionEngineFaster=0x0`); CLI `rubberband` also defaults to R2 [S39][S42]. Calling "Rubber Band" without flags is not R3. | Explicitly set the engine; record the option bitmask; state whether R2, R3, or R3-short-window was used. |
| **Version drift** | R3 behaviour changed across 3.0, 3.1, 3.2, 3.3, 4.0 (stereo mono-compat fix, start delay fix, pitch-mode changes) [S43][S45]. | Pin exact version or commit; archive build; report hash. |
| **Offline vs real-time mode** | Offline supports study pass, exact duration/delay compensation, fixed ratios; realtime has different delay/padding, dynamic ratios, block rounding, and different CPU paths [S39][S40]. | Compare like-for-like; report both if both are targets; never compare an offline studied run against a realtime run without stating it. |
| **Option mismatch** | Formant on/off, channels together/apart, pitch mode, window short/long, transients, phase, threading all change quality and CPU [S39][S40]. | Use pre-declared option profiles (e.g. "quality", "realtime-low-CPU") applied across all systems; publish full flags. Do not hand-tune only one system. |
| **Resampler / FFT backend** | Built-in vs libsamplerate/SpeexDSP/FFTW/IPP/vDSP/SLEEF changes CPU and, for resamplers, output at ratio changes [S44]. | Fix backend across runs; state it; `OptionPitchHighConsistency` keeps resampler active even when time-only, increasing cost [S44]. |
| **Ratio semantics inversion** | Rubber Band `--time` is duration ratio; librosa `rate` is speed; SoundTouch tempo is speed; dataset `β` is speed [S42][S48][S46][S21]. | Convert explicitly; verify with measured output length on a test signal before benchmarking. |
| **Duration rounding/realtime** | Realtime output can be rounded up to internal blocks and ratio changes are delayed; offline pads/compensates [S40]. | Truncate/pad per documented rules; measure and report length error; align before comparison. |
| **Latency misalignment** | Real-time start delay differs by engine/window (512–2048 samples) and offline compensates [S40]. Unaligned outputs distort objective metrics and make ABX detect offset rather than quality. | Measure and compensate delay; for ABX align stimuli; report delay separately as a metric. |
| **Pitch-shift semantics** | `setPitchScale`/`--pitch` semitones vs ratio; pitch-only must keep duration; formant option applies to pitch shifting [S39][S42]. | Verify output duration and `f0`; state semitones/ratio; report formant policy. |
| **Sample rate** | Rubber Band is tuned for 44.1/48 kHz; quality is not expected to improve above 48 kHz; resampling before input adds another stage [S40]. | Use the same sample rate for all systems, ideally 44.1 and 48; avoid implicit resampling in the harness. |
| **Channels** | Mono downmix hides stereo artefacts; `OptionChannelsTogether` vs `Aparts` differ; pre-3.2 R3 stereo mono compatibility had a bug [S21][S40][S43]. | Evaluate stereo material in stereo; report channel mode; include mono-fold-down check; use fixed version. |
| **Loudness / clipping** | Different loudness or clipping changes preference; Rubber Band CLI can restart with reduced gain on clipping [S5][S42]. | Level-match with BS.1770 for listening; keep fixed gain for analysis; use API or disable CLI clipping restart; check true peak. |
| **Block size / push-vs-pull** | Real-time block size affects per-call CPU; fixed push ignoring `available`/`getSamplesRequired` causes buffering artefacts or underruns [S40][S44]. | Use the documented pull model; test several block sizes; report block size and call pattern. |
| **Threading** | `OptionThreadingAuto` can use multiple threads, changing wall time vs CPU time [S39]. | Pin threading mode and affinity; report wall and CPU separately. |
| **Warm-up / first call** | First call or priming dominates; JIT/table precomputation adds startup cost [S44][S26]. | Prime before steady-state timing; report cold and steady separately. |
| **Corpus cherry-picking** | One clip (often piano or speech) hides ratio/material failures; TSM quality is strongly content-dependent [S21]. | Stratified corpus, both directions, near-unity and extremes, hard/easy items; pre-register subset. |
| **Single ratio / average-only** | Quality and CPU curves are non-monotonic; R2 CPU spikes above ~3× speed-up; R2/R3 mode hopping [S44]. | Full ratio grid; report curves and worst cases, not just means. |
| **Statistics** | One run/no dispersion; no confidence intervals; no significance test; pooling listeners in ABX [S16][S37]. | Repeats, medians/IQR/CIs, pre-declared significance approach, effect sizes, per-listener ABX results. |
| **Output capture errors** | Dropping final block, not draining with `final=true`, wrong truncation, or counting pre-roll silence as output [S40]. | Capture full drained output, account for padding/delay, verify exact expected length. |
| **CLI side effects** | Rubber Band CLI clipping restart; `--pitchmap` implies realtime/high-consistency and inexact duration [S42]. | Prefer API or explicitly set `--ignore-clipping` and account for realtime duration. |

### 12.4 Fair comparison protocol [PROPOSED]

1. Pre-register the systems, versions, build flags, engines/options, resampler/FFT backends, and processing modes. Use at least one strong baseline and one simple/legacy baseline.
2. Run all systems through the same I/O, format, sample-rate, channel, loudness, and duration-check harness. Reject/flag any system whose measured duration or pitch deviates from the requested values by more than a stated tolerance before comparing quality.
3. Measure and report latency separately from quality; align outputs when computing full-reference metrics or presenting ABX/MUSHRA stimuli.
4. Evaluate on the same stratified corpus and ratio/pitch grid; include a unity (`α=1`, `r_p=1`) control and an identity check.
5. Blind the listening test: systems are unlabeled, order randomised, hidden reference + anchors included; apply listening-test screening and report full protocol [S1][S13].
6. Report both static and dynamic behaviour, CPU worst-case (not only mean), memory use, and quality with uncertainty. Publish raw configs, corpus IDs, and measurement code so results can be reproduced.
7. Do not generalise from one build or one corpus to "the algorithm". Rubber Band itself states parts of its method are unpublished [S41]; results apply to the pinned implementation.

---

## 13. Validated methods vs proposed methods vs open questions

### 13.1 Validation status table

| Topic / method | Status | Evidence |
|---|---|---|
| MUSHRA (ITU-R BS.1534-3) protocol, scale, hidden reference, anchors | **[STD]** in force | [S1] |
| BS.1116-3 small-impairment ABC/HR | **[STD]** in force | [S2] |
| BS.1284-2 general subjective methods, normalisation guidance | **[STD]** in force | [S3] |
| ACR/MOS for speech (P.800), crowdsourced speech evaluation (P.808) | **[STD]** in force | [S6][S7] |
| P.835 speech-with-noise-suppression methodology, P.501 speech test signals | **[STD]** in force (2026 editions); P.835 not TSM-specific | [S8][S9] |
| Loudness & true-peak measurement (BS.1770-5) | **[STD]** in force | [S5] |
| PEAQ (BS.1387-2) for codec-type quality | **[STD]** in force; **not validated for TSM** | [S4][S22] |
| POLQA (P.863) for speech listening quality; PESQ (P.862) | **[STD]** in force; P.862 **[WITHDRAWN]** | [S11][S10] |
| MUSHRA post-screening rule (hidden ref <90 on >15% items) | Widely reported convention; wording to verify in BS.1534-3 | [S1] + secondary summaries; flagged unresolved |
| MUSHRA biases: range equalising, reference matching, judgment ambiguity | **[STUDY]** demonstrated in specific experiments | [S14][S13] |
| MUSHRA-1S, MUSHRA-NMR/DG | **[EMERGING]** proposed variants with empirical support | [S12][S13] |
| ABX + signal-detection analysis | **[STUDY]** recommendation; discrimination not preference | [S16] |
| TSM-specific SERSER / `D_M` metrics | **[STUDY]** shown to be weak correlators (0.37/0.16) | [S21][S22] |
| PEAQ features + TSM features (OMOQ) | **[STUDY]/[EMERGING]** research predictor, constant-ratio mono dataset; not standard | [S22] |
| PEMO-Q | **[STUDY]** validated for codec-type quality (r=0.90); **not validated for TSM** | [S32] |
| Tonal/transient/noise energy regression | **[STUDY]** insufficient to replace listening | [24] |
| ViSQOL/ViSQOLAudio, FAD, CDPAM | **[STUDY]** for their original domains; **not validated for TSM** | [S33][S34][S35] |
| TSM dataset with subjective labels | **[STUDY]** public CC BY dataset, 42,529 ratings; mono/constant-ratio/44.1 kHz/3.7 s mean | [S21][S23] |
| Noise Morphing listening study | **[STUDY]** / published IEEE SPL 2024; 13 participants, limited size | [S25] |
| Variable-rate real-time pairwise test & runtime benchmark | **[EMERGING]** 2026 preprint; 24 participants, 1,114 ratings | [S26] |
| Rubber Band R2/R3 CPU comparison, latency table | **[MEASURED]** author documentation/benchmark, not independent | [S40][S44] |
| Rubber Band R3 vs R2 quality | **Author claim** ("typically sounds much better"); no independent peer-reviewed listening test found | [S38][S44] |
| Dynamic ratio/pitch evaluation protocol | **[PROPOSED]** no standard found | this document; [S26][S40] |
| Seek/reset evaluation protocol | **[PROPOSED]** no standard found | this document; [S39][S40] |
| Streaming latency measurement protocol | **[PROPOSED]** built from docs and general measurement practice | this document; [S40][S26] |
| CPU/memory benchmark harness + thresholds | **[PROPOSED]** methodology grounded in [S37] and [S44][S26] | this document |
| Diagnostic component metrics (pitch cents, stereo, transients, clicks) | **[PROPOSED]** diagnostics, not overall quality metrics | this document |
| All test matrices M1–M8 and thresholds in §14 | **[PROPOSED]** reference designs, not standards or SoundApp criteria | this document |

---

## 14. Reference measurement and pass/fail catalogue

> **Use only as reference knowledge.** None of the values below is a SoundApp requirement, and none is an ITU/EBU pass/fail standard for TSM quality. Values marked **[STD]** or **[MEASURED]** are sourced; all others are **[PROPOSED]** reference conventions chosen to make discussions concrete.

| Measurement | Reference expectation / threshold (reference only) | Basis / status |
|---|---|---|
| **Requested duration accuracy** | Output length matches `round(T_in / β)` (or integral of commanded ratio) within ±1 sample for offline exact-length processing; real-time streaming may have block-rounding error documented by the API (truncate/pad) | Expected arithmetic; Rubber Band docs on real-time block rounding [S40] / [PROPOSED] |
| **Unity transformation** (`α=1`, `r_p=1`) | Output equals input (bit-exact if documented) or residual ≤ −60 dBFS RMS with no added latency after compensation; no level change | [PROPOSED] control |
| **Pitch accuracy, steady sine** | Median absolute error ≤ 1 cent ideal; ≤ 5 cents "good"; no octave error | [PROPOSED]; no TSM standard found |
| **Pitch accuracy, voice/instrument** | Median absolute `f0` error ≤ 10 cents (good) / ≤ 20 cents (acceptable); octave-error rate reported separately | [PROPOSED]; thresholds depend on vibrato/`f0` tracker |
| **Loudness match (listening)** | Match stimuli to within ≤ 0.1 LU using BS.1770-5 integrated loudness; report the applied gains; avoid clipping | [S5] + [PROPOSED] tolerance |
| **True peak** | ≤ 0 dBTP (ideally ≤ −0.1 dBTP with headroom) and no clipping introduced by processing | [S5] measurement; [PROPOSED] headroom |
| **Duration drift during streams** | Monotonic time map; no cumulative error beyond stated block rounding; for dynamic changes, time-map error reported (e.g. ≤ 1 ms RMS, ≤ 5 ms max as a proposed reference) | [PROPOSED] |
| **Stereo channel sync** | L/R sample counts equal; no drift; inter-channel correlation/level changes reported against reference; mono fold-down loss reported in dB | [PROPOSED]; stereo artefacts documented [S28] |
| **Transient timing** | Onset error ≤ 5–10 ms for clear clicks/attacks (proposed reference); count of doubled/skipped clicks reported | [PROPOSED] |
| **Boundary click** | Compare peak discontinuity/HF flux at seek/join against local steady-state distribution; no audible click in blind listening; numeric threshold to be set by pilot | [PROPOSED] |
| **Seek/reset determinism** | Reset-then-offset output equals fresh-instance-at-offset output (bit/sample-exact) if deterministic reset is the intended contract; otherwise report measured difference | [PROPOSED] |
| **Algorithmic start delay** | Report measured in samples and ms; Rubber Band documented values: R2 short/default/long = 512/1024/2048 samples; R3 short/default = 1280/2048 samples at 44.1/48 kHz | [MEASURED] [S40] |
| **Change latency** | Measured from command to audible effect; for Rubber Band approximately `getStartDelay()` plus scheduling/buffer | [S40] |
| **Real-time headroom** | Proposed reference: sustained processing ≤ 50% of real time (RTF ≤ 0.5, i.e. ≥ 2× real time) average, and p99 block time ≤ 50% of callback period, zero missed deadlines under test load | [PROPOSED] |
| **Memory** | No monotonic RSS growth after warm-up over a sustained run; peak RSS and per-second state/lookup memory reported | [PROPOSED] |
| **MUSHRA hidden reference screen** | Report scores; conventional screen: hidden reference below 90 on >15% of items → exclude listener (verify against BS.1534-3) | [S1] + secondary; see unresolved |
| **MUSHRA anchor ordering** | Low anchor below test systems; hidden reference near top; otherwise session validity is questionable | [S1][S14] |
| **ABX significance** | Use exact binomial or SDT; e.g. one-sided exact binomial at `n=20` requires 15/20 correct for p<0.05; report per-listener and effect size | [S16] + derivation [PROPOSED] |
| **MUSHRA/reference statistics** | Median + IQR + 95% CI + pairwise/rank tests + effect sizes; do not rely on bare means | [S15] + [PROPOSED] |
| **Objective metrics as quality gates** | **Not valid as TSM pass/fail.** PEAQ/PEMO-Q need time alignment and are not TSM-validated; OMOQ is research-only (PCC ≈0.865/RMSE ≈0.487 on its own constant-ratio dataset) | [S4][S22][S32] |

---

## 15. Unresolved questions and evidence gaps

1. **No validated objective quality metric for TSM.** The Roberts & Paliwal OMOQ (PCC ≈ 0.865, RMSE ≈ 0.487) is trained and evaluated on one constant-ratio, mono, 44.1 kHz dataset; no external-validation study across independent corpora, stereo, pitch-shift-only, dynamic ratings, or other algorithms was found [S22]. Its status as a general metric is unresolved.
2. **PEAQ and PEMO-Q on time-scaled audio.** Neither is validated for TSM; both are full-reference and alignment-dependent [S4][S22][S32]. How to time-warp internal representations without erasing the artefacts being measured remains open.
3. **TSM-specific MUSHRA anchors.** Standard anchors are bandwidth degradation (3.5/7 kHz low-pass); they may not bracket phasiness/transient smear. No validated TSM anchor set was found [S1][S14].
4. **Reference-matching bias for pitch shift and extreme stretch.** MUSHRA assumes reference similarity is desirable; pitch-shifted or content-aware TSM outputs deliberately differ. How best to instruct and score listeners in this setting is unresolved [S13][S21][S25].
5. **Dynamic parameter evaluation.** No standard test or metric for time-varying ratio/pitch; how step vs ramp trajectories, change timing, and automation affect perceived quality is not established; the 2026 variable-rate work is a single emerging study [S26][S40].
6. **Seek/reset behaviour.** No published standard, thresholds, or cross-library measurements for reset equivalence, seek click audibility, or state leakage were found; the Rubber Band API documents only "reset internal buffers" [S39].
7. **Independent Rubber Band R2 vs R3 (and vs commercial) listening tests.** Only the library author's claims/measurements and informal audio examples were found [S38][S44]; the TSM dataset used zplane Elastique, not Rubber Band [S21]. Version 4.0 behaviour and `RubberBandLiveShifter` are even less documented.
8. **Streaming latency vs quality trade-offs.** Rubber Band R3 default start delay is ~2048 samples (~43–46 ms at 48/44.1 kHz) [S40]; whether R3 short-window quality is acceptable for particular interactive uses is not established by independent listening tests. Application-specific latency budgets are not standardized for TSM.
9. **MUSHRA post-screening and listener-count rules.** The exact wording of ITU-R BS.1534-3 (hidden-reference <90 on >15% items; recommended listener count) was only confirmed through secondary summaries in this review, not by reading the recommendation text directly. Verify against the standard before using it as a hard rule [S1].
10. **Statistical power and sample size for TSM listening tests.** Different studies report convergence at ~7 ratings/file (TSM dataset) [S21] vs ~6–15 responses/file (MUSHRA-1S) [S12] under different designs; no TSM-specific power analysis was found.
11. **Stereo/multichannel evaluation.** No validated objective metric captures stereo image stability/mono compatibility for TSM; inter-channel measures are diagnostic only [S28][S43].
12. **Formant-preserving pitch shift evaluation.** No standardized metric or listening protocol for "natural" formant handling; preferences likely depend on voice/instrument and intended use [S40][S49].
13. **Level/loudness artefacts of TSM and pitch shift.** Processing can change loudness and spectral balance; how to normalize for listening without masking level artefacts is not standardized.
14. **Memory and CPU benchmark comparability.** No standard TSM benchmark exists; outcomes depend heavily on hardware, compiler flags, FFT/resampler backend, options, threading, and corpus. Rubber Band documentation provides no memory figures [S39][S40]; independent CPU comparisons are scarce.
15. **Corpus generality.** The labelled TSM dataset is small in source variety (88+20 source files, mostly ~3.7 s, mono, 44.1 kHz) and downmixed to mono [S21]. GTZAN, used in the 2026 real-time study, has documented faults [S60]. A diverse, licensed, stereo, multi-sample-rate TSM benchmark is not available as a single artifact.
16. **Interaction of pitch shifting and time stretching.** Whether quality/pitch accuracy should always be evaluated jointly or separately when both are applied, and how internal resample+stretch ordering affects results, is not standardized [S41][S44].
17. **PEAQ standard vs implementations.** ITU-R BS.1387-2 (2023) is in force, but research implementations differ and earlier versions had known ambiguities [S4][S22]. Which implementation/conformance variant is used matters and was not resolved here.
18. **P.835/P.501 2026 editions.** The ITU pages list 2026 editions for P.835 and P.501; their detailed content was not read in this review, and their relevance to TSM evaluation is limited to speech test material and combined noise-processing scenarios [S8][S9].

---

## 16. Sources (65)

Access date for all web sources: 2026-12-19 unless noted on the page.

### Standards and recommendations

- **[S1]** ITU-R, *Recommendation BS.1534-3 (10/2015): Method for the subjective assessment of intermediate quality level of audio systems* (MUSHRA), in force. https://www.itu.int/rec/R-REC-BS.1534-3-201510-I/en
- **[S2]** ITU-R, *Recommendation BS.1116-3 (02/2015): Methods for the subjective assessment of small impairments in audio systems*, in force. https://www.itu.int/rec/R-REC-BS.1116-3-201502-I/en
- **[S3]** ITU-R, *Recommendation BS.1284-2 (01/2019): General methods for the subjective assessment of sound quality*, in force. https://www.itu.int/rec/R-REC-BS.1284-2-201901-I/en
- **[S4]** ITU-R, *Recommendation BS.1387-2 (05/2023): Method for objective measurements of perceived audio quality* (PEAQ), in force. https://www.itu.int/rec/R-REC-BS.1387-2-202305-I/en
- **[S5]** ITU-R, *Recommendation BS.1770-5 (11/2023): Algorithms to measure audio programme loudness and true-peak audio level*, in force. https://www.itu.int/rec/R-REC-BS.1770/en
- **[S6]** ITU-T, *Recommendation P.800 (08/1996): Methods for subjective determination of transmission quality*, in force. https://www.itu.int/rec/T-REC-P.800/en
- **[S7]** ITU-T, *Recommendation P.808 (06/2021): Subjective evaluation of speech quality with a crowdsourcing approach*, in force. https://www.itu.int/rec/T-REC-P.808/en
- **[S8]** ITU-T, *Recommendation P.835 (07/2026): Subjective test methodology for evaluating speech communication systems and terminals providing noise suppression functionality*, in force. https://www.itu.int/rec/T-REC-P.835/en
- **[S9]** ITU-T, *Recommendation P.501 (07/2026): Test signals for use in telephony and other speech-based applications*, in force. https://www.itu.int/rec/T-REC-P.501/en
- **[S10]** ITU-T, *Recommendation P.862: Perceptual evaluation of speech quality (PESQ)* — withdrawn/out of date; deleted 5 January 2024; ITU directs to P.863. https://www.itu.int/rec/T-REC-P.862/en
- **[S11]** ITU-T, *Recommendation P.863 (03/2018) + Amd.1 (04/2020): Perceptual objective listening quality prediction* (POLQA), in force. https://www.itu.int/rec/T-REC-P.863/en
- **[S17]** EBU, *Tech 3253: Sound Quality Assessment Material (SQAM)*, 2008. https://tech.ebu.ch/files/live/sites/tech/files/shared/tech/tech3253.pdf

### Listening-test methodology and bias studies

- **[S12]** L. Lechler and I. Balić, "MUSHRA–1S: A scalable and sensitive test approach for evaluating top-tier speech processing systems," arXiv:2509.19219 (2025). https://arxiv.org/abs/2509.19219
- **[S13]** P. S. Varadhan et al., "Rethinking MUSHRA: Addressing Modern Challenges in Text-to-Speech Evaluation," arXiv:2411.12719 (2024/2025); OpenReview. https://arxiv.org/abs/2411.12719
- **[S14]** S. Zielinski, P. Hardisty, C. Hummersone, and F. Rumsey, "Potential biases in MUSHRA listening tests," Audio Engineering Society (2007). https://openresearch.surrey.ac.uk/esploro/outputs/conferencePresentation/Potential-biases-in-MUSHRA-listening-tests/99511094502346
- **[S15]** S. Schneider, J. Liebetrau, and T. Sporer, "Statistics of MUSHRA Revisited," 126th Audio Engineering Society Convention (2009). https://publica.fraunhofer.de/entities/publication/342f1c54-66ac-40c9-a183-8acc3ff1eaf4
- **[S16]** J. Boley and M. Lester, "Statistical Analysis of ABX Results Using Signal Detection Theory," AES 127th Convention, Paper 7826 (2009). https://www.aes.org/publications/elibrary/elibrary-page/?id=15022 ; author PDF: https://jboley.com/research/AES127_ABX.pdf

### TSM/pitch-shift papers, datasets, and evaluations

- **[S18]** J. Driedger and M. Müller, "A Review of Time-Scale Modification of Music Signals," *Applied Sciences* 6(2):57 (2016). DOI: 10.3390/app6020057. https://doi.org/10.3390/app6020057
- **[S19]** J. Driedger, M. Müller, and S. Ewert, "Improving Time-Scale Modification of Music Signals Using Harmonic-Percussive Separation," *IEEE Signal Processing Letters* 21(1):105–109 (2014). DOI: 10.1109/LSP.2013.2294023. https://doi.org/10.1109/LSP.2013.2294023
- **[S20]** J. Driedger and M. Müller, "TSM Toolbox: MATLAB Implementations of Time-Scale Modification Algorithms," DAFx 2014. https://www.audiolabs-erlangen.de/content/resources/MIR/TSMtoolbox/2014_DriedgerMueller_TSM-Toolbox_DAFX.pdf
- **[S21]** T. Roberts and K. K. Paliwal, "A Time-Scale Modification Dataset with Subjective Quality Labels," *Journal of the Acoustical Society of America* 148(1):201–210 (2020). DOI: 10.1121/10.0001567; arXiv:2006.00848. https://arxiv.org/abs/2006.00848
- **[S22]** T. Roberts and K. K. Paliwal, "An Objective Measure of Quality for Time-Scale Modification of Audio," arXiv:2006.06153 (2020). https://arxiv.org/abs/2006.06153
- **[S23]** T. Roberts, *A Time-Scale Modification Dataset with Subjective Quality Labels*, IEEE DataPort (2020). DOI: 10.21227/ny9p-rv41. https://ieee-dataport.org/open-access/time-scale-modification-dataset-subjective-quality-labels
- **[S24]** L. Fierro and V. Välimäki, "Towards Objective Evaluation of Audio Time-Scale Modification Methods," *Proceedings of the 17th Sound and Music Computing Conference*, pp. 457–462 (2020). https://research.aalto.fi/en/publications/towards-objective-evaluation-of-audio-time-scale-modification-met/
- **[S25]** E. Moliner, L. Fierro, A. Wright, M. S. Hämäläinen, and V. Välimäki, "Noise Morphing for Audio Time Stretching," *IEEE Signal Processing Letters* 31:1144–1148 (2024); arXiv:2312.14586. https://arxiv.org/abs/2312.14586
- **[S26]** S. Lubis, C. Peng, J. Carreño, and T. J. Tsai, "Variable-Rate Harmonic-Percussive Time-Scale Modification with Real-Time Playback in Python," arXiv:2609.18999 (2026). https://arxiv.org/abs/2609.18999
- **[S27]** J. Laroche and M. Dolson, "Improved Phase Vocoder Time-Scale Modification of Audio," *IEEE Transactions on Speech and Audio Processing* 7(3):323–332 (1999). DOI: 10.1109/89.759041. https://doi.org/10.1109/89.759041
- **[S28]** E. Ravelli, M. Sandler, and J. P. Bello, "Fast Implementation for Non-Linear Time-Scaling of Stereo Signals," DAFx 2005. https://www.dafx.de/paper-archive/2005/P_182.pdf
- **[S29]** D. Dorran, "Audio Time-Scale Modification," PhD thesis, Technological University Dublin (2008). https://arrow.tudublin.ie/engdoc/2/
- **[S30]** S. Kim et al., "PyTSMod: A Python Implementation of Time-Scale Modification Algorithms," ISMIR 2020 Late-Breaking Demo. https://archives.ismir.net/ismir2020/latebreaking/000017.pdf ; code: https://github.com/KAIST-MACLab/PyTSMod
- **[S31]** Z. Průša and N. Holighaus, "Phase Vocoder Done Right," arXiv:2202.07382 (2022). https://arxiv.org/abs/2202.07382
- **[S32]** S. D. Huber and B. Kollmeier, "PEMO-Q—A New Method for Objective Audio Quality Assessment Using a Model of Auditory Perception," *IEEE Transactions on Audio, Speech, and Language Processing* 14(6):1902–1911 (2006). https://ieeexplore.ieee.org/document/1709880
- **[S64]** S. Grofit and Y. Lavner, "Time-Scale Modification of Audio Signals Using Enhanced WSOLA With Management of Transients," *IEEE Transactions on Audio, Speech, and Language Processing* 16(1):106–115 (2008). DOI: 10.1109/TASL.2007.909444. https://doi.org/10.1109/TASL.2007.909444

### Objective metrics and benchmarking methodology

- **[S33]** M. Chinen, F. S. C. Lim, J. Skoglund, N. Gureev, F. O'Gorman, and A. Hines, "ViSQOL v3: An Open Source Production Ready Objective Speech and Audio Metric," QoMEX 2020; arXiv:2004.09584. https://arxiv.org/abs/2004.09584
- **[S34]** K. Kilgour, M. Zuluaga, D. Roblek, and M. Sharifi, "Fréchet Audio Distance: A Metric for Evaluating Music Enhancement Algorithms," arXiv:1812.08466 (2019). https://arxiv.org/abs/1812.08466
- **[S35]** P. Manocha, Z. Jin, R. Zhang, and A. Finkelstein, "CDPAM: Contrastive Learning for Perceptual Audio Similarity," ICASSP 2021; arXiv:2102.05109. https://arxiv.org/abs/2102.05109
- **[S36]** C. H. Taal, R. C. Hendriks, R. Heusdens, and J. Jensen, "An Algorithm for Intelligibility Prediction of Time–Frequency Weighted Noisy Speech," *IEEE Transactions on Audio, Speech, and Language Processing* 19(7):2125–2136 (2011). DOI: 10.1109/TASL.2011.2114881. https://doi.org/10.1109/TASL.2011.2114881
- **[S37]** T. Kalibera and R. Jones, "Rigorous Benchmarking in Reasonable Time," *ACM SIGPLAN Notices / ISMM 2013*, pp. 63–74. DOI: 10.1145/2464157.2464160. https://doi.org/10.1145/2464157.2464160

### Rubber Band and baseline tools

- **[S38]** Particular Programs Ltd, *Rubber Band Library* homepage (v4.0, 2024). https://breakfastquay.com/rubberband/
- **[S39]** Rubber Band Library 4.0.0 API documentation, `RubberBand::RubberBandStretcher` and overview. https://breakfastquay.com/rubberband/code-doc/ ; https://breakfastquay.com/rubberband/code-doc/classRubberBand_1_1RubberBandStretcher.html
- **[S40]** Rubber Band Library, *Integration notes and examples* (options, latency, pull model, start pad/delay). https://breakfastquay.com/rubberband/integration.html
- **[S41]** Rubber Band Library, *Technical notes* (R2 engine description, phase resets, lamination, pitch via resampling, references). https://breakfastquay.com/rubberband/technical.html
- **[S42]** Rubber Band Library, command-line utility help/usage text (time/tempo/pitch/frequency semantics, options, clipping, pitch map). https://breakfastquay.com/rubberband/usage.txt
- **[S43]** Rubber Band Library, *CHANGELOG* (v3.0–v4.0 features and fixes). https://github.com/breakfastquay/rubberband/blob/default/CHANGELOG
- **[S44]** C. Cannam, "Performance improvements in Rubber Band Library," The Breakfast Post, 30 September 2022 (R2 vs R3 vs R3-short CPU/latency measurements, resampler/FFT options). https://thebreakfastpost.com/2022/09/30/performance-improvements-in-rubber-band-library/
- **[S45]** Particular Programs Ltd, "Rubber Band Library version 4.0.0 released," 25 October 2024. https://breakfastquay.com/news/20241025.html
- **[S46]** O. Parviainen, *SoundTouch Audio Processing Library* (tempo, pitch, rate; documentation). https://www.surina.net/soundtouch/
- **[S47]** *Sonic* library (waywardgeek/sonic), GitHub. https://github.com/waywardgeek/sonic
- **[S48]** librosa documentation, `librosa.effects.time_stretch` (rate > 1 speeds up; output length round(n/rate)). https://librosa.org/doc/0.10.2/generated/librosa.effects.time_stretch.html
- **[S49]** zplane, *ELASTIQUE SDK — Time Stretching & Pitch Shifting Technology* (commercial product page). https://licensing.zplane.de/technology/elastique
- **[S65]** Signalsmith Audio, *signalsmith-stretch* (C++ polyphonic pitch/time library, MIT). https://github.com/Signalsmith-Audio/signalsmith-stretch

### Corpora and benchmark resources

- **[S50]** SigSep, *MUSDB18* dataset. https://sigsep.github.io/datasets/musdb.html
- **[S51]** MTG, *MTG-Jamendo Dataset* (metadata, scripts, baselines). https://github.com/MTG/mtg-jamendo-dataset
- **[S52]** M. Defferrard et al., *FMA: A Dataset for Music Analysis*. https://github.com/mdeff/fma
- **[S53]** Google Magenta, *The MAESTRO Dataset* (v3.0.0). https://magenta.withgoogle.com/datasets/maestro
- **[S54]** D. Povey et al., *LibriSpeech ASR corpus*, OpenSLR SLR12. https://www.openslr.org/12
- **[S55]** J. Yamagishi, C. Veaux, and K. MacDonald, *CSTR VCTK Corpus (version 0.92)*, University of Edinburgh DataShare (2019), DOI: 10.7488/ds/2645. https://datashare.ed.ac.uk/handle/10283/3443
- **[S56]** *TIMIT Acoustic-Phonetic Continuous Speech Corpus* (LDC93S1), Linguistic Data Consortium. https://catalog.ldc.upenn.edu/LDC93S1
- **[S57]** Mozilla, *Common Voice* datasets. https://commonvoice.mozilla.org/en/datasets
- **[S58]** E. Fonseca, X. Favory, J. Pons, F. Font, and X. Serra, *FSD50K* (2020), Zenodo. https://zenodo.org/records/4060432
- **[S59]** G. Tzanetakis and P. Cook, "Musical Genre Classification of Audio Signals," *IEEE Transactions on Speech and Audio Processing* 10(5):293–302 (2002), DOI: 10.1109/TSA.2002.800560 (GTZAN dataset). https://doi.org/10.1109/TSA.2002.800560
- **[S60]** B. L. Sturm, "The GTZAN dataset: Its contents, its faults, their effects on evaluation, and its future use," arXiv:1306.1461 (2013). https://arxiv.org/abs/1306.1461
- **[S61]** *timepitch-bench* — third-party reproducible performance/quality benchmark harness for Signalsmith Stretch, SoundTouch, Rubber Band v4.0.0, libsamplerate, r8brain (unvalidated by peer review). https://github.com/syshlted/timepitch-bench
- **[S62]** HMC-MIR, *TSMRealTime* — code for the 2026 variable-rate HPS-TSM study. https://github.com/HMC-MIR/TSMRealTime
- **[S63]** T. Roberts, *zygurt/TSM* — MATLAB implementations accompanying the TSM dataset/objective measure. https://github.com/zygurt/TSM

**Source count: 65 unique sources** (S1–S65). Of these, 11 are ITU/EBU recommendation pages (S1–S11, S17), 5 are listening-test methodology/bias papers (S12–S16), 15 are TSM/pitch-shift papers or datasets (S18–S32, S64), 5 are objective metrics/benchmarking methodology (S33–S37), 11 are Rubber Band/baseline tool documentation (S38–S49, S65), and 18 are corpora/benchmark resources (S50–S63). Some tool entries (S39) link two related documentation pages.

---

*End of document. Knowledge acquisition only; no algorithm selection or implementation is made or implied.*

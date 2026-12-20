# Second native-stretch research round — documentation and strategy synthesis

Date: 2026-12-19.
Status: **research and independent advice only; no new DSP or integration was implemented in this round**.

## Executive synthesis

- No public document was found that specifies a complete, product-ready route to Rubber Band R3 quality. The useful new material explains mechanisms and failure modes; it does not expose a missing drop-in recipe.
- The proposed `HpsMr` dual-resolution branch has positive evidence for the dense 0.5× losses, but cannot explain the speech/acoustic losses. Its two independent phase accumulators and valley crossover are an extrapolation, not an architecture validated by the cited literature.
- Multi-resolution literature repeatedly identifies cross-resolution phase coherence, split partials, and resolution-transition/crossover regions as artifact sites. A full streaming `HpsMr` implementation should not begin before an offline component test passes close-partial and crossover gates.
- **Signalsmith is not an untested alternative.** It was integrated and rejected by the owner on music against R3 on 2026-10-24 despite better sine metrics. Its design article remains useful mechanism documentation. Gemini's initial recommendation was corrected on this point.
- **Bungee Basic is the one surveyed, suitably licensed existing music engine without a SoundApp listening verdict.** Gemini recommends testing it before further custom DSP because it is cheaper to falsify and directly serves the proprietary-distribution goal. MPL-2.0 is weak file-level copyleft, not the same as an owned or MIT engine; proprietary larger works are possible with MPL compliance.
- RTPGHI remains implemented but unheard. Its K1 miss was narrow; K2 was a material stretched-noise level failure. A listening round would close an open question but is not required before offline research and should not be presented as a likely turnkey replacement.

## Reconciled recommendation

There are two different next paths, and neither has been started:

1. **Fastest product-reuse answer:** a bounded standalone Bungee Basic CLI and quality-lab comparison, with a four-hour build stop and one-day total cap. This is Gemini's revised first choice if MPL-2.0 is acceptable to the owner.
2. **Owned-engine research answer:** an offline-only dual-resolution harmonic-core component test, not streaming `HpsMr`. It must pass the existing M1 close-partial, M2 crossover, and M4 sustained-material gates before queues, dynamic parameters, allocation work, or SoundApp integration are considered. This is DeepSeek's recommended implementation slice.

A zero-code RTPGHI blind round remains available when the owner is well enough to listen. It should use the same seven cells plus null control and artifact notes. No listening is requested as part of this research report.

## New documentation found by DeepSeek

### N1 — SELEBI: Percussion-aware Time Stretching via Selective Magnitude Spectrogram Compression by Nonstationary Gabor Transform

Natsuki Akaishi, Nicki Holighaus, Kohei Yatabe, 2026. [arXiv:2602.16421](https://arxiv.org/abs/2602.16421); [demos](https://natsukiakaishi.github.io/selebi/).

- Preprint submitted to IEEE, not peer-reviewed. The orchestrator independently verified the arXiv identity, abstract, submitted status, and perfect-reconstruction/adaptive-window claims.
- Attributes percussion smearing to a time-scale mismatch between the smeared magnitude spectrogram and localized synthesized phase.
- Uses a nonstationary Gabor transform with adaptive windows/hops and smooth transitions rather than arbitrarily switching FFT sizes.
- Useful lesson: magnitude/phase time consistency matters, and invertible variable-resolution framing is safer than hard resolution switching.
- Limits: 22.05 kHz, slowing ratios 2/4, no stereo evaluation, high oversampling. Not a bounded SoundApp implementation candidate.

### N2 — The Design of Signalsmith Stretch

Geraint Luff, 2023. [Author technical note](https://www.geraintluff.co.uk/writing/2023/stretch-design/).

- The orchestrator independently verified the article's weighted complex phase prediction and loudest-channel/inter-channel-phase-difference descriptions through indexed source text.
- Blends multiple horizontal/vertical phase predictions as complex weighted averages; preserves stereo by copying the input IPD after prediction from the loudest channel.
- Explains transient copies from overlapping blocks plus vertical phase scaling and discusses non-linear frequency mapping around strong harmonics.
- Useful lesson: our shared-reference stereo approach is not inherently wrong; F4 is the special case of different frequencies occupying one lock region.
- This is mechanism documentation only. The algorithm itself was already rejected by owner listening; exact old options/WAVs were not retained.

### N3 — Enhancing the Quality of Audio Transformations Using the Multi-Scale Short-Time Fourier Transform

Nicolas Juillerat, Stefan Müller Arisona, Simon Schubiger-Banz, IASTED SIP 2008. [Paper](https://www.pitchtech.ch/Confs/SIP2008/623-054.pdf); [companion page](https://www.pitchtech.ch/Confs/SIP2008/index.html).

- Peer-reviewed conference paper; no formal listening test found.
- Represents transient layers with one homogeneous DFT grid and different effective windows; locks transformation parameters across layers/channels through a common signal.
- The orchestrator independently verified indexed paper text stating that locking prevents undesirable phase cancellation/interference between layers.
- Useful lesson: independent resolution phase accumulators cannot simply be summed with an assumption of coherence.

### N4 — Automatic technique in frequency domain for near-lossless time-scale modification of audio

Jordi Bonada, ICMC 2000. [Paper](http://www.mtg.upf.edu/files/publications/icmc00-bonada.pdf); [record](https://mtg.upf.edu/node/163).

- Peer-reviewed conference paper with informal listening, not a formal trial.
- Uses parallel window sizes, peak continuation across channels, time-varying cuts placed to avoid splitting peaks, selective original phase at attacks, and stereo peak phase-difference preservation.
- Useful lesson: a multi-resolution crossover should be peak-aware and phase-aware; a smoothed spectral-valley cut alone is not proven sufficient.
- The paper's own limitations include attack characterization, very low-pitch phase alignment, and computational cost.

### N5 — Phase-vocoder: about this phasiness business

Jean Laroche, Mark Dolson, IEEE WASPAA 1997. [DOI](https://doi.org/10.1109/ASPAA.1997.625603); [PDF](https://www.ee.columbia.edu/~dpwe/papers/LaroD97-phasiness.pdf); [open full text](https://quod.lib.umich.edu/i/icmc/bbp2372.1997.019?rgn=main;view=fulltext).

- Foundational peer-reviewed phase-coherence paper; informal listening.
- Explains horizontal/vertical coherence, channel-crossing phase jumps, peak regions of influence, and peak following across frames.
- The orchestrator independently verified the paper identity and its phase-coherence/peak-locking claims through two indexed full-text sources.
- Useful lesson: peak selection, peak continuity, initial phase, and locking strength interact. This helps explain why the bundled HpsFix changes could trade one artifact for another.
- Peak following is a genuinely untried single-variable idea, but HpsFix makes another phase-core bundle a poor next step.

### N6 — Transient detection and preservation in the phase vocoder

Axel Röbel, ICMC 2003. [HAL record](https://hal.science/hal-01161125).

- Peer-reviewed conference paper. HAL PDF access was bot-blocked; abstract and indexed full text were checked by the research agent, not independently reread in full by the orchestrator.
- Uses spectral-peak group delay for transient detection and selectively reinitializes phase at selected peaks without globally resetting the frame or forcing unity stretch.
- Useful for a future transient-only experiment; it does not address close-partial resolution or the sustained harmonic core.

### N7 — Stereo Time-Scale Modification Using Sum and Difference Transformation

Timothy Roberts, Kuldip K. Paliwal, ICSPCS 2018. [DOI](https://doi.org/10.1109/ICSPCS.2018.8631776); [accepted manuscript record](https://research-repository.griffith.edu.au/items/2bcda8c1-0c37-4095-8382-b56f7ea0b811).

- Peer-reviewed paper with a 12-listener double-blind test and objective stereo phase/balance measurements.
- M/S processing improves on naive independent-channel TSM; the frame variant handles changing balance better than whole-file processing.
- Useful for an isolated stereo experiment only. It does not target the four harmonic-core losses.
- F4-style 440/442 Hz detuning was not tested; M/S could move that problem into close-frequency beating in the difference channel.

### N8 — Automatic Adaptation of the Time-Frequency Resolution for Sound Analysis and Re-Synthesis

Marco Liuni, Axel Röbel, Ewa Matusiak, Marco Romito, Xavier Rodet, IEEE TASLP 2013. [DOI](https://doi.org/10.1109/TASL.2013.2239989); [paper](http://articles.ircam.fr/textes/Liuni13a/index.pdf).

- Peer-reviewed journal paper with reconstruction analysis and a 43-listener perceptual test.
- Identifies reconstruction error near resolution-choice transitions and overlapping weighting masks.
- The orchestrator independently verified the paper's reported conclusion that adaptive resolution only **slightly** surpassed the best fixed window per sound.
- Useful lesson: adaptive resolution is not a guaranteed large perceptual win. The crossover deserves a falsification gate before implementation investment.

### N9 — Real Time Pitch Shifting with Formant Structure Preservation Using the Phase Vocoder

Michał Lenarczyk, Interspeech 2017. [Record and PDF](https://www.isca-archive.org/interspeech_2017/lenarczyk17_interspeech.html).

- Two-page speech-only Show & Tell, not polyphonic-music evidence.
- Uses spectral whitening/inverse filtering, envelope restoration, and high-band noise extension for downshifting.
- Not implicated in the current four losses: all are pitch 0 and both engines shift formants in those comparisons. Keep for a later formant mode.

### N10 — A Novel Transient Handling Scheme for Time Stretching Algorithms

Frederik Nagel, Andreas Walther, AES 2009. [AES record](https://www.aes.org/e-lib/browse.cfm?elib=15121); [Fraunhofer record](https://publica.fraunhofer.de/entities/publication/a1b28cbb-8e6d-4f2a-ab67-10beff1a1187).

- Paywalled; abstract and indexed excerpts only, with no formal listening test visible.
- Stores and reinserts transients with guard intervals and tapers while stretching the quasi-stationary residual.
- Closely related to the already rejected onset-segment direction. It does not solve the sustained harmonic losses.

## What this changes in the current plan

- `HpsMr` must not be treated as a guaranteed all-four-cells solution. F1 already says window size does not explain speech/acoustic; the new sources add concrete coherence/crossover risks.
- The old Gate 2 requirement that `HpsMr` fix all four R3-win cells is logically mismatched to its mechanism. An offline component should first be judged on close partials and crossover stability, with HPS v2's win/ties retained as regression guards if it later reaches listening.
- Do not tune the HPS mask, switch globally to N=4096, add formant correction for pitch-0 losses, revive the HpsFix bundle, or combine stereo/grain changes with the resolution test.
- F3 grain transposition is proven on synthetic probes, but its energy contribution in the four losing real excerpts is unmeasured. Gemini correctly identifies that as a missing diagnostic before more grain work.
- F4 stereo capture is real but separate. Shared-reference/IPD preservation is used in published systems; neither blanket independent channels nor an M/S wrapper is an automatic fix.

## Bounded experiment definitions

### Bungee Basic product-reuse screen — Gemini's revised first choice

- Verify MPL-2.0 acceptability before integration. Bungee's official repository identifies the open library as MPL-2.0; the orchestrator independently checked that current claim.
- Build only a standalone CLI wrapper matching `stretch-render --in/--out/--pitch/--tempo`; stop if the C++20/Eigen/PFFFT build exceeds four hours.
- Run the diverse profile against R3, then one balanced seven-pair/null blind round only if automated results are sane. Require one-line artifact notes on non-ties.
- Pass to live opt-in audition only with valid null, no catastrophic 0.5× or speech/acoustic failure, acceptable CPU/latency, and at most two R3 wins in the seven cells. A partial pass limited to 0.5× should be reported as a product trade-off, not silently threshold-tuned.
- This evaluates reuse, not creation of an owned engine. Signalsmith should not be rerun merely to repeat the October rejection.

### Offline dual-resolution component — owned-engine path

- No streaming queues, dynamic parameters, live integration, no-allocation work, grains, HpsFix, or stereo changes.
- Reuse HPS v2 and only add the 2N low/N high harmonic split specified in document 12.
- M1: at least 12 dB lower inter-partial spur than HPS v2, frequencies within ±2 cents, no worse 5–50 Hz AM.
- M2: no crossover-induced frequency error, modulation, sidebands, or THD+N regression beyond the existing document-12 gates.
- M4: no sustained harmonic/speech/acoustic regression beyond the existing document-12 gates.
- M1/M2 failure stops the branch before streaming. Passing earns a limited listening test on resolution-implicated pairs 1/2 with pairs 3/4/7 as regression guards.

### RTPGHI listening closure — zero DSP code

- Existing renders can produce a balanced seven-pair/null bundle.
- The original K4 gate requires at least two of four R3-win cells to become tie/win, including speech or acoustic, without losing HPS v2's pair-3 win or pair-4/7 ties.
- Failure gives a perceptual rejection rather than an objective-gate-only rejection. Passing would justify a separately scoped transient layer, not immediate integration.

## Separate proprietary-distribution issue

Document 04 §12.2 already records that the pinned FFmpeg bundle identifies itself as `win64-gpl-shared` while distribution notes describe LGPL. Replacing Rubber Band alone therefore does **not** complete proprietary-license clearance. This needs a separate dependency/licensing pass before a commercial release.

## Verification boundaries

- No Rubber Band GPL implementation source or source-derived documentation was used.
- DeepSeek supplied ten sources and marked preprint/paywall/bot-protection limits. The orchestrator independently spot-checked the load-bearing N1, N2, N3, N5, and N8 claims and Bungee's current MPL-2.0 statement; this was not a full reread of every paper.
- Gemini supplied strategy advice, not measurements. Its initial Signalsmith premise was corrected against the 2026-10-24 owner verdict before this synthesis.
- No candidate verdict changes without listening. No code was written and no owner decision is required by this document.

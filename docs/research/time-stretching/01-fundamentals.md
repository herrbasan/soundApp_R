# Time-Stretch Fundamentals (01): Knowledge Base for Judging TSM Algorithms

**Scope:** knowledge acquisition for time-scale modification (TSM) of audio. This document does **not** select or recommend a soundApp design.<br>
**Evidence labels:** `[EST]` established definition/derivation or consensus fact; `[SRC]` claim, measurement, or interpretation reported by a cited source; `[INF]` inference/derived implication of this document, not directly measured in the cited work.<br>
**Convention:** time-scale factor \(\alpha = T_{\text{out}}/T_{\text{in}}\). Some papers call the inverse "speed factor"; always check the definition [EST].

## 1. Problem Definition: TSM, Resampling, and Pitch Shifting

- **TSM** changes duration while (ideally) preserving pitch, timbre, and spectral content [SRC S16, S25]. It is not the same operation as resampling [EST].
- **Resampling** to a new rate \(F_{\text{out}}\) and replaying at the original rate \(F_{\text{in}}\) changes duration and pitch together: duration factor \(r=F_{\text{out}}/F_{\text{in}}\), pitch factor \(p=1/r=F_{\text{in}}/F_{\text{out}}\); formants move with the pitch ("chipmunk" effect for upward shifts) [SRC S16, S25].
- **Pitch shifting** changes pitch without changing duration. One standard construction is resample by \(r=1/p\), then apply TSM with \(\alpha=p\) to restore duration [SRC S16]. Example: 44.1 kHz resampled to 22.05 kHz doubles pitch and halves duration; TSM \(\alpha=2\) restores length [S16].
- **Linear TSM** uses constant \(\alpha\). **Non-linear TSM** follows a strictly increasing time-stretch map \(\tau:\mathbb{R}\to\mathbb{R}\) from input time to output time; frame positions follow \(\tau^{-1}\) [SRC S16].
- TSM is difficult because audio mixes sustained harmonic partials, impulsive transients, noise/textures, and polyphony. Driedger & Müller conclude that **no single TSM method copes with all signal types equally well** [SRC S16]. Noise/texture is a known weak point of classical methods [SRC S26].

**Core relation** (analysis hop \(H_a\), synthesis hop \(H_s\), samples; \(a_a,a_s\) same quantities in Průša's notation):

\[
\alpha=\frac{T_{\text{out}}}{T_{\text{in}}}=\frac{H_s}{H_a}=\frac{a_s}{a_a},\qquad H_a\approx H_s/\alpha
\tag{1}
\]

\(\alpha>1\) stretches/slows; \(\alpha<1\) compresses/speeds up [SRC S16, S21, S25]. For non-linear TSM with synthesis instants \(s_m=mH_s/F_s\): \(a_m=\tau^{-1}(s_m)\) [S16].

## 2. Time-Domain Families: OLA, SOLA, WSOLA, TD-PSOLA

### 2.1 Generic frame relocation and OLA
Frames are cut at analysis positions, windowed, moved to synthesis positions, and overlap-added. With frame \(x_m(r)=x(r+mH_a)\) and window \(w\), a normalized time-domain OLA is [EST/SRC S16]:

\[
y_m(r)=\frac{w(r)\,x_m(r)}{\sum_n w(r-nH_s)},\qquad y(n)=\sum_m y_m(n-mH_s)
\tag{2}
\]

For a Hann window with \(H_s=N/2\), \(\sum_n w(r-nH_s)=1\) [S16]. Plain OLA produces discontinuities/clicks and amplitude fluctuations on harmonic signals because it ignores waveform phase; it preserves noise-like and transient material surprisingly well when the frame is very short [SRC S16, S17].

### 2.2 SOLA (synchronized/synchronous overlap-add)
SOLA aligns successive frames before overlap-add using a similarity criterion, typically cross-correlation, and adjusts the synthesis position by the best alignment offset [SRC S4, S31]:

\[
k_i=\arg\max_k R_i(k),\qquad
R_i(k)=\frac{\sum_r y_{\text{prev}}(r)\,x_i(r+k)}
{\sqrt{\sum_r y_{\text{prev}}(r)^2\sum_r x_i(r+k)^2}}
\tag{3}
\]

The synthesis shift becomes \(S_s^{(i)}=S_s^{(i)}+k_i-k_{i-1}\) [SRC S31]. Consequences: variable overlap/synthesis shift can prevent exact scaling; correlation search is expensive (reported as \(O(N^2)\) per frame in [S31]); SOLAFS fixes synthesis spacing for exact scaling [SRC S31]. It was developed for speech; quality depends on waveform similarity.

### 2.3 WSOLA (waveform-similarity overlap-add)
WSOLA fixes the synthesis grid and moves the next analysis frame within \(\pm\Delta_{\max}\) to match the "natural continuation" of the previous frame [SRC S8, S16]. With \(H_a=H_s/\alpha\), natural continuation \(\tilde x_m(r)=x(r+mH_a+\Delta_m+H_s)\), and extended search region \(x^+_{m+1}\) around \((m+1)H_a\) [S16]:

\[
\Delta_{m+1}=\arg\max_{\Delta\in[-\Delta_{\max},\Delta_{\max}]}
\sum_r \tilde x_m(r)\,x^+_{m+1}(r+\Delta)
\tag{4}
\]

Then \(x'_{m+1}(r)=x(r+(m+1)H_a+\Delta_{m+1})\); windowing/OLA follows Eq. (2) [S16]. Practical rule: frame must span at least one period of the dominant periodicity, and \(\Delta_{\max}\) at least half a period; Driedger's common choice is \(N=50\) ms, \(\Delta_{\max}=25\) ms [SRC S16].

**WSOLA failure modes:** transient **doubling/stuttering** when stretching (\(\alpha>1\)); transient **skipping** when compressing (\(\alpha<1\)); **warbling** on polyphony because only the most prominent periodicity can be aligned; residual phase jumps from other sources [SRC S16]. Explicit transient detectors can freeze the analysis hop near onsets to reduce these artifacts [SRC S16]. [S31] argues WSOLA/SOLA do not always attain exact scaling; this depends on formulation/implementation [SRC/INF].

### 2.4 TD-PSOLA (time-domain pitch-synchronous overlap-add)
TD-PSOLA places analysis windows at pitch marks (glottal epochs/periods), typically spanning 2–3 pitch periods; time scaling repeats/discards pitch-synchronous segments, while pitch scaling changes the spacing/resampling of periods; synthesis is overlap-add [SRC S6, S9, S31]. Variants: FD-PSOLA (frequency-domain, flexible spectral control) and LP-PSOLA (on LP residual) [SRC S6, S31].
**Strengths/limits:** efficient for speech and real-time synthesis [SRC S6]; accurate pitch marks are essential; inaccurate marks cause spectral, pitch, and phase mismatch [SRC S31]; speech-focused, pitch-mark dependent, and generally unsuited to arbitrary polyphonic music [SRC S9, S16]. Time scaling preserves the local period length (pitch); pitch shifting by changing period spacing avoids resampling the whole spectrum, which is why PSOLA is associated with formant-preserving speech pitch modification [EST/SRC S31].

## 3. Frequency-Domain: The Classic Phase Vocoder

### 3.1 STFT analysis and reconstruction
The phase vocoder was introduced by Flanagan & Golden using short-time amplitude and phase-derivative spectra [SRC S1]; the modern FFT analysis/synthesis form is attributed to Portnoff [SRC S2, S21]. Let \(N\) be window/FFT length, \(w[r]\) a window, \(F_s\) sample rate, \(m\) frame index, \(k\) bin index:

\[
X_a(m,k)=\sum_{r=-N/2}^{N/2-1}x(mH_a+r)\,w[r]\,e^{-j2\pi kr/N},\qquad
\phi_a(m,k)=\arg X_a(m,k)
\tag{5}
\]

The bin centre angular frequency is \(\Omega_k=2\pi k/N\) rad/sample; frequency \(F_k=kF_s/N\) Hz [S16]. A modified STFT is generally **not** the STFT of any signal; the least-squares reconstruction (Griffin–Lim) is weighted overlap-add of IFFT frames [SRC S3, S16]:

\[
x_{\mathrm{mod},m}(r)=\frac1N\sum_{k=0}^{N-1}X_{\mathrm{mod}}(m,k)e^{j2\pi kr/N},\qquad
y_m(r)=w(r)\,\frac{x_{\mathrm{mod},m}(r)}{\sum_n w(r-nH_s)^2}
\tag{6}
\]

with \(y(n)=\sum_m y_m(n-mH_s)\); for Hann windows at hop \(N/2\), \(\sum_n w(r-nH_s)=1\), while the \(w^2\) synthesis normalisation is required for modified-STFT reconstruction [S16]. Modified STFT inversion is an approximation unless consistency is enforced; iterative Griffin–Lim estimates a signal from modified magnitude [SRC S3].

### 3.2 Instantaneous frequency and phase unwrapping
Each bin has coarse frequency \(\Omega_k\), but phase evolution refines it. Define the principal-value wrapper \(\operatorname{wrap}_{2\pi}(z)=z-2\pi\,\mathrm{round}(z/2\pi)\) [EST; cf. S21]. With \(\phi_a(m,k)\) in radians, the phase-vocoder instantaneous angular frequency estimate is [EST/SRC S16, S21]:

\[
\widehat{\omega}_k(m)=\Omega_k+\frac{1}{H_a}
\operatorname{wrap}_{2\pi}\!\left(\phi_a(m+1,k)-\phi_a(m,k)-\Omega_k H_a\right)
\tag{7}
\]

Equivalently in Hz, \(\hat f_k(m)=F_s\widehat{\omega}_k(m)/(2\pi)\); in Driedger's cycles-normalized notation, \(F_{\mathrm{IF}}=kF_s/N+\Psi(\phi_2-(\phi_1+(kF_s/N)\Delta t))/\Delta t\), \(\Delta t=H_a/F_s\), with \(\Psi\) wrapping to \([-0.5,0.5)\) [SRC S16]. The wrap assumes the true frequency lies within \(\pm\pi/H_a\) of the bin centre; if the hop is too large, unwrapping gives wrong (aliased/octave) estimates [EST/SRC S10]. For Hann/Hamming windows Puckette requires \(H\le N/4\); for Kaiser \(H\le N/6\) [SRC S10]. Laroche & Dolson report that phase locking permits 50% overlap, versus the usual 75% minimum overlap for phase-vocoder TSM [SRC S11].

### 3.3 Phase propagation and synthesis
Starting with \(\psi(0,k)=\phi_a(0,k)\), propagate synthesis phase at the synthesis hop (or use trapezoidal integration of \(\widehat\omega\) over adjacent analysis frames) [SRC S16, S21]:

\[
\psi(m+1,k)=\operatorname{wrap}_{2\pi}\!\left(\psi(m,k)+H_s\,\widehat{\omega}_k(m)\right),\qquad
X_{\mathrm{mod}}(m,k)=|X_a(m,k)|\,e^{j\psi(m,k)}
\tag{8}
\]

Průša's equivalent time-derivative form is \((\Delta_t\phi_a)(m,n)=\frac{1}{a_a}[\phi_a(m,n)-\phi_a(m,n-1)-2\pi m a_a/N]_{2\pi}+2\pi m/N\), and \(\phi_s(m,n)=\phi_s(m,n-1)+a_s(\Delta_t\phi_a)(m,n)\), optionally trapezoidal [SRC S21]. For constant frequency, Eq. (8) advances phase by the true frequency times \(H_s\), so the partial remains at its original frequency while frames are relocated [EST].

### 3.4 Horizontal and vertical phase coherence
- **Horizontal coherence:** phase continuity of a given component across consecutive frames (time axis); standard phase propagation enforces this [SRC S16, S30].
- **Vertical coherence:** phase relationships among frequency bins within one frame (frequency axis). A single sinusoid excites several adjacent bins with a characteristic relative-phase pattern; independent bin propagation destroys it [SRC S10, S11, S16, S30].
- **Phasiness:** loss of vertical coherence gives a reverberant/"echo"/"loss of presence"/"less bite" coloration; also causes beating/amplitude errors between adjacent bins [SRC S10, S11, S16, S21].
- **Transient smearing:** the stationary-sinusoid model and long analysis window spread impulsive events; the classical PV ignores the frequency-direction phase derivative (local group delay), which is zero only for pure stationary sinusoids [SRC S21; also S16, S30].

### 3.5 Phase locking: Puckette, identity, and scaled locking
Puckette proposed locking adjacent channels to reduce interference/reverberation, using a weighted complex sum of neighbouring channels with sign alternation [SRC S10]. Laroche & Dolson introduced peak-based locking [SRC S11; reviewed in S16, S30, S21]:
- Find spectral peaks \(p\in P_m\) (local maxima of \(|X_a(m,k)|\)); assign each bin \(k\) to a peak's **region of influence** \(R_p\) (e.g., nearest peak / midpoint between adjacent peaks) [SRC S11, S16, S21].
- Propagate the peak phase \(\psi(m,p)\) with Eq. (8) (or another phase method); lock other bins to the peak, preserving their within-frame offset [SRC S11, S16]:

\[
\psi(m,k)=\psi(m,p)+\beta\left(\phi_a(m,k)-\phi_a(m,p)\right),\qquad k\in R_p
\tag{9}
\]

\(\beta=1\) is **identity phase locking**: exact original relative phase offsets are retained [SRC S11, S16]. \(\beta>1\) is **scaled phase locking**: Laroche & Dolson report that \(\beta=\alpha\) reduces residual phasiness for large \(\alpha\) at 75% overlap, while at 50% overlap \(\beta\) must stay closer to 1 to avoid roughness [SRC S11]. They report a factor-of-two computational cost reduction, partly because phase unwrapping is needed only at peaks and 50% analysis overlap becomes usable [SRC S11]. Peak-picking/tracking errors remain a failure mode [SRC S10, S30]. Identity locking is not a complete transient solution [SRC S21].

### 3.6 Phase-gradient extension
Průša & Holighaus estimate both time and frequency partial derivatives of STFT phase and integrate them hierarchically (max-heap propagation, RTPGHI/PGHI), without explicit peak picking, peak tracking, or transient detection; they report avoiding typical PV artifacts even for extreme stretching [SRC S21]. Their centered time derivative requires frames \(n-1,n,n+1\) (one future frame of lookahead) [SRC S21; latency implication INF]. Listening tests at \(\alpha=1.5,2\) found classical PV worse; commercial élastique/IRCAM TS/Melodyne competitive, with IRCAM's active transient preservation rated slightly better on some complex mixes [SRC S21].

### 3.7 Typical classic-PV artifacts
Phasiness, transient smearing/pre-echo, softened attacks, amplitude modulation/beating, loss of clarity, pitch/unwrapping errors, and high cost from large overlap [SRC S10, S11, S16, S21, S25]. Long windows improve frequency resolution (often ~100 ms) but worsen time localization; short windows resolve transients but degrade frequency estimation [SRC S16, S30].

## 4. Transients, Separation, and Transient-Aware Hybrids

### 4.1 Why transients break frame/phase methods
Transients are broadband, non-stationary events whose time localization is encoded in phase structure across frequency; phase propagation assumes slowly varying sinusoids [SRC S21, S30]. Phase-vocoder output smears attacks and may add pre-echo [SRC S21, S25]; WSOLA doubles/skips transients [SRC S16]; plain OLA with very short frames handles noise/transients well but damages harmonics [SRC S16, S17]. Fierro et al. note conventional methods degrade heavily at \(\alpha\ge4\) [SRC S25].

### 4.2 Explicit transient detection / phase reset
Detect transient regions, reinitialize phases and/or freeze stretch (\(\alpha=1\)) there, then compensate elsewhere; alternatives cut transients out, linearly predict/fill gaps, stretch the rest by PV, and reinsert transients [SRC S16, S17, S30]. Problems: detector errors directly affect output; resetting all bins destroys stationary partials from other sources; forcing \(\alpha=1\) requires compensation and is difficult with dense transients; boundaries of reinserted transients can click [SRC S17, S30]. Röbel's refined proposal resets only selected spectral peaks without forcing local stretch changes [SRC S30].

### 4.3 Harmonic/percussive separation (HPS) and STN masks
Median filtering of the magnitude spectrogram separates horizontal (time-persistent, harmonic) from vertical (frequency-broad, percussive) structure [SRC S15, S16, S24]:

\[
\tilde Y_h(m,k)=\operatorname{median}\{Y(m-\ell_h,k),\dots,Y(m+\ell_h,k)\},\quad
\tilde Y_p(m,k)=\operatorname{median}\{Y(m,k-\ell_p),\dots,Y(m,k+\ell_p)\}
\tag{10}
\]

Binary masks: \(M_h=1[\tilde Y_h>\tilde Y_p]\), \(M_p=1-M_h\) [SRC S16]. Soft STN masks use tonalness/transientness [SRC S25; S24]:

\[
R_s=\frac{\tilde Y_h}{\tilde Y_h+\tilde Y_p},\quad
R_t=1-R_s=\frac{\tilde Y_p}{\tilde Y_h+\tilde Y_p},\quad
S=f(R_s),\ T=f(R_t),\ N=1-S-T
\tag{11}
\]

where \(f(a)=1\) for \(a\ge\beta_U\), \(\sin^2(\frac{\pi}{2}\frac{a-\beta_L}{\beta_U-\beta_L})\) for \(\beta_L\le a<\beta_U\), else 0; Fierro uses \(\beta_U=0.8,\beta_L=0.7\), with a two-stage decomposition (large window separates sines from transient+noise residual; short window separates transients) [SRC S25, S24]. Masks are applied to the complex STFT for perfect-reconstruction soft separation [SRC S24].

### 4.4 Component-specific TSM hybrids
- **HPS-TSM:** PV with identity phase locking (large frame, e.g. 4096 at 22.05 kHz) on the harmonic component; short-frame OLA (e.g. 256 samples) on the percussive component; sum the results [SRC S17, S16]. This avoids explicit transient detection; transients may be slightly doubled by OLA but short frames make doubling inaudible [SRC S16, S17]. Listening test (22 listeners, \(\alpha=1.2,1.8\), 10 excerpts) found HPS and commercial élastique significantly better than PV/IPL/WSOLA/transient-preserving PV; HPS best on percussive excerpts; method degrades when separation parameters/signals mismatch [SRC S17].
- **Fuzzy phase vocoder:** each bin receives continuous membership in tonal/noisy/transient classes, and phase propagation is handled differently per bin without explicit component decomposition [SRC S18]. Listening tests found slightly better quality than a state-of-the-art algorithm at large \(\alpha\), roughly equal to a commercial algorithm; all methods were signal-dependent, and it was less good on drum solo/noise+transient-only material [SRC S18].
- **STN + neural noise:** Fierro et al. process sines with PV+IPL, preserve/relocate transients, and resynthesize noise with a WaveNet conditioned on CQT spectrograms; envelope post-processing compensates pre-echo [SRC S25]. At \(\alpha=4,8\) on environmental sounds, 14 listeners rated it better than four baselines for most samples (exception: rooster); fixed representation, 4 h training data, ~200 h GPU training [SRC S25].
- **Noise morphing:** STN decomposition; noise is stretched by morphing time-interpolated log-magnitude spectra with white-noise excitation; authors report better subjective quality across factors, especially extreme stretching [SRC S26].
- **Nonstationary Gabor (NSGF) / adaptive PV:** uses adaptive resolution and adaptive phase locking; keeps stretch = 1 during attack transients and reinitializes selected channels [SRC S20]. See §5.

### 4.5 What the record supports
There is no universal winner: HPS excels on percussive mixtures, fuzzy PV on mixed music, NSGF/PV on sustained tones, WSOLA/TD-PSOLA on suitable monophonic speech, and neural methods on their trained domains [SRC S16–S26]. Comparative claims come from different test sets, listeners, factors, and protocols; treat them as domain-specific evidence, not global rankings [SRC/INF].

## 5. Multi-Resolution and Adaptive STFT

- **Fixed-resolution trade-off:** STFT resolution is constant; a long window gives frequency precision for close partials but merges nearby transients, while a short window localizes transients but blurs partials [SRC S30, S20]. Percussion with rapid transients and chords with close partials motivate adaptive resolution [SRC S30].
- **Variable windows:** choose window length locally from a set; SuperVP implements variable-window PV; a perceptual test reported significant quality gains over a single fixed window for most tested files [SRC S30]. Local adaptation in both time and frequency requires approximation (perfect reconstruction not efficient) and redefining sinusoidal modeling inside the extended phase vocoder [SRC S30].
- **Adaptive multiresolution PV (Juillerat & Hirsbrunner):** to preserve phase coherence between components of different transience, only the **magnitude** is processed adaptively: first a single-resolution PV, then a multiresolution magnitude-correction step [SRC S19].
- **Nonstationary Gabor frames (Ottosen & Dörfler):** adaptive time-frequency representation with good onset/transient time resolution and good sinusoidal frequency resolution; adaptive phase locking; redundancy \(\approx3\) at \(r=1.5\), \(\approx5\) at \(r=3\), \(\approx7\) at \(r=4\) [SRC S20]. On 1000 synthetic signals, magnitude-DGT error was 0.095 vs 0.415–0.440 for classical PV at similar redundancy (~3.6–4.0) [SRC S20]. Limitations: amplitude modulation from peak locking; weak transients missed by onset detection still smear; quality degrades at \(r\ge2\), and steady bass can be unstable for \(r=2.25\) due to changing window lengths; SuperVP (higher redundancy) rated best overall on real signals [SRC S20].
- **Cost implication:** multi-resolution methods often raise redundancy/computation; low-redundancy non-uniform NSGF was specifically designed to avoid the high cost of uniformly sampled multi-resolution representations [SRC S20; INF].

## 6. Sinusoidal, Transient, and Noise Separation

- **Sinusoidal model:** a signal is a sum of sinusoids with time-varying amplitude, frequency, and phase; McAulay & Quatieri developed analysis/synthesis based on this representation [SRC S5; formula in S30: \(x(n)=\sum_k a_k(n)\cos(\Theta_k(n))+r(n)\)]. TSM scales time and updates sinusoidal frequency/phase trajectories; explicit peak picking/tracking can improve frequency estimates over STFT bins [SRC S30].
- **Deterministic + stochastic:** spectral modeling synthesis separates sinusoidal (deterministic) components from noise residual [SRC S7]. **Sines + transients + noise (STN):** transient modeling synthesis adds an explicit transient component; Verma & Meng extended SMS with transient modeling [SRC S12]; STN formulations process sinusoids, transients, and noise separately for TSM [SRC S16, S24].
- **Separation approaches:** sinusoidal peak tracking/residual subtraction; median-filter HPS/STN masks [S15, S24]; fuzzy soft masks [S24]; onset-based transient isolation [S30]. Separation quality depends on signal complexity; all tested STN methods degrade as complexity rises [SRC S24].
- **Artifacts:** peak/parameter estimation errors, missed or spurious partials, transient detection leakage, masking bleed, phase inconsistencies, and noise-model mismatch; explicit transient handling requires accurate detection and boundary treatment [SRC S17, S24, S30]. These models motivate hybrid processing but add analysis stages and latency [INF].

## 7. Formant Preservation and Spectral Envelope

- **Formants** are peaks of the spectral envelope; the envelope strongly affects timbre. Resampling-based pitch shifting scales both harmonics and envelope, moving formants (chipmunk effect) [SRC S16]. Pure TSM should leave formant frequencies unchanged; envelope handling is mainly relevant when pitch shifting, using source-filter models, or correcting timbre distortions introduced by processing [EST/INF; S16, S30].
- **Envelope correction:** with original envelope \(\Gamma_m(k)\) and shifted envelope \(\Gamma_m^{\text{shift}}(k)\), restore the original envelope by [SRC S16, Eq. 36]:

\[
X_{\mathrm{mod}}(m,k)=X_{\mathrm{shift}}(m,k)\,\frac{\Gamma_m(k)}{\Gamma_m^{\mathrm{shift}}(k)}
\tag{12}
\]

- **Envelope estimation:** LPC (all-pole, biased by strong sinusoids; Levinson–Durbin \(O(P^2)\) per frame), cepstral smoothing, and iterative true-envelope estimation; Röbel & Rodet find true envelope robust but computationally demanding and show envelope preservation problems below \(F_0\) and when formants naturally move with pitch [SRC S13, S30]. Driedger notes envelope estimation is complex/error-prone and often needs manual source-range parameters [SRC S16].
- **Speech source-filter / STRAIGHT:** Kawahara et al. use pitch-adaptive time-frequency smoothing and instantaneous-frequency F0 extraction to restructure speech representations, separating repetitive excitation from spectral envelope for high-quality speech manipulation [SRC S14; concepts in S30]. Speech-specific assumptions limit generality to polyphonic music [INF].

## 8. Modern Neural Methods and Practical Constraints

- **TSM-Net / Neuralgram (Chu et al.):** autoencoder compresses 22.05 kHz waveform so each latent vector spans 1024 samples; cubic interpolation stretches the latent sequence; MelGAN-derived decoder is trained with reconstruction/GAN/feature-matching losses [SRC S22]. At 22.05 kHz, a 20 Hz period is ~1102 samples, motivating 1024× compression; lower compression ratios created pitch shifting at low frequencies [SRC S22]. Listening test (68 participants, 580 ratings, speeds 0.5–2.0) gave average MOS 3.06 vs 3.08 (WSOLA) and 3.07 (PV-TSM): **comparable, not superior** [SRC S22]. Reported inference 1.9 ms per 1 s audio on GPU vs 16.5 ms/s WSOLA and 15.4 ms/s PV-TSM; training took one week on a Tesla P100 per dataset (FMA, Musicnet, VCTK); GAN training could diverge; output sometimes had background noise; naive interpolation degraded extreme speeds; model capacity was a stated limitation [SRC S22].
- **ScalerGAN (Cohen et al.):** unsupervised GAN for speech TSM; generator receives speech with desired rate, multi-scale discriminator, decoder maps back to original rate for consistency; trained without time-scale labels; A/B tests reported better speech quality than compared methods [SRC S23]. Scope is speech, not general music [SRC/INF].
- **Neural noise resynthesis (Fierro et al.):** see §4.4; hybrid STN+DSP+WaveNet; 44.1 kHz; fixed CQT conditioning; autoregressive sampling with beam search; stereo channels processed independently; 4 h audio/200 h GPU training; evaluation only at \(\alpha=4,8\) on environmental sounds; future work targets standard factors and larger data [SRC S25]. This demonstrates large training/compute cost and domain specificity.
- **STSM-FiLM (Wisnu et al.):** speech TSM with FiLM conditioning on continuous speed \(\alpha\); encoders: STFT, WavLM, Whisper, EnCodec; decoders: HiFi-GAN or EnCodec; trained to imitate WSOLA-generated targets; linear interpolation resizes features to target duration [SRC S27]. Boundary: quality is supervised by WSOLA; tested on clean speech; waveform-level music is not evaluated [SRC S27; INF].
- **Neural ATSM (Lee et al.):** adaptive speech TSM predicts phoneme-level speaking rates using Montreal forced aligner (MFA) and sentence-specific control, with Gaussian upsampling, attention, VAE/flow models; evaluated on real/synthetic speech; requires phoneme alignment and is speech-specific [SRC S28].
- **General neural constraints:** data-dependent generalization; fixed sample rates/latent rates/spectral representations; high training cost; GPU dependence; autoregressive inference is sequential (WaveNet cited as too slow for real-time in [S22]); throughput numbers are not streaming latency [INF]; GAN instability and model capacity limit quality [SRC S22]; listening tests are small and domain-specific [SRC S23–S28]. No reviewed source establishes a universal neural method for real-time polyphonic music across arbitrary stretch factors [INF].

## 9. Expected Artifacts and Failure Modes

| Family | Primary artifacts | Mechanism / conditions | Evidence |
|---|---|---|---|
| Resampling only | Pitch and formant shift proportional to speed | Changes wavelength and envelope | [SRC S16, S25] |
| OLA | Clicks/discontinuities, amplitude modulation | Frame phase discontinuity; fine for short-frame noise/transients | [SRC S16, S17] |
| SOLA / WSOLA | Transient doubling (\(\alpha>1\)), skipping (\(\alpha<1\)), warbling on polyphony, residual phase jumps | Waveform alignment only preserves dominant periodicity; frame edge errors; search may miss transients | [SRC S16, S31] |
| TD-PSOLA | Rough/buzzy voice, spectral/pitch/phase mismatch | Pitch-mark errors; unvoiced/noisy/polyphonic segments; speaker dependence | [SRC S6, S31] |
| Classical PV | Phasiness (reverb/echo/loss of presence), transient smearing/pre-echo, beating, unwrap errors | Loss of vertical coherence; stationary assumption; long window; hop too large for unwrapping | [SRC S10, S11, S16, S21] |
| PV + identity/scaled locking | Reduced phasiness, residual phasiness at large \(\alpha\); roughness if \(\beta\) too large at 50% overlap | Peak picking/tracking errors; incomplete transient model | [SRC S11, S21] |
| HPS / STN hybrids | Separation bleed, residual artifacts, subtle transient doubling, parameter sensitivity | Median-filter/mask errors; component processing; signal-dependent | [SRC S17, S24, S25] |
| Fuzzy PV | Signal-dependent; weaker on drum solo/noise+transient-only | Membership/phase rules; no explicit decomposition | [SRC S18] |
| Multi-resolution / NSGF | Amplitude modulation, missed weak transients, roughness, unstable bass at large \(r\) | Peak locking, onset detection, changing windows, higher redundancy | [SRC S20, S30] |
| Neural TSM | Background noise, timbre artifacts, pitch shift at low compression ratio, extreme-speed degradation, generalization failure | Training distribution, GAN instability, interpolation, model capacity, fixed representation | [SRC S22, S25, S27] |

## 10. Latency, CPU, and Memory Implications

- **Latency definition:** real-time input-to-output delay from analysis windowing, lookahead, overlap-add buffering, and rate buffering; offline processing has no such constraint [EST]. A causal STFT frame of length \(N\) requires at least ~\(N\) samples of history; centered analysis plus centered synthesis yields roughly \(N\) samples of delay at \(\alpha=1\) (exact value depends on framing and \(\alpha\)) [INF].
- **Lookahead drivers:** WSOLA search \(\pm\Delta_{\max}\) (e.g. 25 ms for 50 ms frame) [SRC S16]; phase-gradient centered difference needs frame \(n+1\) [SRC S21]; transient/onset detectors and median filters add frame lookahead; multi-resolution uses windows up to the largest selected length [SRC S20]. Approximate algorithmic delay ≈ window length + lookahead + OLA tail [INF].
- **Streaming buffer dynamics:** at \(\alpha<1\) the read pointer advances faster than real time; sustaining continuous playback requires buffered input; at \(\alpha>1\) input accumulates unless buffered/consumed asynchronously [INF]. Prebuffer requirements grow when stretching/compressing from live input [INF].
- **Phase-vocoder CPU:** per frame one forward FFT and one inverse FFT, each \(O(N\log N)\), plus \(O(N)\) phase/window work; per output second, frames \(=F_s/H_s\):

\[
C_{\mathrm{PV}}\approx \frac{F_s}{H_s}\left(c_1 N\log_2 N + c_2 N\right)\quad\text{per channel}
\tag{13}
\]

where \(c_1,c_2\) are implementation constants [INF from S16, S20, S30]. Redundancy \(N/H_s\): 75% overlap = 4; 50% overlap = 2; identity phase locking allows 50% overlap and reports ~2× cost reduction [SRC S11, S20]. Stereo/multichannel multiplies cost.
- **Time-domain CPU:** OLA is \(O(N)\) per frame; WSOLA/SOLA add similarity search, \(O(N(2\Delta_{\max}+1))\) brute-force per frame or \(O(N\log N)\) with FFT cross-correlation/decimation [INF; S31 reports \(O(N^2)\) for SOLA]. TD-PSOLA adds pitch tracking/pitch-mark extraction, then cheap \(O(N)\) OLA per period [INF; S31].
- **HPS/STN/multi-resolution:** HPS needs an extra STFT plus median filtering and two processing paths; NSGF redundancy is ~3–7 [SRC S20], raising memory and transform cost; adaptive multiresolution must store multiple window/resolution states [INF]. These costs are per channel and may scale with separate component buffers [INF].
- **Memory:** PV holds input/output queues, one \(N\)-sample frame, an N-bin complex spectrum, phase accumulators, and an N-sample OLA tail: \(O(N)\) per channel. Example (float32, \(N=4096\), 3 buffers, stereo): ~98 KB for time buffers plus ~64 KB for complex spectra, before codec/ring-buffer overhead [INF; arithmetic]. WSOLA needs frame + search window (\(\pm\Delta_{\max}\)); PSOLA needs pitch-period frames and pitch tracker state [INF].
- **Neural:** cost includes model weights, activations/VRAM, and possibly sequential decoding; TSM-Net's 1.9 ms/s GPU throughput is not latency and compares against baseline implementations on unspecified hardware [SRC S22; caveat INF]. WaveNet noise synthesis is autoregressive plus beam search [SRC S25]; STSM-FiLM uses pretrained speech encoders/decoders [SRC S27]; training can take days–weeks of GPU time [SRC S22, S25]. Memory/latency figures must be measured per model/hardware; no source in this review reports end-to-end streaming latency for a neural TSM system [INF].

## 11. Judging Time-Stretch Algorithms

- **Cover the signal/factor matrix:** monophonic voiced speech, polyphonic music, sustained harmonic tones, percussive/transient material, noise/textures, and mixtures; both \(\alpha<1\) and \(\alpha>1\), including extreme factors and non-linear warp maps [EST/INF]. Do not generalize from one signal class: method rankings change with content [SRC S16, S18, S20, S25].
- **Subjective testing:** blind MOS/MUSHRA-style tests with hidden reference, anchors, loudness normalization, and confidence intervals; protocols differ substantially: Driedger 2014 used 22 listeners, \(\alpha=1.2,1.8\), 1–5 MOS [S17]; Průša 2017 used 8 subjects (6 retained), relative comparison rating, \(\alpha=1.5,2\) [S21]; TSM-Net used 68 participants, 580 ratings, 0.5–2.0 [S22]; Fierro 2023 used 14 listeners, \(\alpha=4,8\) [S25]. Cross-paper scores are not directly comparable [INF].
- **Objective checks:** synthetic signals with known perfect stretch allow magnitude-spectrogram error [SRC S20]; learned objective predictors can achieve RMSE 0.487 / Pearson 0.865 on a TSM dataset and found Elastique best for solo/voice while IPL-PV best overall [SRC S29, preprint results]. Objective measures remain dataset-dependent; classical TSM metrics were noted as only coarse indicators of phasiness/quality [SRC S29].
- **Artifact-specific checks:** F0/pitch stability, attack time/transient doubling or skipping, pre-echo, spectral envelope/formant stability, stereo phase/balance, temporal envelope, loudness, boundary clicks, and unwrap/octave errors [EST from S16, S21, S29].
- **Evidence grading:** equations/definitions [EST] > peer-reviewed source measurements [SRC] > author-reported listening tests [SRC] > preprints/abstract-only claims [SRC, qualified] > inference [INF]. Note that many source claims are evaluated on small listener panels, limited factors, or specific corpora [INF].

## 12. Glossary

| Term | Meaning |
|---|---|
| TSM | Time-scale modification: change duration without (ideally) changing pitch [S16]. |
| Time-scale factor \(\alpha\) | \(T_{\text{out}}/T_{\text{in}}\); >1 stretch, <1 compress [S16, S21]. |
| Resampling | Changing sample rate; changes pitch and duration inversely [S16]. |
| Pitch shifting | Changing pitch without duration; often resample + TSM compensation [S16]. |
| OLA | Overlap-add: windowed frames superimposed at synthesis hop [S16]. |
| SOLA | Synchronized OLA: align frames by cross-correlation, adjust synthesis position [S4, S31]. |
| WSOLA | Waveform-similarity OLA: search \(\pm\Delta_{\max}\) around analysis position to match natural continuation [S8, S16]. |
| TD-PSOLA | Time-domain pitch-synchronous OLA: windows at pitch marks; repeat/drop/regrade periods [S6, S9, S31]. |
| Pitch mark / epoch | Glottal-cycle reference instant used to center PSOLA windows [S6, S31]. |
| STFT | Short-time Fourier transform: windowed DFT indexed by frame \(m\), bin \(k\) [S16]. |
| Instantaneous frequency | Phase-derived local frequency of a bin; Eq. (7) [S16, S21]. |
| Phase unwrapping | Removing \(2\pi\) ambiguity using hop/frequency bounds; too-large hop aliases [S10, S21]. |
| Horizontal / vertical coherence | Phase continuity over time / phase relationships across frequency within a frame [S16, S30]. |
| Identity / scaled phase locking | Lock non-peak bin phase to a peak with \(\beta=1\) / \(\beta>1\) relative scaling [S11, S16]. |
| Phasiness | Reverberant/echo/loss-of-presence coloration from incoherent partial phases [S10, S11, S16]. |
| Transient smearing / pre-echo | Broadened/early attack energy caused by windowing and stationary/phase assumptions [S16, S21, S25]. |
| HPS / STN | Harmonic-percussive separation / sines+transients+noise decomposition [S15, S16, S24]. |
| NSGF | Nonstationary Gabor frame: adaptive time-frequency resolution [S20]. |
| Redundancy | Transform coefficients per signal sample; ~4 for 75%-overlap STFT; ~3–7 for NSGF variants [S20]. |
| Spectral envelope / formant | Smooth magnitude contour / its resonance peaks; timbre-related [S16]. |
| Neuralgram / latent TSM | Learned compressed representation stretched by interpolation, then decoded [S22]. |
| Pre-echo / lookahead | Energy preceding an event / samples required ahead of output [S25; INF]. |

## 13. Sources (verified metadata; 31 entries)

- **[S1]** J. L. Flanagan and R. M. Golden, "Phase Vocoder," *Bell System Technical Journal* 45(9):1493–1509, 1966. https://doi.org/10.1002/j.1538-7305.1966.tb01706.x
- **[S2]** M. R. Portnoff, "Implementation of the digital phase vocoder using the fast Fourier transform," *IEEE Trans. ASSP* 24(3):243–248, 1976. https://doi.org/10.1109/TASSP.1976.1162810
- **[S3]** D. W. Griffin and J. S. Lim, "Signal estimation from modified short-time Fourier transform," *IEEE Trans. ASSP* 32(2):236–243, 1984. https://doi.org/10.1109/TASSP.1984.1164317
- **[S4]** S. Roucos and A. M. Wilgus, "High quality time-scale modification for speech," *ICASSP 1985*, pp. 493–496. https://doi.org/10.1109/ICASSP.1985.1168381
- **[S5]** R. J. McAulay and T. F. Quatieri, "Speech analysis/synthesis based on a sinusoidal representation," *IEEE Trans. ASSP* 34(4):744–754, 1986. https://doi.org/10.1109/TASSP.1986.1164910
- **[S6]** E. Moulines and F. Charpentier, "Pitch-synchronous waveform processing techniques for text-to-speech synthesis using diphones," *Speech Communication* 9(5–6):453–467, 1990. https://doi.org/10.1016/0167-6393(90)90021-Z
- **[S7]** X. Serra and J. O. Smith, "Spectral Modeling Synthesis: A Sound Analysis/Synthesis System Based on a Deterministic plus Stochastic Decomposition," *Computer Music Journal* 14(4):12–24, 1990. https://doi.org/10.2307/3680788
- **[S8]** W. Verhelst and M. Roelands, "An overlap-add technique based on waveform similarity (WSOLA) for high quality time-scale modification of speech," *ICASSP 1993*, pp. 554–557. https://doi.org/10.1109/ICASSP.1993.319366
- **[S9]** E. Moulines and J. Laroche, "Non-parametric techniques for pitch-scale and time-scale modification of speech," *Speech Communication* 16(2):175–205, 1995. https://doi.org/10.1016/0167-6393(94)00054-E
- **[S10]** M. Puckette, "Phase-locked vocoder," *IEEE WASPAA 1995*, pp. 222–225. https://doi.org/10.1109/ASPAA.1995.482995 (PDF: https://msp.ucsd.edu/~msp/Publications/mohonk95.pdf)
- **[S11]** J. Laroche and M. Dolson, "Improved phase vocoder time-scale modification of audio," *IEEE Trans. Speech and Audio Processing* 7(3):323–332, 1999. https://doi.org/10.1109/89.759041
- **[S12]** T. S. Verma and T. H. Y. Meng, "Extending Spectral Modeling Synthesis with Transient Modeling Synthesis," *Computer Music Journal* 24(2):47–59, 2000. https://doi.org/10.1162/014892600559317
- **[S13]** A. Röbel and X. Rodet, "Efficient Spectral Envelope Estimation and its application to pitch shifting and envelope preservation," *DAFx-05*, pp. 30–35, 2005. https://hal.science/hal-01161334
- **[S14]** H. Kawahara, I. Masuda-Katsuse, and A. de Cheveigné, "Restructuring speech representations using a pitch-adaptive time-frequency smoothing and an instantaneous-frequency-based F0 extraction," *Speech Communication* 27(3–4):187–207, 1999. https://doi.org/10.1016/S0167-6393(98)00085-5
- **[S15]** D. Fitzgerald, "Harmonic/percussive separation using median filtering," *DAFx 2010*, pp. 246–253. https://arrow.tudublin.ie/context/argcon/article/1078/viewcontent/harmonic.pdf
- **[S16]** J. Driedger and M. Müller, "A Review of Time-Scale Modification of Music Signals," *Applied Sciences* 6(2):57, 2016. https://doi.org/10.3390/app6020057
- **[S17]** J. Driedger, M. Müller, and S. Ewert, "Improving Time-Scale Modification of Music Signals Using Harmonic-Percussive Separation," *IEEE Signal Processing Letters* 21(1):105–109, 2014. https://doi.org/10.1109/LSP.2013.2294023
- **[S18]** E.-P. Damskägg and V. Välimäki, "Audio Time Stretching Using Fuzzy Classification of Spectral Bins," *Applied Sciences* 7(12):1293, 2017. https://doi.org/10.3390/app7121293
- **[S19]** N. Juillerat and B. Hirsbrunner, "Audio time stretching with an adaptive multiresolution phase vocoder," *ICASSP 2017*, pp. 716–720. https://doi.org/10.1109/ICASSP.2017.7952249
- **[S20]** E. S. Ottosen and M. Dörfler, "A Phase Vocoder Based on Nonstationary Gabor Frames," *IEEE/ACM Trans. ASLP* 25(11):2199–2208, 2017. https://doi.org/10.1109/TASLP.2017.2750767 (arXiv:1612.05156)
- **[S21]** Z. Průša and N. Holighaus, "Phase vocoder done right," *EUSIPCO 2017*, pp. 976–980. https://doi.org/10.23919/EUSIPCO.2017.8081353 (extended preprint: https://arxiv.org/abs/2202.07382)
- **[S22]** E. Chu, J.-T. Cheng, and C.-P. Chen, "Audio Time-Scale Modification with Temporal Compressing Networks," *ACM MMAsia 2023*; arXiv:2210.17152. https://arxiv.org/abs/2210.17152
- **[S23]** E. Cohen, F. Kreuk, and J. Keshet, "Speech Time-Scale Modification With GANs," *IEEE Signal Processing Letters* 29:1067–1071, 2022. https://doi.org/10.1109/LSP.2022.3164361
- **[S24]** L. Fierro and V. Välimäki, "Enhanced Fuzzy Decomposition of Sound Into Sines, Transients, and Noise," *J. Audio Engineering Society* 71(7/8):468–480, 2023. https://doi.org/10.17743/jaes.2022.0077 (arXiv:2210.14041)
- **[S25]** L. Fierro, A. Wright, V. Välimäki, and M. Hämäläinen, "Extreme Audio Time Stretching Using Neural Synthesis," *ICASSP 2023*. https://doi.org/10.1109/ICASSP49357.2023.10094738 (arXiv:2211.16992)
- **[S26]** E. Moliner, L. Fierro, A. Wright, M. S. Hämäläinen, and V. Välimäki, "Noise Morphing for Audio Time Stretching," *IEEE Signal Processing Letters* 31, 2024. https://doi.org/10.1109/LSP.2024.3386118 (arXiv:2312.14586)
- **[S27]** D. A. M. G. Wisnu et al., "STSM-FiLM: A FiLM-Conditioned Neural Architecture for Time-Scale Modification of Speech," arXiv:2510.02672, 2025. https://arxiv.org/abs/2510.02672
- **[S28]** J. Lee, S. Jang, and J.-H. Chang, "Neural ATSM: Fully Neural Network-based Adaptive Time-Scale Modification Using Sentence-Specific Dynamic Control," *Interspeech 2024*, pp. 4903–4907. https://doi.org/10.21437/Interspeech.2024-2380
- **[S29]** T. Roberts and K. K. Paliwal, "An objective measure of quality for time-scale modification of audio," *J. Acoust. Soc. Am.* 149(3):1843–1854, 2021. https://doi.org/10.1121/10.0003753 (preprint: arXiv:2006.06153)
- **[S30]** M. Liuni and A. Röebel, "Phase vocoder and beyond," *Musica/Tecnologia* 7:73–89, 2013. https://doi.org/10.13128/Music_Tec-13209
- **[S31]** S. Rudresh, A. Vasisht, K. Vijayan, and C. S. Seelamantula, "Epoch-Synchronous Overlap-Add (ESOLA) for Time- and Pitch-Scale Modification of Speech Signals," arXiv:1801.06492, 2018. https://arxiv.org/abs/1801.06492

**Verification note:** metadata checked via Crossref, OpenAlex, and publisher/repository pages; full texts or substantial sections read for [S10], [S13], [S16], [S17], [S20]–[S22], [S24]–[S31]; other entries verified by abstract/metadata and their use in the reviewed literature. The [S11] full text was not openly accessible, so its claims were checked against its abstract and descriptions in [S16], [S21], [S30]. Equations (1)–(13) are standard forms derived from these sources; any unlabelled numerical example is an `[INF]` arithmetic estimate.

<!-- END OF DOCUMENT: 01-fundamentals.md -->

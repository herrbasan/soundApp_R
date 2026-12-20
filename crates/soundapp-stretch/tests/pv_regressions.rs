//! Regressions for the full-matrix defects: dense-click ring retention, the TD grain content
//! coverage at α < 1 (dropped impulses / click count), the dense skipped-scan (pending onset
//! burying a later one), the TD→PV resume ramp exposure (sweep over-full-scale peaks), and the
//! WSOLA dynamic-range behaviour.

mod common;

use std::f64::consts::TAU;

use common::*;
use soundapp_stretch::{Params, StretchEngine, TransientMode};

fn td_engine(rate: u32, fft: usize, params: Params) -> StretchEngine {
    let mut cfg = active_config(rate);
    cfg.fft_size = fft;
    cfg.transient_mode = TransientMode::TimeDomain;
    let mut e = StretchEngine::new(cfg);
    e.set_params(params);
    e
}

fn mode_engine(rate: u32, fft: usize, params: Params, mode: TransientMode) -> StretchEngine {
    let mut cfg = active_config(rate);
    cfg.fft_size = fft;
    cfg.transient_mode = mode;
    let mut e = StretchEngine::new(cfg);
    e.set_params(params);
    e
}

/// Single-sample impulse train: impulses every `period` frames (the lab corpus geometry).
fn impulse_train(frames: usize, period: usize, amp: f32) -> Vec<f32> {
    let mut sig = vec![0.0f32; frames];
    let mut i = 0usize;
    while i < frames {
        sig[i] = amp;
        i += period;
    }
    stereo_from_mono(&sig)
}

/// Energy centroid and peak of the |x| window within ±`half` of `centre`.
fn event_centroid(x: &[f64], centre: f64, half: usize) -> Option<(f64, f64)> {
    let lo = (centre as isize - half as isize).max(0) as usize;
    let hi = (centre as isize + half as isize + 1).min(x.len() as isize) as usize;
    if hi <= lo {
        return None;
    }
    let seg = &x[lo..hi];
    let peak = seg.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    if peak <= 1e-6 {
        return None;
    }
    let mut e = 0.0f64;
    let mut c = 0.0f64;
    for (i, v) in seg.iter().enumerate() {
        let w = v * v;
        e += w;
        c += w * (lo + i) as f64;
    }
    Some((c / e, peak))
}

fn assert_finite(x: &[f32], what: &str) {
    assert!(
        x.iter().all(|v| v.is_finite()),
        "{what}: non-finite output sample"
    );
}

/// The exact quality-lab panic cell (`clicks_40_4s`, pitch −5, tempo 1.25) plus nearby
/// pitch/tempo cells: the dense coalesced segments must not outrun the input ring, and the
/// nominal grid (raw length) must be unchanged versus the PV-only path.
#[test]
fn r1_dense_click_train_no_panic_and_drain() {
    let frames = 4 * RATE as usize;
    let input = impulse_train(frames, 1920, 0.9);
    let cells: [(f32, f32); 8] = [
        (-5.0, 1.25),
        (-5.0, 0.8),
        (-5.0, 1.5),
        (5.0, 1.25),
        (0.0, 0.5),
        (12.0, 0.5),
        (-12.0, 2.0),
        (7.0, 0.5),
    ];
    for (pitch, tempo) in cells {
        let params = Params {
            pitch_semitones: pitch,
            tempo_ratio: tempo,
        };
        let mut e = td_engine(RATE, 0, params);
        let raw = run_engine(&mut e, &input, 4096, 1024);
        let lag = e.latency_output_frames();
        let stats = e.stats();
        let expected_len = (frames as f64 / tempo as f64).round() as usize;
        let exact = exact_trim(&raw, lag, expected_len);
        assert_finite(&exact, "r1");
        let peak = peak_abs(&exact);
        println!(
            "R1 p={pitch} t={tempo}: raw={} lag={lag} expected={expected_len} peak={peak:.3} segments={} slots={} onsets={} finished={}",
            raw.len() / 2,
            stats.td_segments,
            stats.td_slots,
            stats.onsets_detected,
            e.is_finished()
        );
        assert_eq!(exact.len() / 2, expected_len, "p={pitch} t={tempo}");
        assert!(stats.td_segments > 0, "p={pitch} t={tempo}: no TD segment");
        assert!(peak <= 1.0, "p={pitch} t={tempo}: peak {peak:.3} > 1.0");
        assert!(e.is_finished());
        // The last impulse (3.96 s, 40 ms before the stream end) must survive the EOF catch-up
        // of a still-running segment: at α < 1 the segment's content map lags the analysis
        // centre, so stopping at the analysis-centre end dropped it.
        let m = mono(&exact);
        let last_expect = 3.96 / tempo as f64 * RATE as f64;
        let half = (0.008 * RATE as f64) as usize;
        let lo = (last_expect as usize).saturating_sub(half);
        let hi = (last_expect as usize + half).min(m.len());
        let tail_peak = m[lo..hi].iter().fold(0.0f64, |a, v| a.max(v.abs()));
        println!("  last-click peak {tail_peak:.3} at {lo}..{hi}");
        assert!(
            tail_peak >= 0.05,
            "p={pitch} t={tempo}: last impulse missing at EOF (peak {tail_peak:.4})"
        );

        let mut eo = mode_engine(RATE, 0, params, TransientMode::Off);
        let rawo = run_engine(&mut eo, &input, 4096, 1024);
        let alpha = 2.0f64.powf(pitch as f64 / 12.0) / tempo as f64;
        if alpha >= 1.0 {
            assert_eq!(
                raw.len(),
                rawo.len(),
                "p={pitch} t={tempo}: raw length changed by TD"
            );
        } else {
            // At α < 1 a segment still running at EOF catches up its content map with extra
            // slots (the trailing content would otherwise be dropped); the exact length
            // (above) is the contract, the raw stream only grows.
            assert!(
                raw.len() >= rawo.len(),
                "p={pitch} t={tempo}: raw length shrank"
            );
        }
    }
}

/// Chunk invariance, reset determinism, drain idempotence and the bounded-retention proof on
/// the dense-click input at the worst retention cell (α = 0.25 needs ~2.6N frames of history
/// plus one offline chunk; the ring is `MAX_CHUNK + 4N + 64`).
#[test]
fn r1_dense_clicks_chunk_reset_drain_and_retention() {
    let frames = 4 * RATE as usize;
    let input = impulse_train(frames, 1920, 0.9);
    let bits = |v: &[f32]| v.iter().map(|x| x.to_bits()).collect::<Vec<u32>>();
    let params = Params {
        pitch_semitones: -5.0,
        tempo_ratio: 1.25,
    };
    let mut reference: Option<Vec<u32>> = None;
    for push_chunk in [64usize, 2048, 8192] {
        for pull_chunk in [17usize, 1024] {
            let mut e = td_engine(RATE, 0, params);
            let out = run_engine(&mut e, &input, push_chunk, pull_chunk);
            assert!(e.stats().td_segments > 0);
            let b = bits(&out);
            match &reference {
                None => reference = Some(b),
                Some(r) => assert!(
                    *r == b,
                    "r1 chunk invariance: push={push_chunk} pull={pull_chunk}"
                ),
            }
        }
    }
    // Drain idempotence: after finish + drain the engine reports finished and yields nothing.
    {
        let mut e = td_engine(RATE, 0, params);
        let _ = run_engine(&mut e, &input, 4096, 1024);
        let mut buf = vec![0.0f32; 2 * 1024];
        assert!(e.is_finished(), "r1: not finished after drain");
        assert_eq!(e.pull_interleaved(&mut buf), 0, "r1: output after drain");
    }
    // Reset after a segment-laden run equals a fresh engine on the tail.
    let k = (1.7 * RATE as f64) as usize;
    let mut fresh = td_engine(RATE, 0, params);
    let want = run_engine(&mut fresh, &input[2 * k..], 2048, 1024);
    let mut reused = td_engine(RATE, 0, params);
    let _ = run_engine(&mut reused, &input[..2 * k], 2048, 1024);
    reused.reset();
    let got = run_engine(&mut reused, &input[2 * k..], 2048, 1024);
    assert_eq!(bits(&got), bits(&want), "r1: reset mismatch");
    // Worst retention cell (α = 0.25) with the largest push chunk: every push must be accepted
    // or drainable, never a panic and never `Full` with nothing drainable.
    for (pitch, tempo) in [(-12.0f32, 2.0f32), (-12.0, 1.0), (-5.0, 1.25)] {
        let mut e = td_engine(
            RATE,
            0,
            Params {
                pitch_semitones: pitch,
                tempo_ratio: tempo,
            },
        );
        let out = run_engine(&mut e, &input, 8192, 1024);
        assert!(out.len() > 0 && e.stats().td_segments > 0);
    }
}

/// Pitch-down impulse count (the lab `syn_clicks_250 p−12 t1.00` CLICK_COUNT cell): every
/// impulse must be present at its mapped output time (α ≤ 0.6 keeps every click, no drop).
#[test]
fn r3_pitch_down_impulse_count() {
    let frames = 10 * RATE as usize;
    let input = impulse_train(frames, 12000, 0.9);
    let cells: [(f32, f32); 5] = [
        (-12.0, 1.0),
        (-12.0, 0.8),
        (-7.0, 1.0),
        (-5.0, 1.25),
        (0.0, 0.5),
    ];
    for (pitch, tempo) in cells {
        let params = Params {
            pitch_semitones: pitch,
            tempo_ratio: tempo,
        };
        let mut e = td_engine(RATE, 0, params);
        let raw = run_engine(&mut e, &input, 4096, 1024);
        let lag = e.latency_output_frames();
        let stats = e.stats();
        let expected_len = (frames as f64 / tempo as f64).round() as usize;
        let exact = exact_trim(&raw, lag, expected_len);
        let m = mono(&exact);
        let half_win = (0.020 * RATE as f64) as usize;
        let mut missing = 0usize;
        let mut worst_peak = f64::INFINITY;
        let mut worst_err_ms = 0.0f64;
        for k in 0..40 {
            let t_in = 0.25 * k as f64;
            let expect = t_in / tempo as f64 * RATE as f64;
            let lo = (expect as isize - half_win as isize).max(0) as usize;
            let hi = (expect as usize + half_win).min(m.len());
            let peak = m[lo..hi].iter().fold(0.0f64, |a, v| a.max(v.abs()));
            if peak < 0.05 {
                missing += 1;
            }
            worst_peak = worst_peak.min(peak);
            if let Some((c, _)) = event_centroid(&m, expect, 48) {
                worst_err_ms = worst_err_ms.max((c - expect).abs() / RATE as f64 * 1000.0);
            }
        }
        println!(
            "R3 p={pitch} t={tempo}: segments={} missing={missing}/40 min_peak={worst_peak:.3} worst_centroid_err={worst_err_ms:.2}ms peak={:.3}",
            stats.td_segments,
            peak_abs(&exact)
        );
        assert_eq!(
            missing, 0,
            "p={pitch} t={tempo}: {missing}/40 clicks missing"
        );
        assert!(
            worst_err_ms <= 1.5,
            "p={pitch} t={tempo}: centroid error {worst_err_ms:.2} ms"
        );
        assert!(peak_abs(&exact) <= 1.0, "p={pitch} t={tempo}: peak > 1.0");
    }
}

/// Low-α (0.25) impulse through the TD path: present (nonzero), on the nominal output time,
/// and the exact length — across FFT sizes and both rates. Also checks the raw grid equals the
/// PV-only path's (the segment renders on the nominal map, it does not shift the stream).
#[test]
fn r2_low_alpha_impulse_present_across_n_and_rate() {
    let pitch = -12.0f32;
    let tempo = 2.0f32;
    let params = Params {
        pitch_semitones: pitch,
        tempo_ratio: tempo,
    };
    for rate in [44_100u32, 48_000] {
        let frames = rate as usize;
        let t0 = (0.5 * rate as f64) as usize;
        let mut sig = vec![0.0f32; frames];
        sig[t0] = 0.9;
        let input = stereo_from_mono(&sig);
        for fft in [512usize, 2048, 4096] {
            let mut e = td_engine(rate, fft, params);
            let raw = run_engine(&mut e, &input, 4096, 1024);
            let lag = e.latency_output_frames();
            let stats = e.stats();
            let expected_len = (frames as f64 / tempo as f64).round() as usize;
            let exact = exact_trim(&raw, lag, expected_len);
            let m = mono(&exact);
            let expect = t0 as f64 / tempo as f64;
            let peak = m.iter().fold(0.0f64, |a, v| a.max(v.abs()));
            let (centroid, win_peak) = event_centroid(&m, expect, (0.005 * rate as f64) as usize)
                .expect("impulse disappeared");
            let err_ms = (centroid - expect).abs() / rate as f64 * 1000.0;
            println!(
                "R2 rate={rate} N={fft}: segments={} slots={} peak={peak:.3} win_peak={win_peak:.3} centroid_err={err_ms:.2}ms len={} expected={expected_len} raw={}",
                stats.td_segments,
                stats.td_slots,
                exact.len() / 2,
                raw.len() / 2
            );
            assert_eq!(exact.len() / 2, expected_len, "rate={rate} N={fft}: length");
            assert!(stats.td_segments >= 1, "rate={rate} N={fft}: no segment");
            assert!(
                win_peak >= 0.04,
                "rate={rate} N={fft}: impulse peak {win_peak:.4} vanished"
            );
            assert!(
                err_ms <= 1.5,
                "rate={rate} N={fft}: centroid error {err_ms:.2} ms"
            );
            let mut eo = mode_engine(rate, fft, params, TransientMode::Off);
            let rawo = run_engine(&mut eo, &input, 4096, 1024);
            assert_eq!(
                raw.len(),
                rawo.len(),
                "rate={rate} N={fft}: raw length changed by TD"
            );
        }
    }
}

/// Dense skipped-scan: three clicks inside the span skipped by the first segment. The scan
/// must stop at the first armed pending onset so the later ones are found at the following
/// resumes (previously the third click was scanned past and lost: 2 strips for 3 clicks).
#[test]
fn r4_dense_skipped_scan_three_clicks() {
    let frames = RATE as usize;
    let mut sig = vec![0.0f32; frames];
    for pos in [10_000usize, 10_600, 13_300] {
        sig[pos] = 0.9;
    }
    let input = stereo_from_mono(&sig);
    let tempo = 0.5f32;
    let mut cfg = active_config(RATE);
    cfg.phase_lock_beta = 0.5;
    cfg.transient_mode = TransientMode::TimeDomain;
    let mut e = StretchEngine::new(cfg);
    e.set_params(Params {
        pitch_semitones: 0.0,
        tempo_ratio: tempo,
    });
    let raw = run_engine(&mut e, &input, 4096, 1024);
    let lag = e.latency_output_frames();
    let stats = e.stats();
    let expected_len = (frames as f64 / tempo as f64).round() as usize;
    let exact = exact_trim(&raw, lag, expected_len);
    let m = mono(&exact);
    println!(
        "R4: segments={} onsets={} slots={} lag={lag}",
        stats.td_segments, stats.onsets_detected, stats.td_slots
    );
    assert_eq!(stats.onsets_detected, 3, "R4: onsets detected");
    assert_eq!(stats.td_segments, 3, "R4: TD segments (3 clicks)");
    for pos in [10_000usize, 10_600, 13_300] {
        let expect = pos as f64 / tempo as f64;
        let lo = (expect as usize).saturating_sub(200);
        let hi = (expect as usize + 200).min(m.len());
        let peak = m[lo..hi].iter().fold(0.0f64, |a, v| a.max(v.abs()));
        println!("R4 click {pos}: expect {expect:.0} peak {peak:.3}");
        assert!(peak >= 0.3, "R4: click at {pos} missing (peak {peak:.3})");
    }
}

/// Logarithmic sweep 20 Hz → 20 kHz, 10 s, amplitude 0.5 (the lab `sweep_10s` signal): the TD
/// segment triggered by the sweep's own start must not overshoot full scale. The resuming PV
/// frame is the first of a new window sequence (its ramp-in was covered only by itself, so the
/// OLA divided by w² ≈ 0 and amplified the anchored frame's DC pedestal); the segment's grain
/// tail now covers that hop. The PV-only peaks are kept as the reference level.
#[test]
fn r5_sweep_no_over_full_scale() {
    let frames = 10 * RATE as usize;
    let f0 = 20.0f64;
    let f1 = 20_000.0f64;
    let dur = frames as f64 / RATE as f64;
    let kk = (f1 / f0).ln() / dur;
    let mut sig = vec![0.0f32; frames];
    for (i, v) in sig.iter_mut().enumerate() {
        let t = i as f64 / RATE as f64;
        let phase = TAU * f0 * ((kk * t).exp() - 1.0) / kk;
        *v = (0.5 * phase.sin()) as f32;
    }
    let input = stereo_from_mono(&sig);
    for (pitch, tempo) in [(0.0f32, 0.5f32), (7.0, 1.0), (12.0, 1.0), (5.0, 0.8)] {
        let params = Params {
            pitch_semitones: pitch,
            tempo_ratio: tempo,
        };
        let expected_len = (frames as f64 / tempo as f64).round() as usize;
        let mut td = td_engine(RATE, 0, params);
        let raw = run_engine(&mut td, &input, 4096, 1024);
        let lag = td.latency_output_frames();
        let stats = td.stats();
        let exact = exact_trim(&raw, lag, expected_len);
        assert_finite(&exact, "r5 td");
        let peak_td = peak_abs(&exact);
        let over = exact.iter().filter(|v| v.abs() > 1.0).count();

        let mut off = mode_engine(RATE, 0, params, TransientMode::Off);
        let rawo = run_engine(&mut off, &input, 4096, 1024);
        let lago = off.latency_output_frames();
        let exacto = exact_trim(&rawo, lago, expected_len);
        let peak_off = peak_abs(&exacto);
        println!(
            "R5 p={pitch} t={tempo}: segments={} slots={} peak_td={peak_td:.3} peak_off={peak_off:.3} over1={over}",
            stats.td_segments, stats.td_slots
        );
        assert_eq!(exact.len() / 2, expected_len, "p={pitch} t={tempo}: length");
        assert!(stats.td_segments >= 1, "p={pitch} t={tempo}: no TD segment");
        assert_eq!(
            over, 0,
            "p={pitch} t={tempo}: {over} samples above full scale"
        );
        assert!(
            peak_td <= 0.75,
            "p={pitch} t={tempo}: peak {peak_td:.3} (source 0.5, PV peak {peak_off:.3})"
        );
        assert!(
            (peak_td - peak_off).abs() <= 0.15,
            "p={pitch} t={tempo}: TD peak {peak_td:.3} vs PV peak {peak_off:.3}"
        );
    }
}

/// Dynamic-range examination for the un-normalised WSOLA score: a 5× amplitude step inside the
/// segment (a louder candidate exists in the ±search range). The output must track the step's
/// level (no sticking to the loud content, no dropout), and the stereo ratio must hold.
#[test]
fn t30_td_dynamic_range() {
    let frames = RATE as usize;
    let step = (0.21 * RATE as f64) as usize;
    let click_idx = (0.2 * RATE as f64) as usize;
    let mut bed = vec![0.0f32; frames];
    for (i, v) in bed.iter_mut().enumerate() {
        let amp = if i >= step { 0.40 } else { 0.08 };
        *v = (amp * (TAU * 440.0 * i as f64 / RATE as f64).sin()) as f32;
    }
    for j in 0..(0.010 * RATE as f64) as usize {
        let env = (-(j as f64) / (0.002 * RATE as f64)).exp();
        bed[click_idx + j] += (0.9 * env * (TAU * 2000.0 * j as f64 / RATE as f64).sin()) as f32;
    }
    let mut input = vec![0.0f32; 2 * frames];
    for i in 0..frames {
        input[2 * i] = bed[i];
        input[2 * i + 1] = 0.5 * bed[i];
    }
    let tempo = 0.5f32;
    let expected_len = (frames as f64 / tempo as f64).round() as usize;
    let mut e = td_engine(
        RATE,
        0,
        Params {
            pitch_semitones: 0.0,
            tempo_ratio: tempo,
        },
    );
    let raw = run_engine(&mut e, &input, 4096, 1024);
    let lag = e.latency_output_frames();
    let stats = e.stats();
    let exact = exact_trim(&raw, lag, expected_len);
    assert_finite(&exact, "t30");
    let l = left(&exact);
    let r = right(&exact);
    let seg = |x: &[f64], a: f64, b: f64| -> f64 {
        let lo = (a * RATE as f64) as usize;
        let hi = (b * RATE as f64) as usize;
        rms(&x[lo..hi.min(x.len())])
    };
    // Output times: the segment spans ~0.4 s ± 50 ms (tempo 0.5 → click at 0.2 s maps to 0.4 s).
    let pre = seg(&l, 0.20, 0.32);
    let post = seg(&l, 0.50, 0.62);
    let step_db = 20.0 * (post / pre).log10();
    let ratio: Vec<f64> = r.iter().zip(&l).map(|(b, a)| b / a).collect();
    let ratio_med = {
        let lo = (0.50 * RATE as f64) as usize;
        let hi = (0.62 * RATE as f64) as usize;
        let mut v = ratio[lo..hi].to_vec();
        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
        v[v.len() / 2]
    };
    // Dropout guards over 20 ms windows: the quiet half and the step-up half must each hold
    // their level everywhere inside the segment (the PV→TD blend dip at the segment start is a
    // few ms of partial cancellation and is reported, not gated).
    let w = (0.020 * RATE as f64) as usize;
    let min_win = |a: f64, b: f64| -> (f64, f64) {
        let lo = (a * RATE as f64) as usize;
        let hi = (b * RATE as f64) as usize;
        let mut m = f64::INFINITY;
        let mut at = lo;
        let mut i = lo;
        while i + w <= hi {
            let s = rms(&l[i..i + w]);
            if s < m {
                m = s;
                at = i;
            }
            i += w / 4;
        }
        (m, at as f64 / RATE as f64)
    };
    let (min_pre, at_pre) = min_win(0.30, 0.40);
    let (min_post, at_post) = min_win(0.44, 0.60);
    println!(
        "T30: segments={} slots={} pre_rms={pre:.4} post_rms={post:.4} step={step_db:+.2} dB (input +14.0) r_ratio={ratio_med:.3} min_pre={min_pre:.4}@{at_pre:.3} min_post={min_post:.4}@{at_post:.3}",
        stats.td_segments, stats.td_slots
    );
    assert_eq!(stats.td_segments, 1, "T30: expected one segment");
    assert!(
        (step_db - 13.98).abs() <= 1.5,
        "T30: step {step_db:+.2} dB (input +13.98 dB)"
    );
    assert!(
        (ratio_med - 0.5).abs() <= 0.05,
        "T30: R/L ratio {ratio_med:.3} (input 0.5)"
    );
    assert!(
        min_pre >= 0.015,
        "T30: dropout in the quiet half (min 20 ms RMS {min_pre:.4} at {at_pre:.3} s)"
    );
    assert!(
        min_post >= 0.20,
        "T30: dropout in the step-up half (min 20 ms RMS {min_post:.4} at {at_post:.3} s)"
    );
}

/// Front-of-stream pending onset: impulses at frames 64 and 1500. The frame-0 detector scan
/// (front N/2) arms the first pending at frame 64; the next slot's scan must not run while that
/// pending is still armed (it walked `det_scan` past the second impulse, so two impulses gave
/// one onset at α = 0.25 and α = 1). Both must be detected and present, with exact length, the
/// PV grid on raw, and chunk/reset invariance.
#[test]
fn r6_front_pending_onset_does_not_bury_the_next() {
    let frames = RATE as usize;
    let positions = [64usize, 1500];
    let mut sig = vec![0.0f32; frames];
    for &p in &positions {
        sig[p] = 0.9;
    }
    let input = stereo_from_mono(&sig);
    let cells: [(f32, f32); 4] = [(-12.0, 2.0), (12.0, 2.0), (0.0, 0.5), (5.0, 2.0)];
    for (pitch, tempo) in cells {
        let params = Params {
            pitch_semitones: pitch,
            tempo_ratio: tempo,
        };
        let expected_len = (frames as f64 / tempo as f64).round() as usize;
        let mut e = td_engine(RATE, 0, params);
        let raw = run_engine(&mut e, &input, 4096, 1024);
        let lag = e.latency_output_frames();
        let stats = e.stats();
        let exact = exact_trim(&raw, lag, expected_len);
        assert_finite(&exact, "r6");
        let m = mono(&exact);
        let mut peaks = [0.0f64; 2];
        for (k, &p) in positions.iter().enumerate() {
            let expect = p as f64 / tempo as f64;
            let half = (0.006 * RATE as f64) as usize;
            let lo = (expect as usize).saturating_sub(half);
            let hi = (expect as usize + half).min(m.len());
            peaks[k] = m[lo..hi].iter().fold(0.0f64, |a, v| a.max(v.abs()));
        }
        let mut eo = mode_engine(RATE, 0, params, TransientMode::Off);
        let rawo = run_engine(&mut eo, &input, 4096, 1024);
        println!(
            "R6 p={pitch} t={tempo}: onsets={} segments={} peaks={:.3}/{:.3} raw={} raw_off={} expected={}",
            stats.onsets_detected,
            stats.td_segments,
            peaks[0],
            peaks[1],
            raw.len() / 2,
            rawo.len() / 2,
            expected_len
        );
        assert_eq!(
            stats.onsets_detected, 2,
            "p={pitch} t={tempo}: both impulses detected"
        );
        assert_eq!(stats.td_segments, 2, "p={pitch} t={tempo}: two TD segments");
        assert!(peaks[0] >= 0.03, "p={pitch} t={tempo}: impulse 64 missing");
        assert!(
            peaks[1] >= 0.03,
            "p={pitch} t={tempo}: impulse 1500 missing"
        );
        assert_eq!(exact.len() / 2, expected_len, "p={pitch} t={tempo}: length");
        assert_eq!(
            raw.len(),
            rawo.len(),
            "p={pitch} t={tempo}: raw length changed by TD"
        );
    }
    // Chunk invariance (the frame-0 scan arms the pending on the first pumped slot; the slot
    // sequence and therefore the output must be identical for every push/pull chunking).
    let params = Params {
        pitch_semitones: -12.0,
        tempo_ratio: 2.0,
    };
    let bits = |v: &[f32]| v.iter().map(|x| x.to_bits()).collect::<Vec<u32>>();
    let mut reference: Option<Vec<u32>> = None;
    for push_chunk in [64usize, 2048, 8192] {
        for pull_chunk in [17usize, 1024] {
            let mut e = td_engine(RATE, 0, params);
            let out = run_engine(&mut e, &input, push_chunk, pull_chunk);
            assert_eq!(e.stats().onsets_detected, 2);
            let b = bits(&out);
            match &reference {
                None => reference = Some(b),
                Some(r) => assert!(
                    *r == b,
                    "r6 chunk invariance: push={push_chunk} pull={pull_chunk}"
                ),
            }
        }
    }
    // Drain idempotence and reset determinism.
    {
        let mut e = td_engine(RATE, 0, params);
        let _ = run_engine(&mut e, &input, 4096, 1024);
        let mut buf = vec![0.0f32; 2 * 1024];
        assert!(e.is_finished(), "r6: not finished after drain");
        assert_eq!(e.pull_interleaved(&mut buf), 0, "r6: output after drain");
    }
    let k = (0.6 * RATE as f64) as usize;
    let mut fresh = td_engine(RATE, 0, params);
    let want = run_engine(&mut fresh, &input[2 * k..], 2048, 1024);
    let mut reused = td_engine(RATE, 0, params);
    let _ = run_engine(&mut reused, &input[..2 * k], 2048, 1024);
    reused.reset();
    let got = run_engine(&mut reused, &input[2 * k..], 2048, 1024);
    assert_eq!(bits(&got), bits(&want), "r6: reset mismatch");
}

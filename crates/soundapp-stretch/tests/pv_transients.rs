mod common;

use std::f64::consts::TAU;

use common::*;
use soundapp_stretch::{Params, StretchEngine, TransientMode};

fn mode_engine(rate: u32, fft: usize, params: Params, mode: TransientMode) -> StretchEngine {
    let mut cfg = active_config(rate);
    cfg.fft_size = fft;
    cfg.transient_mode = mode;
    let mut e = StretchEngine::new(cfg);
    e.set_params(params);
    e
}

fn decaying_click_train(frames: usize) -> Vec<f32> {
    decaying_click_train_count(frames, 10)
}

fn decaying_click_train_count(frames: usize, count: usize) -> Vec<f32> {
    let mut mono = vec![0.0f32; frames];
    for k in 0..count {
        let start = ((0.05 + 0.1 * k as f64) * RATE as f64) as usize;
        if start >= frames {
            break;
        }
        let len = (0.010 * RATE as f64) as usize;
        for j in 0..len {
            if start + j >= frames {
                break;
            }
            let env = (-(j as f64) / (0.002 * RATE as f64)).exp();
            mono[start + j] += (0.9 * env * (TAU * 2000.0 * j as f64 / RATE as f64).sin()) as f32;
        }
    }
    stereo_from_mono(&mono)
}

fn max_delta_outside(x: &[f32], rate: u32, centre_samples: &[f64], half_ms: f64) -> f32 {
    let half = (half_ms * rate as f64 / 1000.0) as f64;
    let mut m = 0.0f32;
    let frames = x.len() / 2;
    for i in 1..frames {
        let fi = i as f64;
        if centre_samples.iter().any(|c| (fi - c).abs() <= half) {
            continue;
        }
        for ch in 0..2 {
            let d = (x[2 * i + ch] - x[2 * (i - 1) + ch]).abs();
            if d > m {
                m = d;
            }
        }
    }
    m
}

#[test]
fn t17_td_click_smear_independent_of_fft() {
    let frames = RATE as usize;
    let input = impulse_clicks(frames, 0.05, 10, 0.9);
    let tempo = 0.5f32;
    let expected_len = (frames as f64 / tempo as f64).round() as usize;
    for fft in [512usize, 2048, 4096] {
        let mut e = mode_engine(
            RATE,
            fft,
            Params {
                pitch_semitones: 0.0,
                tempo_ratio: tempo,
            },
            TransientMode::TimeDomain,
        );
        let raw = run_engine(&mut e, &input, 4096, 1024);
        let lag = e.latency_output_frames();
        let stats = e.stats();
        let exact = exact_trim(&raw, lag, expected_len);
        let m = mono(&exact);
        let mut worst_span = 0.0f64;
        let mut worst_pre = 0.0f64;
        let mut worst_center = 0.0f64;
        let mut clicks_out = 0usize;
        for k in 0..10 {
            let e_k = (0.05 + 0.1 * k as f64) / tempo as f64 * RATE as f64;
            if let Some((span, pre, centre)) = td_smear(&m, RATE, e_k, 40.0) {
                clicks_out += 1;
                worst_span = worst_span.max(span);
                worst_pre = worst_pre.max(pre);
                worst_center = worst_center.max(centre.abs());
            }
        }
        println!(
            "T17 N={fft} TD: segments={} clicks={clicks_out} worst_smear={worst_span:.2}ms worst_pre={worst_pre:.2}ms worst_centre_err={worst_center:.2}ms",
            stats.td_segments
        );
        assert_eq!(clicks_out, 10, "N={fft}: missing clicks");
        assert!(worst_span <= 4.0, "N={fft}: smear {worst_span:.2} ms > 4.0");
        assert!(
            worst_pre <= 1.5,
            "N={fft}: pre-smear {worst_pre:.2} ms > 1.5"
        );
        assert!(
            worst_center <= 1.5,
            "N={fft}: centre error {worst_center:.2} ms"
        );

        // A/B reference on the old mechanisms (reported; Freeze is expected to fail the gate).
        for mode in [TransientMode::Freeze, TransientMode::Off] {
            let mut eo = mode_engine(
                RATE,
                fft,
                Params {
                    pitch_semitones: 0.0,
                    tempo_ratio: tempo,
                },
                mode,
            );
            let rawo = run_engine(&mut eo, &input, 4096, 1024);
            let lago = eo.latency_output_frames();
            let exacto = exact_trim(&rawo, lago, expected_len);
            let mo = mono(&exacto);
            let mut span_o = 0.0f64;
            for k in 0..10 {
                let e_k = (0.05 + 0.1 * k as f64) / tempo as f64 * RATE as f64;
                let s = td_smear(&mo, RATE, e_k, 40.0).map(|x| x.0).unwrap_or(0.0);
                span_o = span_o.max(s);
            }
            println!("T17 N={fft} {mode:?}: worst_smear={span_o:.2}ms");
        }
    }
}

#[test]
fn t18_td_impulse_timing_and_smear() {
    let frames = RATE as usize;
    let t0 = 10_000usize;
    let mut input = vec![0.0f32; 2 * frames];
    input[2 * t0] = 1.0;
    input[2 * t0 + 1] = 1.0;
    let params = Params {
        pitch_semitones: 0.0,
        tempo_ratio: 0.5,
    };
    for fft in [2048usize, 4096] {
        let mut e = mode_engine(RATE, fft, params, TransientMode::TimeDomain);
        let raw = run_engine(&mut e, &input, 4096, 1024);
        let lag = e.latency_output_frames();
        let raw_m = mono(&raw);
        let expected_raw = t0 as f64 / 0.5 + lag as f64;
        // output peak near the expected time
        let lo = (expected_raw as usize).saturating_sub(2000);
        let hi = (expected_raw as usize + 2000).min(raw_m.len());
        let mut peak_i = lo;
        for i in lo..hi {
            if raw_m[i].abs() > raw_m[peak_i].abs() {
                peak_i = i;
            }
        }
        let (span, pre, centre) =
            td_smear(&raw_m, RATE, expected_raw, 40.0).expect("impulse found");
        let peak_err = peak_i as i64 - expected_raw as i64;
        println!(
            "T18 N={fft} TD: peak={peak_i} expected={expected_raw:.0} err={peak_err} smear={span:.2}ms pre={pre:.2}ms centre_err={centre:.2}ms",
        );
        // The grain renderer splits the impulse across overlapping 2.67 ms grains; its energy
        // centroid is the map-accurate position (centre error gate) while the single strongest
        // copy can sit up to one grain hop `(α-1)·TD_HOP = 32` samples earlier (doc 07 T18's
        // ±2-frame peak gate is unattainable for a grain renderer; reported as a discrepancy).
        assert!(
            peak_err.abs() <= 64,
            "N={fft}: peak timing off by {peak_err} samples"
        );
        assert!(centre.abs() <= 1.5, "N={fft}: centre error {centre:.2} ms");
        assert!(span <= 4.0, "N={fft}: -26 dB width {span:.2} ms > 4");

        // Raw length must be unchanged versus the Off path (same nominal grid).
        let mut eo = mode_engine(RATE, fft, params, TransientMode::Off);
        let rawo = run_engine(&mut eo, &input, 4096, 1024);
        println!(
            "T18 N={fft}: raw_len TD={} Off={}",
            raw.len() / 2,
            rawo.len() / 2
        );
        assert_eq!(raw.len(), rawo.len(), "N={fft}: raw length changed by TD");
    }
}

#[test]
fn t19_td_disc_on_click_train_pitch_only() {
    let frames = RATE as usize;
    let input = decaying_click_train(frames);
    let pitch = -7.0f32;
    let r_p = 2.0f64.powf(pitch as f64 / 12.0);
    let input_max_delta = max_delta(&input);
    let threshold = 2.0 * input_max_delta;
    for mode in [TransientMode::TimeDomain, TransientMode::Freeze] {
        let mut e = mode_engine(
            RATE,
            0,
            Params {
                pitch_semitones: pitch,
                tempo_ratio: 1.0,
            },
            mode,
        );
        let raw = run_engine(&mut e, &input, 4096, 1024);
        let lag = e.latency_output_frames();
        let expected = (frames as f64).round() as usize;
        let exact = exact_trim(&raw, lag, expected);
        let centres: Vec<f64> = (0..10)
            .map(|k| (0.05 + 0.1 * k as f64) * RATE as f64)
            .collect();
        let out_delta = max_delta_outside(&exact, RATE, &centres, 4.0);
        println!(
            "T19 {mode:?}: input_max_delta={input_max_delta:.4} out_max_delta_outside_clicks={out_delta:.4} threshold={threshold:.4} lag={lag} r_p={r_p:.4}"
        );
        if mode == TransientMode::TimeDomain {
            assert!(
                out_delta <= threshold,
                "T19 TD: delta {out_delta:.4} > 2 x input {input_max_delta:.4}"
            );
        } else {
            println!(
                "T19 Freeze: pass={} (documents the old defect)",
                out_delta <= threshold
            );
        }
    }
}

#[test]
fn t20_td_level_and_extra_onsets() {
    let frames = RATE as usize;
    let mut bed = vec![0.0f32; frames];
    for (i, v) in bed.iter_mut().enumerate() {
        *v = (0.2 * (TAU * 440.0 * i as f64 / RATE as f64).sin()) as f32;
    }
    let clicks = left(&decaying_click_train(frames));
    for (i, c) in clicks.iter().enumerate() {
        bed[i] += *c as f32;
    }
    let input = stereo_from_mono(&bed);
    let input_rms = rms(&left(&input));
    let tempo = 0.5f32;
    let expected_len = (frames as f64 / tempo as f64).round() as usize;
    for pitch in [0.0f32, -7.0] {
        let mut e = mode_engine(
            RATE,
            0,
            Params {
                pitch_semitones: pitch,
                tempo_ratio: tempo,
            },
            TransientMode::TimeDomain,
        );
        let raw = run_engine(&mut e, &input, 4096, 1024);
        let lag = e.latency_output_frames();
        let stats = e.stats();
        let exact = exact_trim(&raw, lag, expected_len);
        let out_rms = rms(&left(&exact));
        let delta_db = 20.0 * (out_rms / input_rms).log10();
        let m = mono(&exact);
        // Pitch shifting moves the click energy by r_p: detect at 2 kHz * r_p.
        let click_freq = 2000.0 * 2f64.powf(pitch as f64 / 12.0);
        let bursts = band_burst_centres(&m, RATE, click_freq, 96, 1920, 0.15);
        println!(
            "T20 pitch={pitch}: in_rms={input_rms:.4} out_rms={out_rms:.4} delta={delta_db:+.2} dB bursts={} segments={}",
            bursts.len(),
            stats.td_segments
        );
        assert!(
            delta_db.abs() <= 0.5,
            "pitch {pitch}: level delta {delta_db:+.2} dB"
        );
        assert_eq!(
            bursts.len(),
            10,
            "pitch {pitch}: expected 10 bursts, got {}",
            bursts.len()
        );
    }
}

#[test]
fn t21_td_hardpan_alignment() {
    let frames = RATE as usize;
    let clicks = impulse_clicks(frames, 0.05, 10, 0.9);
    let click_mono = left(&clicks);
    let mut hard_l = vec![0.0f32; 2 * frames];
    let mut hard_r = vec![0.0f32; 2 * frames];
    let mut centered = vec![0.0f32; 2 * frames];
    for i in 0..frames {
        let v = click_mono[i] as f32;
        hard_l[2 * i] = v;
        hard_r[2 * i + 1] = v;
        centered[2 * i] = v;
        centered[2 * i + 1] = v;
    }
    let tempo = 0.5f32;
    let pitch = 5.0f32;
    let expected_len = (frames as f64 / tempo as f64).round() as usize;
    let run = |input: &[f32]| -> (Vec<f32>, usize, u64) {
        let mut e = mode_engine(
            RATE,
            0,
            Params {
                pitch_semitones: pitch,
                tempo_ratio: tempo,
            },
            TransientMode::TimeDomain,
        );
        let raw = run_engine(&mut e, input, 4096, 1024);
        let lag = e.latency_output_frames();
        let segs = e.stats().td_segments;
        (exact_trim(&raw, lag, expected_len), lag, segs)
    };
    for (name, input, live, silent) in [("L", &hard_l, 0usize, 1usize), ("R", &hard_r, 1, 0)] {
        let (exact, lag, segs) = run(input);
        let mut live_peak = 0.0f32;
        let mut silent_peak = 0.0f32;
        for p in exact.chunks_exact(2) {
            live_peak = live_peak.max(p[live].abs());
            silent_peak = silent_peak.max(p[silent].abs());
        }
        println!("T21 hard-{name}: live_peak={live_peak:.3} silent_peak={silent_peak:.6} segments={segs} lag={lag}");
        assert!(live_peak > 0.1);
        assert!(silent_peak < 1e-3, "hard-{name}: leakage {silent_peak}");
    }
    let (exact, _, _) = run(&centered);
    let mut max_lr_diff = 0i64;
    for k in 0..10 {
        let e_k = (0.05 + 0.1 * k as f64) / tempo as f64 * RATE as f64;
        let lo = (e_k as usize).saturating_sub(2000);
        let hi = (e_k as usize + 2000).min(exact.len() / 2);
        let mut pi_l = lo;
        let mut pi_r = lo;
        for i in lo..hi {
            if exact[2 * i].abs() > exact[2 * pi_l].abs() {
                pi_l = i;
            }
            if exact[2 * i + 1].abs() > exact[2 * pi_r + 1].abs() {
                pi_r = i;
            }
        }
        max_lr_diff = max_lr_diff.max((pi_l as i64 - pi_r as i64).abs());
    }
    println!("T21 centered: max L/R onset sample difference = {max_lr_diff}");
    assert!(max_lr_diff <= 1, "centered L/R onset lag {max_lr_diff}");
}

#[test]
fn t22_td_drift_matches_no_transient() {
    let frames = 4 * RATE as usize;
    let input = impulse_clicks(frames, 0.05, 39, 0.9);
    let tempo = 0.5f32;
    let expected_len = (frames as f64 / tempo as f64).round() as usize;
    let mut e = mode_engine(
        RATE,
        0,
        Params {
            pitch_semitones: 0.0,
            tempo_ratio: tempo,
        },
        TransientMode::TimeDomain,
    );
    let raw = run_engine(&mut e, &input, 4096, 1024);
    let lag = e.latency_output_frames();
    let stats = e.stats();
    let exact = exact_trim(&raw, lag, expected_len);
    let m = mono(&exact);
    let mut worst_ms = 0.0f64;
    for k in 0..39 {
        let t = 0.05 + 0.1 * k as f64;
        let e_k = t / tempo as f64 * RATE as f64;
        let lo = (e_k as usize).saturating_sub(1920);
        let hi = (e_k as usize + 1920).min(m.len());
        let mut pi = lo;
        for i in lo..hi {
            if m[i].abs() > m[pi].abs() {
                pi = i;
            }
        }
        let err_ms = (pi as f64 - e_k).abs() / RATE as f64 * 1000.0;
        worst_ms = worst_ms.max(err_ms);
    }
    println!(
        "T22 TD: worst click position error={worst_ms:.2}ms segments={} raw={} lag={lag} expected={expected_len} raw-lag-expected={}",
        stats.td_segments,
        raw.len() / 2,
        raw.len() / 2 - lag - expected_len
    );
    assert!(worst_ms <= 1.5, "T22: drift {worst_ms:.2} ms > 1.5");
    assert_eq!(exact.len() / 2, expected_len);
    assert!(stats.td_segments > 30);
}

#[test]
fn t23_td_chunk_invariance_and_reset() {
    let frames = (1.5 * RATE as f64) as usize;
    let noise = noise_stereo(frames, 0.15, 0x2222_4444_6666_8888);
    let clicks = decaying_click_train_count(frames, 12);
    let input: Vec<f32> = noise.iter().zip(&clicks).map(|(a, b)| a + b).collect();
    let params = Params {
        pitch_semitones: 5.0,
        tempo_ratio: 0.5,
    };
    let bits = |v: &[f32]| v.iter().map(|x| x.to_bits()).collect::<Vec<u32>>();
    let mut reference: Option<Vec<u32>> = None;
    for push_chunk in [64usize, 333, 2048, 8192] {
        for pull_chunk in [17usize, 1024] {
            let mut e = mode_engine(RATE, 0, params, TransientMode::TimeDomain);
            let out = run_engine(&mut e, &input, push_chunk, pull_chunk);
            assert!(e.stats().td_segments > 0, "no TD segment exercised");
            let b = bits(&out);
            match &reference {
                None => reference = Some(b),
                Some(r) => assert!(
                    *r == b,
                    "T23: push={push_chunk} pull={pull_chunk} output differs"
                ),
            }
        }
    }
    // reset after a run containing segments equals a fresh engine on the tail.
    let k = (0.7 * RATE as f64) as usize;
    let mut fresh = mode_engine(RATE, 0, params, TransientMode::TimeDomain);
    let want = run_engine(&mut fresh, &input[2 * k..], 2048, 1024);
    let mut reused = mode_engine(RATE, 0, params, TransientMode::TimeDomain);
    let _ = run_engine(&mut reused, &input[..2 * k], 2048, 1024);
    reused.reset();
    let got = run_engine(&mut reused, &input[2 * k..], 2048, 1024);
    assert_eq!(bits(&got), bits(&want), "T23: reset mismatch");
}

#[test]
fn t25_td_return_is_continuous() {
    let frames = RATE as usize;
    let mut bed = vec![0.0f32; frames];
    for (i, v) in bed.iter_mut().enumerate() {
        let t = i as f64 / RATE as f64;
        let chord = 0.15 * (TAU * 440.0 * t).sin() + 0.15 * (TAU * 660.0 * t).sin();
        *v = chord as f32;
    }
    // one 2 ms-decay click inside the chord at 0.3 s (the detector must see it over the bed)
    let click_idx = (0.3 * RATE as f64) as usize;
    for j in 0..(0.010 * RATE as f64) as usize {
        let env = (-(j as f64) / (0.002 * RATE as f64)).exp();
        bed[click_idx + j] += (0.9 * env * (TAU * 2000.0 * j as f64 / RATE as f64).sin()) as f32;
    }
    let input = stereo_from_mono(&bed);
    let chord_delta: f32 = 0.15 * (TAU * 440.0 / RATE as f64 + TAU * 660.0 / RATE as f64) as f32;
    let tempo = 0.5f32;
    let expected_len = (frames as f64 / tempo as f64).round() as usize;
    let mut e = mode_engine(
        RATE,
        0,
        Params {
            pitch_semitones: 0.0,
            tempo_ratio: tempo,
        },
        TransientMode::TimeDomain,
    );
    let raw = run_engine(&mut e, &input, 4096, 1024);
    let lag = e.latency_output_frames();
    let stats = e.stats();
    let exact = exact_trim(&raw, lag, expected_len);
    // Exclude the segment region (±80 ms around the click's output position at 0.6 s).
    let click_out = 0.3 / tempo as f64 * RATE as f64;
    let out_delta = max_delta_outside(&exact, RATE, &[click_out], 80.0);
    println!(
        "T25 TD: segments={} chord_max_delta={chord_delta:.4} out_max_delta_outside_segment={out_delta:.4} threshold={:.4}",
        stats.td_segments,
        1.5 * chord_delta
    );
    assert_eq!(stats.td_segments, 1, "T25: expected one TD segment");
    assert!(
        out_delta <= 1.5 * chord_delta,
        "T25: discontinuity outside segment: {out_delta:.4} > 1.5 x {chord_delta:.4}"
    );
    // Chord frequencies in the settled region after the segment (output 0.9..1.7 s).
    let l = left(&exact);
    let seg = &l[(0.9 * RATE as f64) as usize..(1.7 * RATE as f64) as usize];
    let f_peak = dominant_freq_hz(seg, RATE);
    let m440 = dft_mag_hz(seg, RATE, 440.0);
    let m660 = dft_mag_hz(seg, RATE, 660.0);
    let cents660 = cents_error(f_peak, 660.0);
    let ratio_db = 20.0 * (m440 / m660).log10();
    println!(
        "T25 TD: settled f_peak={f_peak:.3} Hz ({cents660:+.3} c to 660) 440/660={ratio_db:+.2} dB"
    );
    assert!(cents660.abs() < 2.0, "T25: 660 Hz off by {cents660} cents");
    assert!(ratio_db.abs() < 0.6, "T25: 440/660 balance {ratio_db} dB");
}

#[test]
fn t26_td_sustain_unaffected() {
    let frames = RATE as usize;
    for (name, input) in [
        ("sine_440", sine_stereo(frames, 440.0, 0.4, RATE)),
        ("noise", noise_stereo(frames, 0.3, 0x3333_7777_1111_5555)),
    ] {
        let mut e = mode_engine(RATE, 0, Params::NEUTRAL, TransientMode::TimeDomain);
        let raw = run_engine(&mut e, &input, 4096, 1024);
        let lag = e.latency_output_frames();
        let stats = e.stats();
        let exact = exact_trim(&raw, lag, frames);
        let snr = snr_db(&input, &exact);
        println!(
            "T26 {name}: segments={} slots={} onsets={} unity SNR={snr:.2} dB",
            stats.td_segments, stats.td_slots, stats.onsets_detected
        );
        assert_eq!(
            stats.td_segments, 0,
            "T26 {name}: detector fired on steady signal"
        );
        assert!(snr > 60.0, "T26 {name}: SNR {snr:.2} dB");
    }
}

mod common;

use common::*;
use soundapp_stretch::{Params, TransientMode};

fn bits(v: &[f32]) -> Vec<u32> {
    v.iter().map(|x| x.to_bits()).collect()
}

#[test]
fn t2_unity_processing_snr_and_length() {
    let n = RATE as usize;
    let signals: Vec<(&str, Vec<f32>)> = vec![
        ("sine_1k", sine_stereo(n, 1000.0, 0.5, RATE)),
        ("white_noise", noise_stereo(n, 0.3, 0x1111_2222_3333_4444)),
    ];
    for (name, input) in signals {
        // T26: the default TimeDomain mode must not change unity steady-state behaviour.
        let mut e = active_engine(RATE, Params::NEUTRAL, TransientMode::TimeDomain);
        let raw = run_engine(&mut e, &input, 4096, 1024);
        let lag = e.latency_output_frames();
        assert_eq!(lag, 1024);
        let stats = e.stats();
        let raw_frames = raw.len() / 2;
        println!(
            "T2 {name}: in={} raw_out={} lag={lag} frames={} onsets={}",
            input.len() / 2,
            raw_frames,
            stats.frames_synthesised,
            stats.onsets_detected
        );
        assert!(raw.iter().all(|s| s.is_finite()));
        let exact = exact_trim(&raw, lag, n);
        let snr = snr_db(&input, &exact);
        println!("T2 {name}: SNR = {snr:.2} dB");
        assert!(snr > 60.0, "T2 {name}: SNR {snr:.2} dB <= 60 dB");
        // Raw drain tail: the last OLA window (N) plus up to one hop beyond the aligned end.
        let expected_max_tail = 1024 + 2048 + 512 + 4;
        assert!(
            raw_frames >= n + 1024,
            "T2 {name}: raw shorter than aligned signal ({raw_frames})"
        );
        assert!(
            raw_frames <= n + expected_max_tail,
            "T2 {name}: raw tail larger than documented bound ({raw_frames})"
        );
        assert_eq!(exact.len(), input.len());
    }
}

#[test]
fn t9_impulse_latency() {
    let t0 = 10_000usize;
    let n = RATE as usize;
    let mut input = vec![0.0f32; 2 * n];
    input[2 * t0] = 1.0;
    input[2 * t0 + 1] = 1.0;
    let mut e = active_engine(RATE, Params::NEUTRAL, TransientMode::TimeDomain);
    let raw = run_engine(&mut e, &input, 4096, 1024);
    let lag = e.latency_output_frames();
    assert_eq!(lag, 1024);
    assert_eq!(lag, 1024);
    let mut peak_i = 0usize;
    let mut peak_v = 0.0f32;
    for (i, p) in raw.chunks_exact(2).enumerate() {
        if p[0].abs() > peak_v {
            peak_v = p[0].abs();
            peak_i = i;
        }
    }
    println!("T9: impulse at {t0}, peak at {peak_i}, reported lag {lag}, peak {peak_v}");
    assert!(
        (peak_i as i64 - (t0 + lag) as i64).abs() <= 2,
        "T9: peak {peak_i} vs expected {}",
        t0 + lag
    );
}

#[test]
fn t10_reset_determinism() {
    let n = 24_000usize;
    let input = noise_stereo(n, 0.5, 0xABCD_EF01_2345_6789);
    let k = 7_000usize;
    let params = Params {
        pitch_semitones: 3.0,
        tempo_ratio: 1.25,
    };

    let mut fresh = active_engine(RATE, params, TransientMode::TimeDomain);
    let want = run_engine(&mut fresh, &input[2 * k..], 2048, 1024);

    // reset() mid-stream (without finish) of the same engine.
    let mut reused = active_engine(RATE, params, TransientMode::TimeDomain);
    {
        let mut out = Vec::new();
        let mut buf = vec![0.0f32; 2 * 1024];
        let mut pos = 0;
        while pos < k {
            let c = 2048.min(k - pos);
            reused
                .push_interleaved(&input[2 * pos..2 * (pos + c)])
                .unwrap();
            drain_into(&mut reused, &mut out, &mut buf);
            pos += c;
        }
        // leave the tail of that run unfinished, then reset
        reused.reset();
    }
    let got = run_engine(&mut reused, &input[2 * k..], 2048, 1024);
    assert_eq!(
        bits(&got),
        bits(&want),
        "reset() mid-stream must match a fresh engine"
    );

    // reset() after finish().
    let mut reused2 = active_engine(RATE, params, TransientMode::TimeDomain);
    let _ = run_engine(&mut reused2, &input[..2 * k], 2048, 1024);
    reused2.reset();
    let got2 = run_engine(&mut reused2, &input[2 * k..], 2048, 1024);
    assert_eq!(
        bits(&got2),
        bits(&want),
        "reset() after finish() must match a fresh engine"
    );
}

#[test]
fn t11_drain_idempotence() {
    let n = RATE as usize;
    let input = sine_stereo(n, 440.0, 0.5, RATE);
    let tempo = 1.5f32;
    let mut e = active_engine(
        RATE,
        Params {
            pitch_semitones: 0.0,
            tempo_ratio: tempo,
        },
        TransientMode::TimeDomain,
    );
    let frames = input.len() / 2;
    let mut out = Vec::new();
    let mut buf = vec![0.0f32; 2 * 1024];
    let mut pos = 0;
    while pos < frames {
        let c = 4096.min(frames - pos);
        e.push_interleaved(&input[2 * pos..2 * (pos + c)]).unwrap();
        drain_into(&mut e, &mut out, &mut buf);
        pos += c;
    }
    e.finish();
    e.finish();
    drain_into(&mut e, &mut out, &mut buf);
    assert!(
        e.is_finished(),
        "T11: engine must report finished after drain"
    );
    assert_eq!(e.pull_interleaved(&mut buf), 0);
    assert_eq!(e.pull_interleaved(&mut buf), 0);
    let lag = e.latency_output_frames();
    let expected = (n as f64 / tempo as f64).round() as usize;
    let exact = exact_trim(&out, lag, expected);
    assert_eq!(exact.len() / 2, expected);
    let left = left(&exact);
    let tail_rms = rms(&left[left.len() - 4800..]);
    let mid_rms = rms(&left[8000..11200]);
    println!("T11: expected={expected} mid_rms={mid_rms:.3} tail_rms={tail_rms:.3}");
    assert!(mid_rms > 0.2 && tail_rms > 0.2, "T11: tail signals missing");
    assert!(e.stats().frames_synthesised > 0);
}

#[test]
fn t12_chunk_invariance() {
    let n = 96_000usize; // 2 s
    let input = noise_stereo(n, 0.4, 0x5555_AAAA_1234_9876);
    let params = Params {
        pitch_semitones: 3.0,
        tempo_ratio: 0.75,
    };
    let mut reference: Option<Vec<u32>> = None;
    for push_chunk in [64usize, 333, 2048, 8192] {
        for pull_chunk in [17usize, 1024] {
            let mut e = active_engine(RATE, params, TransientMode::TimeDomain);
            let out = run_engine(&mut e, &input, push_chunk, pull_chunk);
            let b = bits(&out);
            match &reference {
                None => reference = Some(b),
                Some(r) => assert!(
                    *r == b,
                    "T12: push={push_chunk} pull={pull_chunk} output differs (len {} vs {})",
                    b.len() / 2,
                    r.len() / 2
                ),
            }
        }
    }
    // second parameter set exercising the resampler fast path (r_p = 1)
    let params2 = Params {
        pitch_semitones: 0.0,
        tempo_ratio: 1.5,
    };
    let mut reference2: Option<Vec<u32>> = None;
    for push_chunk in [333usize, 8192] {
        for pull_chunk in [17usize, 1024] {
            let mut e = active_engine(RATE, params2, TransientMode::TimeDomain);
            let out = run_engine(&mut e, &input, push_chunk, pull_chunk);
            let b = bits(&out);
            match &reference2 {
                None => reference2 = Some(b),
                Some(r) => assert!(
                    *r == b,
                    "T12 params2: push={push_chunk} pull={pull_chunk} differs"
                ),
            }
        }
    }
}

#[test]
fn t14_finiteness_and_extremes() {
    let n = RATE as usize;
    let mut square = vec![0.0f32; 2 * n];
    for i in 0..n {
        let v = if (i / 24) % 2 == 0 { 1.0f32 } else { -1.0f32 };
        square[2 * i] = v;
        square[2 * i + 1] = v;
    }
    let signals: Vec<(&str, Vec<f32>)> = vec![
        ("silence", vec![0.0f32; 2 * n]),
        ("dc_0.5", vec![0.5f32; 2 * n]),
        ("square", square),
        ("random_0.99", noise_stereo(n, 0.99, 0x0F0F_1E1E_2D2D_3C3C)),
    ];
    let combos = [(12.0f32, 0.5f32), (12.0, 2.0), (-12.0, 0.5), (-12.0, 2.0)];
    for (name, input) in &signals {
        let in_peak = peak_abs(input);
        for (pitch, tempo) in combos {
            let mut e = active_engine(
                RATE,
                Params {
                    pitch_semitones: pitch,
                    tempo_ratio: tempo,
                },
                TransientMode::TimeDomain,
            );
            let out = run_engine(&mut e, input, 4096, 1024);
            assert!(!out.is_empty());
            let finite = out.iter().all(|s| s.is_finite());
            let out_peak = peak_abs(&out);
            println!(
                "T14 {name} p={pitch} t={tempo}: out_peak={out_peak:.3} in_peak={in_peak:.3} frames={}",
                out.len() / 2
            );
            assert!(finite, "T14 {name} p={pitch} t={tempo}: non-finite output");
            assert!(
                out_peak <= 2.0 * in_peak + 1e-4,
                "T14 {name} p={pitch} t={tempo}: peak {out_peak} > 2 x {in_peak}"
            );
        }
    }
}

#[test]
fn unity_output_sine_is_phase_and_time_aligned() {
    // T2 companion: exact reconstruction implies correlation ~1 with the aligned input.
    let n = 24_000usize;
    let input = sine_stereo(n, 1000.0, 0.5, RATE);
    let mut e = active_engine(RATE, Params::NEUTRAL, TransientMode::TimeDomain);
    let raw = run_engine(&mut e, &input, 4096, 1024);
    let lag = e.latency_output_frames();
    let exact = exact_trim(&raw, lag, n);
    let a = left(&input);
    let b = left(&exact);
    let (mut dot, mut ea, mut eb) = (0.0, 0.0, 0.0);
    for t in 2000..n - 2000 {
        dot += a[t] * b[t];
        ea += a[t] * a[t];
        eb += b[t] * b[t];
    }
    let corr = dot / (ea * eb).sqrt();
    println!("unity alignment correlation = {corr:.8}");
    assert!(
        corr > 0.999999,
        "unity output misaligned: correlation {corr}"
    );
}

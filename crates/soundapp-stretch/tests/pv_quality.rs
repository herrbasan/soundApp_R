mod common;

use std::f64::consts::TAU;

use common::*;
use soundapp_stretch::{Params, TransientMode};

fn click_train(n: usize) -> Vec<f32> {
    let mut mono = vec![0.0f32; n];
    for k in 0..10 {
        let start = ((0.05 + 0.1 * k as f64) * RATE as f64) as usize;
        let len = (0.010 * RATE as f64) as usize;
        for j in 0..len {
            let env = (-(j as f64) / (0.002 * RATE as f64)).exp();
            mono[start + j] += (0.9 * env * (TAU * 2000.0 * j as f64 / RATE as f64).sin()) as f32;
        }
    }
    stereo_from_mono(&mono)
}

fn corr_coeff(a: &[f64], b: &[f64]) -> f64 {
    let (mut ab, mut aa, mut bb) = (0.0, 0.0, 0.0);
    for (x, y) in a.iter().zip(b) {
        ab += x * y;
        aa += x * x;
        bb += y * y;
    }
    ab / (aa * bb).sqrt()
}

#[test]
fn t4_tempo_duration_and_drift() {
    let n = 10 * RATE as usize;
    let mut bed = vec![0.0f32; n];
    for (i, v) in bed.iter_mut().enumerate() {
        *v = (0.3 * (TAU * 440.0 * i as f64 / RATE as f64).sin()) as f32;
    }
    // 40 ms 3 kHz markers centred at input 1.0 s and 9.0 s.
    for &centre_s in &[1.0f64, 9.0] {
        let start = ((centre_s - 0.02) * RATE as f64) as usize;
        let len = (0.04 * RATE as f64) as usize;
        for j in 0..len {
            let w = 0.5 - 0.5 * (TAU * j as f64 / len as f64).cos();
            bed[start + j] += (0.5 * w * (TAU * 3000.0 * j as f64 / RATE as f64).sin()) as f32;
        }
    }
    let input = stereo_from_mono(&bed);
    for tempo in [0.5f32, 0.75, 1.25, 1.5, 2.0] {
        // Drift is measured with transient freeze off: a freeze deliberately moves a transient
        // by a local hop (freeze + compensated debt), so it cannot serve as a time-map probe.
        let mut e = active_engine(
            RATE,
            Params {
                pitch_semitones: 0.0,
                tempo_ratio: tempo,
            },
            TransientMode::Off,
        );
        let raw = run_engine(&mut e, &input, 4096, 1024);
        let lag = e.latency_output_frames();
        let expected = (n as f64 / tempo as f64).round() as usize;
        let exact = exact_trim(&raw, lag, expected);
        let trimmed = exact.len() / 2;
        assert_eq!(trimmed, expected);
        let m = mono(&exact);
        let bursts = band_burst_centres(&m, RATE, 3000.0, 192, 960, 0.3);
        let exp1 = 1.0 / tempo as f64 * RATE as f64;
        let exp2 = 9.0 / tempo as f64 * RATE as f64;
        let (e1, e2) = if bursts.len() == 2 {
            (
                (bursts[0] - exp1).abs() / RATE as f64 * 1000.0,
                (bursts[1] - exp2).abs() / RATE as f64 * 1000.0,
            )
        } else {
            (f64::NAN, f64::NAN)
        };
        println!(
            "T4 tempo={tempo}: raw={} lag={lag} expected={expected} tail={} bursts={} err1={e1:.2}ms err2={e2:.2}ms",
            raw.len() / 2,
            raw.len() / 2 - lag - expected,
            bursts.len()
        );
        assert_eq!(
            bursts.len(),
            2,
            "tempo {tempo}: marker count {}",
            bursts.len()
        );
        assert!(
            e1 < 5.0 && e2 < 5.0,
            "tempo {tempo}: drift err1={e1}ms err2={e2}ms"
        );

        // Freeze on: with the refractory gap each burst freezes once; markers stay within a hop.
        let mut ef = active_engine(
            RATE,
            Params {
                pitch_semitones: 0.0,
                tempo_ratio: tempo,
            },
            TransientMode::Freeze,
        );
        let rawf = run_engine(&mut ef, &input, 4096, 1024);
        let lagf = ef.latency_output_frames();
        let exactf = exact_trim(&rawf, lagf, expected);
        let mf = mono(&exactf);
        let bf = band_burst_centres(&mf, RATE, 3000.0, 192, 960, 0.3);
        let stats = ef.stats();
        println!(
            "T4 tempo={tempo} freeze: onsets={} bursts={} pos_ms={:?} exp_ms=[{:.0}, {:.0}]",
            stats.onsets_detected,
            bf.len(),
            bf.iter()
                .map(|b| (b / RATE as f64 * 1000.0).round())
                .collect::<Vec<_>>(),
            exp1 / RATE as f64 * 1000.0,
            exp2 / RATE as f64 * 1000.0
        );
    }
}

#[test]
fn t5_pitch_accuracy() {
    let n = RATE as usize + RATE as usize / 2; // 1.5 s
    let cases = [(440.0f64, 5.0f32), (100.0, -5.0), (1000.0, 12.0)];
    for (f0, pitch) in cases {
        let input = sine_stereo(n, f0, 0.5, RATE);
        let mut e = active_engine(
            RATE,
            Params {
                pitch_semitones: pitch,
                tempo_ratio: 1.0,
            },
            TransientMode::TimeDomain,
        );
        let raw = run_engine(&mut e, &input, 4096, 1024);
        let lag = e.latency_output_frames();
        let exact = exact_trim(&raw, lag, n);
        assert_eq!(exact.len() / 2, n, "duration changed for pitch {pitch}");
        let l = left(&exact);
        let r_p = 2.0f64.powf(pitch as f64 / 12.0);
        let f_exp = f0 * r_p;
        let f_meas = dominant_freq_hz(&l, RATE);
        let cents = cents_error(f_meas, f_exp);
        let mag_orig = dft_mag_hz(&l, RATE, f0);
        let mag_peak = dft_mag_hz(&l, RATE, f_meas);
        let rel_db = 20.0 * (mag_orig / mag_peak.max(1e-30)).log10();
        println!(
            "T5 f0={f0} pitch={pitch}: f_exp={f_exp:.3} f_meas={f_meas:.3} cents={cents:+.3} orig_rel={rel_db:.1} dB lag={lag}"
        );
        assert!(cents.abs() < 2.0, "pitch {pitch}: {cents:+.3} cents off");
        assert!(
            rel_db < -40.0,
            "pitch {pitch}: residual at original freq {rel_db:.1} dB"
        );
    }
}

#[test]
fn t6_dynamic_tempo_steps() {
    let n = 4 * RATE as usize;
    let mut bed = vec![0.0f32; n];
    for (i, v) in bed.iter_mut().enumerate() {
        let mut s = 0.35 * (TAU * 440.0 * i as f64 / RATE as f64).sin();
        for &centre_s in &[2.0f64, 2.5] {
            let start = ((centre_s - 0.01) * RATE as f64) as usize;
            let len = (0.02 * RATE as f64) as usize;
            if i >= start && i < start + len {
                let j = i - start;
                let w = 0.5 - 0.5 * (TAU * j as f64 / len as f64).cos();
                s += 0.15 * w * (TAU * 3000.0 * j as f64 / RATE as f64).sin();
            }
        }
        *v = s as f32;
    }
    let input = stereo_from_mono(&bed);
    let in_max_delta = max_delta(&input);
    for (from, to) in [(0.5f32, 1.5f32), (1.5, 0.5)] {
        let mut e = active_engine(
            RATE,
            Params {
                pitch_semitones: 0.0,
                tempo_ratio: from,
            },
            TransientMode::TimeDomain,
        );
        let mut out = Vec::new();
        let mut buf = vec![0.0f32; 2 * 1024];
        let step_at = (1.5 * RATE as f64) as usize;
        let mut pos = 0;
        let mut stepped = false;
        while pos < n {
            let c = 2048.min(n - pos);
            e.push_interleaved(&input[2 * pos..2 * (pos + c)]).unwrap();
            pos += c;
            if !stepped && pos >= step_at {
                e.set_params(Params {
                    pitch_semitones: 0.0,
                    tempo_ratio: to,
                });
                stepped = true;
            }
            drain_into(&mut e, &mut out, &mut buf);
        }
        e.finish();
        drain_into(&mut e, &mut out, &mut buf);
        assert!(out.iter().all(|s| s.is_finite()));
        let out_max_delta = max_delta(&out);
        let lag = e.latency_output_frames();
        let aligned: Vec<f32> = out[2 * lag..].to_vec();
        let m = mono(&aligned);
        let bursts: Vec<f64> = band_burst_centres(&m, RATE, 3000.0, 192, 960, 0.3)
            .into_iter()
            .filter(|c| *c >= 0.2 * RATE as f64)
            .collect();
        let (sep_s, err_ms) = if bursts.len() == 2 {
            let sep = (bursts[1] - bursts[0]) / RATE as f64;
            (sep, (sep - 0.5 / to as f64).abs() * 1000.0)
        } else {
            (f64::NAN, f64::NAN)
        };
        println!(
            "T6 tempo {from}->{to}: in_delta={in_max_delta:.4} out_delta={out_max_delta:.4} bursts={} sep={sep_s:.4}s err={err_ms:.2}ms",
            bursts.len()
        );
        assert!(
            out_max_delta <= 0.1 + 1e-3,
            "tempo step click: {out_max_delta}"
        );
        assert_eq!(bursts.len(), 2, "markers not found: {bursts:?}");
        assert!(err_ms < 5.0, "time-map error after settling {err_ms} ms");
    }
}

#[test]
fn t6_dynamic_pitch_steps() {
    let n = 3 * RATE as usize;
    let input = sine_stereo(n, 440.0, 0.4, RATE);
    let mut e = active_engine(RATE, Params::NEUTRAL, TransientMode::TimeDomain);
    let mut out = Vec::new();
    let mut buf = vec![0.0f32; 2 * 1024];
    let mut pos = 0;
    let mut step1 = false;
    let mut step2 = false;
    while pos < n {
        let c = 2048.min(n - pos);
        e.push_interleaved(&input[2 * pos..2 * (pos + c)]).unwrap();
        pos += c;
        if !step1 && pos >= RATE as usize {
            e.set_params(Params {
                pitch_semitones: 7.0,
                tempo_ratio: 1.0,
            });
            step1 = true;
        }
        if !step2 && pos >= 2 * RATE as usize {
            e.set_params(Params {
                pitch_semitones: -7.0,
                tempo_ratio: 1.0,
            });
            step2 = true;
        }
        drain_into(&mut e, &mut out, &mut buf);
    }
    e.finish();
    drain_into(&mut e, &mut out, &mut buf);
    assert!(out.iter().all(|s| s.is_finite()));
    let out_max_delta = max_delta(&out);
    println!("T6 pitch steps: out_max_delta={out_max_delta:.4}");
    assert!(
        out_max_delta <= 0.1 + 1e-3,
        "pitch step click: {out_max_delta}"
    );

    let l = left(&out);
    let seg = |a: f64, b: f64| -> Vec<f64> {
        let s = (a * RATE as f64) as usize;
        let t = ((b * RATE as f64) as usize).min(l.len());
        l[s..t].to_vec()
    };
    let f_before = dominant_freq_hz(&seg(0.4, 0.9), RATE);
    let f_up = dominant_freq_hz(&seg(1.55, 1.95), RATE);
    let f_down = dominant_freq_hz(&seg(2.55, 2.95), RATE);
    let c0 = cents_error(f_before, 440.0);
    let c1 = cents_error(f_up, 440.0 * 2f64.powf(7.0 / 12.0));
    let c2 = cents_error(f_down, 440.0 * 2f64.powf(-7.0 / 12.0));
    println!("T6 pitch steps: f_before={f_before:.2} ({c0:+.1}c) f_up={f_up:.2} ({c1:+.1}c) f_down={f_down:.2} ({c2:+.1}c)");
    assert!(c0.abs() < 20.0 && c1.abs() < 20.0 && c2.abs() < 20.0);
}

#[test]
fn t7_click_train_transient_modes() {
    let n = RATE as usize;
    let input = click_train(n);
    for tempo in [0.5f32, 1.5] {
        for mode in [
            TransientMode::Off,
            TransientMode::Freeze,
            TransientMode::TimeDomain,
            TransientMode::Hps,
        ] {
            let mut e = active_engine(
                RATE,
                Params {
                    pitch_semitones: 0.0,
                    tempo_ratio: tempo,
                },
                mode,
            );
            let raw = run_engine(&mut e, &input, 4096, 1024);
            let lag = e.latency_output_frames();
            let stats = e.stats();
            let expected = (n as f64 / tempo as f64).round() as usize;
            let exact = exact_trim(&raw, lag, expected);
            let m = mono(&exact);
            let bursts = band_burst_centres(&m, RATE, 2000.0, 96, 1920, 0.15);
            let exp_times: Vec<f64> = (0..10)
                .map(|k| (0.05 + 0.1 * k as f64) / tempo as f64 * RATE as f64)
                .collect();
            let mut errs: Vec<f64> = Vec::new();
            if bursts.len() == exp_times.len() {
                for (b, ex) in bursts.iter().zip(&exp_times) {
                    errs.push((b - ex).abs() / RATE as f64 * 1000.0);
                }
            }
            let max_err = errs.iter().cloned().fold(0.0f64, f64::max);
            println!(
                "T7 tempo={tempo} mode={mode:?}: onsets={} segments={} slots={} bursts={} max_err={max_err:.2}ms",
                stats.onsets_detected,
                stats.td_segments,
                stats.td_slots,
                bursts.len()
            );
            match mode {
                TransientMode::Off => assert!(exact.iter().all(|s| s.is_finite())),
                TransientMode::Freeze => {
                    assert_eq!(
                        stats.onsets_detected, 10,
                        "tempo {tempo}: expected 10 onset detections"
                    );
                    assert_eq!(bursts.len(), 10, "tempo {tempo}: expected 10 output clicks");
                    assert!(
                        max_err <= 15.0,
                        "tempo {tempo}: onset-time error {max_err} ms"
                    );
                }
                TransientMode::TimeDomain => {
                    assert_eq!(
                        stats.onsets_detected, 10,
                        "tempo {tempo}: expected 10 TD segments"
                    );
                    assert_eq!(stats.td_segments, 10);
                    assert!(stats.td_slots > 0);
                    assert_eq!(bursts.len(), 10, "tempo {tempo}: expected 10 output clicks");
                    assert!(
                        max_err <= 15.0,
                        "tempo {tempo}: TD onset-time error {max_err} ms"
                    );
                }
                TransientMode::Hps | TransientMode::HpsFix | TransientMode::Rtpghi => {
                    assert!(stats.hps_frames > 0);
                    assert_eq!(bursts.len(), 10, "tempo {tempo}: expected 10 output clicks");
                    assert!(
                        max_err <= 15.0,
                        "tempo {tempo}: HPS onset-time error {max_err} ms"
                    );
                }
            }
        }
    }
}

#[test]
fn t8_stereo_imaging() {
    let n = RATE as usize;
    let clicks = click_train(n);
    let click_mono = left(&clicks);
    let mut hard_l = vec![0.0f32; 2 * n];
    let mut hard_r = vec![0.0f32; 2 * n];
    for i in 0..n {
        hard_l[2 * i] = click_mono[i] as f32;
        hard_r[2 * i + 1] = click_mono[i] as f32;
    }
    let tempo = 1.25f32;
    for (name, input, live_ch, silent_ch) in [("L", &hard_l, 0usize, 1usize), ("R", &hard_r, 1, 0)]
    {
        let mut e = active_engine(
            RATE,
            Params {
                pitch_semitones: 0.0,
                tempo_ratio: tempo,
            },
            TransientMode::TimeDomain,
        );
        let raw = run_engine(&mut e, input, 4096, 1024);
        let lag = e.latency_output_frames();
        let expected = (n as f64 / tempo as f64).round() as usize;
        let exact = exact_trim(&raw, lag, expected);
        let silent_peak = exact
            .chunks_exact(2)
            .map(|p| p[silent_ch].abs())
            .fold(0.0f32, f32::max);
        let live_peak = exact
            .chunks_exact(2)
            .map(|p| p[live_ch].abs())
            .fold(0.0f32, f32::max);
        println!("T8 hard-{name}: live_peak={live_peak:.3} silent_peak={silent_peak:.6}");
        assert!(live_peak > 0.1);
        assert!(silent_peak < 0.01, "T8 hard-{name}: leakage {silent_peak}");
    }

    let mut corr_in = vec![0.0f32; 2 * n];
    let mut anti_in = vec![0.0f32; 2 * n];
    for i in 0..n {
        let v = (0.4 * (TAU * 440.0 * i as f64 / RATE as f64).sin()) as f32;
        corr_in[2 * i] = v;
        corr_in[2 * i + 1] = v;
        anti_in[2 * i] = v;
        anti_in[2 * i + 1] = -v;
    }
    let run = |input: &[f32]| -> Vec<f32> {
        let mut e = active_engine(
            RATE,
            Params {
                pitch_semitones: 0.0,
                tempo_ratio: tempo,
            },
            TransientMode::TimeDomain,
        );
        let raw = run_engine(&mut e, input, 4096, 1024);
        let lag = e.latency_output_frames();
        exact_trim(&raw, lag, (n as f64 / tempo as f64).round() as usize)
    };
    let corr_out = run(&corr_in);
    let c_corr = corr_coeff(&left(&corr_out), &right(&corr_out));
    let anti_out = run(&anti_in);
    let c_anti = corr_coeff(&left(&anti_out), &right(&anti_out));
    let mono_sum_rms = rms(&mono(&anti_out));
    println!(
        "T8 corr={c_corr:.6} anti_corr={c_anti:.6} anti_mono_rms={mono_sum_rms:.2e} ({} dBFS)",
        20.0 * mono_sum_rms.max(1e-12).log10()
    );
    assert!(c_corr > 0.99, "correlated stereo: corr {c_corr}");
    assert!(c_anti < -0.99, "anti-phase stereo: corr {c_anti}");
    assert!(mono_sum_rms < 0.0316, "anti-phase mono sum {mono_sum_rms}");
}

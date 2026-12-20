//! HPS dynamic-parameter regressions: an alpha step while streaming moves the grain content map
//! (`in_step = H/alpha`, `x_left = in_nom - N/(2*alpha)`), so the previous grain's candidate is
//! no longer near the new slot's candidate and `p` trimming must cover the WSOLA target read.

mod common;

use common::*;
use soundapp_stretch::{Config, Params, PushError, StretchEngine, TransientMode};

fn hps_engine(rate: u32, fft: usize, params: Params) -> StretchEngine {
    let mut cfg = Config::new(rate);
    cfg.fft_size = fft;
    cfg.auto_bypass = false;
    cfg.transient_mode = TransientMode::Hps;
    let mut e = StretchEngine::new(cfg);
    e.set_params(params);
    e
}

fn push_drain(e: &mut StretchEngine, input: &[f32], chunk: usize, out: &mut Vec<f32>) {
    let mut buf = vec![0.0f32; 2 * 1024];
    let frames = input.len() / 2;
    let mut pos = 0;
    while pos < frames {
        let n = chunk.min(frames - pos);
        loop {
            match e.push_interleaved(&input[2 * pos..2 * (pos + n)]) {
                Ok(()) => break,
                Err(PushError::Full) => {
                    assert!(
                        drain_into(e, out, &mut buf) > 0,
                        "ring full with nothing drainable"
                    );
                }
            }
        }
        pos += n;
        drain_into(e, out, &mut buf);
    }
}

/// Noise + clicks: grains/WSOLA run on real percussive content (not just zero `p`).
fn noise_clicks(frames: usize, seed: u64) -> Vec<f32> {
    let mut sig = vec![0.0f32; frames];
    let mut state = seed;
    for (i, v) in sig.iter_mut().enumerate() {
        *v = 0.12 * lcg(&mut state);
        if i % 2400 == 1200 {
            *v += 0.7;
        }
    }
    stereo_from_mono(&sig)
}

/// The proven panic: 48k auto N=2048, alpha 0.25 -> alpha 4 across a silence gap (p FIFO miss at
/// 4270 with base 6636), swept over rates, FFT sizes, both directions and ordinary tempo steps.
#[test]
fn r7_dynamic_alpha_step_cells() {
    let cells: [(f32, f32, f32, f32); 6] = [
        (-12.0, 2.0, 12.0, 0.5),
        (12.0, 0.5, -12.0, 2.0),
        (0.0, 1.0, 0.0, 0.5),
        (0.0, 0.5, 0.0, 1.0),
        (0.0, 0.8, 0.0, 1.25),
        (-12.0, 1.0, 12.0, 1.0),
    ];
    let lead = 9600usize;
    let silence = vec![0.0f32; 2 * lead];
    let mut runs = 0usize;
    for rate in [44_100u32, 48_000, 96_000, 192_000] {
        for fft in [0usize, 512, 2048, 4096] {
            for (ci, &(p0, t0, p1, t1)) in cells.iter().enumerate() {
                let mut e = hps_engine(
                    rate,
                    fft,
                    Params {
                        pitch_semitones: p0,
                        tempo_ratio: t0,
                    },
                );
                let mut out = Vec::new();
                push_drain(&mut e, &silence, 4096, &mut out);
                e.set_params(Params {
                    pitch_semitones: p1,
                    tempo_ratio: t1,
                });
                let tail = noise_clicks(9600, 0x1000 + ci as u64);
                push_drain(&mut e, &tail, 4096, &mut out);
                e.finish();
                let mut buf = vec![0.0f32; 2048];
                drain_into(&mut e, &mut out, &mut buf);
                assert!(e.is_finished(), "rate {rate} N {fft} cell {ci}");
                assert!(
                    out.iter().all(|v| v.is_finite()),
                    "rate {rate} N {fft} cell {ci}: non-finite"
                );
                assert!(
                    out.len() > 2 * lead,
                    "rate {rate} N {fft} cell {ci}: output too short ({})",
                    out.len() / 2
                );
                runs += 1;
            }
        }
    }
    println!("r7: {runs} dynamic-alpha cells drained cleanly");
}

/// Steps with no silence: noise + clicks from the first frame, tempo 1 -> 0.5 -> 1 and a pitch
/// step, several rates and FFT sizes.
#[test]
fn r7_dynamic_alpha_noise_and_transients() {
    let mut runs = 0usize;
    for (rate, fft) in [
        (48_000u32, 0usize),
        (48_000, 512),
        (48_000, 4096),
        (44_100, 2048),
        (96_000, 2048),
        (192_000, 512),
    ] {
        let input = noise_clicks(24_000, 0x5151);
        let mut e = hps_engine(
            rate,
            fft,
            Params {
                pitch_semitones: 0.0,
                tempo_ratio: 1.0,
            },
        );
        let mut out = Vec::new();
        push_drain(&mut e, &input[..2 * 9600], 4096, &mut out);
        e.set_params(Params {
            pitch_semitones: 0.0,
            tempo_ratio: 0.5,
        });
        push_drain(&mut e, &input[2 * 9600..2 * 19_200], 4096, &mut out);
        e.set_params(Params {
            pitch_semitones: 7.0,
            tempo_ratio: 1.0,
        });
        push_drain(&mut e, &input[2 * 19_200..], 4096, &mut out);
        e.finish();
        let mut buf = vec![0.0f32; 2048];
        drain_into(&mut e, &mut out, &mut buf);
        assert!(e.is_finished());
        assert!(out.iter().all(|v| v.is_finite()));
        let peak = peak_abs(&out);
        assert!(
            peak > 0.1,
            "rate {rate} N {fft}: output peak {peak:.3} too low"
        );
        runs += 1;
    }
    println!("r7: {runs} no-silence dynamic cells");
}

/// Chunk invariance, reset equality and EOF drain with a mid-stream parameter switch.
#[test]
fn r7_dynamic_alpha_chunk_reset_and_eof() {
    let input = noise_clicks(24_000, 0x7777);
    let schedule = |e: &mut StretchEngine, out: &mut Vec<f32>, chunk: usize, pull: usize| {
        let mut buf = vec![0.0f32; 2 * pull];
        let mut pos = 0usize;
        let mut push = |e: &mut StretchEngine, out: &mut Vec<f32>, to: usize| {
            while pos < to {
                let n = chunk.min(to - pos);
                loop {
                    match e.push_interleaved(&input[2 * pos..2 * (pos + n)]) {
                        Ok(()) => break,
                        Err(PushError::Full) => {
                            assert!(drain_into(e, out, &mut buf) > 0);
                        }
                    }
                }
                pos += n;
                drain_into(e, out, &mut buf);
            }
        };
        push(e, out, 9600);
        e.set_params(Params {
            pitch_semitones: 0.0,
            tempo_ratio: 0.5,
        });
        push(e, out, 19_200);
        e.set_params(Params {
            pitch_semitones: -12.0,
            tempo_ratio: 2.0,
        });
        push(e, out, 24_000);
        e.finish();
        let mut b2 = vec![0.0f32; 2 * pull];
        drain_into(e, out, &mut b2);
    };
    let mut reference: Option<Vec<f32>> = None;
    for &chunk in &[64usize, 333, 2048, 8192] {
        for &pull in &[17usize, 1024] {
            let mut e = hps_engine(
                48_000,
                0,
                Params {
                    pitch_semitones: 0.0,
                    tempo_ratio: 1.0,
                },
            );
            let mut out = Vec::new();
            schedule(&mut e, &mut out, chunk, pull);
            assert!(e.is_finished());
            match &reference {
                None => reference = Some(out),
                Some(r) => {
                    assert_eq!(
                        out.len(),
                        r.len(),
                        "chunk {chunk} pull {pull}: length differs"
                    );
                    assert!(
                        out.iter().zip(r).all(|(a, b)| a.to_bits() == b.to_bits()),
                        "chunk {chunk} pull {pull}: output differs"
                    );
                }
            }
        }
    }
    let reference = reference.unwrap();
    // reset after a switch equals a fresh instance
    let mut e = hps_engine(
        48_000,
        0,
        Params {
            pitch_semitones: 0.0,
            tempo_ratio: 1.0,
        },
    );
    let mut pre = Vec::new();
    push_drain(&mut e, &input[..2 * 12_000], 4096, &mut pre);
    e.set_params(Params {
        pitch_semitones: 12.0,
        tempo_ratio: 0.5,
    });
    push_drain(&mut e, &input[2 * 12_000..], 4096, &mut pre);
    e.reset();
    e.set_params(Params {
        pitch_semitones: 0.0,
        tempo_ratio: 1.0,
    });
    let mut out = Vec::new();
    schedule(&mut e, &mut out, 4096, 1024);
    assert_eq!(out.len(), reference.len(), "reset: length differs");
    assert!(
        out.iter()
            .zip(&reference)
            .all(|(a, b)| a.to_bits() == b.to_bits()),
        "reset: output differs from a fresh engine"
    );
    println!(
        "r7: chunk/reset invariant ({} raw frames)",
        reference.len() / 2
    );
}

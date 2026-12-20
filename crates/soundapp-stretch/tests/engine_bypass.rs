use soundapp_stretch::{Config, Params, PushError, StretchEngine};

fn lcg(state: &mut u64) -> f32 {
    *state = state
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    let bits = (*state >> 40) as u32;
    (bits as f32 / (1u32 << 24) as f32) * 2.0 - 1.0
}

fn signal(frames: usize) -> Vec<f32> {
    let mut state = 0xfeed_face_dead_beefu64;
    let mut v: Vec<f32> = (0..2 * frames).map(|_| lcg(&mut state)).collect();
    if frames >= 5 {
        v[0] = 0.0;
        v[1] = -0.0;
        v[2] = 1.0;
        v[3] = -1.0;
        v[4] = f32::MIN_POSITIVE;
        v[5] = -f32::MIN_POSITIVE;
        v[6] = 1.0e-30;
        v[7] = -1.0e-30;
    }
    v
}

fn bits(v: &[f32]) -> Vec<u32> {
    v.iter().map(|x| x.to_bits()).collect()
}

/// Drives an engine like the CLI: push `push_chunk`-frame slices, drain fully after each push
/// using `pull_chunk`-frame requests (retrying on `Full`), then finish and drain.
fn run_stream(
    engine: &mut StretchEngine,
    input: &[f32],
    push_chunk: usize,
    pull_chunk: usize,
) -> Vec<f32> {
    let mut out = Vec::new();
    let mut buf = vec![0.0f32; 2 * pull_chunk];
    let frames = input.len() / 2;
    let mut pos = 0usize;
    while pos < frames {
        let n = push_chunk.min(frames - pos);
        let chunk = &input[2 * pos..2 * (pos + n)];
        loop {
            match engine.push_interleaved(chunk) {
                Ok(()) => break,
                Err(PushError::Full) => {
                    let got = pull_some(engine, &mut out, &mut buf);
                    assert!(got > 0, "ring full but nothing drainable");
                }
            }
        }
        pos += n;
        drain(engine, &mut out, &mut buf);
    }
    engine.finish();
    drain(engine, &mut out, &mut buf);
    out
}

fn pull_some(engine: &mut StretchEngine, out: &mut Vec<f32>, buf: &mut [f32]) -> usize {
    let got = engine.pull_interleaved(buf);
    out.extend_from_slice(&buf[..2 * got]);
    got
}

fn drain(engine: &mut StretchEngine, out: &mut Vec<f32>, buf: &mut [f32]) {
    while pull_some(engine, out, buf) > 0 {}
}

#[test]
fn bypass_is_bit_exact_zero_latency_and_drain_safe() {
    let input = signal(3000);
    let mut e = StretchEngine::new(Config::new(48_000));
    assert!(e.is_bypassed());
    assert_eq!(e.latency_output_frames(), 0);
    assert_eq!(e.latency_media_frames(), 0);

    let mut out = Vec::new();
    let mut buf = vec![0.0f32; 2 * 512];
    let frames = input.len() / 2;
    let mut pos = 0;
    while pos < frames {
        let n = 512.min(frames - pos);
        e.push_interleaved(&input[2 * pos..2 * (pos + n)]).unwrap();
        let got = e.pull_interleaved(&mut buf);
        assert_eq!(got, n, "bypass must return pushed frames immediately");
        out.extend_from_slice(&buf[..2 * got]);
        pos += n;
    }
    assert_eq!(bits(&out), bits(&input));
    assert!(!e.is_finished());
    e.finish();
    e.finish();
    assert!(e.is_finished());
    assert_eq!(e.pull_interleaved(&mut buf), 0);
    let stats = e.stats();
    assert_eq!(stats.frames_pushed, 3000);
    assert_eq!(stats.output_frames_emitted, 3000);
    assert_eq!(stats.input_frames_processed, 0);
    assert_eq!(stats.frames_synthesised, 0);
    assert_eq!(stats.onsets_detected, 0);
}

#[test]
fn bypass_chunk_invariance() {
    let input = signal(20_000);
    let want = bits(&input);
    for push_chunk in [64usize, 333, 2048, 8192] {
        for pull_chunk in [17usize, 1024] {
            let mut e = StretchEngine::new(Config::new(44_100));
            let out = run_stream(&mut e, &input, push_chunk, pull_chunk);
            assert_eq!(
                out.len(),
                input.len(),
                "push {push_chunk} pull {pull_chunk}: length"
            );
            assert!(
                bits(&out) == want,
                "push {push_chunk} pull {pull_chunk}: output differs from input"
            );
            assert!(e.is_finished());
        }
    }
}

#[test]
fn explicit_bypass_overrides_non_neutral_params() {
    let input = signal(1500);
    // auto_bypass off: engine starts active; set_bypass(true) enables the working path.
    let mut cfg = Config::new(48_000);
    cfg.auto_bypass = false;
    let mut e = StretchEngine::new(cfg);
    assert!(!e.is_bypassed());
    e.set_params(Params {
        pitch_semitones: 5.0,
        tempo_ratio: 1.25,
    });
    assert!(!e.is_bypassed());
    e.set_bypass(true);
    assert!(e.is_bypassed());
    assert_eq!(e.latency_output_frames(), 0);
    let out = run_stream(&mut e, &input, 2048, 1024);
    assert_eq!(bits(&out), bits(&input));

    // auto_bypass on + non-neutral params: active until set_bypass(true).
    let mut e = StretchEngine::new(Config::new(48_000));
    e.set_params(Params {
        pitch_semitones: 3.0,
        tempo_ratio: 1.0,
    });
    assert!(!e.is_bypassed());
    e.set_bypass(true);
    assert!(e.is_bypassed());
    let out = run_stream(&mut e, &input, 512, 512);
    assert_eq!(bits(&out), bits(&input));
}

#[test]
fn bypass_transitions_discard_state_and_leaving_bypass_clears_ring() {
    let input = signal(500);
    let mut e = StretchEngine::new(Config::new(48_000));
    e.push_interleaved(&input).unwrap();
    // Leaving bypass discards in-flight state: the buffered frames are gone.
    e.set_params(Params {
        pitch_semitones: 2.0,
        tempo_ratio: 1.0,
    });
    assert!(!e.is_bypassed());
    assert_eq!(e.stats().frames_pushed, 0);
    let r_p = 2.0f64.powf(2.0 / 12.0);
    assert_eq!(
        e.latency_output_frames(),
        (2048.0 / (2.0 * r_p)).round() as usize
    );
    // Re-entering bypass starts clean.
    e.set_params(Params::NEUTRAL);
    assert!(e.is_bypassed());
    let mut buf = vec![0.0f32; 2 * 1000];
    assert_eq!(e.pull_interleaved(&mut buf), 0);
    e.push_interleaved(&input[..200]).unwrap();
    let got = e.pull_interleaved(&mut buf);
    assert_eq!(got, 100);
    assert_eq!(bits(&buf[..200]), bits(&input[..200]));
}

#[test]
fn identical_params_reapply_is_noop_but_clamping_and_transitions_work() {
    let input = signal(100);
    let mut e = StretchEngine::new(Config::new(48_000));
    e.push_interleaved(&input).unwrap();
    e.set_params(Params::NEUTRAL);
    assert!(e.is_bypassed());
    let mut buf = vec![0.0f32; 2 * 100];
    assert_eq!(e.pull_interleaved(&mut buf), 100);
    assert_eq!(bits(&buf), bits(&input));

    e.set_params(Params {
        pitch_semitones: 99.0,
        tempo_ratio: 0.01,
    });
    assert_eq!(
        e.params(),
        Params {
            pitch_semitones: 12.0,
            tempo_ratio: 0.5
        }
    );
    e.set_params(Params {
        pitch_semitones: -99.0,
        tempo_ratio: 9.0,
    });
    assert_eq!(
        e.params(),
        Params {
            pitch_semitones: -12.0,
            tempo_ratio: 2.0
        }
    );
}

#[test]
fn reset_restores_fresh_engine_behaviour_and_keeps_state_config() {
    let input = signal(8000);
    let k = 1234usize;

    let mut fresh = StretchEngine::new(Config::new(48_000));
    let want = run_stream(&mut fresh, &input[2 * k..], 777, 131);

    let mut reused = StretchEngine::new(Config::new(48_000));
    reused.set_bypass(true);
    let _ = run_stream(&mut reused, &input[..2 * k], 500, 64);
    assert!(reused.is_finished());
    reused.reset();
    assert!(!reused.is_finished());
    assert!(reused.is_bypassed());
    assert_eq!(reused.params(), Params::NEUTRAL);
    assert_eq!(reused.config(), Config::new(48_000));
    assert_eq!(reused.stats().frames_pushed, 0);
    let got = run_stream(&mut reused, &input[2 * k..], 777, 131);
    assert_eq!(bits(&got), bits(&want));
    assert_eq!(got.len(), input.len() - 2 * k);
}

#[test]
fn push_full_is_atomic_and_returns_full() {
    // Large enough to exceed the ring capacity (MAX_CHUNK + 4N + 64 at N = 2048) without pulling.
    let input = signal(40_000);
    let mut e = StretchEngine::new(Config::new(48_000));
    let mut accepted = 0usize;
    let mut hit_full = false;
    for _ in 0..8 {
        let n = soundapp_stretch::MAX_CHUNK_FRAMES.min(input.len() / 2 - accepted);
        match e.push_interleaved(&input[2 * accepted..2 * (accepted + n)]) {
            Ok(()) => accepted += n,
            Err(PushError::Full) => {
                hit_full = true;
                break;
            }
        }
    }
    assert!(hit_full, "ring never reported Full");
    assert!(accepted >= soundapp_stretch::MAX_CHUNK_FRAMES);

    let mut out = Vec::new();
    let mut buf = vec![0.0f32; 2 * 1000];
    drain(&mut e, &mut out, &mut buf);
    assert_eq!(
        out.len(),
        2 * accepted,
        "failed push must not have copied anything"
    );
    assert_eq!(bits(&out), bits(&input[..2 * accepted]));
    assert_eq!(e.stats().frames_pushed, accepted as u64);
}

fn settle_smoothed_params(e: &mut StretchEngine) {
    // 1 s of audio at 48 kHz is 50 smoothing time constants (tau = 20 ms).
    let silence = vec![0.0f32; 2 * 2048];
    let mut buf = vec![0.0f32; 2 * 1024];
    let mut pushed = 0usize;
    while pushed < 48_000 {
        e.push_interleaved(&silence).unwrap();
        pushed += 2048;
        while e.pull_interleaved(&mut buf) > 0 {}
    }
}

#[test]
fn latency_formulas() {
    let mut cfg = Config::new(48_000);
    cfg.auto_bypass = false;
    let mut e = StretchEngine::new(cfg);
    assert_eq!(e.latency_output_frames(), 1024);
    assert_eq!(e.latency_media_frames(), 0);

    e.set_params(Params {
        pitch_semitones: 12.0,
        tempo_ratio: 1.0,
    });
    settle_smoothed_params(&mut e);
    assert_eq!(e.latency_output_frames(), 512);
    assert_eq!(e.latency_media_frames(), 512);

    e.set_params(Params {
        pitch_semitones: -12.0,
        tempo_ratio: 1.0,
    });
    settle_smoothed_params(&mut e);
    assert_eq!(e.latency_output_frames(), 2048);
    assert_eq!(e.latency_media_frames(), 2048);

    // Tempo changes latency_media_frames (N * beta / (2 r_s)) but not D_out.
    e.set_params(Params {
        pitch_semitones: 0.0,
        tempo_ratio: 2.0,
    });
    settle_smoothed_params(&mut e);
    assert_eq!(e.latency_output_frames(), 1024);
    assert_eq!(e.latency_media_frames(), 2048);

    let mut cfg = Config::new(96_000);
    cfg.auto_bypass = false;
    let e = StretchEngine::new(cfg);
    assert_eq!(e.latency_output_frames(), 2048);

    let mut cfg = Config::new(48_000);
    cfg.auto_bypass = false;
    cfg.fft_size = 1024;
    let e = StretchEngine::new(cfg);
    assert_eq!(e.latency_output_frames(), 512);

    let e = StretchEngine::new(Config::new(48_000));
    assert_eq!(e.latency_output_frames(), 0);
    assert_eq!(e.latency_media_frames(), 0);
}

#[test]
fn phase_lock_beta_is_clamped_in_config() {
    let mut cfg = Config::new(48_000);
    cfg.phase_lock_beta = 9.0;
    let e = StretchEngine::new(cfg);
    assert_eq!(e.config().phase_lock_beta, 2.0);
    cfg.phase_lock_beta = 0.1;
    let e = StretchEngine::new(cfg);
    assert_eq!(e.config().phase_lock_beta, 0.5);
}

#[test]
fn active_path_runs_when_bypass_is_off() {
    let mut cfg = Config::new(48_000);
    cfg.auto_bypass = false;
    let e = StretchEngine::new(cfg);
    assert!(!e.is_bypassed());
    assert_eq!(e.latency_output_frames(), 1024);
}

#[test]
#[should_panic(expected = "push_interleaved called after finish")]
fn push_after_finish_panics() {
    let mut e = StretchEngine::new(Config::new(48_000));
    e.finish();
    let _ = e.push_interleaved(&[0.0, 0.0]);
}

#[test]
#[should_panic(expected = "sample_rate")]
fn invalid_sample_rate_panics() {
    let _ = StretchEngine::new(Config::new(4_000));
}

#[test]
#[should_panic(expected = "fft_size")]
fn invalid_fft_size_panics() {
    let mut cfg = Config::new(48_000);
    cfg.fft_size = 500;
    let _ = StretchEngine::new(cfg);
}

#[test]
#[should_panic(expected = "even")]
fn odd_length_push_panics() {
    let mut e = StretchEngine::new(Config::new(48_000));
    let _ = e.push_interleaved(&[0.0, 0.0, 0.0]);
}

#[test]
#[should_panic(expected = "finite")]
fn non_finite_params_panic() {
    let mut e = StretchEngine::new(Config::new(48_000));
    e.set_params(Params {
        pitch_semitones: f32::NAN,
        tempo_ratio: 1.0,
    });
}

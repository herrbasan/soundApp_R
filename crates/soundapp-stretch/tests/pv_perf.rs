mod common;

use std::hint::black_box;
use std::time::Instant;

use common::*;
use soundapp_stretch::fft::RealFft;
use soundapp_stretch::{Params, TransientMode};

#[test]
fn t15_cpu_timing() {
    if cfg!(debug_assertions) {
        println!("T15: debug build, timing gate skipped");
        return;
    }
    let n = 10 * RATE as usize; // 10 s at 48 kHz
    let input = noise_stereo(n, 0.3, 0x1357_2468_9ACE_BDF0);
    let audio_s = n as f64 / RATE as f64;

    // Raw FFT cost at N = 2048 for the share estimate (4 transforms per synthesised frame).
    let mut fft = RealFft::new(2048);
    let mut re: Vec<f32> = (0..2048).map(|i| (i as f32 * 0.017).sin()).collect();
    let mut im = vec![0.0f32; 2048];
    for _ in 0..64 {
        fft.forward(black_box(&mut re), black_box(&mut im));
        fft.inverse(black_box(&mut re), black_box(&mut im));
    }
    let iters = 2000;
    let t0 = Instant::now();
    for _ in 0..iters {
        fft.forward(black_box(&mut re), black_box(&mut im));
        fft.inverse(black_box(&mut re), black_box(&mut im));
    }
    let fft_ns = t0.elapsed().as_nanos() as f64 / (2 * iters) as f64;

    let combos = [
        (0.0f32, 1.0f32),
        (0.0, 0.5),
        (0.0, 2.0),
        (7.0, 1.0),
        (7.0, 0.5),
        (7.0, 2.0),
        (-7.0, 1.0),
        (-7.0, 0.5),
        (-7.0, 2.0),
    ];
    let mut worst = 0.0f64;
    for (pitch, tempo) in combos {
        let mut e = active_engine(
            RATE,
            Params {
                pitch_semitones: pitch,
                tempo_ratio: tempo,
            },
            TransientMode::TimeDomain,
        );
        let start = Instant::now();
        let raw = run_engine(&mut e, &input, 8192, 4096);
        let wall = start.elapsed();
        let stats = e.stats();
        let rtf = wall.as_secs_f64() / audio_s;
        let fft_s = stats.frames_synthesised as f64 * 4.0 * fft_ns / 1e9;
        let fft_share = fft_s / wall.as_secs_f64().max(1e-9);
        worst = worst.max(rtf);
        println!(
            "T15 pitch={pitch:+.0} tempo={tempo}: rtf={rtf:.4} wall={}ms frames={} raw_out={} fft_share={:.1}%",
            wall.as_millis(),
            stats.frames_synthesised,
            raw.len() / 2,
            fft_share * 100.0
        );
        assert!(
            rtf <= 0.25,
            "T15 pitch={pitch} tempo={tempo}: rtf {rtf:.4} > 0.25"
        );
    }
    println!("T15 fft_ns={fft_ns:.0} worst_rtf={worst:.4}");
}

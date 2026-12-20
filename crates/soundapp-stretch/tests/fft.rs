use std::hint::black_box;
use std::time::Instant;

use soundapp_stretch::fft::RealFft;

fn lcg(state: &mut u64) -> f32 {
    *state = state
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    let bits = (*state >> 40) as u32;
    (bits as f32 / (1u32 << 24) as f32) * 2.0 - 1.0
}

#[test]
fn round_trip_identity_real_and_complex() {
    for n in [256, 2048, 4096] {
        let mut fft = RealFft::new(n);
        let mut state = 0x1234_5678_9abc_def0u64;

        let orig_re: Vec<f32> = (0..n).map(|_| lcg(&mut state)).collect();
        let mut re = orig_re.clone();
        let mut im = vec![0.0f32; n];
        fft.forward(&mut re, &mut im);
        fft.inverse(&mut re, &mut im);
        let max_err = orig_re
            .iter()
            .zip(&re)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        let max_im = im.iter().map(|v| v.abs()).fold(0.0f32, f32::max);
        assert!(
            max_err < 1e-5,
            "N={n}: round-trip max error {max_err} >= 1e-5"
        );
        assert!(max_im < 1e-5, "N={n}: imaginary residue {max_im} >= 1e-5");

        let orig_im: Vec<f32> = (0..n).map(|_| lcg(&mut state)).collect();
        let mut cre = orig_re.clone();
        let mut cim = orig_im.clone();
        fft.forward(&mut cre, &mut cim);
        fft.inverse(&mut cre, &mut cim);
        let max_err = orig_re
            .iter()
            .zip(&cre)
            .map(|(a, b)| (a - b).abs())
            .chain(orig_im.iter().zip(&cim).map(|(a, b)| (a - b).abs()))
            .fold(0.0f32, f32::max);
        assert!(
            max_err < 1e-5,
            "N={n}: complex round-trip max error {max_err} >= 1e-5"
        );
    }
}

#[test]
fn forward_matches_naive_dft() {
    let n = 64usize;
    let mut fft = RealFft::new(n);
    let mut state = 0x0fed_cba9_8765_4321u64;
    let re0: Vec<f32> = (0..n).map(|_| lcg(&mut state)).collect();
    let im0: Vec<f32> = (0..n).map(|_| lcg(&mut state)).collect();
    let mut re = re0.clone();
    let mut im = im0.clone();
    fft.forward(&mut re, &mut im);
    let mut max_err = 0.0f64;
    for k in 0..n {
        let (mut sr, mut si) = (0.0f64, 0.0f64);
        for t in 0..n {
            let ang = -std::f64::consts::TAU * (k * t) as f64 / n as f64;
            let (s, c) = ang.sin_cos();
            let (xr, xi) = (re0[t] as f64, im0[t] as f64);
            sr += xr * c - xi * s;
            si += xr * s + xi * c;
        }
        max_err = max_err
            .max((sr - re[k] as f64).abs())
            .max((si - im[k] as f64).abs());
    }
    assert!(max_err < 1e-3, "forward vs naive DFT max error {max_err}");
}

#[test]
fn timing_report() {
    for n in [2048usize, 4096] {
        let mut fft = RealFft::new(n);
        let mut re: Vec<f32> = (0..n).map(|i| (i as f32 * 0.017).sin()).collect();
        let mut im = vec![0.0f32; n];
        for _ in 0..64 {
            fft.forward(black_box(&mut re), black_box(&mut im));
            fft.inverse(black_box(&mut re), black_box(&mut im));
        }
        let iters = 2000;
        let mut acc = 0.0f32;
        let start = Instant::now();
        for _ in 0..iters {
            fft.forward(black_box(&mut re), black_box(&mut im));
            fft.inverse(black_box(&mut re), black_box(&mut im));
            acc += re[0];
        }
        let per_transform_ns = start.elapsed().as_nanos() as f64 / (2 * iters) as f64;
        println!(
            "FFT N={n}: {per_transform_ns:.0} ns/transform (forward+inverse pair {:.0} ns, checksum {acc:e})",
            per_transform_ns * 2.0
        );
    }
}

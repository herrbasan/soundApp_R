use soundapp_stretch::window::{hann_periodic, ResampleTables, RESAMPLE_HALF};

#[test]
fn hann_periodic_properties() {
    let n = 2048usize;
    let w = hann_periodic(n);
    assert_eq!(w.len(), n);
    assert!(w[0].abs() < 1e-7, "w[0] = {}", w[0]);
    assert!((w[n / 2] - 1.0).abs() < 1e-6, "w[N/2] = {}", w[n / 2]);
    for i in 1..n {
        assert!(
            (w[i] - w[n - i]).abs() < 1e-6,
            "symmetry broken at {i}: {} vs {}",
            w[i],
            w[n - i]
        );
    }
    let sum: f64 = w.iter().map(|&v| v as f64).sum();
    assert!((sum - n as f64 / 2.0).abs() < 1e-2, "sum {sum}");

    // Overlap-add at hop N/4: sum of window = 2.0, sum of squares = 1.5.
    let hop = n / 4;
    for i in 0..n {
        let mut ws = 0.0f64;
        let mut ws2 = 0.0f64;
        for k in 0..4usize {
            let idx = (i + n - k * hop) % n;
            ws += w[idx] as f64;
            ws2 += (w[idx] as f64) * (w[idx] as f64);
        }
        assert!((ws - 2.0).abs() < 1e-5, "OLA sum at {i}: {ws}");
        assert!((ws2 - 1.5).abs() < 1e-5, "OLA square sum at {i}: {ws2}");
    }
}

#[test]
fn resampler_table_values() {
    let t = ResampleTables::new();
    assert!((t.eval(0.0, 1.0) - 1.0).abs() < 1e-6);
    assert_eq!(t.eval(RESAMPLE_HALF as f64, 1.0), 0.0);
    assert_eq!(t.eval(RESAMPLE_HALF as f64 + 0.5, 1.0), 0.0);
    // sinc integer zeros
    for m in 1..RESAMPLE_HALF {
        assert!(
            t.eval(m as f64, 1.0).abs() < 1e-5,
            "sinc zero at t={m}: {}",
            t.eval(m as f64, 1.0)
        );
    }
    // t = 0.5, k = 1: sinc(0.5) * 0.5 (1 + cos(pi * 0.5 / K))
    let expected = (0.5f64 * std::f64::consts::PI).sin() / (0.5f64 * std::f64::consts::PI)
        * (0.5 * (1.0 + (std::f64::consts::PI * 0.5 / RESAMPLE_HALF as f64).cos()));
    assert!(
        (t.eval(0.5, 1.0) - expected).abs() < 1e-4,
        "eval(0.5) = {}",
        t.eval(0.5, 1.0)
    );
    // k < 1 widens the main lobe: at t = 1 the zero moves, value must be non-zero for k = 0.5.
    assert!(t.eval(1.0, 0.5).abs() > 0.1);
}

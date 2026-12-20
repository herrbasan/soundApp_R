use soundapp_stretch::resample::Resampler;

fn estimate_cycles_per_sample(x: &[f32]) -> f64 {
    let mut first = None;
    let mut last = 0.0;
    let mut crossings = 0usize;
    for i in 1..x.len() {
        if x[i - 1] <= 0.0 && x[i] > 0.0 {
            let t = (i - 1) as f64 + (-x[i - 1] as f64) / (x[i] - x[i - 1]) as f64;
            if first.is_none() {
                first = Some(t);
            } else {
                crossings += 1;
            }
            last = t;
        }
    }
    let first = first.expect("at least one upward zero crossing");
    assert!(
        crossings >= 2,
        "need at least two zero-crossing periods, got {crossings}"
    );
    crossings as f64 / (last - first)
}

fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|&v| (v as f64) * (v as f64)).sum::<f64>() / x.len() as f64).sqrt()
}

#[test]
fn unity_step_is_bit_exact_copy() {
    let len = 3000usize;
    let l: Vec<f32> = (0..len).map(|i| ((i as f32) * 0.013).sin() * 0.7).collect();
    let r: Vec<f32> = (0..len).map(|i| ((i as f32) * 0.021).cos() * 0.4).collect();
    let mut rs = Resampler::new();
    rs.reset(1.0);
    let mut n = 0;
    while rs.position() < len as f64 {
        let (yl, yr) = rs.next_frame(0, &l, &r);
        assert_eq!(yl.to_bits(), l[n].to_bits());
        assert_eq!(yr.to_bits(), r[n].to_bits());
        n += 1;
    }
    assert_eq!(n, len);
}

#[test]
fn unity_step_with_fractional_position_uses_kernel_but_preserves_signal() {
    let len = 2000usize;
    let l: Vec<f32> = (0..len)
        .map(|i| ((std::f64::consts::TAU * 0.02 * i as f64).sin() * 0.5) as f32)
        .collect();
    let r = l.clone();
    // Advance one frame at a non-unit step first, then switch to step 1.0 at a fractional position.
    let mut rs = Resampler::new();
    rs.reset(0.5);
    let _ = rs.next_frame(0, &l, &r);
    assert!((rs.position() - 0.5).abs() < 1e-12);
    rs.set_step(1.0);
    let mut out = Vec::new();
    while rs.lookahead_end() < len as i64 {
        let (yl, _) = rs.next_frame(0, &l, &r);
        out.push(yl);
    }
    let mid = &out[64..out.len() - 64];
    let expected_cycles = 0.02;
    let got = estimate_cycles_per_sample(mid);
    assert!(
        (got - expected_cycles).abs() / expected_cycles < 2e-3,
        "got {got}"
    );
    assert!((rms(mid) - 0.5 / 2.0f64.sqrt()).abs() < 0.02);
}

#[test]
fn dc_gain_is_unity_for_steps_half_one_one_and_a_half() {
    let len = 4000i64;
    let l = vec![0.75f32; len as usize];
    let r = vec![-0.25f32; len as usize];
    for step in [0.5f32, 1.0, 1.5] {
        let mut rs = Resampler::new();
        rs.reset(step);
        let mut checked = 0usize;
        while rs.lookahead_end() < len {
            let hist = rs.history_start();
            let (yl, yr) = rs.next_frame(0, &l, &r);
            if hist >= 0 {
                assert!((yl - 0.75).abs() < 1e-4, "step {step}: DC L = {yl}");
                assert!((yr + 0.25).abs() < 1e-4, "step {step}: DC R = {yr}");
                checked += 1;
            }
        }
        assert!(
            checked > 1000,
            "step {step}: only {checked} interior frames checked"
        );
    }
}

#[test]
fn frequency_and_amplitude_follow_the_step() {
    let len = 20000i64;
    let f_digital = 0.02f64;
    let amp = 0.8f64;
    let l: Vec<f32> = (0..len)
        .map(|i| (amp * (std::f64::consts::TAU * f_digital * i as f64).sin()) as f32)
        .collect();
    let r: Vec<f32> = (0..len)
        .map(|i| (amp * (std::f64::consts::TAU * f_digital * i as f64 + 0.7).sin()) as f32)
        .collect();
    for step in [0.5f32, 1.0, 1.5] {
        let mut rs = Resampler::new();
        rs.reset(step);
        let mut ol = Vec::new();
        let mut or = Vec::new();
        while rs.lookahead_end() < len {
            let (yl, yr) = rs.next_frame(0, &l, &r);
            ol.push(yl);
            or.push(yr);
        }
        let mid_l = &ol[64..ol.len() - 64];
        let mid_r = &or[64..or.len() - 64];
        let expected_cycles = f_digital * step as f64;
        let got = estimate_cycles_per_sample(mid_l);
        let rel_err = (got - expected_cycles).abs() / expected_cycles;
        assert!(
            rel_err < 1e-3,
            "step {step}: freq {got} vs expected {expected_cycles}"
        );
        let got_r = estimate_cycles_per_sample(mid_r);
        assert!((got_r - expected_cycles).abs() / expected_cycles < 1e-3);
        let expected_rms = amp / 2.0f64.sqrt();
        for (ch, mid) in [("L", mid_l), ("R", mid_r)] {
            let got_rms = rms(mid);
            let rel = (got_rms - expected_rms).abs() / expected_rms;
            assert!(
                rel < 0.02,
                "step {step} {ch}: RMS {got_rms} vs {expected_rms}"
            );
        }
    }
}

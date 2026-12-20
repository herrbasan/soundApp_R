//! Analysis/synthesis Hann window and the tabulated windowed-sinc resampler kernel.

/// Resampler half-length `K` in taps (`2K = 16` taps per output frame).
pub const RESAMPLE_HALF: usize = 8;
/// Intervals in the resampler kernel tables.
pub const RESAMPLE_TABLE_STEPS: usize = 1024;
/// Table entries: `RESAMPLE_TABLE_STEPS + 1` so `|t| = K` (window = 0) is representable.
pub const RESAMPLE_TABLE_LEN: usize = RESAMPLE_TABLE_STEPS + 1;

/// Periodic Hann window `w[n] = 0.5 - 0.5 cos(2 pi n / N)`, `n = 0..N`.
pub fn hann_periodic(n: usize) -> Vec<f32> {
    assert!(n > 0, "Hann window length must be positive");
    let tau = std::f64::consts::TAU;
    (0..n)
        .map(|i| {
            let ang = tau * i as f64 / n as f64;
            (0.5 - 0.5 * ang.cos()) as f32
        })
        .collect()
}

/// `SINC[j] = sinc(j * K / 1024)` and `WIN[j] = 0.5 (1 + cos(pi * j / 1024))` over the kernel
/// support `|t| = j * K / 1024`, `j = 0..=1024`.
pub struct ResampleTables {
    sinc: [f32; RESAMPLE_TABLE_LEN],
    win: [f32; RESAMPLE_TABLE_LEN],
}

impl ResampleTables {
    pub fn new() -> Self {
        let mut sinc = [0.0f32; RESAMPLE_TABLE_LEN];
        let mut win = [0.0f32; RESAMPLE_TABLE_LEN];
        let pi = std::f64::consts::PI;
        for (j, (s, w)) in sinc.iter_mut().zip(win.iter_mut()).enumerate() {
            let u = j as f64 / RESAMPLE_TABLE_STEPS as f64;
            let t = u * RESAMPLE_HALF as f64;
            let x = pi * t;
            *s = (if t == 0.0 { 1.0 } else { x.sin() / x }) as f32;
            *w = (0.5 * (1.0 + (pi * u).cos())) as f32;
        }
        Self { sinc, win }
    }

    fn lerp(table: &[f32; RESAMPLE_TABLE_LEN], pos: f64) -> f32 {
        let clamped = pos.clamp(0.0, (RESAMPLE_TABLE_LEN - 1) as f64);
        let i = clamped as usize;
        if i >= RESAMPLE_TABLE_LEN - 1 {
            return table[RESAMPLE_TABLE_LEN - 1];
        }
        let f = (clamped - i as f64) as f32;
        table[i] + (table[i + 1] - table[i]) * f
    }

    /// Kernel `h(t) = win(t) * sinc(k t)` for `t_abs = |t|` and `k = min(1, 1/step)`;
    /// identically zero for `t_abs >= K`.
    pub fn eval(&self, t_abs: f64, k: f64) -> f64 {
        if t_abs >= RESAMPLE_HALF as f64 {
            return 0.0;
        }
        let pw = t_abs * RESAMPLE_TABLE_STEPS as f64 / RESAMPLE_HALF as f64;
        let win = Self::lerp(&self.win, pw) as f64;
        let sinc = Self::lerp(&self.sinc, k * pw) as f64;
        win * sinc
    }
}

impl Default for ResampleTables {
    fn default() -> Self {
        Self::new()
    }
}

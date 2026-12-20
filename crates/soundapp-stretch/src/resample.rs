//! Windowed-sinc fractional resampler: `y[n] = u(n * step)` over the PV output stream.

use crate::window::{ResampleTables, RESAMPLE_HALF};

/// Tap range for the frame at `pos`: absolute PV-output frames `[floor(pos) - K + 1, floor(pos) + K]`.
/// Frames outside the supplied `(base, l, r)` window read as zero; the tap sum normalizes DC gain.
pub struct Resampler {
    tables: ResampleTables,
    pos: f64,
    step: f64,
}

impl Resampler {
    pub fn new() -> Self {
        Self {
            tables: ResampleTables::new(),
            pos: 0.0,
            step: 1.0,
        }
    }

    pub fn reset(&mut self, step: f32) {
        self.set_step(step);
        self.pos = 0.0;
    }

    pub fn set_step(&mut self, step: f32) {
        assert!(
            step.is_finite() && step > 0.0,
            "resampler step must be finite and > 0"
        );
        self.step = step as f64;
    }

    pub fn step(&self) -> f32 {
        self.step as f32
    }

    /// Absolute PV-output frame of the next output frame (`f64`, starts at 0).
    pub fn position(&self) -> f64 {
        self.pos
    }

    /// Lowest absolute PV-output frame the next `next_frame` call reads.
    pub fn history_start(&self) -> i64 {
        self.pos.floor() as i64 - RESAMPLE_HALF as i64 + 1
    }

    /// Highest absolute PV-output frame the next `next_frame` call reads.
    pub fn lookahead_end(&self) -> i64 {
        self.pos.floor() as i64 + RESAMPLE_HALF as i64
    }

    /// Produce the next output frame at `pos` and advance `pos` by `step`.
    /// `base` is the absolute frame index of element 0 of `l`/`r`.
    pub fn next_frame(&mut self, base: i64, l: &[f32], r: &[f32]) -> (f32, f32) {
        assert!(
            l.len() == r.len(),
            "resampler L/R slices must have equal length"
        );
        let m = self.pos.floor();
        let frac = self.pos - m;
        let m = m as i64;
        let out = if self.step == 1.0 && frac == 0.0 {
            // Exact-copy fast path: unity step on an integer read position skips the kernel.
            let idx = m - base;
            if idx >= 0 && (idx as usize) < l.len() {
                (l[idx as usize], r[idx as usize])
            } else {
                (0.0, 0.0)
            }
        } else {
            let k = (1.0 / self.step).min(1.0);
            let mut num_l = 0.0f64;
            let mut num_r = 0.0f64;
            let mut den = 0.0f64;
            for i in (-(RESAMPLE_HALF as i64) + 1)..=(RESAMPLE_HALF as i64) {
                let h = self.tables.eval((i as f64 - frac).abs(), k);
                den += h;
                let idx = m + i - base;
                if idx >= 0 {
                    let idx = idx as usize;
                    if idx < l.len() {
                        num_l += l[idx] as f64 * h;
                        num_r += r[idx] as f64 * h;
                    }
                }
            }
            ((num_l / den) as f32, (num_r / den) as f32)
        };
        self.pos += self.step;
        out
    }
}

impl Default for Resampler {
    fn default() -> Self {
        Self::new()
    }
}

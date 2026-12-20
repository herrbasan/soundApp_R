//! In-tree radix-2 complex FFT (forward + inverse) with precomputed bit-reversal and twiddles.
//!
//! The engine feeds real-valued frames (`im` zeroed); the inverse reconstructs a real output.

pub struct RealFft {
    n: usize,
    bitrev: Vec<u32>,
    tw_re: Vec<f32>,
    tw_im: Vec<f32>,
}

impl RealFft {
    /// `n` must be a power of two >= 2. Twiddles are `exp(-2 pi i k / n)`, `k < n/2`.
    pub fn new(n: usize) -> Self {
        assert!(
            n >= 2 && n.is_power_of_two(),
            "FFT length must be a power of two >= 2"
        );
        let bits = n.trailing_zeros();
        let bitrev: Vec<u32> = (0..n)
            .map(|i| (i as u32).reverse_bits() >> (32 - bits))
            .collect();
        let mut tw_re = Vec::with_capacity(n / 2);
        let mut tw_im = Vec::with_capacity(n / 2);
        let tau = std::f64::consts::TAU;
        for k in 0..n / 2 {
            let ang = -tau * k as f64 / n as f64;
            tw_re.push(ang.cos() as f32);
            tw_im.push(ang.sin() as f32);
        }
        Self {
            n,
            bitrev,
            tw_re,
            tw_im,
        }
    }

    pub fn len(&self) -> usize {
        self.n
    }

    pub fn is_empty(&self) -> bool {
        self.n == 0
    }

    /// Forward DFT `X[k] = sum_n x[n] exp(-2 pi i k n / N)`, in place on `re`/`im`.
    pub fn forward(&mut self, re: &mut [f32], im: &mut [f32]) {
        assert!(
            re.len() == self.n && im.len() == self.n,
            "FFT buffer length must equal N"
        );
        let n = self.n;
        for i in 0..n {
            let j = self.bitrev[i] as usize;
            if j > i {
                re.swap(i, j);
                im.swap(i, j);
            }
        }
        let mut len = 2;
        while len <= n {
            let half = len / 2;
            let step = n / len;
            let mut start = 0;
            while start < n {
                for j in 0..half {
                    let a = start + j;
                    let b = a + half;
                    let wr = self.tw_re[j * step];
                    let wi = self.tw_im[j * step];
                    let (br, bi) = (re[b], im[b]);
                    let tr = br * wr - bi * wi;
                    let ti = br * wi + bi * wr;
                    let (ar, ai) = (re[a], im[a]);
                    re[a] = ar + tr;
                    im[a] = ai + ti;
                    re[b] = ar - tr;
                    im[b] = ai - ti;
                }
                start += len;
            }
            len <<= 1;
        }
    }

    /// Inverse DFT with `1/N` scaling, computed as `conj(forward(conj(X))) / N`.
    pub fn inverse(&mut self, re: &mut [f32], im: &mut [f32]) {
        assert!(
            re.len() == self.n && im.len() == self.n,
            "FFT buffer length must equal N"
        );
        for x in im.iter_mut() {
            *x = -*x;
        }
        self.forward(re, im);
        let scale = 1.0 / self.n as f32;
        for i in 0..self.n {
            re[i] *= scale;
            im[i] = -im[i] * scale;
        }
    }
}

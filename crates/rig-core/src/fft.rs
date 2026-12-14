//! In-place radix-2 complex FFT of a fixed power-of-two size, tables built once. A port of
//! `packages/dsp-host/src/fft.ts` (ADR-0010); `forward` and `inverse` allocate nothing.

use std::f64::consts::PI;

pub struct Fft {
    n: usize,
    rev: Vec<usize>,
    cos: Vec<f64>,
    sin: Vec<f64>,
}

impl Fft {
    pub fn new(n: usize) -> Self {
        assert!(n.is_power_of_two(), "FFT size must be a power of two");
        let mut rev = vec![0usize; n];
        let mut j = 0usize;
        for r in rev.iter_mut().skip(1) {
            let mut bit = n >> 1;
            while j & bit != 0 {
                j ^= bit;
                bit >>= 1;
            }
            j ^= bit;
            *r = j;
        }
        Self {
            n,
            rev,
            cos: (0..n / 2)
                .map(|k| (-2.0 * PI * k as f64 / n as f64).cos())
                .collect(),
            sin: (0..n / 2)
                .map(|k| (-2.0 * PI * k as f64 / n as f64).sin())
                .collect(),
        }
    }

    pub fn forward(&self, re: &mut [f64], im: &mut [f64]) {
        let n = self.n;
        for (i, &j) in self.rev.iter().enumerate().skip(1) {
            if i < j {
                re.swap(i, j);
                im.swap(i, j);
            }
        }
        let mut len = 2;
        while len <= n {
            let step = n / len;
            let mut i = 0;
            while i < n {
                for k in 0..len / 2 {
                    let (c, s) = (self.cos[k * step], self.sin[k * step]);
                    let a = i + k;
                    let b = a + len / 2;
                    let tr = re[b] * c - im[b] * s;
                    let ti = re[b] * s + im[b] * c;
                    re[b] = re[a] - tr;
                    im[b] = im[a] - ti;
                    re[a] += tr;
                    im[a] += ti;
                }
                i += len;
            }
            len <<= 1;
        }
    }

    /// Inverse transform, scaled so that `inverse(forward(x))` returns x.
    pub fn inverse(&self, re: &mut [f64], im: &mut [f64]) {
        for v in im.iter_mut() {
            *v = -*v;
        }
        self.forward(re, im);
        let n = self.n as f64;
        for i in 0..self.n {
            re[i] /= n;
            im[i] = -im[i] / n;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inverse_undoes_forward() {
        let f = Fft::new(256);
        let x: Vec<f64> = (0..256)
            .map(|i| ((i * 7 % 13) as f64 - 6.0) / 6.0)
            .collect();
        let (mut re, mut im) = (x.clone(), vec![0.0; 256]);
        f.forward(&mut re, &mut im);
        f.inverse(&mut re, &mut im);
        assert!(re.iter().zip(&x).all(|(a, b)| (a - b).abs() < 1e-12));
        assert!(im.iter().all(|v| v.abs() < 1e-12));
    }

    #[test]
    fn a_sine_lands_in_its_bin() {
        let f = Fft::new(64);
        let mut re: Vec<f64> = (0..64)
            .map(|i| (2.0 * PI * 5.0 * i as f64 / 64.0).sin())
            .collect();
        let mut im = vec![0.0; 64];
        f.forward(&mut re, &mut im);
        let mag: Vec<f64> = re.iter().zip(&im).map(|(a, b)| a.hypot(*b)).collect();
        assert!((mag[5] - 32.0).abs() < 1e-9);
        assert!(mag[3] < 1e-9);
    }
}

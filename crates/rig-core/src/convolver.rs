//! Uniform partitioned convolution (overlap-save). A port of `packages/dsp-host/src/convolver.ts`
//! (ADR-0010). `Convolver::process` allocates nothing once built.

use crate::fft::Fft;

/// An impulse response split into block-sized partitions and transformed once.
pub struct IrSpectra {
    re: Vec<Vec<f64>>,
    im: Vec<Vec<f64>>,
}

/// `ir` is cut into partitions of `block` samples, each zero-padded to 2x and transformed.
pub fn ir_spectra(ir: &[f32], block: usize) -> IrSpectra {
    let fft = Fft::new(2 * block);
    let parts = ir.len().div_ceil(block);
    let mut out = IrSpectra {
        re: Vec::new(),
        im: Vec::new(),
    };
    for p in 0..parts {
        let mut re = vec![0.0; 2 * block];
        let mut im = vec![0.0; 2 * block];
        for (i, r) in re.iter_mut().take(block).enumerate() {
            *r = ir.get(p * block + i).copied().unwrap_or(0.0) as f64;
        }
        fft.forward(&mut re, &mut im);
        out.re.push(re);
        out.im.push(im);
    }
    out
}

pub struct Convolver {
    h: IrSpectra,
    block: usize,
    fft: Fft,
    fdl_re: Vec<Vec<f64>>,
    fdl_im: Vec<Vec<f64>>,
    re: Vec<f64>,
    im: Vec<f64>,
    acc_re: Vec<f64>,
    acc_im: Vec<f64>,
    prev: Vec<f64>,
    head: usize,
}

impl Convolver {
    pub fn new(h: IrSpectra, block: usize) -> Self {
        let n = 2 * block;
        let parts = h.re.len();
        Self {
            fft: Fft::new(n),
            fdl_re: vec![vec![0.0; n]; parts],
            fdl_im: vec![vec![0.0; n]; parts],
            re: vec![0.0; n],
            im: vec![0.0; n],
            acc_re: vec![0.0; n],
            acc_im: vec![0.0; n],
            prev: vec![0.0; block],
            head: 0,
            h,
            block,
        }
    }

    /// Forget everything heard so far.
    pub fn reset(&mut self) {
        for f in self.fdl_re.iter_mut().chain(self.fdl_im.iter_mut()) {
            f.fill(0.0);
        }
        self.prev.fill(0.0);
    }

    /// Convolve one block (`block` samples) of `input` into `output`.
    pub fn process(&mut self, input: &[f32], output: &mut [f32]) {
        let block = self.block;
        let n = 2 * block;
        for i in 0..block {
            self.re[i] = self.prev[i];
            self.re[block + i] = input[i] as f64;
            self.prev[i] = input[i] as f64;
        }
        self.im.fill(0.0);
        self.fft.forward(&mut self.re, &mut self.im);
        let parts = self.h.re.len();
        self.head = (self.head + 1) % parts;
        self.fdl_re[self.head].copy_from_slice(&self.re);
        self.fdl_im[self.head].copy_from_slice(&self.im);
        self.acc_re.fill(0.0);
        self.acc_im.fill(0.0);
        for p in 0..parts {
            let slot = (self.head + parts - p) % parts;
            let (xr, xi) = (&self.fdl_re[slot], &self.fdl_im[slot]);
            let (hr, hi) = (&self.h.re[p], &self.h.im[p]);
            for k in 0..n {
                self.acc_re[k] = self.acc_re[k] + xr[k] * hr[k] - xi[k] * hi[k];
                self.acc_im[k] = self.acc_im[k] + xr[k] * hi[k] + xi[k] * hr[k];
            }
        }
        self.fft.inverse(&mut self.acc_re, &mut self.acc_im);
        for i in 0..block {
            output[i] = self.acc_re[block + i] as f32;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn convolving_with_a_delayed_impulse_delays_the_signal() {
        let mut ir = vec![0.0f32; 300];
        ir[200] = 0.5; // 200 frames: crosses a partition boundary at block 128
        let mut c = Convolver::new(ir_spectra(&ir, 128), 128);
        let mut out = Vec::new();
        for b in 0..4 {
            let input: Vec<f32> = (0..128)
                .map(|i| if b == 0 && i == 0 { 1.0 } else { 0.0 })
                .collect();
            let mut o = vec![0.0f32; 128];
            c.process(&input, &mut o);
            out.extend(o);
        }
        for (i, v) in out.iter().enumerate() {
            let want = if i == 200 { 0.5 } else { 0.0 };
            assert!((v - want).abs() < 1e-6, "frame {i}: {v}");
        }
    }
}

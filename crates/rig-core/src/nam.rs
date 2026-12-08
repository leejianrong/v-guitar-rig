//! Neural Amp Modeler WaveNet inference (ADR-0009), ported from NeuralAmpModelerCore (MIT,
//! Copyright (c) 2023 Steven Atkinson). Streaming, one sample at a time, no allocation after
//! construction. Only the classic architecture is supported (no FiLM, groups or bottleneck);
//! hosts check the model file and refuse the rest.

/// Activation applied to the dilated convolution output.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Act {
    Tanh,
    Relu,
    Sigmoid,
}

impl Act {
    fn from_code(c: i32) -> Result<Act, String> {
        match c {
            0 => Ok(Act::Tanh),
            1 => Ok(Act::Relu),
            2 => Ok(Act::Sigmoid),
            _ => Err(format!("unknown activation code {c}")),
        }
    }
    #[inline]
    fn apply(self, x: f32) -> f32 {
        match self {
            Act::Tanh => fast_tanh(x),
            Act::Relu => x.max(0.0),
            Act::Sigmoid => 0.5 + 0.5 * fast_tanh(0.5 * x),
        }
    }
}

/// Rational approximation of tanh (continued-fraction [7/6] Pade). The libm tanh is the slowest
/// thing in a WASM build: a capture needs a few hundred per sample.
#[inline]
fn fast_tanh(x: f32) -> f32 {
    let x = x.clamp(-4.97, 4.97);
    let x2 = x * x;
    let n = x * (135135.0 + x2 * (17325.0 + x2 * (378.0 + x2)));
    let d = 135135.0 + x2 * (62370.0 + x2 * (3150.0 + x2 * 28.0));
    n / d
}

/// Reads weights in file order.
struct Weights<'a> {
    w: &'a [f32],
    at: usize,
}

impl Weights<'_> {
    fn take(&mut self, n: usize) -> Result<&[f32], String> {
        let end = self.at + n;
        if end > self.w.len() {
            return Err(format!(
                "model has {} weights but needs more than that",
                self.w.len()
            ));
        }
        let s = &self.w[self.at..end];
        self.at = end;
        Ok(s)
    }
}

/// Causal dilated convolution with its own history of past inputs.
struct Conv {
    inp: usize,
    out: usize,
    k: usize,
    dil: usize,
    /// `[tap][in][out]`, so the inner loop runs over outputs and vectorises.
    w: Vec<f32>,
    bias: Vec<f32>,
    /// Ring of the last `slots` inputs, stored twice so a read never wraps.
    hist: Vec<f32>,
    pos: usize,
    slots: usize,
}

impl Conv {
    fn new(
        ws: &mut Weights,
        inp: usize,
        out: usize,
        k: usize,
        dil: usize,
        bias: bool,
    ) -> Result<Conv, String> {
        let raw = ws.take(out * inp * k)?;
        // file order is [out][in][tap]
        let mut w = vec![0.0; k * inp * out];
        let mut n = 0;
        for o in 0..out {
            for i in 0..inp {
                for t in 0..k {
                    w[(t * inp + i) * out + o] = raw[n];
                    n += 1;
                }
            }
        }
        let bias = if bias {
            ws.take(out)?.to_vec()
        } else {
            vec![0.0; out]
        };
        let slots = (k - 1) * dil + 1;
        Ok(Conv {
            inp,
            out,
            k,
            dil,
            w,
            bias,
            hist: vec![0.0; 2 * slots * inp],
            pos: 0,
            slots,
        })
    }

    fn step(&mut self, x: &[f32], y: &mut [f32]) {
        let (inp, out, slots) = (self.inp, self.out, self.slots);
        self.pos += 1;
        if self.pos == slots {
            self.pos = 0;
        }
        self.hist[self.pos * inp..(self.pos + 1) * inp].copy_from_slice(x);
        let mirror = (self.pos + slots) * inp;
        self.hist[mirror..mirror + inp].copy_from_slice(x);
        let y = &mut y[..out];
        match out {
            1 => self.taps::<1>(y),
            2 => self.taps::<2>(y),
            4 => self.taps::<4>(y),
            8 => self.taps::<8>(y),
            16 => self.taps::<16>(y),
            32 => self.taps::<32>(y),
            _ => {
                y.copy_from_slice(&self.bias);
                for t in 0..self.k {
                    let at = (self.pos + slots - self.dil * (self.k - 1 - t)) * inp;
                    let wt = &self.w[t * inp * out..(t + 1) * inp * out];
                    for (col, hv) in wt.chunks_exact(out).zip(&self.hist[at..at + inp]) {
                        for (yo, wv) in y.iter_mut().zip(col) {
                            *yo += wv * hv;
                        }
                    }
                }
            }
        }
    }

    /// All taps for a fixed output width `N`, with the accumulators in registers throughout.
    #[inline(always)]
    fn taps<const N: usize>(&self, y: &mut [f32]) {
        let (inp, slots) = (self.inp, self.slots);
        let mut acc = [0.0f32; N];
        acc.copy_from_slice(&self.bias[..N]);
        for t in 0..self.k {
            let at = (self.pos + slots - self.dil * (self.k - 1 - t)) * inp;
            let wt = &self.w[t * inp * N..(t + 1) * inp * N];
            for (col, hv) in wt.as_chunks::<N>().0.iter().zip(&self.hist[at..at + inp]) {
                for (a, w) in acc.iter_mut().zip(col) {
                    *a += w * hv;
                }
            }
        }
        y[..N].copy_from_slice(&acc);
    }

    fn reset(&mut self) {
        self.hist.fill(0.0);
        self.pos = 0;
    }
}

struct Layer {
    conv: Conv,
    mixin: Conv,
    mix1x1: Conv,
    act: Act,
    gated: bool,
    ch: usize,
    z: Vec<f32>,
    zm: Vec<f32>,
    act_out: Vec<f32>,
    r: Vec<f32>,
}

struct LayerArray {
    rechannel: Conv,
    layers: Vec<Layer>,
    head: Conv,
    ch: usize,
    /// The residual stream after the last layer: the next array's input.
    cur: Vec<f32>,
    tmp: Vec<f32>,
    head_acc: Vec<f32>,
    head_out: Vec<f32>,
}

/// A loaded WaveNet capture.
pub struct Wavenet {
    arrays: Vec<LayerArray>,
    head_scale: f32,
    receptive: usize,
}

impl Wavenet {
    /// `header`: `[n_arrays, then per array: input_size, condition_size, head_size, channels,
    /// kernel_size, head_bias(0/1), gated(0/1), activation, n_dilations, dilations...]`.
    /// `weights`: the model file's flat weights; the last one is the head scale.
    pub fn new(header: &[i32], weights: &[f32]) -> Result<Wavenet, String> {
        let mut h = header.iter().copied();
        let mut next = |what: &str| -> Result<i32, String> {
            h.next().ok_or_else(|| format!("header ends before {what}"))
        };
        let n_arrays = next("array count")?;
        if !(1..=8).contains(&n_arrays) {
            return Err(format!("{n_arrays} layer arrays is not supported"));
        }
        let mut ws = Weights { w: weights, at: 0 };
        let mut arrays = Vec::new();
        let mut receptive = 1usize;
        for _ in 0..n_arrays {
            let input_size = next("input_size")?;
            let cond = next("condition_size")?;
            let head_size = next("head_size")?;
            let ch = next("channels")?;
            let k = next("kernel_size")?;
            let head_bias = next("head_bias")? != 0;
            let gated = next("gated")? != 0;
            let act = Act::from_code(next("activation")?)?;
            let nd = next("dilation count")?;
            if [input_size, cond, head_size, ch, k, nd]
                .iter()
                .any(|&v| v < 1)
                || cond != 1
            {
                return Err("layer array sizes must be positive and condition_size 1".into());
            }
            let (input_size, head_size, ch, k) = (
                input_size as usize,
                head_size as usize,
                ch as usize,
                k as usize,
            );
            let rechannel = Conv::new(&mut ws, input_size, ch, 1, 1, false)?;
            let mut layers = Vec::new();
            for _ in 0..nd {
                let d = next("dilation")?;
                if d < 1 {
                    return Err("dilation must be positive".into());
                }
                let d = d as usize;
                receptive += (k - 1) * d;
                let zc = if gated { 2 * ch } else { ch };
                layers.push(Layer {
                    conv: Conv::new(&mut ws, ch, zc, k, d, true)?,
                    mixin: Conv::new(&mut ws, 1, zc, 1, 1, false)?,
                    mix1x1: Conv::new(&mut ws, ch, ch, 1, 1, true)?,
                    act,
                    gated,
                    ch,
                    z: vec![0.0; zc],
                    zm: vec![0.0; zc],
                    act_out: vec![0.0; ch],
                    r: vec![0.0; ch],
                });
            }
            let head = Conv::new(&mut ws, ch, head_size, 1, 1, head_bias)?;
            arrays.push(LayerArray {
                rechannel,
                layers,
                head,
                ch,
                cur: vec![0.0; ch],
                tmp: vec![0.0; ch],
                head_acc: vec![0.0; ch],
                head_out: vec![0.0; head_size],
            });
        }
        let head_scale = ws.take(1)?[0];
        if ws.at != weights.len() {
            return Err(format!(
                "model has {} weights but the architecture uses {}",
                weights.len(),
                ws.at
            ));
        }
        for pair in arrays.windows(2) {
            if pair[0].head.out != pair[1].ch {
                return Err(
                    "a layer array's head size must equal the next array's channels".into(),
                );
            }
        }
        if arrays.last().is_none_or(|a| a.head.out != 1) {
            return Err("the last layer array must have head_size 1".into());
        }
        let mut net = Wavenet {
            arrays,
            head_scale,
            receptive,
        };
        net.prewarm();
        Ok(net)
    }

    /// Run silence through the network so the biases have settled, as the reference runtime does
    /// on reset. Without it the first few hundred samples differ.
    fn prewarm(&mut self) {
        for _ in 0..self.receptive {
            self.step(0.0);
        }
    }

    /// Samples of past input that still affect the output.
    pub fn receptive_field(&self) -> usize {
        self.receptive
    }

    pub fn reset(&mut self) {
        for a in &mut self.arrays {
            a.rechannel.reset();
            a.head.reset();
            for l in &mut a.layers {
                l.conv.reset();
                l.mixin.reset();
                l.mix1x1.reset();
            }
        }
        self.prewarm();
    }

    pub fn process(&mut self, input: &[f32], output: &mut [f32]) {
        for (x, y) in input.iter().zip(output.iter_mut()) {
            *y = self.step(*x);
        }
    }

    fn step(&mut self, x: f32) -> f32 {
        let cond = [x];
        for i in 0..self.arrays.len() {
            let (before, rest) = self.arrays.split_at_mut(i);
            let a = &mut rest[0];
            let prev = before.last();
            let x_in = [x];
            let layer_in: &[f32] = prev.map_or(&x_in[..], |p| &p.cur);
            a.rechannel.step(layer_in, &mut a.tmp);
            a.cur.copy_from_slice(&a.tmp);
            match prev {
                Some(p) => a.head_acc.copy_from_slice(&p.head_out),
                None => a.head_acc.fill(0.0),
            }
            for l in &mut a.layers {
                l.conv.step(&a.cur, &mut l.z);
                l.mixin.step(&cond, &mut l.zm);
                if l.gated {
                    for c in 0..l.ch {
                        let gate = Act::Sigmoid.apply(l.z[l.ch + c] + l.zm[l.ch + c]);
                        l.act_out[c] = l.act.apply(l.z[c] + l.zm[c]) * gate;
                    }
                } else {
                    for ((o, z), m) in l.act_out.iter_mut().zip(&l.z).zip(&l.zm) {
                        *o = l.act.apply(z + m);
                    }
                }
                for (h, o) in a.head_acc.iter_mut().zip(&l.act_out) {
                    *h += o;
                }
                l.mix1x1.step(&l.act_out, &mut l.r);
                for c in 0..l.ch {
                    a.cur[c] += l.r[c];
                }
            }
            a.head.step(&a.head_acc, &mut a.head_out);
        }
        self.arrays.last().map_or(0.0, |a| a.head_out[0]) * self.head_scale
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fast_tanh_is_within_2e_4_of_tanh_everywhere() {
        let mut worst = 0.0f32;
        let mut x = -12.0f32;
        while x < 12.0 {
            worst = worst.max((fast_tanh(x) - x.tanh()).abs());
            x += 0.001;
        }
        assert!(worst < 2e-4, "worst {worst}");
    }

    #[test]
    fn a_wrong_number_of_weights_is_refused() {
        let err = Wavenet::new(&TINY, &[0.0; 3]).err().unwrap();
        assert!(err.contains("weights"), "{err}");
    }

    #[test]
    fn unsupported_headers_are_refused() {
        assert!(Wavenet::new(&[], &[]).is_err());
        let mut bad_act = TINY;
        bad_act[8] = 9;
        assert!(Wavenet::new(&bad_act, &[0.0; 12]).is_err());
    }

    /// 1 array: input 1, cond 1, head 1, channels 1, kernel 1, head_bias, not gated, tanh, one layer
    /// of dilation 1.
    const TINY: [i32; 11] = [1, 1, 1, 1, 1, 1, 1, 0, 0, 1, 1];

    #[test]
    fn a_net_that_only_scales_its_input_does_exactly_that() {
        // weights in file order: rechannel 1; conv w, b; mixin w; 1x1 w, b; head w, b; scale.
        // Rechannel 1, conv 0, mixin 0, 1x1 0: the layer adds nothing, and its activated output is
        // tanh(0) = 0, so the head only sees zero. The output is head_b * scale = 0.5 * 2 = 1.
        let w = [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.5, 2.0];
        let mut net = Wavenet::new(&TINY, &w).unwrap();
        let mut out = [0.0; 3];
        net.process(&[0.3, -0.7, 0.0], &mut out);
        assert_eq!(out, [1.0, 1.0, 1.0]);
    }

    #[test]
    fn the_mixin_carries_the_input_to_the_head_through_tanh() {
        // conv 0, mixin 1: z = x, head sees tanh(x); head w=1, b=0, scale 1
        let w = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 1.0];
        let mut net = Wavenet::new(&TINY, &w).unwrap();
        let mut out = [0.0; 2];
        net.process(&[0.5, -2.0], &mut out);
        assert!((out[0] - 0.5f32.tanh()).abs() < 1e-6);
        assert!((out[1] - (-2.0f32).tanh()).abs() < 1e-6);
    }

    /// Native speed of the standard 16/8-channel model, for ADR-0010. Run with
    /// `cargo test -p rig-core --release -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn native_speed_of_the_standard_model() {
        let dil = [1, 2, 4, 8, 16, 32, 64, 128, 256, 512];
        let mut h = vec![2, 1, 1, 8, 16, 3, 0, 0, 0, 10];
        h.extend(dil);
        h.extend([16, 1, 1, 8, 3, 1, 0, 0, 10]);
        h.extend(dil);
        let weights: Vec<f32> = (0..13802)
            .map(|i| ((i * 37 % 101) as f32 - 50.0) * 1e-3)
            .collect();
        let mut net = Wavenet::new(&h, &weights).unwrap();
        let input = vec![0.1f32; 48000];
        let mut out = vec![0.0f32; 48000];
        let t = std::time::Instant::now();
        for _ in 0..10 {
            net.process(&input, &mut out);
        }
        let secs = t.elapsed().as_secs_f64();
        println!("native NAM: {:.1}x real time", 10.0 / secs);
    }
}

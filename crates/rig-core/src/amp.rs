//! The valve amp: preamp, power amp and the two together. A port of `packages/dsp-host/src/amp.ts`
//! (ADR-0010), keeping its evaluation order so golden output matches.

use crate::biquad::{Biquad, Kind};
use crate::chain::{ModuleDef, ParamSpec, Processor};

/// A triode-like stage: asymmetric, so it adds even harmonics as well as odd.
fn triode(x: f64) -> f64 {
    if x >= 0.0 {
        x.tanh()
    } else {
        ((x * 0.7).tanh() / 0.7) * 0.85
    }
}

fn knob_db(v: f64, range: f64) -> f64 {
    (v - 0.5) * 2.0 * range
}

/// Tight low end, two valve stages at 2x, DC block, then the bass/mid/treble stack.
struct Preamp {
    sr: f64,
    tight: Biquad,
    bass: Biquad,
    mid: Biquad,
    treble: Biquad,
    aa1: Biquad,
    aa2: Biquad,
    last: [f64; 3],
    prev: f64,
    dc_in: f64,
    dc_out: f64,
    g: f64,
}

impl Preamp {
    fn new(sr: f64) -> Self {
        let (mut tight, mut aa1, mut aa2) = (Biquad::new(), Biquad::new(), Biquad::new());
        tight.design(Kind::Low, 80.0, sr, -12.0, 0.7); // a low shelf cut tightens the bottom end
        aa1.design(Kind::Lp, 0.45 * sr, 2.0 * sr, 0.0, 0.54); // anti-alias low-pass at 2x rate
        aa2.design(Kind::Lp, 0.45 * sr, 2.0 * sr, 0.0, 1.31);
        Self {
            sr,
            tight,
            bass: Biquad::new(),
            mid: Biquad::new(),
            treble: Biquad::new(),
            aa1,
            aa2,
            last: [f64::NAN; 3],
            prev: 0.0,
            dc_in: 0.0,
            dc_out: 0.0,
            g: 1.0,
        }
    }

    /// `p` is `[gain, bass, mid, treble]`.
    fn set(&mut self, p: &[f64]) {
        let (b, m, t) = (p[1], p[2], p[3]);
        if b != self.last[0] {
            self.bass
                .design(Kind::Low, 120.0, self.sr, knob_db(b, 12.0), 0.7);
        }
        if m != self.last[1] {
            self.mid
                .design(Kind::Peak, 650.0, self.sr, knob_db(m, 10.0), 0.7);
        }
        if t != self.last[2] {
            self.treble
                .design(Kind::High, 3000.0, self.sr, knob_db(t, 12.0), 0.7);
        }
        self.last = [b, m, t];
        self.g = p[0].sqrt(); // gain is shared between the two stages
    }

    fn tick(&mut self, input: f64) -> f64 {
        let x = self.tight.run(input);
        let g = self.g;
        // preamp at 2x rate: two valve stages, then low-pass and keep every second sample
        let mid2 = (self.prev + x) / 2.0;
        self.prev = x;
        let v = self.aa2.run(triode(g * triode(g * mid2) * 0.8));
        self.aa1.run(v);
        let v = self.aa2.run(triode(g * triode(g * x) * 0.8));
        let wet = self.aa1.run(v);
        let y = wet - self.dc_in + 0.995 * self.dc_out;
        self.dc_in = wet;
        self.dc_out = y;
        let y = self.bass.run(y);
        let y = self.mid.run(y);
        self.treble.run(y)
    }
}

/// Loud passages pull the supply down, so gain eases and recovers slowly; then the output tubes clip.
struct Power {
    env: f64,
    sag: f64,
    master: f64,
    attack: f64,
    release: f64,
}

impl Power {
    fn new(sr: f64) -> Self {
        Self {
            env: 0.0,
            sag: 0.0,
            master: 0.7,
            attack: 1.0 - (-1.0 / (0.005 * sr)).exp(),
            release: 1.0 - (-1.0 / (0.15 * sr)).exp(),
        }
    }

    /// `p` is `[sag, master]`.
    fn set(&mut self, p: &[f64]) {
        self.sag = p[0];
        self.master = p[1];
    }

    fn tick(&mut self, x: f64) -> f64 {
        let a = x.abs();
        self.env += (if a > self.env {
            self.attack
        } else {
            self.release
        }) * (a - self.env);
        (1.2 * x * (1.0 - 0.5 * self.sag * self.env.min(1.0))).tanh() * self.master
    }
}

/// Either half or both: the preamp's four knobs come first, then the power amp's two.
struct Amp {
    pre: Option<Preamp>,
    pow: Option<Power>,
}

impl Processor for Amp {
    fn process(&mut self, input: &[f32], output: &mut [f32], p: &[f64]) {
        let off = if self.pre.is_some() { 4 } else { 0 };
        if let Some(s) = &mut self.pre {
            s.set(&p[..4]);
        }
        if let Some(s) = &mut self.pow {
            s.set(&p[off..off + 2]);
        }
        for (o, x) in output.iter_mut().zip(input) {
            let mut v = *x as f64;
            if let Some(s) = &mut self.pre {
                v = s.tick(v);
            }
            if let Some(s) = &mut self.pow {
                v = s.tick(v);
            }
            *o = v as f32;
        }
    }
}

fn preamp_params() -> Vec<ParamSpec> {
    vec![
        ParamSpec::new("gain", 1.0, 80.0, 8.0)
            .label("Gain")
            .unit("x")
            .log(),
        ParamSpec::new("bass", 0.0, 1.0, 0.5).label("Bass"),
        ParamSpec::new("mid", 0.0, 1.0, 0.5).label("Mid"),
        ParamSpec::new("treble", 0.0, 1.0, 0.5).label("Treble"),
    ]
}

fn power_params() -> Vec<ParamSpec> {
    vec![
        ParamSpec::new("sag", 0.0, 1.0, 0.3).label("Sag"),
        ParamSpec::new("master", 0.0, 1.5, 0.7)
            .label("Master")
            .unit("x"),
    ]
}

pub fn preamp_module() -> ModuleDef {
    ModuleDef::new("preamp@1", preamp_params(), |sr| {
        Ok(Box::new(Amp {
            pre: Some(Preamp::new(sr)),
            pow: None,
        }))
    })
}

pub fn poweramp_module() -> ModuleDef {
    ModuleDef::new("poweramp@1", power_params(), |sr| {
        Ok(Box::new(Amp {
            pre: None,
            pow: Some(Power::new(sr)),
        }))
    })
}

/// The whole amp in one module: the preamp and the power amp with nothing in the loop between them.
pub fn amp_module() -> ModuleDef {
    let mut params = preamp_params();
    params.extend(power_params());
    ModuleDef::new("amp@1", params, |sr| {
        Ok(Box::new(Amp {
            pre: Some(Preamp::new(sr)),
            pow: Some(Power::new(sr)),
        }))
    })
}

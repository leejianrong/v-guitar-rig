//! The built-in modules that have no circuit netlist, ported from `packages/dsp-host/src/starter.ts`
//! (ADR-0010). Each keeps the TypeScript arithmetic order so golden output matches; the schema (ids,
//! ranges, defaults, labels, units, tapers) is compared against the TypeScript registry in a test.

use crate::chain::{ModuleDef, ParamSpec, Processor, BLOCK};
use crate::solver::Circuit;
use std::f64::consts::PI;

const TWO_PI: f64 = 2.0 * PI;

/// All ported modules, ready to hand to `Chain::new`.
pub fn registry() -> Vec<ModuleDef> {
    vec![
        diode_clipper(),
        overdrive(),
        fuzz(),
        delay(),
        chorus(),
        reverb(),
        noise_gate(),
    ]
}

/// Linear interpolation into a ring buffer `delay` frames behind the write head.
fn tap(buf: &[f32], w: usize, delay: f64) -> f64 {
    let len = buf.len() as f64;
    let pos = (w as f64 - delay + len) % len;
    let i0 = pos.floor() as usize;
    let f = pos - i0 as f64;
    buf[i0] as f64 * (1.0 - f) + buf[(i0 + 1) % buf.len()] as f64 * f
}

struct Delay {
    sr: f64,
    buf: Vec<f32>,
    w: usize,
}

impl Processor for Delay {
    fn process(&mut self, input: &[f32], output: &mut [f32], p: &[f64]) {
        let (time, feedback, mix) = (p[0], p[1], p[2]);
        let d = (time / 1000.0) * self.sr;
        for (o, x) in output.iter_mut().zip(input) {
            let wet = tap(&self.buf, self.w, d);
            let x = *x as f64;
            self.buf[self.w] = (x + wet * feedback) as f32;
            self.w = (self.w + 1) % self.buf.len();
            *o = (x + wet * mix) as f32;
        }
    }
}

fn delay() -> ModuleDef {
    ModuleDef::new(
        "delay@1",
        vec![
            ParamSpec::new("time", 20.0, 1000.0, 380.0)
                .label("Time")
                .unit("ms")
                .log(),
            ParamSpec::new("feedback", 0.0, 0.95, 0.4).label("Feedback"),
            ParamSpec::new("mix", 0.0, 1.0, 0.3).label("Mix"),
        ],
        |sr| {
            Ok(Box::new(Delay {
                sr,
                buf: vec![0.0; (sr * 1.05).ceil() as usize],
                w: 0,
            }))
        },
    )
}

struct Chorus {
    sr: f64,
    buf: Vec<f32>,
    w: usize,
    phase: f64,
}

impl Processor for Chorus {
    fn process(&mut self, input: &[f32], output: &mut [f32], p: &[f64]) {
        let (rate, depth, mix) = (p[0], p[1], p[2]);
        for (o, x) in output.iter_mut().zip(input) {
            self.phase = (self.phase + rate / self.sr) % 1.0;
            let d = ((12.0 + (TWO_PI * self.phase).sin() * 6.0 * depth) / 1000.0) * self.sr;
            let wet = tap(&self.buf, self.w, d);
            let x = *x as f64;
            self.buf[self.w] = x as f32;
            self.w = (self.w + 1) % self.buf.len();
            *o = (x * (1.0 - mix * 0.5) + wet * mix) as f32;
        }
    }
}

fn chorus() -> ModuleDef {
    ModuleDef::new(
        "chorus@1",
        vec![
            ParamSpec::new("rate", 0.1, 8.0, 0.8)
                .label("Rate")
                .unit("Hz")
                .log(),
            ParamSpec::new("depth", 0.0, 1.0, 0.5).label("Depth"),
            ParamSpec::new("mix", 0.0, 1.0, 0.5).label("Mix"),
        ],
        |sr| {
            Ok(Box::new(Chorus {
                sr,
                buf: vec![0.0; (sr * 0.05).ceil() as usize],
                w: 0,
                phase: 0.0,
            }))
        },
    )
}

const COMB_MS: [f64; 4] = [25.3, 26.9, 28.9, 30.7];
const ALLPASS_MS: [f64; 2] = [12.6, 10.0];

struct Comb {
    b: Vec<f32>,
    i: usize,
    s: f64,
}

struct Allpass {
    b: Vec<f32>,
    i: usize,
}

struct Reverb {
    combs: Vec<Comb>,
    aps: Vec<Allpass>,
}

impl Processor for Reverb {
    fn process(&mut self, input: &[f32], output: &mut [f32], p: &[f64]) {
        let (size, mix) = (p[0], p[1]);
        let fb = 0.7 + 0.28 * size;
        for (o, x) in output.iter_mut().zip(input) {
            let x = *x as f64;
            let mut acc = 0.0;
            for c in &mut self.combs {
                let out = c.b[c.i] as f64;
                c.s += 0.3 * (out - c.s); // damping
                c.b[c.i] = (x * 0.25 + c.s * fb) as f32;
                c.i = (c.i + 1) % c.b.len();
                acc += out;
            }
            for a in &mut self.aps {
                let out = a.b[a.i] as f64;
                a.b[a.i] = (acc + out * 0.5) as f32;
                acc = out - acc * 0.5;
                a.i = (a.i + 1) % a.b.len();
            }
            *o = (x + acc * mix) as f32;
        }
    }
}

fn reverb() -> ModuleDef {
    ModuleDef::new(
        "reverb@1",
        vec![
            ParamSpec::new("size", 0.0, 1.0, 0.6).label("Size"),
            ParamSpec::new("mix", 0.0, 1.0, 0.3).label("Mix"),
        ],
        |sr| {
            let line = |ms: f64| vec![0.0f32; ((ms / 1000.0) * sr).round() as usize];
            Ok(Box::new(Reverb {
                combs: COMB_MS
                    .iter()
                    .map(|ms| Comb {
                        b: line(*ms),
                        i: 0,
                        s: 0.0,
                    })
                    .collect(),
                aps: ALLPASS_MS
                    .iter()
                    .map(|ms| Allpass { b: line(*ms), i: 0 })
                    .collect(),
            }))
        },
    )
}

struct NoiseGate {
    sr: f64,
    env: f64,
    g: f64,
}

impl Processor for NoiseGate {
    fn process(&mut self, input: &[f32], output: &mut [f32], p: &[f64]) {
        let thr = 10f64.powf(p[0] / 20.0);
        let rel = (-1.0 / ((p[1] / 1000.0) * self.sr)).exp();
        for (o, x) in output.iter_mut().zip(input) {
            let x = *x as f64;
            self.env = x.abs().max(self.env * rel);
            let open = if self.env > thr { 1.0 } else { 0.0 };
            self.g += (open - self.g) * if open == 1.0 { 0.05 } else { 0.002 };
            *o = (x * self.g) as f32;
        }
    }
}

fn noise_gate() -> ModuleDef {
    ModuleDef::new(
        "noise-gate@1",
        vec![
            ParamSpec::new("threshold", -80.0, -20.0, -55.0)
                .label("Threshold")
                .unit("dB"),
            ParamSpec::new("release", 10.0, 500.0, 80.0)
                .label("Release")
                .unit("ms")
                .log(),
        ],
        |sr| {
            Ok(Box::new(NoiseGate {
                sr,
                env: 0.0,
                g: 1.0,
            }))
        },
    )
}

/// The one-pole low-pass coefficient for a cutoff in Hz.
fn lp(hz: f64, sr: f64) -> f64 {
    1.0 - (-TWO_PI * hz / sr).exp()
}

struct Overdrive {
    sr: f64,
    y: f64,
}

impl Processor for Overdrive {
    fn process(&mut self, input: &[f32], output: &mut [f32], p: &[f64]) {
        let (drive, tone, level) = (p[0], p[1], p[2]);
        let a = lp(tone, self.sr);
        for (o, x) in output.iter_mut().zip(input) {
            self.y += a * ((*x as f64 * drive).tanh() - self.y);
            *o = (self.y * level) as f32;
        }
    }
}

fn overdrive() -> ModuleDef {
    ModuleDef::new(
        "overdrive@1",
        vec![
            ParamSpec::new("drive", 1.0, 40.0, 6.0)
                .label("Drive")
                .unit("x")
                .log(),
            ParamSpec::new("tone", 800.0, 8000.0, 3000.0)
                .label("Tone")
                .unit("Hz")
                .log(),
            ParamSpec::new("level", 0.0, 1.5, 0.7)
                .label("Level")
                .unit("x"),
        ],
        |sr| Ok(Box::new(Overdrive { sr, y: 0.0 })),
    )
}

struct Fuzz;

impl Processor for Fuzz {
    fn process(&mut self, input: &[f32], output: &mut [f32], p: &[f64]) {
        let (fuzz, level) = (p[0], p[1]);
        for (o, x) in output.iter_mut().zip(input) {
            let x = *x as f64 * fuzz;
            let y = if x > 0.0 {
                x.tanh()
            } else {
                (-0.55f64).max((x * 1.6).tanh() * 0.8)
            };
            *o = (y * level) as f32;
        }
    }
}

fn fuzz() -> ModuleDef {
    ModuleDef::new(
        "fuzz@1",
        vec![
            ParamSpec::new("fuzz", 1.0, 100.0, 30.0)
                .label("Fuzz")
                .unit("x")
                .log(),
            ParamSpec::new("level", 0.0, 1.0, 0.4)
                .label("Level")
                .unit("x"),
        ],
        |_| Ok(Box::new(Fuzz)),
    )
}

/// The diode clipper netlist, shared with the TypeScript side (a test there checks they are identical).
const DIODE_CLIPPER: &str = include_str!("../netlists/diode-clipper.cir");

struct DiodeClipper {
    circuit: Circuit,
    tmp: [f32; BLOCK],
}

impl Processor for DiodeClipper {
    fn process(&mut self, input: &[f32], output: &mut [f32], p: &[f64]) {
        let g = 10f64.powf(p[0] / 20.0);
        for (t, x) in self.tmp.iter_mut().zip(input) {
            *t = (*x as f64 * g) as f32;
        }
        self.circuit.process(&self.tmp, output);
        for o in output.iter_mut() {
            *o = (*o as f64 * p[1]) as f32;
        }
    }
}

fn diode_clipper() -> ModuleDef {
    ModuleDef::new(
        "diode-clipper@1",
        vec![
            ParamSpec::new("drive", -12.0, 24.0, 0.0)
                .label("Drive")
                .unit("dB"),
            ParamSpec::new("level", 0.0, 2.0, 1.0)
                .label("Level")
                .unit("x"),
        ],
        |sr| {
            Ok(Box::new(DiodeClipper {
                circuit: Circuit::new(DIODE_CLIPPER, sr, 4)?,
                tmp: [0.0; BLOCK],
            }))
        },
    )
}

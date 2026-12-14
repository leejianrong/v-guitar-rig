//! Direct-form II transposed biquad with RBJ cookbook coefficients. A port of
//! `packages/dsp-host/src/biquad.ts`; the arithmetic is kept in the same order so results match.

use std::f64::consts::PI;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Low shelf.
    Low,
    /// High shelf.
    High,
    Peak,
    Lp,
    Hp,
}

#[derive(Clone, Copy, Debug)]
pub struct Biquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    z1: f64,
    z2: f64,
}

impl Default for Biquad {
    fn default() -> Self {
        Self::new()
    }
}

impl Biquad {
    /// Passes the signal through unchanged until `design` is called.
    pub fn new() -> Self {
        Self {
            b0: 1.0,
            b1: 0.0,
            b2: 0.0,
            a1: 0.0,
            a2: 0.0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    pub fn run(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }

    /// `gain_db` applies to the shelves and the peak; the pass filters ignore it.
    pub fn design(&mut self, kind: Kind, hz: f64, sr: f64, gain_db: f64, q: f64) {
        let w = (2.0 * PI * hz) / sr;
        let (cos, sin) = (w.cos(), w.sin());
        let a = 10f64.powf(gain_db / 40.0);
        let alpha = sin / (2.0 * q);
        let (b0, b1, b2, a0, a1, a2);
        match kind {
            Kind::Hp => {
                (b0, b1, b2) = ((1.0 + cos) / 2.0, -(1.0 + cos), (1.0 + cos) / 2.0);
                (a0, a1, a2) = (1.0 + alpha, -2.0 * cos, 1.0 - alpha);
            }
            Kind::Lp => {
                (b0, b1, b2) = ((1.0 - cos) / 2.0, 1.0 - cos, (1.0 - cos) / 2.0);
                (a0, a1, a2) = (1.0 + alpha, -2.0 * cos, 1.0 - alpha);
            }
            Kind::Peak => {
                (b0, b1, b2) = (1.0 + alpha * a, -2.0 * cos, 1.0 - alpha * a);
                (a0, a1, a2) = (1.0 + alpha / a, -2.0 * cos, 1.0 - alpha / a);
            }
            Kind::Low | Kind::High => {
                let s = 2.0 * a.sqrt() * alpha;
                let sign = if kind == Kind::Low { 1.0 } else { -1.0 }; // high shelf mirrors the low shelf
                b0 = a * (a + 1.0 - sign * (a - 1.0) * cos + s);
                b1 = sign * 2.0 * a * (a - 1.0 - sign * (a + 1.0) * cos);
                b2 = a * (a + 1.0 - sign * (a - 1.0) * cos - s);
                a0 = a + 1.0 + sign * (a - 1.0) * cos + s;
                a1 = -sign * 2.0 * (a - 1.0 + sign * (a + 1.0) * cos);
                a2 = a + 1.0 + sign * (a - 1.0) * cos - s;
            }
        }
        self.b0 = b0 / a0;
        self.b1 = b1 / a0;
        self.b2 = b2 / a0;
        self.a1 = a1 / a0;
        self.a2 = a2 / a0;
    }
}

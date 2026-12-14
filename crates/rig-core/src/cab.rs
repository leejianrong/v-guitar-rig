//! The speaker cab: four voicings built from filters, turned into impulse responses and run by
//! partitioned convolution. A port of `packages/dsp-host/src/cab.ts` (ADR-0010).

use crate::biquad::{Biquad, Kind};
use crate::chain::{ModuleDef, ParamSpec, Processor, BLOCK};
use crate::convolver::{ir_spectra, Convolver};
use std::f64::consts::PI;

/// 21 ms at 48 kHz: the speaker's body, without a room.
pub const IR_LENGTH: usize = 1024;
const FADE_BLOCKS: usize = 4;

/// kind, Hz, dB (peaks), Q
type Stage = (Kind, f64, f64, f64);

/// Four speaker voicings, built from filters so they are original and need no licence.
fn voicings() -> [Vec<Stage>; 4] {
    use Kind::{Hp, Lp, Peak};
    [
        // Open 1x12
        vec![
            (Hp, 90.0, 0.0, 0.7),
            (Peak, 120.0, 4.0, 1.2),
            (Peak, 2500.0, 3.0, 1.0),
            (Lp, 5500.0, 0.0, 0.7),
            (Lp, 5500.0, 0.0, 0.7),
        ],
        // Combo 2x12
        vec![
            (Hp, 80.0, 0.0, 0.7),
            (Peak, 100.0, 5.0, 1.1),
            (Peak, 3000.0, 2.0, 1.0),
            (Lp, 5000.0, 0.0, 0.7),
            (Lp, 5000.0, 0.0, 0.7),
        ],
        // Closed 4x12
        vec![
            (Hp, 70.0, 0.0, 0.7),
            (Peak, 90.0, 6.0, 1.1),
            (Peak, 700.0, -3.0, 0.8),
            (Peak, 2000.0, 4.0, 1.2),
            (Lp, 4500.0, 0.0, 0.7),
            (Lp, 4500.0, 0.0, 0.7),
        ],
        // Bright 1x10
        vec![
            (Hp, 110.0, 0.0, 0.7),
            (Peak, 3500.0, 5.0, 1.0),
            (Lp, 7000.0, 0.0, 0.7),
            (Lp, 7000.0, 0.0, 0.7),
        ],
    ]
}

/// The impulse response of cab `index`, scaled to unit gain at 1 kHz and faded out at the tail.
pub fn cab_ir(index: usize, sample_rate: f64) -> Vec<f32> {
    let all = voicings();
    let mut filters: Vec<Biquad> = all[index.min(all.len() - 1)]
        .iter()
        .map(|&(kind, hz, db, q)| {
            let mut f = Biquad::new();
            f.design(kind, hz.min(0.45 * sample_rate), sample_rate, db, q);
            f
        })
        .collect();
    let len = IR_LENGTH as f64;
    let mut ir = vec![0.0f64; IR_LENGTH];
    for (i, slot) in ir.iter_mut().enumerate() {
        let mut x = if i == 0 { 1.0 } else { 0.0 };
        for f in &mut filters {
            x = f.run(x);
        }
        let fade = if (i as f64) < len * 0.75 {
            1.0
        } else {
            0.5 + 0.5 * (PI * (i as f64 - len * 0.75) / (len * 0.25)).cos()
        };
        *slot = x * fade;
    }
    let (mut re, mut im) = (0.0, 0.0); // gain at 1 kHz, by direct DFT
    for (i, v) in ir.iter().enumerate() {
        re += v * (2.0 * PI * 1000.0 * i as f64 / sample_rate).cos();
        im -= v * (2.0 * PI * 1000.0 * i as f64 / sample_rate).sin();
    }
    let norm = 1.0 / re.hypot(im);
    ir.iter().map(|v| (v * norm) as f32).collect()
}

struct Cab {
    convs: Vec<Convolver>,
    active: usize,
    leaving: Option<usize>,
    /// Samples of crossfade still to run.
    left: usize,
    a: [f32; BLOCK],
    b: [f32; BLOCK],
}

fn pick(v: f64) -> usize {
    (v.round().max(0.0) as usize).min(3)
}

impl Processor for Cab {
    fn process(&mut self, input: &[f32], output: &mut [f32], p: &[f64]) {
        let want = pick(p[0]);
        if want != self.active {
            self.leaving = Some(self.active); // keeps running while it fades out, so the swap does not click
            self.active = want;
            self.convs[want].reset();
            self.left = FADE_BLOCKS * BLOCK;
        }
        self.convs[self.active].process(input, &mut self.a);
        if let Some(old) = self.leaving {
            self.convs[old].process(input, &mut self.b);
            for i in 0..BLOCK {
                let w = self.left.saturating_sub(i) as f64 / (FADE_BLOCKS * BLOCK) as f64; // weight of the old cab
                self.a[i] = (self.a[i] as f64 * (1.0 - w) + self.b[i] as f64 * w) as f32;
            }
            self.left = self.left.saturating_sub(BLOCK);
            if self.left == 0 {
                self.leaving = None;
            }
        }
        let level = p[1];
        for i in 0..BLOCK {
            output[i] = (self.a[i] as f64 * level) as f32;
        }
    }
}

pub fn cab_module() -> ModuleDef {
    ModuleDef::new(
        "cab@1",
        vec![
            ParamSpec::new("cab", 0.0, 3.0, 1.0)
                .label("Cab")
                .unit("voicing"),
            ParamSpec::new("level", 0.0, 2.0, 1.0)
                .label("Level")
                .unit("x"),
        ],
        |sr| {
            // all four are built now, so switching allocates nothing in the audio callback
            let convs = (0..4)
                .map(|i| Convolver::new(ir_spectra(&cab_ir(i, sr), BLOCK), BLOCK))
                .collect();
            Ok(Box::new(Cab {
                convs,
                active: pick(1.0),
                leaving: None,
                left: 0,
                a: [0.0; BLOCK],
                b: [0.0; BLOCK],
            }))
        },
    )
}

//! A Neural Amp Modeler capture as a module (ADR-0003 kind 3): input and level knobs around the
//! WaveNet. A port of `packages/dsp-host/src/capture.ts` (ADR-0010).

use crate::chain::{ModuleDef, ParamSpec, Processor, BLOCK};
use crate::nam::Wavenet;

struct Capture {
    nam: Wavenet,
    tmp: [f32; BLOCK],
}

impl Processor for Capture {
    fn process(&mut self, input: &[f32], output: &mut [f32], p: &[f64]) {
        let gi = 10f64.powf(p[0] / 20.0);
        for (t, x) in self.tmp.iter_mut().zip(input) {
            *t = (*x as f64 * gi) as f32;
        }
        self.nam.process(&self.tmp, output);
        let go = 10f64.powf(p[1] / 20.0);
        for o in output.iter_mut() {
            *o = (*o as f64 * go) as f32;
        }
    }
}

/// A capture from its little-endian header (i32s) and weights (f32s), trained at `sample_rate`.
/// Building it at any other rate fails, like the TypeScript module.
pub fn capture_module(
    id: &str,
    header: &'static [u8],
    weights: &'static [u8],
    sample_rate: f64,
) -> ModuleDef {
    let h: Vec<i32> = header
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| i32::from_le_bytes(*b))
        .collect();
    let w: Vec<f32> = weights
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect();
    ModuleDef::new(
        id,
        vec![
            ParamSpec::new("input", -12.0, 12.0, 0.0)
                .label("Input")
                .unit("dB"),
            ParamSpec::new("level", -24.0, 12.0, 0.0)
                .label("Level")
                .unit("dB"),
        ],
        move |sr| {
            if sr != sample_rate {
                return Err(format!(
                    "capture was trained at {sample_rate} Hz, the rig runs at {sr} Hz"
                ));
            }
            Ok(Box::new(Capture {
                nam: Wavenet::new(&h, &w)?,
                tmp: [0.0; BLOCK],
            }))
        },
    )
}

/// The licence-cleared stand-in capture (ADR-0009).
pub fn nam_test() -> ModuleDef {
    capture_module(
        "nam-test@1",
        include_bytes!("../captures/nam-test.header"),
        include_bytes!("../captures/nam-test.weights"),
        48_000.0,
    )
}

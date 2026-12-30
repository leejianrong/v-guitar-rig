//! The board engine, native side: ordered slots, per-slot bypass, smoothed parameters and a click-free
//! fade whenever order, membership or bypass changes. This is a line-for-line port of
//! `packages/dsp-host/src/chain.ts`; parity with it is tested against golden files that the TypeScript
//! side generates and checks too (ADR-0010: one engine, the port may not drift).
//!
//! Like the rest of this crate it makes no browser or OS calls.

use std::collections::{HashMap, HashSet};

/// Frames per block. Every module sees exactly this many.
pub const BLOCK: usize = crate::BLOCK_FRAMES;
/// Parameter smoothing time constant in ms: a 99% move takes about 4.6x this.
pub const SMOOTH_MS: f64 = 10.0;
/// Output fades out over this long, the chain changes, then fades back in.
pub const FADE_MS: f64 = 10.0;

/// How a knob's position maps to its value in a UI or host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Taper {
    Linear,
    Log,
}

/// One knob. Values are clamped to `min..=max`; a missing or non-finite value becomes `default`.
/// The fields mirror the TypeScript `ParamSpec`, so a host can show the same controls.
#[derive(Clone, Debug)]
pub struct ParamSpec {
    pub id: String,
    pub label: String,
    pub min: f64,
    pub max: f64,
    pub default: f64,
    pub unit: String,
    pub taper: Taper,
}

impl ParamSpec {
    pub fn new(id: &str, min: f64, max: f64, default: f64) -> Self {
        Self {
            id: id.to_string(),
            label: id.to_string(),
            min,
            max,
            default,
            unit: String::new(),
            taper: Taper::Linear,
        }
    }

    pub fn label(mut self, label: &str) -> Self {
        self.label = label.to_string();
        self
    }

    pub fn unit(mut self, unit: &str) -> Self {
        self.unit = unit.to_string();
        self
    }

    pub fn log(mut self) -> Self {
        self.taper = Taper::Log;
        self
    }
}

/// Per-instance audio processor. `params` holds the current smoothed values in the order of the
/// module's `ParamSpec`s.
pub trait Processor: Send {
    fn process(&mut self, input: &[f32], output: &mut [f32], params: &[f64]);
}

type Factory = Box<dyn Fn(f64) -> Result<Box<dyn Processor>, String> + Send>;

/// A module type: id, parameter schema and a constructor taking the sample rate.
pub struct ModuleDef {
    pub id: String,
    pub params: Vec<ParamSpec>,
    create: Factory,
}

impl ModuleDef {
    pub fn new(
        id: &str,
        params: Vec<ParamSpec>,
        create: impl Fn(f64) -> Result<Box<dyn Processor>, String> + Send + 'static,
    ) -> Self {
        Self {
            id: id.to_string(),
            params,
            create: Box::new(create),
        }
    }
}

/// One position on the board (the same shape as the board file's slot).
#[derive(Clone, Debug, PartialEq)]
pub struct Slot {
    pub id: String,
    pub module: String,
    pub bypass: bool,
    pub params: HashMap<String, f64>,
}

/// A module that failed to build or produced NaN or infinity; it is skipped from then on.
#[derive(Clone, Debug, PartialEq)]
pub struct Fault {
    pub slot_id: String,
    pub message: String,
}

struct Instance {
    module_id: String,
    def: usize,
    proc: Box<dyn Processor>,
    cur: Vec<f64>,
    target: Vec<f64>,
}

#[derive(Clone, Copy, PartialEq)]
enum Fade {
    Idle,
    Out,
    In,
}

pub struct Chain {
    pub faults: Vec<Fault>,
    /// The signal entering the board, then after each slot: `slots.len() + 1` blocks, for scopes.
    pub taps: Vec<[f32; BLOCK]>,
    sample_rate: f64,
    registry: Vec<ModuleDef>,
    slots: Vec<Slot>,
    pending: Option<Vec<Slot>>,
    inst: HashMap<String, Instance>,
    faulted: HashSet<String>,
    blocks: u64,
    fade_pos: usize,
    state: Fade,
    fade_frames: usize,
    alpha: f64,
    a: [f32; BLOCK],
    b: [f32; BLOCK],
}

impl Chain {
    pub fn new(sample_rate: f64, registry: Vec<ModuleDef>) -> Self {
        Self {
            faults: Vec::new(),
            taps: vec![[0.0; BLOCK]],
            sample_rate,
            registry,
            slots: Vec::new(),
            pending: None,
            inst: HashMap::new(),
            faulted: HashSet::new(),
            blocks: 0,
            fade_pos: 0,
            state: Fade::Idle,
            fade_frames: (FADE_MS / 1000.0 * sample_rate).round() as usize,
            alpha: 1.0 - (-(BLOCK as f64) / (SMOOTH_MS / 1000.0 * sample_rate)).exp(),
            a: [0.0; BLOCK],
            b: [0.0; BLOCK],
        }
    }

    /// Replace the board. Parameter-only changes are smoothed in; structural changes fade.
    pub fn set_slots(&mut self, next: &[Slot]) {
        let copy = next.to_vec();
        let same_shape = copy.len() == self.slots.len()
            && copy
                .iter()
                .zip(&self.slots)
                .all(|(s, o)| o.id == s.id && o.module == s.module && o.bypass == s.bypass);
        if self.blocks == 0 {
            self.apply(copy);
        } else if same_shape && self.pending.is_none() {
            self.slots = copy;
            self.retarget();
        } else {
            self.pending = Some(copy);
        }
    }

    /// Move one knob of a live slot to `value` (clamped to its range) and glide there, without
    /// allocating, so a host can call it from the audio thread. It lasts until the next `set_slots`.
    /// Returns false when the slot or the knob does not exist.
    pub fn set_param(&mut self, slot_id: &str, param_id: &str, value: f64) -> bool {
        let Some(i) = self.inst.get_mut(slot_id) else {
            return false;
        };
        let params = &self.registry[i.def].params;
        let Some(k) = params.iter().position(|p| p.id == param_id) else {
            return false;
        };
        i.target[k] = params[k].max.min(params[k].min.max(value));
        true
    }

    fn spec(def: &ModuleDef, slot: &Slot) -> Vec<f64> {
        def.params
            .iter()
            .map(|p| {
                let v = match slot.params.get(&p.id) {
                    Some(v) if v.is_finite() => *v,
                    _ => p.default,
                };
                p.max.min(p.min.max(v))
            })
            .collect()
    }

    fn retarget(&mut self) {
        for s in &self.slots {
            if let Some(i) = self.inst.get_mut(&s.id) {
                i.target = Self::spec(&self.registry[i.def], s);
            }
        }
    }

    fn apply(&mut self, next: Vec<Slot>) {
        let keep: HashSet<&str> = next.iter().map(|s| s.id.as_str()).collect();
        self.inst.retain(|id, _| keep.contains(id.as_str()));
        for s in &next {
            if self
                .inst
                .get(&s.id)
                .is_some_and(|o| o.module_id == s.module)
            {
                continue;
            }
            self.inst.remove(&s.id);
            let built = match self.registry.iter().position(|d| d.id == s.module) {
                None => Err("not in the module registry".to_string()),
                Some(def) => {
                    let params = Self::spec(&self.registry[def], s);
                    (self.registry[def].create)(self.sample_rate).map(|proc| Instance {
                        module_id: s.module.clone(),
                        def,
                        proc,
                        cur: params.clone(),
                        target: params,
                    })
                }
            };
            match built {
                Ok(i) => {
                    self.inst.insert(s.id.clone(), i);
                }
                Err(message) => self.fault(&s.id, message),
            }
        }
        self.taps.resize(next.len() + 1, [0.0; BLOCK]);
        self.slots = next;
        self.retarget();
    }

    fn fault(&mut self, slot_id: &str, message: String) {
        self.faulted.insert(slot_id.to_string());
        self.faults.push(Fault {
            slot_id: slot_id.to_string(),
            message,
        });
    }

    /// Process exactly one block. `input` and `output` must both be `BLOCK` frames.
    pub fn process(&mut self, input: &[f32], output: &mut [f32]) {
        assert_eq!(input.len(), BLOCK, "input must be one block");
        assert_eq!(output.len(), BLOCK, "output must be one block");
        self.blocks += 1;
        let alpha = self.alpha;
        self.a.copy_from_slice(input);
        self.taps[0] = self.a;
        for k in 0..self.slots.len() {
            self.run_slot(k, alpha);
            self.taps[k + 1] = self.a;
        }
        output.copy_from_slice(&self.a);
        self.fade(output);
    }

    /// Run slot `k` on `self.a` in place; a bypassed, faulted or missing slot leaves the signal alone.
    fn run_slot(&mut self, k: usize, alpha: f64) {
        let slot = &self.slots[k];
        if slot.bypass || self.faulted.contains(&slot.id) {
            return;
        }
        let Some(i) = self.inst.get_mut(&slot.id) else {
            return;
        };
        for (c, t) in i.cur.iter_mut().zip(&i.target) {
            *c = if (t - *c).abs() < 1e-9 {
                *t
            } else {
                *c + (t - *c) * alpha
            };
        }
        i.proc.process(&self.a, &mut self.b, &i.cur);
        if self.b.iter().all(|v| v.is_finite()) {
            std::mem::swap(&mut self.a, &mut self.b);
        } else {
            let id = slot.id.clone();
            self.fault(&id, "module produced NaN or Infinity".to_string());
        }
    }

    /// Click-free structural change: ramp to silence, swap the chain, ramp back up.
    fn fade(&mut self, output: &mut [f32]) {
        let f = self.fade_frames;
        if self.pending.is_some() && self.state != Fade::Out {
            self.fade_pos = if self.state == Fade::In {
                f - self.fade_pos
            } else {
                0
            };
            self.state = Fade::Out;
        }
        if self.state == Fade::Idle {
            return;
        }
        for n in 0..output.len() {
            if self.state == Fade::Out {
                let g = (1.0 - self.fade_pos as f64 / f as f64).max(0.0);
                output[n] = (output[n] as f64 * g) as f32;
                self.fade_pos += 1;
                if self.fade_pos >= f {
                    if let Some(p) = self.pending.take() {
                        self.apply(p);
                    }
                    self.state = Fade::In;
                    self.fade_pos = 0;
                    output[n + 1..].fill(0.0); // the rest of this block still came from the old chain
                    return;
                }
            } else {
                output[n] = (output[n] as f64 * (self.fade_pos as f64 / f as f64)) as f32;
                self.fade_pos += 1;
                if self.fade_pos >= f {
                    self.state = Fade::Idle;
                    return; // full level from here: looping on would scale the rest of the block above 1
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Gain;
    impl Processor for Gain {
        fn process(&mut self, input: &[f32], output: &mut [f32], p: &[f64]) {
            for (o, i) in output.iter_mut().zip(input) {
                *o = (*i as f64 * p[0]) as f32;
            }
        }
    }

    struct Nan;
    impl Processor for Nan {
        fn process(&mut self, _: &[f32], output: &mut [f32], _: &[f64]) {
            output[3] = f32::NAN;
        }
    }

    fn registry() -> Vec<ModuleDef> {
        let g = vec![ParamSpec::new("g", 0.0, 4.0, 1.0)];
        vec![
            ModuleDef::new("gain@1", g, |_| Ok(Box::new(Gain))),
            ModuleDef::new("nan@1", vec![], |_| Ok(Box::new(Nan))),
        ]
    }

    fn slot(id: &str, module: &str, bypass: bool, g: Option<f64>) -> Slot {
        Slot {
            id: id.into(),
            module: module.into(),
            bypass,
            params: g.map(|v| ("g".to_string(), v)).into_iter().collect(),
        }
    }

    fn run(c: &mut Chain, blocks: usize, level: f32) -> Vec<f32> {
        let input = [level; BLOCK];
        let mut out = Vec::new();
        for _ in 0..blocks {
            let mut o = [0.0; BLOCK];
            c.process(&input, &mut o);
            out.extend_from_slice(&o);
        }
        out
    }

    #[test]
    fn a_chain_can_move_between_threads() {
        fn send<T: Send>() {}
        send::<Chain>(); // a plugin builds a chain off the audio thread and hands it over
    }

    #[test]
    fn an_empty_board_passes_audio_through() {
        let mut c = Chain::new(48_000.0, registry());
        c.set_slots(&[]);
        assert!(run(&mut c, 2, 0.25).iter().all(|v| *v == 0.25));
    }

    #[test]
    fn a_gain_slot_scales_and_a_bypassed_one_does_not() {
        let mut c = Chain::new(48_000.0, registry());
        c.set_slots(&[slot("a", "gain@1", false, Some(2.0))]);
        assert!((run(&mut c, 1, 0.25)[10] - 0.5).abs() < 1e-6);
        let mut c = Chain::new(48_000.0, registry());
        c.set_slots(&[slot("a", "gain@1", true, Some(2.0))]);
        assert!((run(&mut c, 1, 0.25)[10] - 0.25).abs() < 1e-6);
    }

    #[test]
    fn a_knob_move_glides_instead_of_jumping() {
        let mut c = Chain::new(48_000.0, registry());
        c.set_slots(&[slot("a", "gain@1", false, Some(1.0))]);
        run(&mut c, 2, 1.0);
        c.set_slots(&[slot("a", "gain@1", false, Some(3.0))]);
        let out = run(&mut c, 40, 1.0);
        assert!(
            out[0] > 1.0 && out[0] < 1.5,
            "first block starts near the old gain: {}",
            out[0]
        );
        assert!(
            (out[out.len() - 1] - 3.0).abs() < 0.01,
            "and settles on the new one"
        );
        assert!(
            out.windows(2).all(|w| w[1] >= w[0] - 1e-6),
            "monotonic, no overshoot"
        );
    }

    #[test]
    fn set_param_glides_to_the_new_value_and_clamps_it() {
        let mut c = Chain::new(48_000.0, registry());
        c.set_slots(&[slot("a", "gain@1", false, Some(1.0))]);
        run(&mut c, 2, 1.0);
        assert!(c.set_param("a", "g", 3.0));
        let out = run(&mut c, 40, 1.0);
        assert!(out[0] > 1.0 && out[0] < 1.5, "glides: {}", out[0]);
        assert!((out[out.len() - 1] - 3.0).abs() < 0.01);
        assert!(c.set_param("a", "g", 99.0));
        assert!(
            (run(&mut c, 60, 1.0)[7000] - 4.0).abs() < 0.01,
            "clamped to the range"
        );
        assert!(!c.set_param("nope", "g", 1.0) && !c.set_param("a", "nope", 1.0));
    }

    #[test]
    fn a_params_value_is_clamped_to_its_range() {
        let mut c = Chain::new(48_000.0, registry());
        c.set_slots(&[slot("a", "gain@1", false, Some(99.0))]);
        assert!((run(&mut c, 1, 1.0)[5] - 4.0).abs() < 1e-6);
    }

    #[test]
    fn toggling_bypass_fades_through_silence_without_a_step() {
        let mut c = Chain::new(48_000.0, registry());
        c.set_slots(&[slot("a", "gain@1", false, Some(2.0))]);
        run(&mut c, 2, 0.25);
        c.set_slots(&[slot("a", "gain@1", true, Some(2.0))]);
        let out = run(&mut c, 8, 0.25);
        let biggest_step = out
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0, f32::max);
        assert!(biggest_step < 0.01, "no click: step {biggest_step}");
        assert!(out.iter().any(|v| v.abs() < 0.01), "dips to near silence");
        assert!(
            (out[out.len() - 1] - 0.25).abs() < 1e-6,
            "ends dry: {:?}",
            &out[out.len() - 4..]
        );
    }

    #[test]
    fn an_unknown_module_is_a_fault_and_the_rest_keeps_playing() {
        let mut c = Chain::new(48_000.0, registry());
        c.set_slots(&[
            slot("x", "nope@1", false, None),
            slot("a", "gain@1", false, Some(2.0)),
        ]);
        assert!((run(&mut c, 1, 0.25)[0] - 0.5).abs() < 1e-6);
        assert_eq!(c.faults.len(), 1);
        assert_eq!(c.faults[0].slot_id, "x");
    }

    #[test]
    fn a_module_that_emits_nan_is_skipped_so_output_stays_finite() {
        let mut c = Chain::new(48_000.0, registry());
        c.set_slots(&[slot("n", "nan@1", false, None)]);
        let out = run(&mut c, 2, 0.25);
        assert!(out.iter().all(|v| v.is_finite() && *v == 0.25));
        assert_eq!(c.faults.len(), 1);
    }
}

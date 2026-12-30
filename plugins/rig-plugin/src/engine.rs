//! The host-agnostic half of the plugin: presets, the 128-frame block adapter, trims and a preset swap
//! with a crossfade. Nothing here knows about nih-plug, so the tests drive it like a host would with
//! buffers of any size. `Engine::process` allocates nothing; building a `ChainSet` does, so it is done
//! off the audio thread and handed over with `Engine::install`.

use rig_core::chain::{Chain, Slot, BLOCK};
use rig_core::modules::registry;
use serde_json::Value;
use std::collections::HashMap;

/// The shipped presets, a snapshot the TypeScript tests keep in step with `presets.ts`.
const PRESETS_JSON: &str =
    include_str!("../../../packages/dsp-host/test-data/presets/presets.json");

/// Frames of delay the block adapter adds: report this to the host.
pub const LATENCY: usize = BLOCK;
/// A preset swap crossfades over this many frames (10.7 ms at 48 kHz).
const FADE_FRAMES: usize = 4 * BLOCK;

#[derive(Clone)]
pub struct Preset {
    pub id: String,
    pub name: String,
    pub slots: Vec<Slot>,
}

pub fn presets() -> Vec<Preset> {
    let v: Value = serde_json::from_str(PRESETS_JSON).expect("presets.json");
    v.as_array()
        .expect("presets.json is an array")
        .iter()
        .map(|p| Preset {
            id: p["id"].as_str().unwrap().into(),
            name: p["name"].as_str().unwrap().into(),
            slots: p["slots"]
                .as_array()
                .unwrap()
                .iter()
                .map(|s| Slot {
                    id: s["id"].as_str().unwrap().into(),
                    module: s["module"].as_str().unwrap().into(),
                    bypass: s["bypass"].as_bool().unwrap(),
                    params: s["params"]
                        .as_object()
                        .unwrap()
                        .iter()
                        .map(|(k, v)| (k.clone(), v.as_f64().unwrap()))
                        .collect::<HashMap<_, _>>(),
                })
                .collect(),
        })
        .collect()
}

/// Knob offsets on top of the preset, all neutral at zero so a preset sounds as shipped.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Trims {
    /// -1..1: scales the amp's gain by 2^(2x), a factor of 0.25 to 4.
    pub gain: f64,
    /// Added to the amp's tone knobs (their range is 0..1; the chain clamps).
    pub bass: f64,
    pub mid: f64,
    pub treble: f64,
    /// Scales the power amp's master by this many dB.
    pub master_db: f64,
}

#[derive(Clone, Copy)]
enum How {
    GainFactor,
    Add(fn(&Trims) -> f64),
    MasterDb,
}

struct Target {
    slot: String,
    param: &'static str,
    base: f64,
    how: How,
}

impl Target {
    fn value(&self, t: &Trims) -> f64 {
        match self.how {
            How::GainFactor => self.base * 2f64.powf(2.0 * t.gain),
            How::Add(f) => self.base + f(t),
            How::MasterDb => self.base * 10f64.powf(t.master_db / 20.0),
        }
    }
}

/// A preset built for one sample rate and channel count: a chain per channel.
pub struct ChainSet {
    chains: Vec<Chain>,
    targets: Vec<Target>,
}

impl ChainSet {
    /// Builds the chains. Allocates; never call it from the audio thread.
    pub fn build(preset: &Preset, sample_rate: f64, channels: usize) -> Box<ChainSet> {
        let defs = registry();
        let base = |slot: &Slot, param: &str| -> f64 {
            slot.params.get(param).copied().unwrap_or_else(|| {
                defs.iter()
                    .find(|d| d.id == slot.module)
                    .and_then(|d| d.params.iter().find(|p| p.id == param))
                    .map_or(0.0, |p| p.default)
            })
        };
        let mut targets = Vec::new();
        for s in &preset.slots {
            let mut add = |param: &'static str, how: How| {
                targets.push(Target {
                    slot: s.id.clone(),
                    param,
                    base: base(s, param),
                    how,
                });
            };
            if s.module == "preamp@1" || s.module == "amp@1" {
                add("gain", How::GainFactor);
                add("bass", How::Add(|t| t.bass));
                add("mid", How::Add(|t| t.mid));
                add("treble", How::Add(|t| t.treble));
            }
            if s.module == "poweramp@1" || s.module == "amp@1" {
                add("master", How::MasterDb);
            }
        }
        let chains = (0..channels)
            .map(|_| {
                let mut c = Chain::new(sample_rate, registry());
                c.set_slots(&preset.slots);
                c
            })
            .collect();
        Box::new(ChainSet { chains, targets })
    }

    fn apply(&mut self, t: &Trims) {
        for chain in &mut self.chains {
            for target in &self.targets {
                chain.set_param(&target.slot, target.param, target.value(t));
            }
        }
    }
}

struct Lane {
    input: [f32; BLOCK],
    output: [f32; BLOCK],
    filled: usize,
}

pub struct Engine {
    active: Box<ChainSet>,
    /// The set being faded out after an `install`.
    fading: Option<Box<ChainSet>>,
    /// A set whose fade ended, waiting for the host glue to free it off the audio thread.
    finished: Option<Box<ChainSet>>,
    fade_left: usize,
    trims: Trims,
    lanes: Vec<Lane>,
    in_gain: f64,
    out_gain: f64,
    in_target: f64,
    out_target: f64,
    smooth: f64,
    fresh: [f32; BLOCK],
    old: [f32; BLOCK],
}

impl Engine {
    pub fn new(mut set: Box<ChainSet>, sample_rate: f64) -> Self {
        let channels = set.chains.len();
        set.apply(&Trims::default());
        Self {
            active: set,
            fading: None,
            finished: None,
            fade_left: 0,
            trims: Trims::default(),
            lanes: (0..channels)
                .map(|_| Lane {
                    input: [0.0; BLOCK],
                    output: [0.0; BLOCK],
                    filled: 0,
                })
                .collect(),
            in_gain: 1.0,
            out_gain: 1.0,
            in_target: 1.0,
            out_target: 1.0,
            smooth: 1.0 - (-1.0 / (0.01 * sample_rate)).exp(),
            fresh: [0.0; BLOCK],
            old: [0.0; BLOCK],
        }
    }

    pub fn channels(&self) -> usize {
        self.lanes.len()
    }

    /// Swap in a new preset with a crossfade. Returns a set that is no longer needed (a fade that was
    /// still running), to be freed off the audio thread.
    pub fn install(&mut self, mut set: Box<ChainSet>) -> Option<Box<ChainSet>> {
        set.apply(&self.trims);
        let displaced = self.fading.take();
        self.fading = Some(std::mem::replace(&mut self.active, set));
        self.fade_left = FADE_FRAMES;
        displaced
    }

    /// A set whose crossfade ended: free it off the audio thread.
    pub fn take_finished(&mut self) -> Option<Box<ChainSet>> {
        self.finished.take()
    }

    pub fn set_trims(&mut self, t: Trims) {
        if t == self.trims {
            return;
        }
        self.trims = t;
        self.active.apply(&t);
        if let Some(f) = &mut self.fading {
            f.apply(&t);
        }
    }

    pub fn set_gains_db(&mut self, input: f64, output: f64) {
        self.in_target = 10f64.powf(input / 20.0);
        self.out_target = 10f64.powf(output / 20.0);
    }

    /// Process any number of frames in place. Output lags input by `LATENCY` frames.
    pub fn process(&mut self, channels: &mut [&mut [f32]]) {
        let frames = channels.iter().map(|c| c.len()).min().unwrap_or(0);
        for n in 0..frames {
            self.in_gain += self.smooth * (self.in_target - self.in_gain);
            self.out_gain += self.smooth * (self.out_target - self.out_gain);
            let mut full = false;
            for (lane, ch) in self.lanes.iter_mut().zip(channels.iter_mut()) {
                let x = ch[n];
                ch[n] = (lane.output[lane.filled] as f64 * self.out_gain) as f32;
                lane.input[lane.filled] = (x as f64 * self.in_gain) as f32;
                lane.filled += 1;
                full = lane.filled == BLOCK;
            }
            if full {
                self.run_blocks();
            }
        }
    }

    fn run_blocks(&mut self) {
        for (k, lane) in self.lanes.iter_mut().enumerate() {
            lane.filled = 0;
            self.active.chains[k].process(&lane.input, &mut self.fresh);
            match &mut self.fading {
                Some(old) if self.fade_left > 0 => {
                    old.chains[k].process(&lane.input, &mut self.old);
                    for i in 0..BLOCK {
                        let w = self.fade_left.saturating_sub(i) as f64 / FADE_FRAMES as f64;
                        lane.output[i] =
                            (self.fresh[i] as f64 * (1.0 - w) + self.old[i] as f64 * w) as f32;
                    }
                }
                _ => lane.output = self.fresh,
            }
        }
        if self.fading.is_some() {
            self.fade_left = self.fade_left.saturating_sub(BLOCK);
            if self.fade_left == 0 && self.finished.is_none() {
                self.finished = self.fading.take();
            }
        }
    }
}

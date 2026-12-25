//! The rig as a CLAP effect (ADR-0010): the same board engine as the browser, run natively. The
//! controls are the host's generic ones (ADR-0011): a preset choice, input and output level, and five
//! trims that start at zero so a preset sounds as shipped.

#[cfg(feature = "editor")]
pub mod editor;
pub mod engine;
pub mod table;
#[cfg(feature = "vst3")]
pub mod vst3;

use engine::{presets, ChainSet, Engine, Preset, Trims, LATENCY};
use nih_plug::prelude::*;
use std::num::NonZeroU32;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

/// Peak levels of the last audio block, written by the audio thread and read by the editor.
#[derive(Default)]
pub struct Meters {
    pub input: AtomicU32,
    pub output: AtomicU32,
}

impl Meters {
    fn store(slot: &AtomicU32, buffer: &[&mut [f32]]) {
        let peak = buffer
            .iter()
            .flat_map(|c| c.iter())
            .fold(0.0f32, |m, v| m.max(v.abs()));
        slot.store(peak.to_bits(), Ordering::Relaxed);
    }
    pub fn peaks(&self) -> (f32, f32) {
        (
            f32::from_bits(self.input.load(Ordering::Relaxed)),
            f32::from_bits(self.output.load(Ordering::Relaxed)),
        )
    }
}

#[derive(Params)]
pub struct RigParams {
    #[persist = "editor"]
    #[cfg(feature = "editor")]
    pub editor_state: Arc<nih_plug_egui::EguiState>,
    #[id = "preset"]
    pub preset: IntParam,
    #[id = "in"]
    pub input: FloatParam,
    #[id = "out"]
    pub output: FloatParam,
    #[id = "gain"]
    pub gain: FloatParam,
    #[id = "bass"]
    pub bass: FloatParam,
    #[id = "mid"]
    pub mid: FloatParam,
    #[id = "treble"]
    pub treble: FloatParam,
    #[id = "master"]
    pub master: FloatParam,
}

fn float(i: usize) -> FloatParam {
    let d = &table::PARAMS[i];
    let p = FloatParam::new(
        d.name,
        d.default as f32,
        FloatRange::Linear {
            min: d.min as f32,
            max: d.max as f32,
        },
    );
    if d.unit.is_empty() {
        p.with_step_size(0.01)
            .with_value_to_string(formatters::v2s_f32_rounded(2))
    } else {
        p.with_unit(" dB")
            .with_value_to_string(formatters::v2s_f32_rounded(1))
    }
}

impl Default for RigParams {
    fn default() -> Self {
        let names: Arc<Vec<String>> = Arc::new(presets().into_iter().map(|p| p.name).collect());
        let shown = names.clone();
        let parsed = names.clone();
        let d = &table::PARAMS[0];
        Self {
            #[cfg(feature = "editor")]
            editor_state: nih_plug_egui::EguiState::from_size(editor::WIDTH, editor::HEIGHT),
            preset: IntParam::new(
                d.name,
                d.default as i32,
                IntRange::Linear {
                    min: d.min as i32,
                    max: d.max as i32,
                },
            )
            .with_value_to_string(Arc::new(move |v| {
                shown.get(v as usize).cloned().unwrap_or_default()
            }))
            .with_string_to_value(Arc::new(move |s| {
                let s = s.trim();
                parsed
                    .iter()
                    .position(|n| n.eq_ignore_ascii_case(s))
                    .map(|i| i as i32)
                    .or_else(|| s.parse().ok())
            })),
            input: float(1),
            output: float(2),
            gain: float(3),
            bass: float(4),
            mid: float(5),
            treble: float(6),
            master: float(7),
        }
    }
}

pub enum Task {
    /// Build preset `n` for the current rate and channel count.
    Build(usize),
    /// Drop a set that is no longer used, off the audio thread.
    Free(Box<ChainSet>),
}

type Mailbox = Arc<Mutex<Option<Box<ChainSet>>>>;

pub struct RigPlugin {
    params: Arc<RigParams>,
    meters: Arc<Meters>,
    bank: Arc<Vec<Preset>>,
    engine: Option<Engine>,
    /// Sample rate and channels of the current `initialize`, shared with the build task.
    format: Arc<Mutex<(f64, usize)>>,
    mailbox: Mailbox,
    requested: usize,
}

impl Default for RigPlugin {
    fn default() -> Self {
        Self {
            params: Arc::new(RigParams::default()),
            meters: Arc::new(Meters::default()),
            bank: Arc::new(presets()),
            engine: None,
            format: Arc::new(Mutex::new((48_000.0, 2))),
            mailbox: Arc::new(Mutex::new(None)),
            requested: 0,
        }
    }
}

impl Plugin for RigPlugin {
    const NAME: &'static str = "Virtual Guitar Rig";
    const VENDOR: &'static str = "v-guitar-rig";
    const URL: &'static str = "https://github.com/leejianrong/v-guitar-rig";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(2),
            main_output_channels: NonZeroU32::new(2),
            ..AudioIOLayout::const_default()
        },
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(1),
            main_output_channels: NonZeroU32::new(1),
            ..AudioIOLayout::const_default()
        },
    ];

    type SysExMessage = ();
    type BackgroundTask = Task;

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    #[cfg(feature = "editor")]
    fn editor(&mut self, _executor: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        editor::create(self.params.clone(), self.meters.clone(), self.bank.clone())
    }

    fn task_executor(&mut self) -> TaskExecutor<Self> {
        let bank = self.bank.clone();
        let format = self.format.clone();
        let mailbox = self.mailbox.clone();
        Box::new(move |task| match task {
            Task::Build(n) => {
                let (rate, channels) = *format.lock().unwrap();
                let set = ChainSet::build(&bank[n.min(bank.len() - 1)], rate, channels);
                *mailbox.lock().unwrap() = Some(set); // a set nobody collected is dropped here
            }
            Task::Free(set) => drop(set),
        })
    }

    fn initialize(
        &mut self,
        layout: &AudioIOLayout,
        config: &BufferConfig,
        ctx: &mut impl InitContext<Self>,
    ) -> bool {
        let channels = layout.main_input_channels.map_or(2, |c| c.get() as usize);
        let rate = config.sample_rate as f64;
        *self.format.lock().unwrap() = (rate, channels);
        self.requested = self.params.preset.value() as usize;
        let set = ChainSet::build(&self.bank[self.requested], rate, channels);
        self.engine = Some(Engine::new(set, rate));
        ctx.set_latency_samples(LATENCY as u32);
        true
    }

    fn reset(&mut self) {
        // rebuilt on the next `initialize`; a host calls reset after a transport jump, where the tail
        // of the old signal is harmless
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        _aux: &mut AuxiliaryBuffers,
        ctx: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        let Some(engine) = &mut self.engine else {
            return ProcessStatus::Normal;
        };
        let want = self.params.preset.value() as usize;
        if want != self.requested {
            self.requested = want;
            ctx.execute_background(Task::Build(want));
        }
        if let Ok(mut slot) = self.mailbox.try_lock() {
            if let Some(set) = slot.take() {
                drop(slot);
                if let Some(old) = engine.install(set) {
                    ctx.execute_background(Task::Free(old));
                }
            }
        }
        if let Some(done) = engine.take_finished() {
            ctx.execute_background(Task::Free(done));
        }
        let p = &self.params;
        engine.set_trims(Trims {
            gain: p.gain.value() as f64,
            bass: p.bass.value() as f64,
            mid: p.mid.value() as f64,
            treble: p.treble.value() as f64,
            master_db: p.master.value() as f64,
        });
        engine.set_gains_db(p.input.value() as f64, p.output.value() as f64);
        let channels = buffer.as_slice();
        Meters::store(&self.meters.input, channels);
        engine.process(channels);
        Meters::store(&self.meters.output, buffer.as_slice());
        ProcessStatus::Normal
    }
}

impl ClapPlugin for RigPlugin {
    const CLAP_ID: &'static str = "com.github.leejianrong.v-guitar-rig";
    const CLAP_DESCRIPTION: Option<&'static str> =
        Some("Guitar pedals, amp and cab modelled from circuits and captures");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::AudioEffect,
        ClapFeature::Distortion,
        ClapFeature::Stereo,
        ClapFeature::Mono,
    ];
}

nih_export_clap!(RigPlugin);

//! A CLAP effect that runs rig-core's diode clipper circuit solver on the host's audio, natively.
//! It answers one question for ADR-0010: can the Rust core live inside a DAW plugin as it is?

use nih_plug::prelude::*;
use rig_core::Circuit;
use std::num::NonZeroU32;
use std::sync::Arc;

const CLIPPER: &str = "* diode clipper (2.2k + 10n lowpass into antiparallel 1N4148)
V vin in 0 IN 10
R r1 in out 2.2k
C c1 out 0 10n
D d1 out 0 1N4148
D d2 0 out 1N4148
OUT out 1.4
";

#[derive(Params)]
struct SpikeParams {
    #[id = "drive"]
    drive: FloatParam,
}

struct Spike {
    params: Arc<SpikeParams>,
    circuits: Vec<Circuit>,
    scratch: Vec<f32>,
    out: Vec<f32>,
}

impl Default for Spike {
    fn default() -> Self {
        Self {
            params: Arc::new(SpikeParams {
                drive: FloatParam::new(
                    "Drive",
                    0.0,
                    FloatRange::Linear { min: -12.0, max: 24.0 },
                )
                .with_unit(" dB"),
            }),
            circuits: Vec::new(),
            scratch: Vec::new(),
            out: Vec::new(),
        }
    }
}

impl Plugin for Spike {
    const NAME: &'static str = "Rig Clipper Spike";
    const VENDOR: &'static str = "v-guitar-rig";
    const URL: &'static str = "https://github.com/leejianrong/v-guitar-rig";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = "0.0.0";

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[AudioIOLayout {
        main_input_channels: NonZeroU32::new(2),
        main_output_channels: NonZeroU32::new(2),
        ..AudioIOLayout::const_default()
    }];

    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn initialize(
        &mut self,
        layout: &AudioIOLayout,
        config: &BufferConfig,
        _ctx: &mut impl InitContext<Self>,
    ) -> bool {
        let channels = layout.main_input_channels.map_or(2, |c| c.get() as usize);
        self.circuits = (0..channels)
            .map(|_| Circuit::new(CLIPPER, config.sample_rate as f64, 4).expect("netlist"))
            .collect();
        let max = config.max_buffer_size as usize;
        self.scratch = vec![0.0; max];
        self.out = vec![0.0; max];
        true
    }

    fn reset(&mut self) {
        for c in &mut self.circuits {
            c.reset();
        }
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        _aux: &mut AuxiliaryBuffers,
        _ctx: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        let gain = util::db_to_gain(self.params.drive.value());
        for (ch, samples) in buffer.as_slice().iter_mut().enumerate() {
            let n = samples.len();
            for (s, d) in samples.iter().zip(&mut self.scratch[..n]) {
                *d = *s * gain;
            }
            self.circuits[ch].process(&self.scratch[..n], &mut self.out[..n]);
            samples.copy_from_slice(&self.out[..n]);
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for Spike {
    const CLAP_ID: &'static str = "com.github.leejianrong.v-guitar-rig.clipper-spike";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("rig-core diode clipper, native");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Distortion];
}

nih_export_clap!(Spike);

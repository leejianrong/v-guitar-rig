//! The parameter list every plugin format shares: ids, ranges and defaults live here once, so the
//! CLAP parameters (nih-plug) and the VST3 ones cannot drift apart. A test compares them.

/// Number of shipped presets; a test checks it against the preset bank.
pub const PRESET_COUNT: usize = 13;

pub struct ParamDef {
    pub id: &'static str,
    pub name: &'static str,
    pub unit: &'static str,
    pub min: f64,
    pub max: f64,
    pub default: f64,
    /// 0 for a continuous knob, else the number of steps (a stepped choice has `max - min` steps).
    pub steps: u32,
}

pub const PARAMS: [ParamDef; 8] = [
    ParamDef {
        id: "preset",
        name: "Preset",
        unit: "",
        min: 0.0,
        max: (PRESET_COUNT - 1) as f64,
        default: 0.0,
        steps: (PRESET_COUNT - 1) as u32,
    },
    ParamDef {
        id: "in",
        name: "Input",
        unit: "dB",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        steps: 0,
    },
    ParamDef {
        id: "out",
        name: "Output",
        unit: "dB",
        min: -24.0,
        max: 12.0,
        default: 0.0,
        steps: 0,
    },
    ParamDef {
        id: "gain",
        name: "Gain trim",
        unit: "",
        min: -1.0,
        max: 1.0,
        default: 0.0,
        steps: 0,
    },
    ParamDef {
        id: "bass",
        name: "Bass trim",
        unit: "",
        min: -0.5,
        max: 0.5,
        default: 0.0,
        steps: 0,
    },
    ParamDef {
        id: "mid",
        name: "Mid trim",
        unit: "",
        min: -0.5,
        max: 0.5,
        default: 0.0,
        steps: 0,
    },
    ParamDef {
        id: "treble",
        name: "Treble trim",
        unit: "",
        min: -0.5,
        max: 0.5,
        default: 0.0,
        steps: 0,
    },
    ParamDef {
        id: "master",
        name: "Master trim",
        unit: "dB",
        min: -12.0,
        max: 12.0,
        default: 0.0,
        steps: 0,
    },
];

impl ParamDef {
    pub fn to_plain(&self, normalized: f64) -> f64 {
        let v = self.min + (self.max - self.min) * normalized.clamp(0.0, 1.0);
        if self.steps > 0 {
            v.round()
        } else {
            v
        }
    }

    pub fn to_normalized(&self, plain: f64) -> f64 {
        ((plain - self.min) / (self.max - self.min)).clamp(0.0, 1.0)
    }

    pub fn default_normalized(&self) -> f64 {
        self.to_normalized(self.default)
    }
}

/// The trims and gains a block of normalized values means, in `PARAMS` order.
pub fn plain_values(normalized: &[f64; 8]) -> [f64; 8] {
    std::array::from_fn(|i| PARAMS[i].to_plain(normalized[i]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_and_normalized_round_trip() {
        for d in &PARAMS {
            for t in [0.0, 0.3, 0.5, 1.0] {
                let plain = d.to_plain(t);
                let back = d.to_plain(d.to_normalized(plain));
                assert!(
                    (back - plain).abs() < 1e-9,
                    "{}: {plain} came back as {back}",
                    d.id
                );
            }
            assert_eq!(d.to_normalized(d.min), 0.0);
            assert_eq!(d.to_normalized(d.max), 1.0);
            assert!((d.to_plain(d.default_normalized()) - d.default).abs() < 1e-9);
        }
    }

    #[test]
    fn a_stepped_choice_lands_on_whole_presets() {
        let p = &PARAMS[0];
        assert_eq!(p.to_plain(0.5 / 12.0 + 0.001), 1.0);
        assert_eq!(p.to_plain(1.0), 12.0);
    }
}

//! What a host sees and saves: the parameter list, and that its state survives a save and a load.

use nih_plug::prelude::*;
use rig_plugin::RigParams;

fn ids(p: &RigParams) -> Vec<String> {
    p.param_map().into_iter().map(|(id, _, _)| id).collect()
}

#[test]
fn the_host_sees_the_preset_and_the_knobs_with_stable_ids() {
    let p = RigParams::default();
    assert_eq!(
        ids(&p),
        ["preset", "in", "out", "gain", "bass", "mid", "treble", "master"]
    );
}

#[test]
fn the_preset_parameter_shows_the_preset_names() {
    let p = RigParams::default();
    let (_, ptr, _) = p.param_map().into_iter().next().unwrap();
    let at = |plain: i32| unsafe {
        ptr.normalized_value_to_string(p.preset.preview_normalized(plain), false)
    };
    assert_eq!(at(0), "Glass Clean");
    assert_eq!(at(12), "Captured Amp");
    assert_eq!(p.preset.preview_plain(1.0), 12, "thirteen presets");
}

/// clap-validator found that typing a preset name did nothing: every parameter must convert text back to
/// a value, or none may.
#[test]
fn a_preset_name_typed_by_the_host_selects_that_preset() {
    let p = RigParams::default();
    let (_, ptr, _) = p.param_map().into_iter().next().unwrap();
    for (name, plain) in [
        ("Glass Clean", 0),
        ("captured amp", 12),
        (" Blue Crunch ", 1),
    ] {
        let n = unsafe { ptr.string_to_normalized_value(name) }
            .unwrap_or_else(|| panic!("{name:?} did not parse"));
        assert_eq!(p.preset.preview_plain(n), plain, "{name:?}");
    }
    assert!(unsafe { ptr.string_to_normalized_value("no such amp") }.is_none());
}

/// A host saves each parameter's value and restores it through its normalized form. nih-plug keeps the
/// setter private to its wrappers, so this checks the conversion in both directions, which is where a
/// range or step mistake would lose a value.
#[test]
fn values_survive_the_normalized_round_trip_a_host_save_goes_through() {
    let p = RigParams::default();
    let back = |norm: f32, f: &dyn Fn(f32) -> f32| f(norm);
    for plain in [0, 1, 6, 12] {
        let n = p.preset.preview_normalized(plain);
        assert_eq!(p.preset.preview_plain(n), plain, "preset {plain}");
    }
    let floats = [
        (&p.input, -12.0f32, 12.0f32),
        (&p.output, -24.0, 12.0),
        (&p.gain, -1.0, 1.0),
        (&p.bass, -0.5, 0.5),
        (&p.mid, -0.5, 0.5),
        (&p.treble, -0.5, 0.5),
        (&p.master, -12.0, 12.0),
    ];
    for (param, min, max) in floats {
        for t in [0.0f32, 0.25, 0.5, 0.9, 1.0] {
            let plain = min + (max - min) * t;
            let again = back(param.preview_normalized(plain), &|n| param.preview_plain(n));
            assert!(
                (again - plain).abs() < 0.011,
                "{plain} came back as {again}"
            );
        }
        assert_eq!(param.preview_normalized(min), 0.0);
        assert_eq!(param.preview_normalized(max), 1.0);
    }
    assert_eq!(p.gain.value(), 0.0, "every trim starts neutral");
    assert_eq!(p.preset.value(), 0);
}

/// CLAP (nih-plug) and VST3 build their parameters from one table; this is what keeps the two from drifting.
#[test]
fn the_clap_parameters_match_the_shared_table() {
    use rig_plugin::table::{PARAMS, PRESET_COUNT};
    let p = RigParams::default();
    assert_eq!(rig_plugin::engine::presets().len(), PRESET_COUNT);
    assert_eq!(ids(&p), PARAMS.map(|d| d.id));
    let floats = [
        &p.input, &p.output, &p.gain, &p.bass, &p.mid, &p.treble, &p.master,
    ];
    for (param, d) in floats.into_iter().zip(&PARAMS[1..]) {
        assert_eq!(param.preview_plain(0.0) as f64, d.min, "{} min", d.id);
        assert_eq!(param.preview_plain(1.0) as f64, d.max, "{} max", d.id);
        assert_eq!(
            param.default_plain_value() as f64,
            d.default,
            "{} default",
            d.id
        );
    }
    assert_eq!(p.preset.preview_plain(1.0) as f64, PARAMS[0].max);
}

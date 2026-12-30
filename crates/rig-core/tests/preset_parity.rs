//! The parity gate of ADR-0010: every shipped preset, rendered by the Rust Chain, must match what the
//! TypeScript Chain renders (`packages/dsp-host/src/presets.golden.int.test.ts` fails if the TS side
//! drifts or if the presets change without the snapshot). One engine, two implementations.

use rig_core::chain::{Chain, Slot, BLOCK};
use rig_core::modules::registry;
use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;

mod common;

fn dir() -> PathBuf {
    common::data("presets")
}

fn f32s(name: &str) -> Vec<f32> {
    common::f32s(&dir(), name)
}

fn slots(v: &Value) -> Vec<Slot> {
    v.as_array()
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
        .collect()
}

fn rms_db(x: &[f32]) -> f64 {
    let ms = x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len() as f64;
    10.0 * ms.max(1e-20).log10()
}

#[test]
fn every_shipped_preset_matches_the_typescript_chain() {
    let presets: Value =
        serde_json::from_slice(&std::fs::read(dir().join("presets.json")).unwrap()).unwrap();
    let presets = presets.as_array().unwrap();
    assert_eq!(presets.len(), 13, "all thirteen shipped presets");
    let input = f32s("input.f32");
    assert_eq!(input.len() % BLOCK, 0);
    for p in presets {
        let id = p["id"].as_str().unwrap();
        let mut chain = Chain::new(48_000.0, registry());
        chain.set_slots(&slots(&p["slots"]));
        let mut out = vec![0.0f32; input.len()];
        for b in 0..input.len() / BLOCK {
            let r = b * BLOCK..(b + 1) * BLOCK;
            chain.process(&input[r.clone()], &mut out[r]);
        }
        assert!(chain.faults.is_empty(), "{id}: {:?}", chain.faults);
        // the WASM render is diffed against this one in packages/dsp-host (`make test-integration`)
        if let Ok(dir) = std::env::var("RIG_NATIVE_RENDERS") {
            let bytes: Vec<u8> = out.iter().flat_map(|v| v.to_le_bytes()).collect();
            std::fs::write(PathBuf::from(dir).join(format!("{id}.f32")), bytes).unwrap();
        }
        let want = f32s(&format!("{id}.f32"));
        assert_eq!(out.len(), want.len(), "{id}: length");
        let worst = out
            .iter()
            .zip(&want)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f32::max);
        let level = (rms_db(&out) - rms_db(&want)).abs();
        eprintln!("{id}: worst sample error {worst:.2e}, level difference {level:.5} dB");
        assert!(worst < 1e-5, "{id}: worst sample error {worst}");
        assert!(level < 0.001, "{id}: level differs by {level} dB");
    }
}

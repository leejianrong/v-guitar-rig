//! The Rust ports must reproduce what the TypeScript modules render and declare
//! (`packages/dsp-host/src/modules.golden.test.ts` fails if the TS side drifts). ADR-0010.

use rig_core::biquad::{Biquad, Kind};
use rig_core::chain::{Chain, ModuleDef, ParamSpec, Processor, Slot, Taper, BLOCK};
use rig_core::modules::registry;
use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../packages/dsp-host/test-data/modules")
}

fn f32s(name: &str) -> Vec<f32> {
    let bytes = std::fs::read(dir().join(name)).unwrap();
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect()
}

fn json(name: &str) -> Value {
    serde_json::from_slice(&std::fs::read(dir().join(name)).unwrap()).unwrap()
}

/// The test module the TypeScript golden test defines to cover the biquad in all five kinds.
struct BiquadModule(Biquad, f64);
impl Processor for BiquadModule {
    fn process(&mut self, input: &[f32], output: &mut [f32], p: &[f64]) {
        let kind = [Kind::Low, Kind::High, Kind::Peak, Kind::Lp, Kind::Hp][p[0].round() as usize];
        self.0.design(kind, p[1], self.1, p[2], p[3]);
        for (o, i) in output.iter_mut().zip(input) {
            *o = self.0.run(*i as f64) as f32;
        }
    }
}

fn all_modules() -> Vec<ModuleDef> {
    let mut r = registry();
    r.push(ModuleDef::new(
        "bq@1",
        vec![
            ParamSpec::new("kind", 0.0, 4.0, 0.0),
            ParamSpec::new("hz", 20.0, 20000.0, 1000.0),
            ParamSpec::new("gain", -24.0, 24.0, 0.0),
            ParamSpec::new("q", 0.1, 10.0, 0.7),
        ],
        |sr| Ok(Box::new(BiquadModule(Biquad::new(), sr))),
    ));
    r
}

#[test]
fn every_case_matches_the_typescript_module() {
    let cases = json("cases.json");
    let blocks = cases["blocks"].as_u64().unwrap() as usize;
    let input = f32s("input.f32");
    for case in cases["cases"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let slot = |id: String, module: &Value, params: &Value| Slot {
            id,
            module: module.as_str().unwrap().into(),
            bypass: false,
            params: params
                .as_object()
                .unwrap()
                .iter()
                .map(|(k, v)| (k.clone(), v.as_f64().unwrap()))
                .collect::<HashMap<_, _>>(),
        };
        let slots: Vec<Slot> = match case["chain"].as_array() {
            Some(c) => c
                .iter()
                .enumerate()
                .map(|(i, s)| slot(format!("m{i}"), &s["module"], &s["params"]))
                .collect(),
            None => vec![slot("m0".into(), &case["module"], &case["params"])],
        };
        let mut chain = Chain::new(cases["sampleRate"].as_f64().unwrap(), all_modules());
        chain.set_slots(&slots);
        let events: Vec<(usize, HashMap<String, f64>)> = case["events"]
            .as_array()
            .map(|e| {
                e.iter()
                    .map(|e| {
                        let params = e["params"].as_object().unwrap();
                        let params = params.iter().map(|(k, v)| (k.clone(), v.as_f64().unwrap()));
                        (e["block"].as_u64().unwrap() as usize, params.collect())
                    })
                    .collect()
            })
            .unwrap_or_default();
        let mut slots = slots;
        let mut out = vec![0.0f32; blocks * BLOCK];
        for b in 0..blocks {
            for (at, params) in &events {
                if *at == b {
                    slots[0].params.extend(params.clone());
                    chain.set_slots(&slots);
                }
            }
            let r = b * BLOCK..(b + 1) * BLOCK;
            chain.process(&input[r.clone()], &mut out[r]);
        }
        assert!(chain.faults.is_empty(), "{name}: {:?}", chain.faults);
        let want = f32s(&format!("{name}.f32"));
        assert_eq!(out.len(), want.len(), "{name}: length");
        let worst = out
            .iter()
            .zip(&want)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f32::max);
        assert!(worst < 1e-6, "{name}: worst difference {worst}");
    }
}

#[test]
fn the_schema_equals_the_typescript_registry() {
    let schema = json("schema.json");
    let reg = registry();
    assert_eq!(schema.as_object().unwrap().len(), reg.len(), "same modules");
    for def in &reg {
        let want = schema[&def.id]
            .as_array()
            .unwrap_or_else(|| panic!("{} not in the TS registry", def.id));
        assert_eq!(want.len(), def.params.len(), "{}: param count", def.id);
        for (w, p) in want.iter().zip(&def.params) {
            let ctx = format!("{}.{}", def.id, p.id);
            assert_eq!(w["id"], p.id.as_str(), "{ctx}: id");
            assert_eq!(w["label"], p.label.as_str(), "{ctx}: label");
            assert_eq!(w["unit"], p.unit.as_str(), "{ctx}: unit");
            assert_eq!(w["min"].as_f64().unwrap(), p.min, "{ctx}: min");
            assert_eq!(w["max"].as_f64().unwrap(), p.max, "{ctx}: max");
            assert_eq!(w["default"].as_f64().unwrap(), p.default, "{ctx}: default");
            let taper = if p.taper == Taper::Log {
                "log"
            } else {
                "linear"
            };
            assert_eq!(w["taper"], taper, "{ctx}: taper");
        }
    }
}

#[test]
fn the_cab_impulse_responses_match_the_typescript_ones() {
    for i in 0..4 {
        let want = f32s(&format!("cab-ir-{i}.f32"));
        let got = rig_core::cab::cab_ir(i, 48_000.0);
        assert_eq!(got.len(), want.len(), "voicing {i}: length");
        let worst = got
            .iter()
            .zip(&want)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f32::max);
        assert!(worst < 1e-5, "voicing {i}: worst difference {worst}");
    }
}

//! The native Chain must reproduce the golden files rendered by the TypeScript Chain
//! (`packages/dsp-host/src/chain.golden.test.ts`, which also fails if the TS side drifts). ADR-0010.

use rig_core::chain::{Chain, ModuleDef, ParamSpec, Processor, Slot, BLOCK};
use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../packages/dsp-host/test-data/chain")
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

struct Gain;
impl Processor for Gain {
    fn process(&mut self, input: &[f32], output: &mut [f32], p: &[f64]) {
        for (o, i) in output.iter_mut().zip(input) {
            *o = (*i as f64 * p[0]) as f32;
        }
    }
}

struct Lp(f64);
impl Processor for Lp {
    fn process(&mut self, input: &[f32], output: &mut [f32], p: &[f64]) {
        for (o, i) in output.iter_mut().zip(input) {
            self.0 += p[0] * (*i as f64 - self.0);
            *o = self.0 as f32;
        }
    }
}

fn spec(id: &str, min: f64, max: f64, default: f64) -> Vec<ParamSpec> {
    vec![ParamSpec {
        id: id.into(),
        min,
        max,
        default,
    }]
}

fn registry() -> Vec<ModuleDef> {
    vec![
        ModuleDef::new("gain@1", spec("g", 0.0, 4.0, 1.0), |_| Ok(Box::new(Gain))),
        ModuleDef::new("lp@1", spec("a", 0.001, 1.0, 0.1), |_| {
            Ok(Box::new(Lp(0.0)))
        }),
    ]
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

#[test]
fn every_scenario_matches_the_typescript_chain() {
    let sc: Value =
        serde_json::from_slice(&std::fs::read(dir().join("scenarios.json")).unwrap()).unwrap();
    let blocks = sc["blocks"].as_u64().unwrap() as usize;
    let input = f32s("input.f32");
    let cases = sc["cases"].as_array().unwrap();
    assert!(!cases.is_empty());
    for case in cases {
        let name = case["name"].as_str().unwrap();
        let events: Vec<(usize, Vec<Slot>)> = case["events"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| (e["block"].as_u64().unwrap() as usize, slots(&e["slots"])))
            .collect();
        let mut chain = Chain::new(sc["sampleRate"].as_f64().unwrap(), registry());
        let mut out = vec![0.0f32; blocks * BLOCK];
        for b in 0..blocks {
            for (at, s) in &events {
                if *at == b {
                    chain.set_slots(s);
                }
            }
            let (i, o) = (
                &input[b * BLOCK..(b + 1) * BLOCK],
                &mut out[b * BLOCK..(b + 1) * BLOCK],
            );
            chain.process(i, o);
        }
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

//! Drives the plugin engine the way a host does: buffers of arbitrary size, one or two channels, preset
//! swaps and knob moves in the middle of the stream. The reference is the golden render of the
//! TypeScript Chain (`packages/dsp-host/test-data/presets`), so these tests tie the plugin to the
//! browser rig through the Rust port.

use rig_plugin::engine::{presets, ChainSet, Engine, Trims, LATENCY};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::path::PathBuf;

struct Counting;
thread_local! {
    static COUNT: Cell<usize> = const { Cell::new(0) };
}
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        COUNT.with(|c| c.set(c.get() + 1));
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) }
    }
}
#[global_allocator]
static A: Counting = Counting;

fn golden(name: &str) -> Vec<f32> {
    let dir =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../packages/dsp-host/test-data/presets");
    let bytes = std::fs::read(dir.join(name)).unwrap();
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect()
}

fn engine(preset: &str, channels: usize) -> Engine {
    let bank = presets();
    let p = bank.iter().find(|p| p.id == preset).unwrap();
    Engine::new(ChainSet::build(p, 48_000.0, channels), 48_000.0)
}

/// Feed `input` through `e` as a host would, in chunks of the given sizes (cycled), mono.
fn run_mono(e: &mut Engine, input: &[f32], chunks: &[usize]) -> Vec<f32> {
    let mut out = Vec::with_capacity(input.len());
    let (mut at, mut k) = (0, 0);
    while at < input.len() {
        let n = chunks[k % chunks.len()].min(input.len() - at);
        let mut buf = input[at..at + n].to_vec();
        e.process(&mut [&mut buf[..]]);
        out.extend(buf);
        at += n;
        k += 1;
    }
    out
}

fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len() as f64).sqrt()
}

fn worst(a: &[f32], b: &[f32]) -> f32 {
    a.iter()
        .zip(b)
        .map(|(x, y)| (x - y).abs())
        .fold(0.0, f32::max)
}

const ODD: &[usize] = &[37, 128, 1, 512, 100, 333, 7, 64];

#[test]
fn the_plugin_renders_the_golden_preset_after_exactly_its_latency() {
    let input = golden("input.f32");
    for id in ["glass-clean", "gilmour-lead", "iron-wall", "captured-amp"] {
        let out = run_mono(&mut engine(id, 1), &input, ODD);
        let want = golden(&format!("{id}.f32"));
        let n = input.len() - LATENCY;
        let diff = worst(&out[LATENCY..LATENCY + n], &want[..n]);
        assert!(diff < 1e-5, "{id}: worst difference {diff}");
        assert!(
            out[..LATENCY].iter().all(|v| *v == 0.0),
            "{id}: silent until the first block is ready"
        );
    }
}

#[test]
fn the_output_does_not_depend_on_how_the_host_chops_the_buffer() {
    let input = golden("input.f32");
    let reference = run_mono(&mut engine("echo-drift", 1), &input, &[128]);
    for chunks in [&[1usize][..], &[37, 91], &[512], &[1000, 3]] {
        let out = run_mono(&mut engine("echo-drift", 1), &input, chunks);
        assert_eq!(out, reference, "chunks {chunks:?}");
    }
}

#[test]
fn two_channels_are_processed_independently() {
    let input = golden("input.f32");
    let quiet: Vec<f32> = input.iter().map(|v| v * 0.25).collect();
    let mut e = engine("blue-crunch", 2);
    let (mut l, mut r) = (input.clone(), quiet.clone());
    for (a, b) in l.chunks_mut(200).zip(r.chunks_mut(200)) {
        e.process(&mut [a, b]);
    }
    assert_eq!(l, run_mono(&mut engine("blue-crunch", 1), &input, &[200]));
    assert_eq!(r, run_mono(&mut engine("blue-crunch", 1), &quiet, &[200]));
}

#[test]
fn the_master_trim_lowers_the_level_by_exactly_that_many_db() {
    let input = golden("input.f32");
    let base = run_mono(&mut engine("glass-clean", 1), &input, &[128]);
    let mut e = engine("glass-clean", 1);
    e.set_trims(Trims {
        master_db: -12.0,
        ..Trims::default()
    });
    let quiet = run_mono(&mut e, &input, &[128]);
    let (a, b) = (rms(&base[20_000..]), rms(&quiet[20_000..]));
    let db = 20.0 * (b / a).log10();
    assert!(
        (db + 12.0).abs() < 0.05,
        "master trim moved the level by {db} dB"
    );
}

#[test]
fn the_gain_and_tone_trims_change_the_sound() {
    let input = golden("input.f32");
    let base = run_mono(&mut engine("blue-crunch", 1), &input, &[128]);
    for (name, trims) in [
        (
            "gain",
            Trims {
                gain: 1.0,
                ..Trims::default()
            },
        ),
        (
            "bass",
            Trims {
                bass: 0.5,
                ..Trims::default()
            },
        ),
        (
            "treble",
            Trims {
                treble: -0.5,
                ..Trims::default()
            },
        ),
    ] {
        let mut e = engine("blue-crunch", 1);
        e.set_trims(trims);
        let out = run_mono(&mut e, &input, &[128]);
        assert!(
            worst(&base[20_000..], &out[20_000..]) > 0.01,
            "{name} trim changed nothing"
        );
        assert!(out.iter().all(|v| v.is_finite()));
    }
}

#[test]
fn a_preset_swap_crossfades_without_a_click() {
    // A steady sine with a 512-frame period, so block boundaries (128 frames) land on every quarter of
    // the wave; swapping at each of four consecutive blocks means one of them cuts at a crest.
    let input: Vec<f32> = (0..72_000)
        .map(|i| 0.3 * (2.0 * std::f32::consts::PI * i as f32 / 512.0).sin())
        .collect();
    let bank = presets();
    let build = |id: &str| ChainSet::build(bank.iter().find(|p| p.id == id).unwrap(), 48_000.0, 1);
    let step = |x: &[f32]| {
        x.windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0f32, f32::max)
    };
    let steady = |id: &str| {
        let mut e = Engine::new(build(id), 48_000.0);
        step(&run_mono(&mut e, &input, &[128])[40_000..])
    };
    let (from, to) = ("blue-crunch", "velvet-jazz");
    let limit = steady(from).max(steady(to)) * 2.0;
    for k in 0..4 {
        let at = 48_000 + 128 * k;
        let mut e = Engine::new(build(from), 48_000.0);
        let mut out = run_mono(&mut e, &input[..at], &[128]);
        assert!(e.install(build(to)).is_none());
        out.extend(run_mono(&mut e, &input[at..], &[128]));
        let around = step(&out[at..at + 1500]);
        assert!(
            around <= limit,
            "swap {k}: step {around} against a limit of {limit}"
        );
        assert!(
            e.take_finished().is_some(),
            "the old chains are handed back to be freed elsewhere"
        );
        assert!(rms(&out[66_000..]) > 0.01, "the new preset is playing");
    }
}

#[test]
fn processing_allocates_nothing() {
    let input = golden("input.f32");
    let bank = presets();
    let mut e = engine("gilmour-lead", 2);
    let mut l = input[..4096].to_vec();
    let mut r = input[..4096].to_vec();
    e.process(&mut [&mut l, &mut r]);
    // building a preset allocates and is meant to, so it happens before the counted section
    let mut incoming = Some(ChainSet::build(
        bank.iter().find(|p| p.id == "stack-rock").unwrap(),
        48_000.0,
        2,
    ));
    COUNT.with(|c| c.set(0));
    for b in 0..40usize {
        if b == 10 {
            assert!(e.install(incoming.take().unwrap()).is_none());
        }
        e.set_trims(Trims {
            gain: (b % 5) as f64 * 0.2,
            bass: 0.1,
            ..Trims::default()
        });
        e.set_gains_db(-3.0, (b % 3) as f64);
        let (a, c) = (
            &mut l[b * 100..b * 100 + 100],
            &mut r[b * 100..b * 100 + 100],
        );
        e.process(&mut [a, c]);
        let _ = e.take_finished();
    }
    let n = COUNT.with(|c| c.get());
    assert_eq!(n, 0, "the audio path allocated {n} times");
}

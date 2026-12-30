//! The audio callback must not allocate (ADR-0010: the plugin runs `Chain::process` on a host's audio
//! thread). A counting allocator checks a steady-state chain of every ported module, with knobs moving.

use rig_core::chain::{Chain, Slot, BLOCK};
use rig_core::modules::registry;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::collections::HashMap;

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

fn slot(i: usize, module: &str, params: &[(&str, f64)]) -> Slot {
    Slot {
        id: format!("s{i}"),
        module: module.into(),
        bypass: false,
        params: params
            .iter()
            .map(|(k, v)| (k.to_string(), *v))
            .collect::<HashMap<_, _>>(),
    }
}

#[test]
fn steady_state_processing_allocates_nothing() {
    let ids = [
        "wah@1",
        "overdrive@1",
        "fuzz@1",
        "diode-clipper@1",
        "preamp@1",
        "delay@1",
        "chorus@1",
        "poweramp@1",
        "cab@1",
        "reverb@1",
        "noise-gate@1",
    ];
    let mut chain = Chain::new(48_000.0, registry());
    let board = |g: f64| -> Vec<Slot> {
        ids.iter()
            .enumerate()
            .map(|(i, m)| {
                slot(
                    i,
                    m,
                    &[("drive", g), ("gain", 4.0 * g), ("cab", g), ("mix", 0.4)],
                )
            })
            .collect()
    };
    chain.set_slots(&board(1.0));
    let input: Vec<f32> = (0..BLOCK).map(|i| 0.3 * (i as f32 * 0.07).sin()).collect();
    let mut out = vec![0.0f32; BLOCK];
    for _ in 0..4 {
        chain.process(&input, &mut out);
    }
    COUNT.with(|c| c.set(0));
    for b in 0..200 {
        // knob moves through `set_param` are allowed on the audio thread
        chain.set_param("s5", "mix", 0.2 + (b % 7) as f64 * 0.1);
        chain.set_param("s4", "gain", 2.0 + (b % 5) as f64);
        chain.process(&input, &mut out);
    }
    let allocations = COUNT.with(|c| c.get());
    assert!(chain.faults.is_empty(), "{:?}", chain.faults);
    assert_eq!(
        allocations, 0,
        "Chain::process allocated {allocations} times"
    );
}

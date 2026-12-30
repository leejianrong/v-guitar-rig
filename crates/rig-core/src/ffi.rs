//! C ABI for hosts (AudioWorklet, Node). No wasm-bindgen: hosts allocate buffers in
//! linear memory with `rig_alloc` and pass pointers.

use crate::board::parse_slots;
use crate::chain::{Chain, BLOCK};
use crate::modules::registry;
use crate::solver::Circuit;
use std::sync::Mutex;

static LAST_ERROR: Mutex<String> = Mutex::new(String::new());

#[no_mangle]
pub extern "C" fn rig_alloc(len: usize) -> *mut u8 {
    let mut v = Vec::<u8>::with_capacity(len.max(1));
    let p = v.as_mut_ptr();
    std::mem::forget(v);
    p
}

/// # Safety
/// `ptr` must come from `rig_alloc(len)` and not be used afterwards.
#[no_mangle]
pub unsafe extern "C" fn rig_free(ptr: *mut u8, len: usize) {
    drop(Vec::from_raw_parts(ptr, 0, len.max(1)));
}

/// Parse a netlist and build a circuit. Returns null on error; see `rig_error_*`.
///
/// # Safety
/// `ptr..ptr+len` must be readable linear memory holding UTF-8.
#[no_mangle]
pub unsafe extern "C" fn rig_load(
    ptr: *const u8,
    len: usize,
    sample_rate: f32,
    oversample: u32,
) -> *mut Circuit {
    let text = String::from_utf8_lossy(std::slice::from_raw_parts(ptr, len)).into_owned();
    match Circuit::new(&text, sample_rate as f64, oversample as usize) {
        Ok(c) => Box::into_raw(Box::new(c)),
        Err(e) => {
            *LAST_ERROR.lock().unwrap() = e;
            std::ptr::null_mut()
        }
    }
}

#[no_mangle]
pub extern "C" fn rig_error_len() -> usize {
    LAST_ERROR.lock().unwrap().len()
}

/// # Safety
/// `out` must have room for `rig_error_len()` bytes.
#[no_mangle]
pub unsafe extern "C" fn rig_error_copy(out: *mut u8) {
    let e = LAST_ERROR.lock().unwrap();
    std::ptr::copy_nonoverlapping(e.as_ptr(), out, e.len());
}

/// # Safety
/// `c` from `rig_load`; `input` and `output` valid for `n` f32s.
#[no_mangle]
pub unsafe extern "C" fn rig_process(
    c: *mut Circuit,
    input: *const f32,
    output: *mut f32,
    n: usize,
) {
    let c = &mut *c;
    c.process(
        std::slice::from_raw_parts(input, n),
        std::slice::from_raw_parts_mut(output, n),
    );
}

/// # Safety
/// `c` from `rig_load`, not used afterwards.
#[no_mangle]
pub unsafe extern "C" fn rig_destroy(c: *mut Circuit) {
    drop(Box::from_raw(c));
}

use crate::nam::Wavenet;

/// Build a NAM WaveNet. Returns null on error; see `rig_error_*`.
///
/// # Safety
/// `header` readable for `header_len` i32s, `weights` for `weights_len` f32s.
#[no_mangle]
pub unsafe extern "C" fn rig_nam_load(
    header: *const i32,
    header_len: usize,
    weights: *const f32,
    weights_len: usize,
) -> *mut Wavenet {
    let h = std::slice::from_raw_parts(header, header_len);
    let w = std::slice::from_raw_parts(weights, weights_len);
    match Wavenet::new(h, w) {
        Ok(n) => Box::into_raw(Box::new(n)),
        Err(e) => {
            *LAST_ERROR.lock().unwrap() = e;
            std::ptr::null_mut()
        }
    }
}

/// # Safety
/// `n` from `rig_nam_load`; `input` and `output` valid for `len` f32s.
#[no_mangle]
pub unsafe extern "C" fn rig_nam_process(
    n: *mut Wavenet,
    input: *const f32,
    output: *mut f32,
    len: usize,
) {
    (*n).process(
        std::slice::from_raw_parts(input, len),
        std::slice::from_raw_parts_mut(output, len),
    );
}

/// # Safety
/// `n` from `rig_nam_load`, not used afterwards.
#[no_mangle]
pub unsafe extern "C" fn rig_nam_destroy(n: *mut Wavenet) {
    drop(Box::from_raw(n));
}

/// The frames per block `rig_chain_process` takes.
#[no_mangle]
pub extern "C" fn rig_block_frames() -> usize {
    BLOCK
}

/// A board engine with every built-in module (ADR-0012). It starts empty; see `rig_chain_set_board`.
#[no_mangle]
pub extern "C" fn rig_chain_new(sample_rate: f64) -> *mut Chain {
    Box::into_raw(Box::new(Chain::new(sample_rate, registry())))
}

/// Replace the board with a JSON list of slots. Returns 1, or 0 with the reason in `rig_error_*`.
///
/// # Safety
/// `c` from `rig_chain_new`; `ptr..ptr+len` readable UTF-8.
#[no_mangle]
pub unsafe extern "C" fn rig_chain_set_board(c: *mut Chain, ptr: *const u8, len: usize) -> i32 {
    let text = String::from_utf8_lossy(std::slice::from_raw_parts(ptr, len));
    match parse_slots(&text) {
        Ok(slots) => {
            (*c).set_slots(&slots);
            1
        }
        Err(e) => {
            *LAST_ERROR.lock().unwrap() = e;
            0
        }
    }
}

/// Move one knob of a live slot. Returns 1, or 0 when the slot or knob does not exist.
///
/// # Safety
/// `c` from `rig_chain_new`; both names readable UTF-8.
#[no_mangle]
pub unsafe extern "C" fn rig_chain_set_param(
    c: *mut Chain,
    slot: *const u8,
    slot_len: usize,
    param: *const u8,
    param_len: usize,
    value: f64,
) -> i32 {
    let slot = std::str::from_utf8(std::slice::from_raw_parts(slot, slot_len)).unwrap_or("");
    let param = std::str::from_utf8(std::slice::from_raw_parts(param, param_len)).unwrap_or("");
    (*c).set_param(slot, param, value) as i32
}

/// Process one block of `rig_block_frames()` frames.
///
/// # Safety
/// `c` from `rig_chain_new`; `input` and `output` valid for `rig_block_frames()` f32s.
#[no_mangle]
pub unsafe extern "C" fn rig_chain_process(c: *mut Chain, input: *const f32, output: *mut f32) {
    (*c).process(
        std::slice::from_raw_parts(input, BLOCK),
        std::slice::from_raw_parts_mut(output, BLOCK),
    );
}

/// How many blocks `rig_chain_tap` can return: the board input, then the output of each slot.
///
/// # Safety
/// `c` from `rig_chain_new`.
#[no_mangle]
pub unsafe extern "C" fn rig_chain_tap_count(c: *const Chain) -> usize {
    (*c).taps.len()
}

/// The `rig_block_frames()` f32s of tap `i`, valid until the board changes.
///
/// # Safety
/// `c` from `rig_chain_new`; `i < rig_chain_tap_count(c)`.
#[no_mangle]
pub unsafe extern "C" fn rig_chain_tap(c: *const Chain, i: usize) -> *const f32 {
    (&(*c).taps)[i].as_ptr()
}

/// The modules that failed to build or went non-finite, as a JSON list of `{slotId, message}`. Written
/// where `rig_error_*` reads it; returns the length.
///
/// # Safety
/// `c` from `rig_chain_new`.
#[no_mangle]
pub unsafe extern "C" fn rig_chain_faults(c: *const Chain) -> usize {
    let list: Vec<_> = (*c)
        .faults
        .iter()
        .map(|f| serde_json::json!({"slotId": f.slot_id, "message": f.message}))
        .collect();
    let mut last = LAST_ERROR.lock().unwrap();
    *last = serde_json::Value::from(list).to_string();
    last.len()
}

/// # Safety
/// `c` from `rig_chain_new`, not used afterwards.
#[no_mangle]
pub unsafe extern "C" fn rig_chain_destroy(c: *mut Chain) {
    drop(Box::from_raw(c));
}

//! Host-agnostic DSP core (ADR-0001). No browser or OS calls in this crate:
//! the same code runs in an AudioWorklet, in Node, and later in a native host.

pub mod amp;
pub mod biquad;
pub mod board;
pub mod cab;
pub mod capture;
pub mod chain;
pub mod convolver;
pub mod ffi;
pub mod fft;
pub mod modules;
pub mod nam;
pub mod netlist;
pub mod oversample;
pub mod solver;

pub use solver::Circuit;

/// Block size in frames used by every host (docs/PLAN.md, Q17). `chain::BLOCK` is this value.
pub const BLOCK_FRAMES: usize = 128;

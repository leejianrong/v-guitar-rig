//! Shared by the parity tests: the golden files the TypeScript side writes.
#![allow(dead_code)] // each test binary uses a different part

use std::path::{Path, PathBuf};

/// `packages/dsp-host/test-data/<sub>`.
pub fn data(sub: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../packages/dsp-host/test-data")
        .join(sub)
}

/// A little-endian f32 file.
pub fn f32s(dir: &Path, name: &str) -> Vec<f32> {
    let bytes = std::fs::read(dir.join(name)).unwrap();
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect()
}

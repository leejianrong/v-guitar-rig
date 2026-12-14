//! ADR-0010 and Q30: nothing in the plugin's dependency tree may be GPL-only. nih-plug's VST3 export
//! pulls in a GPL-flagged binding, which is why its default features are off.

use serde_json::Value;
use std::process::Command;

#[test]
fn no_dependency_is_gpl_only_or_unlicensed() {
    let out = Command::new(env!("CARGO"))
        .args([
            "metadata",
            "--format-version",
            "1",
            "--all-features",
            "--manifest-path",
        ])
        .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml"))
        .output()
        .expect("cargo metadata");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let meta: Value = serde_json::from_slice(&out.stdout).unwrap();
    let mut bad = Vec::new();
    for p in meta["packages"].as_array().unwrap() {
        let name = p["name"].as_str().unwrap();
        let license = p["license"].as_str().unwrap_or("");
        // an SPDX expression is fine if at least one alternative is not (L/A)GPL
        let ok = license
            .replace('/', " OR ")
            .split(" OR ")
            .any(|alt| !alt.is_empty() && !alt.contains("GPL"));
        if !ok {
            bad.push(format!("{name} ({license:?})"));
        }
    }
    assert!(
        bad.is_empty(),
        "GPL-only or unlicensed dependencies: {bad:?}"
    );
}

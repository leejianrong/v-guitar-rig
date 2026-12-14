# 0010: Distribution: standalone app first, then a native CLAP and VST3 plugin

Status: accepted (2026-12-14). Standalone first; the plugin slice (option B) is approved too and is not gated on DAW demand (see the note below). Proposed 2026-12-09. The spike below is measured, but nobody has yet loaded the plugin in a DAW; that step is in `docs/hardware-checks.md`.

## Context

People outside this repo should be able to run the rig. Two shapes were on the table: a download that runs on its own, and a plugin (VST3, CLAP, AU) inside Ableton, Logic and the like. The product today is a browser UI, a Node daemon, TypeScript DSP running in an AudioWorklet, and a Rust core compiled to WASM (ADR-0001, ADR-0002).

## What was measured (VGR-49)

| Question                                                 | Result                                                                                                                                                                                                                                                                                                              |
| -------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Does `rig-core` build natively inside a plugin as it is? | Yes. `spikes/clap` is a CLAP effect (nih-plug, ISC, no VST3 feature) that runs the diode-clipper circuit solver on the host's buffers. It builds in 20 s and needed no change to `rig-core`.                                                                                                                        |
| How fast is NAM natively?                                | 7.9x real time for the standard 16/8-channel WaveNet, against 3.1x in Node and 5.9x on a Chromium main thread (ADR-0009).                                                                                                                                                                                           |
| How much DSP is in TypeScript and would have to move?    | About 900 lines: `chain`, `starter` (the pedals), `amp`, `cab`, `wah`, `convolver`, `biquad`. The circuit solver, oversampler and NAM are already Rust.                                                                                                                                                             |
| What can a plugin not run?                               | Vibe-coded modules. They are untrusted TypeScript (ADR-0004) and run in a sandbox; a plugin has no JS engine and should not get one (a GC pause on the audio thread, and an interpreter 20 to 50 times slower than V8).                                                                                             |
| Licences                                                 | CLAP is MIT. The VST3 SDK is MIT since 2025. nih-plug is ISC, but its VST3 export uses `vst3-sys`, which it flags for GPL compliance, so VST3 must come from a permissively licensed binding (the `vst3` crate) instead. AU needs a Mac and Apple's SDK. All of this fits Q30 only if no GPL crate is in the build. |
| Does it load in a DAW?                                   | **Not verified.** Running the downloaded `clap-validator` was not done in the spike session. See "Still to check".                                                                                                                                                                                                  |

## Options

| Option                                                                    | Reuses                           | Costs                                                                                                                                     | Reaches                                  |
| ------------------------------------------------------------------------- | -------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------- |
| A. Standalone app: the daemon and web UI packaged as one desktop download | Everything, vibe-coding included | A packaging effort (days, not weeks); latency is the browser's, with no ASIO                                                              | Guitarists with no DAW                   |
| B. Native plugin (CLAP, VST3) on `rig-core`                               | The core, NAM and presets        | Port about 900 lines of TS DSP to Rust; a new UI (embedded web view or native); no vibe-coded modules; a parity test against the TS chain | DAW users                                |
| C. Plugin that embeds a JS engine and the WASM core                       | All TS                           | Real-time hazards and speed, as above                                                                                                     | Not recommended                          |
| D. WASM in a plugin shell                                                 | The WASM core only               | Same port as B, plus a WASM runtime in the audio thread                                                                                   | Not recommended: B is faster and simpler |

## Decision

1. **Ship A first.** It carries the whole product, including prompt-to-tone and vibe-coded pedals, to people who can run a download. Latency stays a known limit.
2. **Build B as a separate slice, once there is demand from DAW users.** Port the built-in modules to Rust behind the same param schema, test parity against the TS `Chain` on the shipped presets, and export CLAP and VST3 from one crate. The plugin gets built-ins, circuits and captures; vibe-coded modules stay a feature of the app. AU follows only with a Mac.
3. **Keep the one-engine rule (AGENTS.md)** by making the Rust port the engine the TypeScript `Chain` is tested against, not a second path that drifts: the parity test is the gate.

## Recommendation

Start with A and keep B on the shelf until someone with a DAW asks for it. A needs no rewrite and ships everything, while B costs a Rust port of about 900 lines plus a second UI, and a plugin cannot run vibe-coded modules. The first package is a tarball that needs only Node (VGR-51); bundling Node and installers come after the tarball has real users.

## Note, 2026-12-14: plugin slice approved

The owner decided that DAW users matter and is happy to port the TypeScript DSP to Rust, so option B starts now, in parallel with the standalone tarball (VGR-51). This replaces point 2 of the decision above ("once there is demand"). Work is tracked in epic V11 on the board. The parity test against the TypeScript `Chain` on the shipped presets stays the gate (point 3), the VST3 export uses the permissively licensed `vst3` crate with no GPL dependency, and `clap-validator` runs in CI. Cards that need a real DAW stay flagged for the owner.

## Still to check (manual)

- `spikes/clap`: `cargo build --release`, copy `target/release/librig_clap_spike.so` to `rig-clipper-spike.clap`, run `clap-validator validate` on it, then load it in a CLAP host (Reaper, Bitwig or Carla) and confirm the clipper distorts a guitar track.
- Record the result in the table in `docs/hardware-checks.md`.

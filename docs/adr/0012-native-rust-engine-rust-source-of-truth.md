# 0012: A native Rust engine plays the audio; Rust is the source of truth

Status: accepted (2026-12-26). Supersedes ADR-0001's "audio runs in the browser", ADR-0003's behavioural-TypeScript module kind and ADR-0004's sandbox for generated TypeScript, once the gates below are met. Builds on ADR-0010 and ADR-0011.

## Context

ADR-0001 put realtime audio in the browser and kept a native host "possible, built only if measured latency is a problem". It is a problem. On native Ubuntu with a Scarlett 2i2 at a PipeWire quantum of 64 (2026-12-26):

- `pw-top` showed the Scarlett nodes at 64 frames but Firefox's own streams at **1200 frames in and 900 out**, about 44 ms of buffers the page cannot change. The round trip was audibly late.
- Chrome was tried and was not better (felt, not yet measured with the loopback test).

The rig itself costs a few milliseconds either way. The delay is who owns the audio device.

## Decisions

1. **A native engine owns the audio device.** A Rust process (`rig-engine`) runs `rig-core` on the audio thread and talks to the interface through `cpal`, with JACK as the low-latency Linux path. No allocation, locks or I/O on that thread; control changes arrive through a lock-free queue and are smoothed (the 10 ms smoothing already in `Chain`).
2. **Front ends are clients of the engine over a local socket.** First a CLI (`rig play`, `list`, `set`, `render`, `measure`), and the existing browser UI, which draws scopes from a binary tap stream and sends knob changes back. A TUI or an egui desktop app can come later; a Tauri or Electron shell is packaging only and fixes nothing on its own.
3. **Rust is the source of truth.** `rig-core` leads; new built-in modules start there. The TypeScript `Chain` and modules are **deprecated**: maintenance only (fixes needed for parity), no new modules, archived as early exploratory work once the gates below pass.
4. **The browser keeps a playground.** The Rust chain gets WASM exports (create from a preset, set a param, process a block) and runs in the AudioWorklet, so the hosted playground with sample tracks works without an instrument and runs the same code as native. TypeScript is archived only after the browser plays all thirteen presets from the Rust chain within tolerance. Native versus WASM is compared at a tolerance (about 1e-5), not bit-for-bit, because the platform maths library differs.
5. **New pedals are written in Rust, in tiers.** (1) A declarative graph of existing Rust blocks and the circuit-netlist kind: no compile step, nothing to sandbox. (2) A small Rust SDK (`Module`: parameters and `process`) compiled to `wasm32` and loaded as a `.wasm` file, sandboxed, hot-swapped with the preset crossfade, and loadable by the browser's own WebAssembly engine, the native engine and the plugin alike. (3) NAM captures as before. Generated Rust is never loaded as a native library. A Python SDK is not part of authoring (per-sample DSP in Python cannot run in real time); it may come later for offline analysis.
6. **Phase it.** The native engine ships first with built-in modules and the thirteen presets only. Generated modules keep running in browser mode and offline render until the tier 2 SDK exists. TypeScript behavioural modules and the sandbox (`compileModule`, `gateModule`, the sandbox process) are archived with the TypeScript engine.
7. **Offline render moves to a native `rig render`** before the TypeScript engine is archived; the agent's "ears" (ADR-0006) keep working throughout.
8. **The Node daemon moves into the engine in stages**, ending as one Rust binary (audio, board store, HTTP and live events, MCP, CLI). The engine owns the live board; ADR-0002's rules (one writer, a `rev` on every board, stale writes rejected with 409, loopback only) carry over unchanged. Order: engine and CLI with the daemon untouched, then `render`, then storage and the API, then MCP.
9. **The CLAP and VST3 plugin keeps shipping.** It is the same engine under a DAW, which owns the device, so it already gets the latency. Open items stay: the VST3 category, the check in a real host (VGR-64), and nih-plug's state bugs found by `clap-validator`.

## Gates

| Step               | Gate                                                                                                                                                                                        |
| ------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Build `rig-engine` | `rig-standalone` on the Scarlett at quantum 64 clearly beats the browser by feel and by the loopback measurement (target well under 15 ms). If not, stop and look at the audio setup first. |
| Archive TypeScript | The browser plays all thirteen presets from the Rust chain within tolerance; `rig render` is native; the agent loop works without Node.                                                     |
| Retire the daemon  | Storage, API and MCP exist in the engine with the existing integration tests passing against it.                                                                                            |

## Consequences

- Goldens: until the archive, the TypeScript goldens stay the contract. After it they become Rust snapshots and are regenerated by Rust.
- The browser UI keeps its pedals and scopes but its audio path changes: first it also plays natively through a client, then the WASM worklet replaces the TypeScript one.
- Costs: a second runtime path to test (native and WASM), an authoring toolchain (Rust and the `wasm32` target) for whoever writes pedals, and a rewrite of about 2,450 lines of daemon TypeScript. Unproven and to be spiked: WASM modules on the audio thread (wasmtime), and calling a module's WASM from the core inside the browser.
- What does not change: `rig-core`, the presets and goldens, the plugin crate, the circuit solver and NAM runtime.

# 0009: NAM captures: licences, and a Rust port of the inference

Status: accepted (2026-12-08)

## Context

V7 adds Neural Amp Modeler captures as a module kind (ADR-0003). Q30 allows only MIT, Apache and BSD in the shipped path, and ADR-0001 keeps `rig-core` free of browser and OS calls so it runs in an AudioWorklet and in Node.

## Findings (checked 2026-12-08)

| Item                                       | Licence            | Note                                                                                                               |
| ------------------------------------------ | ------------------ | ------------------------------------------------------------------------------------------------------------------ |
| NeuralAmpModelerCore (C++ runtime)         | MIT                | Active; builds with plain g++                                                                                      |
| neural-amp-modeler (Python trainer)        | MIT                | Not shipped; only used to make captures                                                                            |
| Eigen (core dependency)                    | MPL-2.0            | File-level copyleft. Allowed by neither "MIT/Apache/BSD only" nor ruled out, but it would enter the shipped binary |
| nlohmann/json, AudioDSPTools               | MIT                |                                                                                                                    |
| `example_models/*.nam` in the core repo    | MIT (repo licence) | Small test models with no metadata about the amp or training data                                                  |
| A capture downloaded from a community site | Per upload         | Many carry no licence; none is bundled on trust                                                                    |

## Decisions

1. **Port the inference to Rust in `rig-core`** (WaveNet first, LSTM after) instead of compiling the C++ runtime with Emscripten. This keeps one WASM module, adds no C++ or Eigen to the shipped path, and runs unchanged in the worklet and in Node. The MIT core is the reference for the maths and for the golden test outputs; its copyright notice is kept in the port.
2. **Parity is tested** against output rendered by the reference C++ runtime from the same model file and input, stored as a small golden file. The tolerance is 1e-4.
3. **Captures shipped in the repo must be either from the MIT core repo or recorded by the owner on their own gear and released under Apache-2.0.** Nothing is downloaded and bundled without a stated licence that allows redistribution.
4. **Engineering stand-in:** `wavenet_a1_standard.nam` from the core's `example_models` is the capture used by tests and by the first preset. It is not a recognisable amp. A real amp capture is a follow-up that needs the owner to train one.

## Consequences

Buys: no new toolchain, a licence story that fits Q30, one engine for browser and Node. Costs: we own a WaveNet implementation and must keep it in step with new NAM model versions; only the architectures we port load, and the loader must refuse the rest with a clear message.

## Measured (VGR-40)

The Rust WaveNet matches the reference C++ runtime within 1e-4 on `wavenet_a1_standard.nam` (a 16/8-channel, 20-layer model) after a silence prewarm of one receptive field, as the reference does on reset. The core uses a rational tanh (max error 2e-4) because libm tanh dominated the cost, and builds with WASM SIMD (`.cargo/config.toml`). Convolutions use fixed-width accumulators so they stay in registers. In Node this model runs about 3.1x real time on one core, and about 5.9x on the main thread of headless Chromium.

The AudioWorklet has no clock, so the CPU budget (VGR-43) is measured on the main thread before a capture is switched in: it must reach 2x real time, or the capture is bypassed, the modelled amp is switched back on and a notice says so. That checks the machine's speed, not the live load; a dropout counter at run time is a possible later addition.

# ADR-0013: Declarative pedal graphs (tier 1 of ADR-0012 decision 5)

- Status: Proposed. Waiting on review (VGR-84); nothing is built yet.
- Date: 2026-12-30
- Deciders: Jian

## Context

ADR-0012 retires generated TypeScript modules. Most pedals people ask an agent for are a few familiar blocks wired together: gain into a clipper into a tone filter, an LFO moving a delay, a filter swept by an envelope. These need no compiled code, so they need no sandbox and no compile step. Today's Rust modules (`modules.rs`) are monolithic `Processor`s; only `Biquad`, the oversampler and the delay-line helpers are reusable pieces.

## Decision

A **graph module** is one JSON file: the same metadata and `params` schema as every module (ADR-0003), plus a list of nodes drawn from a fixed set of primitives. `rig-core` parses it into a `Processor` and registers it as a `ModuleDef`, so boards, knobs, presets, the plugin and the WASM chain treat it like a built-in. It is a fourth module kind in ADR-0003's terms; the param schema is unchanged.

### Shape

```json
{
  "schema": 1,
  "id": "warm-drive@1",
  "name": "Warm Drive",
  "category": "drive",
  "params": [
    {
      "id": "drive",
      "label": "Drive",
      "min": 1,
      "max": 40,
      "default": 8,
      "taper": "log",
      "unit": "x"
    },
    {
      "id": "tone",
      "label": "Tone",
      "min": 500,
      "max": 6000,
      "default": 2400,
      "taper": "log",
      "unit": "Hz"
    },
    { "id": "level", "label": "Level", "min": 0, "max": 1.5, "default": 0.8 }
  ],
  "nodes": [
    { "id": "pre", "type": "gain", "gain": "$drive" },
    { "id": "clip", "type": "shaper", "curve": "tanh", "oversample": 4 },
    { "id": "tone", "type": "filter", "mode": "lowpass", "freq": "$tone", "q": 0.707 },
    { "id": "out", "type": "gain", "gain": "$level" }
  ]
}
```

- Each node takes its input from the node before it. A node may say `"from": ["a", "b"]` to sum several nodes, and `"in"` names the board input. The last node is the output unless `"output": "<id>"` says otherwise. A plain list therefore reads top to bottom; parallel paths (dry/wet) add `from`.
- A node parameter is a number, `"$knob"` (the module param with that id), or `{ "ref": "knob", "to": [a, b], "curve": "lin" | "log" }` to remap a knob into the range the node wants. Nothing else: no expressions.
- A modulation source is the output of a control node (`lfo`, `envelope`), used as `{ "mod": "lfo1", "center": 6, "depth": "$depth" }`.

### Primitives in v1

| Type       | Does                                                                          | Reuses                                |
| ---------- | ----------------------------------------------------------------------------- | ------------------------------------- |
| `gain`     | multiply, or a fixed dB trim                                                  | new, trivial                          |
| `shaper`   | `tanh`, `hard`, `soft`, `asym` (with `bias`); optional `oversample` 1, 2 or 4 | `oversample.rs`                       |
| `filter`   | lowpass, highpass, bandpass, peak, low/high shelf                             | `biquad.rs`                           |
| `delay`    | time (ms, may be modulated), `feedback`, optional `mix`                       | the delay-line helper in `modules.rs` |
| `lfo`      | control signal: sine, triangle, square; `rate`                                | new                                   |
| `envelope` | control signal: follows the input level, `attack`, `release`                  | new                                   |
| `mix`      | weighted sum of `from` nodes                                                  | new, trivial                          |
| `dcblock`  | high-pass at 20 Hz                                                            | `biquad.rs`                           |

A circuit (ADR-0007) or NAM capture stays a module of its own kind and is not a node; boards chain them with graph modules as usual.

### Rules the parser enforces, each with the node id in the message

- Ids are unique; every `from`, `$knob`, `ref` and `mod` resolves; unknown types and fields are errors, not ignored.
- Cycles are allowed only through a `delay` node of at least one block (128 frames, 2.7 ms at 48 kHz), because the graph runs block by block in dependency order. Short feedback (flangers, comb filters under 2.7 ms) is out of scope for v1.
- Every param has min < max and a default inside it; the file has at most 64 nodes.
- No allocation on the audio thread: buffers and delay lines are sized when the module is created, as built-ins do.

### Where it lives and how an agent uses it

- Code: `crates/rig-core/src/graph.rs` (parse, validate, run) and a `registry_with(graphs)` entry so a host adds graph modules to the built-ins. No browser or OS calls (ADR-0001).
- Files: a rig directory's `modules/<name>.graph.json`, next to stored TypeScript modules during the transition.
- Workflow: write the JSON, `rig module add file.json` (the Rust parser validates and returns the node-level errors), put it on a board, `rig render` and listen (ADR-0006). Until the `rig` binary exists, the daemon calls a `rig_graph_validate` WASM export for the same check.
- Tests: each primitive has an audible-behaviour test (a lowpass cuts a high sine, a `tanh` shaper bounds a loud one, an LFO moves a delay's pitch); the example above is a golden render checked by Rust. There is no TypeScript implementation: the TypeScript engine does not run graphs.

## Alternatives considered

| Option                                          | Why not                                                                                                                |
| ----------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------- |
| Expressions in params (`"$drive * 2 + 1"`)      | An expression parser is a second language to specify, test and teach; remap-by-range covers the knob cases seen so far |
| Sample-by-sample graph evaluation               | Allows tight feedback but costs several times the CPU of block evaluation; the pedals asked for do not need it         |
| Faust or a DSP DSL                              | Rejected already in ADR-0003: a fourth language, a heavier toolchain, weaker agent fluency                             |
| Skip tier 1, go straight to the WASM module SDK | Every simple pedal would need a compile step and a sandbox for no gain                                                 |

## Consequences

Buys: pedals an agent can write and validate in one JSON file, nothing to sandbox, the same render in the engine, the browser and the plugin. Costs: a primitive set that must grow with real requests, a parser with good error messages, and a ceiling (no short feedback, no custom maths) that pushes some pedals to tier 2.

## Questions for review

1. Is the v1 primitive set right? Candidates left out: `compressor`, `pitch-shift`, `reverb` (all stay built-ins for now).
2. Is block-delayed feedback acceptable, or must short feedback work in v1?
3. Where should graph files live: per rig directory only, or also shipped in the repo like presets?
4. Should the first deliverable include the daemon route (`rig_graph_validate` over WASM), or wait for the `rig` CLI (VGR-76)?

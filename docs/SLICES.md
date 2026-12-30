# Virtual Guitar Rig: Slices

Vertical increments. Each ends in something you can demonstrate. Slice 1 confronts the riskiest unknown (realtime circuit solving in a worklet, plus browser latency).

## V1: One circuit pedal, live

**Delivers:** R0, R5, R2 (partial)

**Build plan**

1. Scaffold pnpm monorepo, Rust crate, Vite app, Apache-2.0 LICENSE, CI that builds and runs tests.
2. Rust core: netlist parser (R, C, diode), MNA solver with Newton step, oversampling helper; compile to WASM.
3. AudioWorklet host that loads the WASM and runs a diode-clipper netlist at 128-frame blocks.
4. Input: `getUserMedia` with echo cancellation, noise suppression and AGC off, plus DI file loop fallback; output with a master limiter.
5. Minimal page: waveform and spectrogram of input and output, CPU headroom meter, latency loopback test button.
6. ngspice reference harness for the clipper transient.

**Demo:** Open the page, pick the DI loop or your interface, enable the clipper, hear distortion, see harmonics appear in the output spectrogram, and read round-trip latency and CPU headroom.

**Rests on assumptions:** Q3 (<= 40 ms is acceptable), Q17 (48 kHz, 128-frame blocks); if wrong, retune block size or prioritise a native host.

### Test plan

#### End-to-end

- In headless Chromium with a looped 110 Hz sine DI, enabling the clipper raises 3rd-harmonic energy at least 20 dB above the bypassed case.
- A 10-minute run reports zero worklet underruns, with measured CPU headroom of at least 4x for the clipper alone (render time per block <= 25% of block duration).
- Loopback measurement on the author's interface is recorded in the repo and is <= 40 ms (or the miss is documented as a native-host trigger).

#### Integration

- WASM solver output for a 1 kHz sine through the diode clipper matches an independent fine-step reference within 2% RMS error (done in Rust; ngspice cross-check is a later addition).
- The worklet loads, processes and unloads the WASM module without allocating in the audio callback.

#### Unit

- Solver converges (no NaN) for full-scale square, DC and silence inputs.
- Oversampler passband is flat to 0.1 dB up to 18 kHz and rejects images by at least 60 dB.

## V2: Daemon and offline render parity

**Delivers:** R6, R7

**Build plan**

1. Node daemon with an HTTP API (live board changes arrive over server-sent events in V3), token auth, 127.0.0.1 bind; docker compose file serving UI and API.
2. Host the same WASM in Node; `rig render --board --input --out` plus `--json`.
3. Parity harness comparing worklet output (captured in Chromium) to Node render.
4. Rig directory with schema-versioned board file and watcher.

**Demo:** `docker compose up`, open the UI on Windows, and run `rig render` on the same board and clip; show both spectrograms match.

**Rests on assumptions:** Q25 (localhost-only exposure), Q23 (1e-5 parity).

### Test plan

#### End-to-end

- `docker compose up` then UI loads from Windows at localhost and connects with the session token.
- A request without a token is rejected and nothing is bound off 127.0.0.1.

#### Integration

- Offline render equals worklet capture within 1e-5 for the clipper on a 5 s clip.
- Stale-rev board write returns exit code 3 and the current state.

#### Unit

- Board schema validation rejects missing `schema` and unknown module ids.

## V3: Pedalboard and library UI

**Delivers:** R1, R2 (partial)

**Build plan**

1. Module registry and param schema for behavioral modules; loader in worklet and Node.
2. Ship a starter set: overdrive, fuzz, delay, chorus, reverb, noise gate (plus the circuit-solved diode clipper).
3. Shelf and board editor: add, remove, reorder (drag or buttons), bypass footswitch, rotary knobs; 10 ms parameter smoothing, and a 10 ms fade-out/fade-in (a duck, not a true crossfade) around any change of order, membership or bypass.
4. Jacks between pedals pick the tap shown in the signal view (waveform and spectrogram).
5. The daemon pushes accepted board writes to the UI over server-sent events, so agent edits appear live.

**Demo:** Build a board of four pedals, reorder them while playing, and hear no clicks while the waveform and spectrogram follow each stage.

**Rests on assumptions:** Q15 (slot UUIDs), Q16 (param schema expressive enough).

### Test plan

#### End-to-end

- In Chromium, a board can be edited end to end: add, reorder, tune a knob by keyboard, reset it, bypass, pick a tap, remove.
- Against the real docker stack, a pedal and knob value written by another client appear in the UI without a reload.
- Browser worklet output still equals the Node render within 1e-5 with the shared `Chain` engine.

#### Integration

- Two concurrent board edits: the second with a stale rev is rejected, not lost; accepted writes are streamed to subscribers.
- Reordering two pedals, or toggling bypass, mid-stream adds no step larger than 0.01 (-40 dBFS) over the unswapped baseline.

#### Unit

- Taper functions map 0..1 to the declared range monotonically.
- Parameter smoothing is within 1% of target after 50 ms; out-of-range values are clamped.
- Every starter pedal stays finite and bounded on impulse, noise, full-scale square and DC; a module that throws or emits NaN is bypassed and reported.

## V4: Per-effect real-time visuals

**Delivers:** R2

**Build plan**

Stories are on Pandan board VGR, epic VGR-E4 (25 points).

1. Selecting a pedal opens a detail panel (VGR-1).
2. The worklet streams the selected pedal's input and output taps as a pair, through the existing tap path (VGR-2).
3. Before/after spectrum, then envelope follower (VGR-3, VGR-4).
4. Transfer curve and frequency response, measured on a throwaway module copy on the main thread so live audio cannot be disturbed (VGR-5, VGR-6).
5. Declared descriptors drawn by the host: delay taps, chorus LFO (VGR-7).
6. Frame and underrun counters plus a 60 s soak; canvases move to OffscreenCanvas only if the budget is missed (VGR-8).

**Demo:** Select a fuzz pedal and see its measured transfer curve and before/after spectrum update live as you turn the gain knob; select the delay and see its tap times drawn.

**Rests on assumptions:** Q10 (host-drawn only).

### Test plan

#### End-to-end

- With six modules active the UI holds >= 55 fps average over 60 s (asserted). Zero underruns is a manual check on real hardware (docs/hardware-checks.md): headless Chromium on WSL2 reports underruns even idle, so asserting it there would measure the environment.
- The transfer curve of a hard clipper shows the declared clip level within 1 dB.

#### Integration

- Probe measurement does not change live output (bit-identical with and without the probe running).

#### Unit

- FFT of a known sine puts peak energy in the correct bin; frequency-response probe of a known filter matches its analytic response within 0.5 dB.

## V5: Vibe-code a pedal through MCP and CLI

**Delivers:** R3, R6

**Build plan**

1. MCP server and CLI commands: `module new`, `module check`, `board set`, `render` with descriptors and optional spectrogram PNG.
2. Safety gate: compile, schema, stability tests, CPU budget; sandbox process with permission model and a vm realm (not a worker: the permission model is per process).
3. Auto-bypass on runtime fault with error returned to UI and agent.
4. Documented agent workflow prompt (spec for the LLM client).

**Demo:** In an LLM client attached to the MCP, ask for "a warm tape-style echo"; watch the module appear, pass the gate, and play, with descriptors returned to the agent.

**Rests on assumptions:** Q21 (descriptors are enough feedback), Q24 (sandbox adequate).

### Test plan

#### End-to-end

- A scripted MCP client creates a compiling pedal from a fixed spec within 3 attempts and activates it on a board.
- A module that outputs NaN is auto-bypassed within one block and the board keeps playing.

#### Integration

- A module that tries `fs` or network access inside the sandbox is denied and reported with exit code 4.
- `render` returns identical descriptors on repeated runs of the same board and input.

#### Unit

- Stability gate rejects infinite gain, NaN and unbounded growth; accepts a well-behaved filter.

## V6: Presets, hand-DSP amp and prompt-to-tone search

**Delivers:** R4

**Build plan**

1. Behavioral amp (preamp waveshaper, tone stack, power-stage sag) and IR cab via partitioned convolution; bundle only licence-cleared IRs.
2. Preset schema with tags (artist, era, genre, descriptors); ~12 starter presets.
3. `preset search` tool and the preset-first workflow in the MCP guidance.
4. Knob-tuning loop using `render`.

**Demo:** Prompt "I want to sound like David Gilmour"; the agent picks a chain, loads it, and then "more spacey and dreamy" raises delay feedback and reverb mix.

**Rests on assumptions:** Q14 (original names), Q29 (oversampling and IR cabs).

### Test plan

#### End-to-end

- A fixed prompt set returns a preset whose tags match for at least 8 of 10 prompts.
- "More spacey" raises measured reverb/delay tail time by a stated minimum without exceeding output limits.

#### Integration

- Search results are deterministic for the same library and query.

#### Unit

- Convolution of an impulse reproduces the IR within 1e-6; amp output stays bounded for full-scale input.

## V7: NAM amp preset

**Delivers:** R4, R0 (realism). Decisions in ADR-0009. Done, with a stand-in capture.

**Build plan**

1. Run NAM WaveNet inference in `rig-core` (a Rust port, not the C++ runtime) as a Capture module kind.
2. Package one licence-cleared capture (the MIT stand-in from the NAM core's examples); add it to a shipped preset with an Amp switch. A real amp capture needs the owner's gear (VGR-50).
3. CPU budget check before a capture is switched in, and fallback to the behavioral amp if over budget.

**Demo:** Switch a preset between the behavioral amp and the NAM capture and hear and see the difference in spectrogram.

**Rests on assumptions:** Q8 (NAM only for shipped presets), Q30 (licence acceptable under Apache-2.0).

### Test plan

#### End-to-end

- The NAM preset plays with zero underruns on the author's machine for 10 minutes.

#### Integration

- A capture exceeding the CPU budget triggers fallback to the behavioral amp, with a visible notice.

#### Unit

- The capture module exposes the common param schema and reports its sample rate.

## V8: Riffs, virtual guitar, amp with effects loop, wah

**Delivers:** test a tone on a riff, an amp that looks and works like one. Decisions in ADR-0008. Done.

**Build plan**

1. Riffs as JSON (and ASCII tab) in `rig/riffs`, with a plucked-string guitar synth shared by the worklet and Node; CLI, MCP and `render --riff`.
2. Tab editor with playhead, loop and live edit; audio-file source.
3. LUFS meter (BS.1770); presets levelled to -16 LUFS on the shipped riffs.
4. Amp split into preamp and power amp (`amp@1` kept), drawn as one head with a SEND/RETURN loop; presets moved to the new layout.
5. Wah with a treadle.

**Demo:** Load Cosmic Lead, play the pentatonic riff, drag the delay in and out of the loop and watch the Level strip.

### Test plan

#### End-to-end

- Edit a riff in the browser and hear it; a riff written through the CLI plays; the meter reads the output; the wah's low tone falls at the toe.

#### Integration

- Every preset renders loud enough and sits within tolerance of -16 LUFS; a pedal in the loop is pushed through the power stage.

#### Unit

- Synth tuning within 0.4 cents; the EBU reference reads -23.0 LUFS; preamp plus power amp match `amp@1` to 1e-5; tab parse and format round-trip.

## V9: Live instruments: real guitar and MIDI keyboard

**Delivers:** play a real electric guitar through an audio interface, and a USB MIDI keyboard as an electric piano, into the same board.

**Build plan**

1. Input device and channel picker for the Guitar source (a Focusrite's Hi-Z jacks are channels 1 and 2); input trim and a clip light.
2. Web MIDI keyboard source: note on/off, sustain, all-notes-off, unplug handling.
3. Polyphonic electric piano voice (8 voices, tine and pickup), shared by the worklet and Node, with an offline event-list render.
4. Hardware check on Ubuntu with the Focusrite (`docs/hardware-checks.md`, manual).

**Demo:** plug in a guitar and a keyboard, pick each as the source, and hear them through the same amp.

### Test plan

- **End-to-end:** a fake stereo input plays only the chosen channel; a fake MIDI port plays notes through the board and unplugging stops them.
- **Unit:** each key within 1 cent; eight notes stay under full scale; trim of +6 dB doubles the peak.

## V10: Release tarball (ADR-0010, standalone first)

**Delivers:** a download that runs the whole rig with only Node installed.

**Build plan**

1. `make dist` bundles the daemon (`rig.mjs`, `sandbox.mjs`), the web UI, `rig_core.wasm`, a launcher and `INSTALL.md` into `dist/rig-<version>-<os>-<arch>.tar.gz` with a checksum.
2. `make dist-smoke` extracts it, starts it and exercises it.
3. `docs/install.md`: start, files, guitar and MIDI setup, PipeWire latency tip, troubleshooting.

**Demo:** extract the tarball on a machine with Node 24, run `./rig`, open the printed address and play.

### Test plan

- **Smoke (`make dist-smoke`, not in `make check`):** the UI is served, an authenticated API call works and an unauthenticated one gets 401, `INSTALL.md` is in the tarball, and the documented `render` and `--help` commands run from the extracted folder with no environment set.
- Publishing the tarball from CI on a version tag is VGR-53 and needs a workflow edit.

## V11: Native plugin (ADR-0010 option B, ADR-0011)

**Delivers:** the rig as a CLAP and a VST3 effect, so DAW users can load it.

**Build plan**

1. `crates/rig-core` ports the `Chain` and every module, amp, cab and the NAM capture to Rust (the same engine for WASM and native, no browser or OS calls).
2. `plugins/rig-plugin` (own workspace): one crate, a shared parameter table, thirteen presets, input and output level and five trims, a 128-frame latency, and a crossfade on preset change. CLAP through nih-plug (ISC); VST3 through the `vst3` crate (MIT or Apache-2.0), never nih-plug's GPL-flagged binding. An optional egui window (`--features editor`) for CLAP.
3. `make plugin` builds `dist/rig-plugin.clap` and `dist/rig-plugin.vst3/`; `make test-plugin` and `make plugin-shot` check them.

**Demo:** load the plugin in a host, pick a preset and play a guitar track through it.

### Test plan

- **Parity:** golden files from the TypeScript `Chain` (`packages/dsp-host/test-data`) are checked by both sides at 1e-6 (modules) and 1e-5 (the 13 shipped presets); a change to a TypeScript module or preset fails until the Rust side matches.
- **Real time:** `Chain::process` and the plugin's audio path allocate nothing (counting allocator).
- **Host-style:** the plugin renders the golden after exactly its latency at any buffer size, channels are independent, a preset swap makes no click, automation and state round-trip through the VST3 COM interfaces, and no dependency is GPL-only.
- **Manual:** loading in a real DAW and running the validators (`docs/hardware-checks.md`, VGR-63 and VGR-64).

## V12: Native engine and CLI (ADR-0012)

**Delivers:** playable latency. A native Rust process owns the audio device; a CLI and the browser UI are clients.

**Build plan**

1. Measure `rig-standalone` on the interface at quantum 64 against the browser (the gate in ADR-0012).
2. `rig-engine`: audio thread (`cpal`, JACK on Linux) running `rig-core`, a control thread, a lock-free parameter queue, device and preset selection.
3. `rig` CLI: `play`, `list`, `set`, `measure` (loopback latency), `render`.
4. A local socket protocol: control messages in, binary tap frames out; the browser UI connects as a client.

**Demo:** plug in the guitar, run `rig play --preset "Stack Rock"`, and play with the loopback figure printed by `rig measure`.

### Test plan

- **Real time:** the audio callback allocates and locks nothing (counting allocator and a lock-free queue test).
- **Parity:** the engine renders the same goldens as the plugin.
- **Manual:** latency and dropouts on the interface (`docs/hardware-checks.md`).

## V13: The Rust chain in the browser

**Delivers:** the hosted playground with sample tracks, running the same Rust code as native, so the TypeScript engine can be archived.

**Build plan**

1. WASM exports for the chain: create from a preset, set a param, process a block.
2. The AudioWorklet drives the Rust chain; a switch keeps the TypeScript one until parity.
3. A native-versus-WASM golden check at a tolerance of about 1e-5 for all thirteen presets.

**Demo:** open the page with no instrument, pick a sample track and a preset, and hear it.

## V14: Rust module SDK (WASM)

**Delivers:** new pedals written in Rust by an agent or by hand, sandboxed.

**Build plan**

1. A declarative graph format over existing Rust blocks (tier 1).
2. A `Module` SDK crate compiled to `wasm32`, a loader in the engine (wasmtime spike first), hot swap with the preset crossfade (tier 2).
3. The same `.wasm` loads in the browser worklet.
4. An agent workflow: write, build, render, listen, adjust.

## V15: Daemon into the engine, archive TypeScript

**Delivers:** one Rust binary, no Node at run time, and the TypeScript engine archived.

**Build plan**

1. Native `rig render` replaces the TypeScript render for the agent loop.
2. Board storage and the HTTP API and live events move into the engine, keeping ADR-0002's rules.
3. MCP moves last.
4. Archive the TypeScript `Chain`, modules, sandbox and daemon; goldens become Rust snapshots; update AGENTS.md.

## Later milestones (not sliced yet)

- M2: circuit builder, more parts (BJT, JFET, op-amp, triode), schematic view, BOM export.
- M3: public registry and hosted playground.
- M4: tone match from a track; digital twin; manufacturing.

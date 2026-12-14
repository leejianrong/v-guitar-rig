# Hardware checks

CI has no sound card, so these are run by hand on a real interface and recorded here per release.

## V1: latency and stability

1. `make dev` and open http://127.0.0.1:5173 in Chrome on Windows.
2. Connect the interface output to an input with a cable (turn monitoring and volume down first).
3. Choose "Guitar input", press Start audio, then "Measure loopback latency". Repeat 5 times.
4. Switch to the test tone, enable the clipper, and let it play 10 minutes; note any dropouts. The footer's "Frame rate" line shows the browser's own underrun count (Chrome only).
5. V4: add six pedals, select each in turn for a minute, and note the fps and dropout count in the footer (target: >= 55 fps, 0 dropouts).

Target: round trip <= 40 ms, no dropouts in 10 minutes (docs/QUESTIONS.md Q3).

| Date               | Interface | Browser | Round trip (ms) | 10-min dropouts | Notes |
| ------------------ | --------- | ------- | --------------- | --------------- | ----- |
| _not yet measured_ |           |         |                 |                 |       |

## Linux (PipeWire): latency and stability with a Focusrite

Setup of the author's machine (2026-12-09): Ubuntu, PipeWire 1.0.5 with WirePlumber, Scarlett 2i2 3rd Gen as the default sink and source (two channels, so the input picker's Input 1 and Input 2 are the two jacks). PipeWire's default quantum is **1024 frames (21 ms at 48 kHz)**, which alone puts the round trip well over the 40 ms target, so lower it first.

1. Check the current setting: `pw-metadata -n settings 0` (`clock.quantum`, `clock.rate`).
2. Lower it for this session (not persistent; it resets on restart): `pw-metadata -n settings 0 clock.force-quantum 128`. Try 64 if 128 is clean. Undo with `pw-metadata -n settings 0 clock.force-quantum 0`.
3. Plug a cable from the interface's line output to input 2 (turn monitoring and volume down first), `pnpm --filter @rig/web dev`, open http://127.0.0.1:5173, choose "Guitar input", pick the Scarlett and Input 2, press Start audio, then "Measure loopback latency" five times.
4. Let the test tone run 10 minutes with `pw-top` open in another terminal and note any ERR (xrun) count against the browser's dropout count in the footer.
5. Chrome and Edge have Web MIDI and the lowest audio latency; Firefox works for audio but its Web MIDI needs a permission step.

Target: round trip <= 40 ms, no dropouts in 10 minutes. If it misses at quantum 64, record the numbers and file a card for a native audio host (docs/PLAN.md, ADR-0010).

| Date               | Quantum | Browser | Round trip (ms, 5 runs) | 10-min dropouts | Notes |
| ------------------ | ------- | ------- | ----------------------- | --------------- | ----- |
| _not yet measured_ |         |         |                         |                 |       |

## V10: CLAP spike in a real host

`spikes/clap` is a native CLAP effect built on `rig-core` (ADR-0010). It builds, but has not been loaded in a host.

1. `cd spikes/clap && cargo build --release`, then copy `target/release/librig_clap_spike.so` to `rig-clipper-spike.clap` in `~/.clap/`.
2. Download `clap-validator` from https://github.com/free-audio/clap-validator/releases, run `clap-validator validate ~/.clap/rig-clipper-spike.clap`, and note any failed test.
3. Load it as an effect in a CLAP host (Reaper, Bitwig, Carla). Play a guitar or a DI track through it and turn Drive up.

| Date          | Host | Validator | Audio passes and distorts | Notes |
| ------------- | ---- | --------- | ------------------------- | ----- |
| _not yet run_ |      |           |                           |       |

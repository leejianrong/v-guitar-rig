# Hardware checks

CI has no sound card, so these are run by hand on a real interface and recorded here per release.

## V1: latency and stability

1. `make wasm`, then `pnpm --filter @rig/web dev` and open http://127.0.0.1:5173 in Chrome on Windows.
2. Connect the interface output to an input with a cable (turn monitoring and volume down first).
3. Choose "Guitar input", press Start audio, then "Measure loopback latency". Repeat 5 times.
4. Switch to the test tone, enable the clipper, and let it play 10 minutes; note any dropouts. The footer's "Frame rate" line shows the browser's own underrun count (Chrome only).
5. V4: add six pedals, select each in turn for a minute, and note the fps and dropout count in the footer (target: >= 55 fps, 0 dropouts).

Target: round trip <= 40 ms, no dropouts in 10 minutes (docs/QUESTIONS.md Q3).

| Date | Interface | Browser | Round trip (ms) | 10-min dropouts | Notes |
|------|-----------|---------|-----------------|-----------------|-------|
| _not yet measured_ | | | | | |

## V10: CLAP spike in a real host

`spikes/clap` is a native CLAP effect built on `rig-core` (ADR-0010). It builds, but has not been loaded in a host.

1. `cd spikes/clap && cargo build --release`, then copy `target/release/librig_clap_spike.so` to `rig-clipper-spike.clap` in `~/.clap/`.
2. Download `clap-validator` from https://github.com/free-audio/clap-validator/releases, run `clap-validator validate ~/.clap/rig-clipper-spike.clap`, and note any failed test.
3. Load it as an effect in a CLAP host (Reaper, Bitwig, Carla). Play a guitar or a DI track through it and turn Drive up.

| Date | Host | Validator | Audio passes and distorts | Notes |
|------|------|-----------|---------------------------|-------|
| _not yet run_ | | | | |

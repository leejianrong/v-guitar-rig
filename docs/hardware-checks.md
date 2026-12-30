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

| Date       | Quantum     | Browser | Round trip (ms, 5 runs)              | 10-min dropouts | Notes                                                                                                                                                                                                                                                                                                     |
| ---------- | ----------- | ------- | ------------------------------------ | --------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 2026-12-26 | 64 (forced) | Firefox | not measured (no loopback cable yet) | not measured    | `pw-top` while playing: Scarlett sink and source nodes at quant 64, but the Firefox streams ran at **1200 frames in (25 ms) and 900 out (19 ms)**, so the browser's own buffers, not the device, set the delay. Firefox streams logged ERR 7 to 14 xruns. `pactl` showed no sink-inputs. Retry in Chrome. |

## Linux: rig-standalone against the browser (VGR-74, the ADR-0012 gate)

The gate for the native engine: the standalone must clearly beat the browser at the same device and quantum. Pass is a round trip well under 15 ms and no dropouts in 10 minutes; otherwise look at the audio setup first.

1. Build: `cd plugins/rig-plugin && cargo build --release --features vst3,editor,standalone --bin rig-standalone`.
2. Force the quantum: `pw-metadata -n settings 0 clock.force-quantum 64` (resets on restart; undo with `... clock.force-quantum 0`). Close the browser tab so only one client is running.
3. Run it through PipeWire's ALSA device (there is no `pw-jack` on this machine, and `hw:` is held by PipeWire): `plugins/rig-plugin/target/release/rig-standalone -b alsa --input-device pipewire --output-device pipewire -p 64 -r 48000`. The Scarlett must be the default sink and source.
4. Round trip: cable from line output to input 2 (monitoring and volume down), guitar unplugged. Run `pw-jack plugins/rig-plugin/target/release/rig-loopback --count 20` (built with the standalone), and in a second terminal link it: `pw-link rig_loopback:out <sink>:playback_FL` and `pw-link <input 2 capture port> rig_loopback:in` (port names from `pw-link -o` and `-i`; link within two seconds or the first clicks are reported missed). It plays a 0.5 ms click every half second and prints the frames until it comes back, then min, median and max. Run it with the standalone stopped, since it measures the interface and graph, not the rig. Repeat five times.
5. Dropouts: run `rig-standalone` for 10 minutes with `pw-top` open and note the ERR change on `virtual_guitar_rig`. Without a cable, linking `rig_loopback:in` to the sink's `monitor_FL` reads about one quantum (1.33 ms at 64) and only checks the tool.

| Date               | Quantum | Host           | Round trip (ms, 5 runs) | 10-min dropouts | Notes |
| ------------------ | ------- | -------------- | ----------------------- | --------------- | ----- |
| _not yet measured_ |         | rig-standalone |                         |                 |       |

## V11: the plugin in a real host

`make plugin` builds `dist/rig-plugin.clap` and `dist/rig-plugin.vst3/` (ADR-0010). The tests drive both through a fake host; neither has been loaded in a real one.

1. `make plugin`, then `mkdir -p ~/.clap ~/.vst3 && cp dist/rig-plugin.clap ~/.clap/ && cp -r dist/rig-plugin.vst3 ~/.vst3/`.
2. Optional validators: `clap-validator validate ~/.clap/rig-plugin.clap` (https://github.com/free-audio/clap-validator/releases) and `pluginval` for the VST3.
3. Load it as an effect in a free host (Carla: `sudo apt install carla`), once as CLAP and once as VST3. Play a guitar or a DI track through it, switch presets, move a trim, and note any crackle. The CLAP build also opens the egui window.

| Date          | Host | Format | Validator | Sounds right, presets switch | Notes |
| ------------- | ---- | ------ | --------- | ---------------------------- | ----- |
| _not yet run_ |      |        |           |                              |       |

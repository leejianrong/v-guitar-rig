# Install and first run

For the downloaded tarball (Linux, x86-64 or arm64). You need **Node 24 or newer** and **Chrome or Edge**; nothing else is installed.

## Start

```bash
tar -xzf rig-*-linux-*.tar.gz
cd rig-*-linux-*/
./rig
```

It prints the address, `http://127.0.0.1:7878`. Open it in Chrome. Stop with Ctrl-C.

- Another port: `./rig --port 8000`.
- Your boards, presets, riffs and modules live in `~/.local/share/guitar-rig` (set `RIG_DIR` to move them). Back up that folder to keep your work; deleting it resets the rig.
- The server only listens on your own machine (`127.0.0.1`). The page gets its access token automatically; command-line tools read it from `<rig dir>/.rig/token`.

## Play a guitar through it

1. Plug the guitar into the interface's **instrument/Hi-Z** input. Turn monitoring ("direct monitor") **off** on the interface, or you will hear the dry guitar a few milliseconds before the processed one.
2. Turn the speakers or headphones down. In the page, set **Source** to **Guitar input** and pick your interface and the input channel (on a two-input Focusrite, Input 1 and Input 2 are the two jacks).
3. Press **Start audio**. Raise the volume slowly; the **Output volume** control sits after the limiter.
4. Pick a preset, or add pedals from the shelf.

Use headphones if you can: with speakers in the same room as the pickup you will get feedback.

## Lower the latency (Linux, PipeWire)

Ubuntu's default buffer is 1024 frames, about 21 ms each way. For playing, lower it for this session:

```bash
pw-metadata -n settings 0 clock.force-quantum 128   # try 64 if 128 is clean
pw-metadata -n settings 0 clock.force-quantum 0     # undo
```

It resets when PipeWire restarts. If you hear crackles, go back up. With the guitar plugged in, "Measure loopback latency" in the page measures the real round trip when an output is cabled back to an input.

## Play a MIDI keyboard

Plug the keyboard in over USB, then in the page pick it under **MIDI input** (Chrome asks for permission once). Notes drive the built-in electric piano, which goes through the same board. If the picker is empty, check that `aconnect -l` lists the keyboard.

## From the command line

`./rig` is the same program as the developer CLI. For example, render a board offline to a WAV file:

```bash
node rig.mjs render --rig-dir ~/.local/share/guitar-rig --board default --riff pentatonic-lick --out out.wav
```

Pass `--rig-dir` as above for any command that reads your boards (the default is a `rig` folder in the current directory, which collides with the launcher). Run `node rig.mjs --help` for the rest (boards, presets, riffs, new pedals, MCP for an LLM).

## Troubleshooting

| Symptom                               | Try                                                                                                                   |
| ------------------------------------- | --------------------------------------------------------------------------------------------------------------------- |
| "Node 24 or newer is required"        | Install Node 24+ from https://nodejs.org and run `./rig` again.                                                       |
| No input device in the list           | Allow the microphone for the page (the lock icon in the address bar), then reload.                                    |
| Page says the browser has no Web MIDI | Use Chrome or Edge.                                                                                                   |
| Crackles or dropouts                  | Raise the PipeWire quantum (above), close other audio apps, and use the interface's own driver rather than a USB hub. |
| Port already in use                   | `./rig --port 8001`.                                                                                                  |

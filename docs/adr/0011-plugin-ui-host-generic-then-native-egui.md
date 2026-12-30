# 0011: Plugin UI: the host's generic controls first, then a native egui editor

Status: accepted (2026-12-15), with one manual check outstanding (see the end). Follows ADR-0010.

## Context

The native plugin (ADR-0010, epic V11) has no window yet. The browser rig is a React app that depends on an AudioWorklet, a Node daemon and analyser data. A DAW plugin gets a parent window from the host and must not drag a runtime or a GC pause onto the audio thread. The choice is how the plugin shows its knobs.

## Options

| Option                                        | What it is                                                                                                                                                     | Licence                                                         | Cost                                                                                                                                                                                                                                                                                          |
| --------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| A. Host-generic UI                            | No editor. The host draws a slider per parameter from the plugin's parameter list.                                                                             | none needed                                                     | Nothing to build; every CLAP and VST3 host supports it. No pedal faces, no meters.                                                                                                                                                                                                            |
| B. Native egui editor                         | An immediate-mode UI in Rust (`nih_plug_egui`, egui, baseview) that draws knobs from the same `ParamSpec` list the core already declares (label, unit, taper). | egui MIT or Apache, baseview MIT or Apache, `nih_plug_egui` ISC | A UI to write and look after in a second language; no pedal artwork for free; X11, macOS and Windows hosts, with no native Wayland embedding.                                                                                                                                                 |
| C. Embedded web view of the existing React UI | A system web view (wry: WebKitGTK, WKWebView, WebView2) inside the plugin window.                                                                              | wry MIT or Apache; the system web view is a runtime dependency  | Reuses the look, but the React UI reads signals from the worklet and the daemon, so a bridge to the audio thread has to be built anyway. A web view needs a GTK or platform event loop inside the host's window; that is a known source of host-specific trouble on Linux. Not measured here. |

## Measured (2026-12-15)

The egui path was audited from the dependency graph of the CLAP spike with `standalone` features switched on (`cargo metadata` over the resolved graph, normal and build edges): **316 packages, none GPL and none with an unknown licence** (about 160 MIT or Apache-2.0, 61 MIT, 6 ISC, the rest permissive dual licences). The GPL-flagged `vst3-sys` is not in that graph because the spike builds CLAP only; VST3 stays a separate card with the permissively licensed `vst3` crate.

Not measured: a rendered window. The build stops at the `x11` crate's `pkg-config` step on this machine: `pkg-config` and the X11, xcb and GL **development** packages are not installed (the runtime libraries are). Installing them needs `sudo`, so the spike code was reverted rather than merged unverified.

## Decision

1. **The first plugin (VGR-61) ships with option A.** It exposes the board's knobs and a preset choice as host parameters. That is enough to load it, automate it and test it, and it needs no UI dependency.
2. **Build option B next, as its own card.** The knob list, labels, units and tapers already live in the Rust `ParamSpec`, so one definition drives the host parameters and the editor. Meters and a preset list come before any artwork.
3. **Do not build option C now.** Revisit it only if the plugin must show the pedalboard visuals; the bridge to the audio thread, not the drawing, is the expensive part.
4. **Native Wayland hosts are a known gap of B** (baseview embeds through X11); say so in the plugin's notes.

## Result of the manual check

Done on 2026-12-21 (VGR-65). With `pkg-config` and the X11, GL, ALSA and JACK development packages installed, the egui editor builds in the `rig-plugin` crate (`--features editor`) and opens through nih-plug's standalone wrapper under Xvfb with the dummy backend. `make plugin-shot` clicks a preset, drags two knobs and checks the pixels; its screenshot is `docs/img/plugin-editor.png`. The editor shows the host parameters only; per-module knobs would need dynamic parameters. Loading it inside a real DAW is still open (VGR-64).

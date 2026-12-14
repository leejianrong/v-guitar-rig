import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { renderRiff } from "./guitar";
import { STARTER_PRESETS } from "./presets";
import { renderBoard } from "./render";
import { STARTER_RIFFS } from "./riffs";

// Every shipped preset, rendered through the TypeScript Chain on a riff, as golden files for the Rust
// Chain (crates/rig-core/tests/preset_parity.rs): the parity gate of ADR-0010. A preset or module that
// changes in only one engine fails one of the two. Regenerate with UPDATE_GOLDEN=1 after a deliberate change.
const dir = join(__dirname, "..", "test-data", "presets");
const BLOCKS = 336; // the first 0.9 s of the riff: several notes, 172 kB per preset
const wasm = new WebAssembly.Module(
  readFileSync(
    new URL("../../../target/wasm32-unknown-unknown/release/rig_core.wasm", import.meta.url),
  ),
);

const riff = STARTER_RIFFS[0];
if (!riff) throw new Error("no shipped riff");
const input = renderRiff(riff, 48000, 0).slice(0, BLOCKS * 128);
const peak = (a: Float32Array) => a.reduce((m, v) => Math.max(m, Math.abs(v)), 0);
const render = (slots: (typeof STARTER_PRESETS)[number]["slots"], id: string) =>
  renderBoard(wasm, { schema: 1, id, name: id, rev: 0, slots }, input);
const f32 = (a: Float32Array) => Buffer.from(a.buffer, a.byteOffset, a.byteLength);
const snapshot = () => STARTER_PRESETS.map((p) => ({ id: p.id, name: p.name, slots: p.slots }));

describe("preset golden files (shared with the Rust Chain)", () => {
  if (process.env.UPDATE_GOLDEN) {
    writeFileSync(join(dir, "input.f32"), f32(input));
    writeFileSync(join(dir, "presets.json"), `${JSON.stringify(snapshot(), null, 1)}\n`);
    for (const p of STARTER_PRESETS)
      writeFileSync(join(dir, `${p.id}.f32`), f32(render(p.slots, p.id)));
  }

  it("the preset snapshot is the shipped presets, so Rust renders the same boards", () => {
    expect(JSON.parse(readFileSync(join(dir, "presets.json"), "utf8"))).toEqual(snapshot());
  });

  it("the input is a whole number of blocks of a real riff", () => {
    expect(input.length % 128).toBe(0);
    expect(peak(input)).toBeGreaterThan(0.05);
  });

  it.each(STARTER_PRESETS.map((p) => p.id))("%s renders as the golden file says", (id) => {
    const p = STARTER_PRESETS.find((x) => x.id === id);
    if (!p) throw new Error(id);
    const got = render(p.slots, p.id);
    const buf = readFileSync(join(dir, `${id}.f32`));
    const want = new Float32Array(buf.buffer, buf.byteOffset, buf.byteLength / 4);
    expect(got.length).toBe(want.length);
    let worst = 0;
    for (let i = 0; i < got.length; i++)
      worst = Math.max(worst, Math.abs((got[i] ?? 0) - (want[i] ?? 0)));
    expect(worst).toBeLessThan(1e-7);
    expect(peak(got), id).toBeGreaterThan(0.01);
  });
});

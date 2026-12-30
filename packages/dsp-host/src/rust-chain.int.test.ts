import { readFileSync } from "node:fs";
import type { Slot } from "@rig/shared";
import { describe, expect, it } from "vitest";
import { RigChain } from "./rust-chain";

const wasm = readFileSync(
  new URL("../../../target/wasm32-unknown-unknown/release/rig_core.wasm", import.meta.url),
);
const instance = () => new WebAssembly.Instance(new WebAssembly.Module(wasm), {});
const data = (name: string) => new URL(`../test-data/presets/${name}`, import.meta.url);
const f32s = (name: string) => {
  const b = readFileSync(data(name));
  return new Float32Array(b.buffer, b.byteOffset, b.byteLength / 4);
};
const presets: { id: string; slots: Slot[] }[] = JSON.parse(
  readFileSync(data("presets.json"), "utf8"),
);

function render(chain: RigChain, input: Float32Array): Float32Array {
  const out = new Float32Array(input.length);
  const block = chain.blockFrames;
  for (let i = 0; i < input.length; i += block)
    chain.process(input.subarray(i, i + block), out.subarray(i, i + block));
  return out;
}

describe("the Rust Chain in WASM (ADR-0012)", () => {
  it("has all thirteen presets to render", () => expect(presets).toHaveLength(13));

  for (const p of presets) {
    it(`renders ${p.id} like the golden file`, () => {
      const chain = new RigChain(instance(), 48000);
      chain.setSlots(p.slots);
      const input = f32s("input.f32");
      const got = render(chain, input);
      const want = f32s(`${p.id}.f32`);
      expect(got.length).toBe(want.length);
      let worst = 0;
      for (let i = 0; i < got.length; i++)
        worst = Math.max(worst, Math.abs((got[i] ?? 0) - (want[i] ?? 0)));
      expect(worst).toBeLessThan(1e-5);
      expect(chain.faults).toEqual([]);
      chain.destroy();
    });
  }

  for (const p of presets) {
    it(`renders ${p.id} like the native engine`, () => {
      const dir = new URL("../../../target/native-renders/", import.meta.url);
      const b = readFileSync(new URL(`${p.id}.f32`, dir)); // written by `make test-integration`
      const native = new Float32Array(b.buffer, b.byteOffset, b.byteLength / 4);
      const chain = new RigChain(instance(), 48000);
      chain.setSlots(p.slots);
      const got = render(chain, f32s("input.f32"));
      expect(got.length).toBe(native.length);
      let worst = 0;
      for (let i = 0; i < got.length; i++)
        worst = Math.max(worst, Math.abs((got[i] ?? 0) - (native[i] ?? 0)));
      expect(worst).toBeLessThan(1e-5);
      chain.destroy();
    });
  }

  it("turning a level knob down makes the output quieter", () => {
    const chain = new RigChain(instance(), 48000);
    const board = presets.find((p) => p.id === "glass-clean")?.slots ?? [];
    chain.setSlots(board);
    const input = f32s("input.f32").subarray(0, 128 * 200);
    const rms = (x: Float32Array) => Math.sqrt(x.reduce((a, v) => a + v * v, 0) / x.length);
    const loud = rms(render(chain, input).subarray(128 * 100));
    expect(chain.setParam("cab", "level", 0.2)).toBe(true);
    const quiet = rms(render(chain, input).subarray(128 * 100));
    expect(quiet).toBeLessThan(loud * 0.5);
    expect(chain.setParam("nope", "level", 1)).toBe(false);
    chain.destroy();
  });

  it("taps the signal after each slot and reports a module that is not in the registry", () => {
    const chain = new RigChain(instance(), 48000);
    chain.setSlots([
      { id: "a", module: "chorus@1", bypass: false, params: {} },
      { id: "b", module: "nope@1", bypass: false, params: {} },
    ]);
    const input = f32s("input.f32").subarray(0, 128);
    render(chain, input);
    expect(chain.taps).toHaveLength(3);
    expect(Array.from(chain.taps[0] as Float32Array)).toEqual(Array.from(input));
    expect(chain.faults).toEqual([{ slotId: "b", message: "not in the module registry" }]);
    chain.destroy();
  });

  it("rejects a board that is not valid JSON of slots, with the core's message", () => {
    const chain = new RigChain(instance(), 48000);
    expect(() => chain.setSlots({ not: "a list" } as unknown as Slot[])).toThrow(/slots/);
    chain.destroy();
  });
});

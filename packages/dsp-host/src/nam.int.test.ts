import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { RigNam } from "./core";
import { parseNam } from "./nam";

const wasm = readFileSync(
  new URL("../../../target/wasm32-unknown-unknown/release/rig_core.wasm", import.meta.url),
);
const instance = () => new WebAssembly.Instance(new WebAssembly.Module(wasm), {});
const data = (f: string) => new URL(`../test-data/nam/${f}`, import.meta.url);
const f32 = (f: string) => {
  const b = readFileSync(data(f));
  return new Float32Array(b.buffer.slice(b.byteOffset, b.byteOffset + b.byteLength));
};
const model = () => parseNam(readFileSync(data("wavenet_a1_standard.nam"), "utf8"));

describe("NAM WaveNet in rig-core", () => {
  it("matches the reference C++ runtime within 1e-4 on a 0.2 s guitar-like clip", () => {
    const input = f32("input.f32");
    const ref = f32("reference.f32");
    const nam = new RigNam(instance(), model());
    const out = new Float32Array(input.length);
    const blk = new Float32Array(128);
    for (let i = 0; i < input.length; i += 128) {
      nam.process(input.subarray(i, i + 128), blk);
      out.set(blk, i);
    }
    let worst = 0;
    let peak = 0;
    for (let i = 0; i < out.length; i++) {
      worst = Math.max(worst, Math.abs((out[i] as number) - (ref[i] as number)));
      peak = Math.max(peak, Math.abs(ref[i] as number));
    }
    expect(peak).toBeGreaterThan(0.3); // the reference really is a loud signal, not silence
    expect(worst).toBeLessThan(1e-4);
  });

  it("gives the same samples whatever the block size", () => {
    const input = f32("input.f32").subarray(0, 1280);
    const a = new RigNam(instance(), model(), 128);
    const b = new RigNam(instance(), model(), 64);
    const oa = new Float32Array(1280);
    const ob = new Float32Array(1280);
    const t = new Float32Array(128);
    for (let i = 0; i < 1280; i += 128) {
      a.process(input.subarray(i, i + 128), t);
      oa.set(t.subarray(0, 128), i);
    }
    const u = new Float32Array(64);
    for (let i = 0; i < 1280; i += 64) {
      b.process(input.subarray(i, i + 64), u);
      ob.set(u, i);
    }
    expect(Array.from(ob)).toEqual(Array.from(oa));
  });

  it("refuses a model whose weights do not fit, with the core's message", () => {
    const m = model();
    expect(() => new RigNam(instance(), { ...m, weights: m.weights.slice(0, 100) })).toThrow(
      /weights/,
    );
  });

  it("names the feature when a file is not the classic WaveNet", () => {
    const j = JSON.parse(readFileSync(data("wavenet_a1_standard.nam"), "utf8"));
    j.config.layers[0].groups_input = 2;
    expect(() => parseNam(JSON.stringify(j))).toThrow(/groups_input/);
    expect(() => parseNam(JSON.stringify({ ...j, architecture: "LSTM" }))).toThrow(/LSTM/);
  });
});

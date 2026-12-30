import { readFileSync } from "node:fs";
import type { Board } from "@rig/shared";
import { describe, expect, it } from "vitest";
import { RigNam } from "./core";
import { MODULES } from "./modules";
import { parseNam } from "./nam";
import { renderBoard } from "./render";

const wasm = new WebAssembly.Module(
  readFileSync(
    new URL("../../../target/wasm32-unknown-unknown/release/rig_core.wasm", import.meta.url),
  ),
);
const data = (f: string) => readFileSync(new URL(`../test-data/nam/${f}`, import.meta.url));
const input = (() => {
  const b = data("input.f32");
  return new Float32Array(b.buffer.slice(b.byteOffset, b.byteOffset + 128 * 40 * 4));
})();
const board = (bypass: boolean, params = {}): Board => ({
  schema: 1,
  id: "cap",
  name: "Capture",
  rev: 0,
  slots: [{ id: "n", module: "nam-test@1", bypass, params }],
});

describe("capture module (ADR-0003)", () => {
  it("has the common param schema and reports the rate it was trained at", () => {
    const def = MODULES["nam-test@1"];
    expect(def?.category).toBe("amp");
    expect(def?.params.map((p) => p.id)).toEqual(["input", "level"]);
    expect(def?.sampleRate).toBe(48000);
  });

  it("renders through a board exactly as the bare WaveNet does", () => {
    const out = renderBoard(wasm, board(false), input);
    const nam = new RigNam(
      new WebAssembly.Instance(wasm, {}),
      parseNam(data("wavenet_a1_standard.nam").toString("utf8")),
    );
    const ref = new Float32Array(input.length);
    const blk = new Float32Array(128);
    for (let i = 0; i < input.length; i += 128) {
      nam.process(input.subarray(i, i + 128), blk);
      ref.set(blk, i);
    }
    let worst = 0;
    // the board fades a slot in; compare once the fade is over
    for (let i = 128 * 8; i < out.length; i++)
      worst = Math.max(worst, Math.abs((out[i] as number) - (ref[i] as number)));
    expect(worst).toBeLessThan(1e-6);
  });

  it("passes the signal through untouched when bypassed", () => {
    const out = renderBoard(wasm, board(true), input);
    expect(Array.from(out.subarray(128 * 8))).toEqual(Array.from(input.subarray(128 * 8)));
  });

  it("level turns the capture down by that many dB", () => {
    const a = renderBoard(wasm, board(false), input);
    const b = renderBoard(wasm, board(false, { level: -6 }), input);
    const peak = (x: Float32Array) =>
      x.subarray(128 * 20).reduce((m, v) => Math.max(m, Math.abs(v)), 0);
    expect(20 * Math.log10(peak(b) / peak(a))).toBeCloseTo(-6, 0);
  });

  it("refuses to run at a rate the capture was not trained at", () => {
    expect(() => renderBoard(wasm, board(false), input, 44100)).toThrow(/trained at 48000/);
  });

  it("stays finite and bounded on an impulse, noise, a full-scale square and DC", () => {
    const n = 128 * 400;
    const stimuli = {
      impulse: Float32Array.from({ length: n }, (_, i) => (i === 0 ? 1 : 0)),
      noise: Float32Array.from({ length: n }, (_, i) => Math.sin(i * 12.9898) * 0.9),
      square: Float32Array.from({ length: n }, (_, i) => (Math.floor(i / 60) % 2 ? 1 : -1)),
      dc: new Float32Array(n).fill(1),
    };
    for (const [name, x] of Object.entries(stimuli)) {
      const out = renderBoard(wasm, board(false), x);
      for (const v of out) expect(Number.isFinite(v), name).toBe(true);
      expect(
        out.reduce((m, v) => Math.max(m, Math.abs(v)), 0),
        name,
      ).toBeLessThan(8);
    }
  });
});

import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { Slot } from "@rig/shared";
import { describe, expect, it } from "vitest";
import { BLOCK, Chain } from "./chain";
import type { ModuleDef } from "./modules";

// The scenarios and golden outputs are shared with crates/rig-core/tests/chain_parity.rs: the Rust Chain
// must reproduce what this one renders (ADR-0010). Regenerate with UPDATE_GOLDEN=1 after a deliberate change.
const dir = join(__dirname, "..", "test-data", "chain");
const wasm = {} as WebAssembly.Module;

const param = (id: string, min: number, max: number, def: number) => ({
  id,
  label: id,
  min,
  max,
  default: def,
  unit: "",
  taper: "linear" as const,
});

const base = { name: "t", category: "drive" as const, description: "test module" };
const gain: ModuleDef = {
  ...base,
  id: "gain@1",
  params: [param("g", 0, 4, 1)],
  create: () => ({
    process(i, o, p) {
      for (let n = 0; n < BLOCK; n++) o[n] = (i[n] ?? 0) * (p.g ?? 1);
    },
  }),
};
const lp: ModuleDef = {
  ...base,
  id: "lp@1",
  params: [param("a", 0.001, 1, 0.1)],
  create: () => {
    let y = 0;
    return {
      process(i, o, p) {
        for (let n = 0; n < BLOCK; n++) {
          y += (p.a ?? 0.1) * ((i[n] ?? 0) - y);
          o[n] = y;
        }
      },
    };
  },
};

interface Scenarios {
  sampleRate: number;
  blocks: number;
  cases: { name: string; events: { block: number; slots: Slot[] }[] }[];
}

/** A fixed test signal: a 110 Hz sine plus a deterministic LCG hiss, so both engines see the same input. */
function input(blocks: number): Float32Array {
  const x = new Float32Array(blocks * BLOCK);
  let s = 12345;
  for (let i = 0; i < x.length; i++) {
    s = (Math.imul(s, 1103515245) + 12345) >>> 0;
    x[i] = 0.4 * Math.sin((2 * Math.PI * 110 * i) / 48000) + 0.1 * (s / 2 ** 32 - 0.5);
  }
  return x;
}

function render(sc: Scenarios, events: { block: number; slots: Slot[] }[]): Float32Array {
  const c = new Chain(wasm, sc.sampleRate, { "gain@1": gain, "lp@1": lp });
  const x = input(sc.blocks);
  const out = new Float32Array(x.length);
  const o = new Float32Array(BLOCK);
  for (let b = 0; b < sc.blocks; b++) {
    for (const e of events) if (e.block === b) c.setSlots(e.slots);
    c.process(x.subarray(b * BLOCK, (b + 1) * BLOCK), o);
    out.set(o, b * BLOCK);
  }
  return out;
}

const f32 = (a: Float32Array) => Buffer.from(a.buffer, a.byteOffset, a.byteLength);

describe("Chain golden files (shared with the Rust Chain)", () => {
  const sc = JSON.parse(readFileSync(join(dir, "scenarios.json"), "utf8")) as Scenarios;
  if (process.env.UPDATE_GOLDEN) {
    mkdirSync(dir, { recursive: true });
    writeFileSync(join(dir, "input.f32"), f32(input(sc.blocks)));
    for (const c of sc.cases) writeFileSync(join(dir, `${c.name}.f32`), f32(render(sc, c.events)));
  }
  it("has a golden file for every case", () => {
    for (const c of sc.cases) expect(existsSync(join(dir, `${c.name}.f32`))).toBe(true);
  });
  it.each(sc.cases.map((c) => c.name))("%s renders exactly as the golden file says", (name) => {
    const c = sc.cases.find((k) => k.name === name);
    if (!c) throw new Error(name);
    const got = render(sc, c.events);
    const buf = readFileSync(join(dir, `${name}.f32`));
    const want = new Float32Array(buf.buffer, buf.byteOffset, buf.byteLength / 4);
    expect(got.length).toBe(want.length);
    let worst = 0;
    for (let i = 0; i < got.length; i++)
      worst = Math.max(worst, Math.abs((got[i] ?? 0) - (want[i] ?? 0)));
    expect(worst).toBeLessThan(1e-7);
  });
});

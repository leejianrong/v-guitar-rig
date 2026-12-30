import { join } from "node:path";
import { design, newBiquad, run as runBiquad } from "./biquad";
import { BLOCK, Chain } from "./chain";
import { MODULES, type ModuleDef } from "./modules";

// Helpers for the golden-file tests of the real TypeScript modules, shared with
// crates/rig-core/tests/modules_parity.rs: the Rust ports must reproduce them (ADR-0010).
export const dir = join(__dirname, "..", "test-data", "modules");
export const PORTED = [
  "delay@1",
  "chorus@1",
  "reverb@1",
  "noise-gate@1",
  "overdrive@1",
  "fuzz@1",
  "diode-clipper@1",
  "preamp@1",
  "poweramp@1",
  "amp@1",
  "wah@1",
  "cab@1",
  "nam-test@1",
];

/** A test module so the Rust biquad is checked in all five kinds. */
const KINDS = ["low", "high", "peak", "lp", "hp"] as const;
const bq: ModuleDef = {
  id: "bq@1",
  name: "Biquad",
  category: "drive",
  description: "test module",
  params: [
    { id: "kind", label: "kind", min: 0, max: 4, default: 0, unit: "", taper: "linear" },
    { id: "hz", label: "hz", min: 20, max: 20000, default: 1000, unit: "", taper: "linear" },
    { id: "gain", label: "gain", min: -24, max: 24, default: 0, unit: "", taper: "linear" },
    { id: "q", label: "q", min: 0.1, max: 10, default: 0.7, unit: "", taper: "linear" },
  ],
  create(sr) {
    const f = newBiquad();
    return {
      process(i, o, p) {
        design(
          f,
          KINDS[Math.round(p.kind ?? 0)] ?? "lp",
          p.hz ?? 1000,
          sr,
          p.gain ?? 0,
          p.q ?? 0.7,
        );
        for (let n = 0; n < BLOCK; n++) o[n] = runBiquad(f, i[n] ?? 0);
      },
    };
  },
};

export interface Cases {
  sampleRate: number;
  blocks: number;
  cases: {
    name: string;
    module: string;
    params: Record<string, number>;
    /** Several slots in order, instead of `module` and `params` (they are then ignored). */
    /** Knob changes applied to the first slot just before `block` (smoothed in, like a hand on the knob). */
    events?: { block: number; params: Record<string, number> }[];
    chain?: { module: string; params: Record<string, number> }[];
    /** Needs the WASM core, so it is rendered by the integration test. */
    core?: boolean;
  }[];
}

/** A played note that stops: 220 Hz for the first third with an impulse up front, then only faint hiss. */
export function input(blocks: number): Float32Array {
  const x = new Float32Array(blocks * BLOCK);
  let s = 777;
  for (let i = 0; i < x.length; i++) {
    s = (Math.imul(s, 1103515245) + 12345) >>> 0;
    const hiss = (s / 2 ** 32 - 0.5) * (i < x.length / 3 ? 0.004 : 0.001);
    x[i] = (i < x.length / 3 ? 0.5 * Math.sin((2 * Math.PI * 220 * i) / 48000) : 0) + hiss;
  }
  x[0] = 1;
  return x;
}

export function render(
  sc: Cases,
  c: Cases["cases"][number],
  wasm: WebAssembly.Module,
): Float32Array {
  const chain = new Chain(wasm, sc.sampleRate, { ...MODULES, "bq@1": bq });
  const slots = c.chain ?? [{ module: c.module, params: c.params }];
  chain.setSlots(
    slots.map((s, i) => ({ id: `m${i}`, module: s.module, bypass: false, params: s.params })),
  );
  const x = input(sc.blocks);
  const out = new Float32Array(x.length);
  const o = new Float32Array(BLOCK);
  for (let b = 0; b < sc.blocks; b++) {
    for (const e of c.events ?? []) {
      if (e.block !== b) continue;
      const first = slots[0];
      if (first) first.params = { ...first.params, ...e.params };
      chain.setSlots(
        slots.map((s, i) => ({ id: `m${i}`, module: s.module, bypass: false, params: s.params })),
      );
    }
    chain.process(x.subarray(b * BLOCK, (b + 1) * BLOCK), o);
    out.set(o, b * BLOCK);
  }
  return out;
}

export const f32 = (a: Float32Array) => Buffer.from(a.buffer, a.byteOffset, a.byteLength);
export const schema = () =>
  Object.fromEntries(PORTED.map((id) => [id, MODULES[id]?.params.map((p) => ({ ...p }))]));

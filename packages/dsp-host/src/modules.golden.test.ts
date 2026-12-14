import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { design, newBiquad, run as runBiquad } from "./biquad";
import { BLOCK, Chain } from "./chain";
import { MODULES, type ModuleDef } from "./modules";

// Golden output of the real TypeScript modules, shared with crates/rig-core/tests/modules_parity.rs: the
// Rust ports must reproduce it (ADR-0010). Regenerate with UPDATE_GOLDEN=1 after a deliberate change.
const dir = join(__dirname, "..", "test-data", "modules");
const wasm = {} as WebAssembly.Module;
const PORTED = ["delay@1", "chorus@1", "reverb@1", "noise-gate@1"];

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

interface Cases {
  sampleRate: number;
  blocks: number;
  cases: { name: string; module: string; params: Record<string, number> }[];
}

/** A played note that stops: 220 Hz for the first third with an impulse up front, then only faint hiss. */
function input(blocks: number): Float32Array {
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

function render(sc: Cases, c: Cases["cases"][number]): Float32Array {
  const chain = new Chain(wasm, sc.sampleRate, { ...MODULES, "bq@1": bq });
  chain.setSlots([{ id: "m", module: c.module, bypass: false, params: c.params }]);
  const x = input(sc.blocks);
  const out = new Float32Array(x.length);
  const o = new Float32Array(BLOCK);
  for (let b = 0; b < sc.blocks; b++) {
    chain.process(x.subarray(b * BLOCK, (b + 1) * BLOCK), o);
    out.set(o, b * BLOCK);
  }
  return out;
}

const f32 = (a: Float32Array) => Buffer.from(a.buffer, a.byteOffset, a.byteLength);
const schema = () =>
  Object.fromEntries(PORTED.map((id) => [id, MODULES[id]?.params.map((p) => ({ ...p }))]));

describe("module golden files (shared with the Rust ports)", () => {
  const sc = JSON.parse(readFileSync(join(dir, "cases.json"), "utf8")) as Cases;
  if (process.env.UPDATE_GOLDEN) {
    mkdirSync(dir, { recursive: true });
    writeFileSync(join(dir, "input.f32"), f32(input(sc.blocks)));
    writeFileSync(join(dir, "schema.json"), `${JSON.stringify(schema(), null, 1)}\n`);
    for (const c of sc.cases) writeFileSync(join(dir, `${c.name}.f32`), f32(render(sc, c)));
  }

  it("has a golden file for every case", () => {
    for (const c of sc.cases) expect(existsSync(join(dir, `${c.name}.f32`))).toBe(true);
  });

  it("the schema file matches the registry, so the Rust schema is compared with the real one", () => {
    expect(JSON.parse(readFileSync(join(dir, "schema.json"), "utf8"))).toEqual(schema());
  });

  it.each(sc.cases.map((c) => c.name))("%s renders as the golden file says", (name) => {
    const c = sc.cases.find((k) => k.name === name);
    if (!c) throw new Error(name);
    const got = render(sc, c);
    const buf = readFileSync(join(dir, `${name}.f32`));
    const want = new Float32Array(buf.buffer, buf.byteOffset, buf.byteLength / 4);
    expect(got.length).toBe(want.length);
    let worst = 0;
    for (let i = 0; i < got.length; i++)
      worst = Math.max(worst, Math.abs((got[i] ?? 0) - (want[i] ?? 0)));
    expect(worst).toBeLessThan(1e-7);
  });

  it("the signals are not silent, so a port that outputs zeros cannot pass", () => {
    for (const c of sc.cases) {
      const out = render(sc, c);
      expect(Math.max(...out.map(Math.abs)), c.name).toBeGreaterThan(0.01);
    }
  });
});

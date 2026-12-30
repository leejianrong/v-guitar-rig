import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { cabIr } from "./cab";
import { type Cases, dir, f32, input, render, schema } from "./golden-modules";

// Regenerate with UPDATE_GOLDEN=1 after a deliberate change (the circuit cases come from the .int test).
const wasm = {} as WebAssembly.Module;

describe("module golden files (shared with the Rust ports)", () => {
  const sc = JSON.parse(readFileSync(join(dir, "cases.json"), "utf8")) as Cases;
  const own = sc.cases.filter((c) => !c.core);
  if (process.env.UPDATE_GOLDEN) {
    mkdirSync(dir, { recursive: true });
    writeFileSync(join(dir, "input.f32"), f32(input(sc.blocks)));
    writeFileSync(join(dir, "schema.json"), `${JSON.stringify(schema(), null, 1)}\n`);
    for (const c of own) writeFileSync(join(dir, `${c.name}.f32`), f32(render(sc, c, wasm)));
    for (let i = 0; i < 4; i++)
      writeFileSync(join(dir, `cab-ir-${i}.f32`), f32(cabIr(i, sc.sampleRate)));
  }

  it.each([0, 1, 2, 3])("cab voicing %i builds the golden impulse response", (i) => {
    const buf = readFileSync(join(dir, `cab-ir-${i}.f32`));
    const want = new Float32Array(buf.buffer, buf.byteOffset, buf.byteLength / 4);
    const got = cabIr(i, sc.sampleRate);
    expect(got.length).toBe(want.length);
    for (let k = 0; k < got.length; k++) expect(got[k]).toBeCloseTo(want[k] ?? 0, 7);
  });

  it("has a golden file for every case", () => {
    for (const c of sc.cases) expect(existsSync(join(dir, `${c.name}.f32`))).toBe(true);
  });

  it("the schema file matches the registry, so the Rust schema is compared with the real one", () => {
    expect(JSON.parse(readFileSync(join(dir, "schema.json"), "utf8"))).toEqual(schema());
  });

  it.each(own.map((c) => c.name))("%s renders as the golden file says", (name) => {
    const c = own.find((k) => k.name === name);
    if (!c) throw new Error(name);
    const got = render(sc, c, wasm);
    const buf = readFileSync(join(dir, `${name}.f32`));
    const want = new Float32Array(buf.buffer, buf.byteOffset, buf.byteLength / 4);
    expect(got.length).toBe(want.length);
    let worst = 0;
    for (let i = 0; i < got.length; i++)
      worst = Math.max(worst, Math.abs((got[i] ?? 0) - (want[i] ?? 0)));
    expect(worst).toBeLessThan(1e-7);
  });

  it("the signals are not silent, so a port that outputs zeros cannot pass", () => {
    for (const c of own) {
      const out = render(sc, c, wasm);
      expect(Math.max(...out.map(Math.abs)), c.name).toBeGreaterThan(0.01);
    }
  });
});

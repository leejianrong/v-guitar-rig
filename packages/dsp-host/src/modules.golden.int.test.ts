import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { DIODE_CLIPPER } from "./core";
import { type Cases, dir, f32, render } from "./golden-modules";

// The circuit-backed cases need the WASM core. Regenerate with UPDATE_GOLDEN=1 after a deliberate change.
const wasm = new WebAssembly.Module(
  readFileSync(
    new URL("../../../target/wasm32-unknown-unknown/release/rig_core.wasm", import.meta.url),
  ),
);

describe("circuit module golden files (shared with the Rust ports)", () => {
  const sc = JSON.parse(readFileSync(join(dir, "cases.json"), "utf8")) as Cases;
  const core = sc.cases.filter((c) => c.core);
  if (process.env.UPDATE_GOLDEN)
    for (const c of core) writeFileSync(join(dir, `${c.name}.f32`), f32(render(sc, c, wasm)));

  it("the netlist file the Rust port includes is the one the TypeScript module solves", () => {
    const file = join(__dirname, "..", "..", "..", "crates", "rig-core", "netlists");
    expect(readFileSync(join(file, "diode-clipper.cir"), "utf8")).toBe(DIODE_CLIPPER);
  });

  it.each(core.map((c) => c.name))("%s renders as the golden file says", (name) => {
    const c = core.find((k) => k.name === name);
    if (!c) throw new Error(name);
    const got = render(sc, c, wasm);
    const buf = readFileSync(join(dir, `${name}.f32`));
    const want = new Float32Array(buf.buffer, buf.byteOffset, buf.byteLength / 4);
    let worst = 0;
    for (let i = 0; i < got.length; i++)
      worst = Math.max(worst, Math.abs((got[i] ?? 0) - (want[i] ?? 0)));
    expect(worst).toBeLessThan(1e-7);
    expect(Math.max(...got.map(Math.abs)), name).toBeGreaterThan(0.01);
  });
});

import { readFileSync } from "node:fs";
import { expect, test } from "@playwright/test";
import { KNOWN_MODULES, renderBoard } from "@rig/dsp-host";
import { type Board, testClip, validateBoard } from "@rig/shared";

// V2 acceptance: the live AudioWorklet code path (run offline in Chromium) and the Node renderer
// produce the same samples within 1e-5 for the same board and clip (docs/PLAN.md, Q23).
const board: Board = {
  schema: 1,
  id: "parity",
  name: "Parity",
  rev: 0,
  slots: [{ id: "s1", module: "diode-clipper@1", bypass: false, params: {} }],
};

for (const [name, slots] of [
  ["a circuit pedal", board.slots],
  ["a NAM capture", [{ id: "n", module: "nam-test@1", bypass: false, params: {} }]],
] as const) {
  test(`browser worklet output matches Node render within 1e-5 on a 5 s clip through ${name}`, async ({
    page,
  }) => {
    const board: Board = { schema: 1, id: "parity", name: "Parity", rev: 0, slots: [...slots] };
    expect(validateBoard(board, KNOWN_MODULES).ok).toBe(true);
    const clip = testClip(5 * 48000);
    const wasm = new WebAssembly.Module(
      readFileSync(
        new URL("../../../target/wasm32-unknown-unknown/release/rig_core.wasm", import.meta.url),
      ),
    );
    const node = renderBoard(wasm, board, clip);

    await page.goto("/");
    const browser = await page.evaluate(([c, slots]) => window.__rigOffline?.(c, slots), [
      Array.from(clip),
      board.slots,
    ] as const);
    expect(browser?.length).toBe(node.length);

    let maxDiff = 0;
    for (let i = 0; i < node.length; i++)
      maxDiff = Math.max(maxDiff, Math.abs((browser?.[i] ?? 0) - (node[i] ?? 0)));
    console.log(`max |browser - node| = ${maxDiff}`);
    expect(maxDiff).toBeLessThanOrEqual(1e-5);
  });
}

import { expect, test } from "@playwright/test";

test("?engine=rust plays a preset through the Rust chain, with live scopes and meter", async ({
  page,
}) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
  await page.goto("/?engine=rust");
  await page.getByRole("button", { name: "Load preset Cosmic Lead" }).click();
  await page.getByLabel("Source").selectOption("riff");
  await page.getByRole("button", { name: "Start audio" }).click();
  await page.waitForFunction(() => window.__rig?.ready === true, undefined, { timeout: 30_000 });
  await expect(page.getByTestId("engine")).toHaveText("Rust (WASM)");

  // the tap after the cab is the board output; the scope and meter both read it
  await page.getByRole("button", { name: "Listen here: Output" }).click();
  await expect.poll(() => page.evaluate(() => window.__rig?.level(110))).toBeGreaterThan(-60);
  const momentary = async () =>
    Number((await page.getByTestId("meter-momentary").textContent()) ?? "-120");
  await expect.poll(momentary, { timeout: 15_000 }).toBeGreaterThan(-40);

  // turning the preset's cab level down is heard: the board output gets quieter
  const before = await page.evaluate(() => window.__rig?.level(110) ?? -120);
  const level = page.getByTestId("pedal-cab@1").getByRole("slider", { name: "Level" });
  await level.focus();
  for (let i = 0; i < 30; i++) await page.keyboard.press("ArrowLeft");
  await expect
    .poll(() => page.evaluate(() => window.__rig?.level(110) ?? -120))
    .toBeLessThan(before - 6);
  await page.screenshot({ path: "test-results/rust-engine.png" });
  expect(errors).toEqual([]);
});

test("the TypeScript chain is still the default", async ({ page }) => {
  await page.goto("/");
  await expect(page.getByTestId("engine")).toHaveText("TypeScript");
});

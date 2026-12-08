import { expect, test } from "@playwright/test";

test("the amp switch swaps the modelled amp for the NAM capture and the spectrum changes", async ({
  page,
}) => {
  await page.goto("/");
  await page.getByRole("button", { name: "Load preset Captured Amp" }).click();
  const capture = page.getByRole("button", { name: "NAM capture" });
  const modelled = page.getByRole("button", { name: "Modelled" });
  await expect(capture).toHaveAttribute("aria-pressed", "true"); // the preset starts on the capture
  await expect(page.getByTestId("pedal-nam-test@1")).toBeVisible();

  await page.getByRole("button", { name: "Start audio" }).click();
  await page.waitForFunction(() => window.__rig?.ready === true, undefined, { timeout: 30_000 });
  await page.getByRole("button", { name: "Listen here: Output" }).click();

  const spectrum = () =>
    page.evaluate(() => [110, 220, 330, 440, 550, 660].map((f) => window.__rig?.level(f) ?? -200));
  await expect.poll(() => page.evaluate(() => window.__rig?.level(110))).toBeGreaterThan(-70);
  await page.waitForTimeout(800);
  const a = await spectrum();
  await page.screenshot({ path: "test-results/capture-nam.png" });

  await modelled.click();
  await expect(modelled).toHaveAttribute("aria-pressed", "true");
  await expect(page.getByTestId("amp-head").getByTestId("pedal-preamp@1")).toBeVisible();
  await expect.poll(() => page.evaluate(() => window.__rig?.level(110))).toBeGreaterThan(-70);
  await page.waitForTimeout(800);
  const b = await spectrum();
  await page.screenshot({ path: "test-results/capture-modelled.png" });

  const worst = Math.max(...a.map((v, i) => Math.abs(v - (b[i] as number))));
  console.log("A", a.map((v) => v.toFixed(1)).join(" "), "B", b.map((v) => v.toFixed(1)).join(" "));
  expect(worst).toBeGreaterThan(3); // some harmonic differs by 3 dB or more
});

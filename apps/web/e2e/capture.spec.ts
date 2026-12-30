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

const startOnCapturePreset = async (page: import("@playwright/test").Page, minRt: number) => {
  await page.addInitScript((v) => {
    window.__rigCaptureMinRt = v;
  }, minRt);
  await page.goto("/");
  await page.getByRole("button", { name: "Load preset Captured Amp" }).click();
  await page.getByRole("button", { name: "Start audio" }).click();
  await page.waitForFunction(() => window.__rig?.ready === true, undefined, { timeout: 30_000 });
  await page.getByRole("button", { name: "Listen here: Output" }).click();
};

test("a capture over the CPU budget is switched off, the modelled amp takes over and a notice says so", async ({
  page,
}) => {
  await startOnCapturePreset(page, 1_000_000); // no machine reaches this
  const notice = page.getByTestId("capture-notice");
  await expect(notice).toBeVisible({ timeout: 15_000 });
  await expect(notice).toContainText("needs 1000000.0x real time");
  await expect(notice).toContainText("modelled amp is back on");
  await expect(page.getByRole("button", { name: "Modelled" })).toHaveAttribute(
    "aria-pressed",
    "true",
  );
  // the sound keeps coming out
  await expect.poll(() => page.evaluate(() => window.__rig?.level(110))).toBeGreaterThan(-70);
  await page.screenshot({ path: "test-results/capture-fallback.png" });
  // asking for the capture again is refused the same way
  await page.getByRole("button", { name: "NAM capture" }).click();
  await expect(page.getByRole("button", { name: "Modelled" })).toHaveAttribute(
    "aria-pressed",
    "true",
  );
});

test("a capture within the CPU budget stays on, with no notice", async ({ page }) => {
  await startOnCapturePreset(page, 0.01);
  await expect.poll(() => page.evaluate(() => window.__rig?.level(110))).toBeGreaterThan(-70);
  await page.waitForTimeout(1500); // long enough for the benchmark to have finished
  await expect(page.getByTestId("capture-notice")).toHaveCount(0);
  await expect(page.getByRole("button", { name: "NAM capture" })).toHaveAttribute(
    "aria-pressed",
    "true",
  );
});

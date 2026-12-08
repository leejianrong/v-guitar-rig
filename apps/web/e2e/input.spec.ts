import { writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, test } from "@playwright/test";

/** A stereo WAV with a 110 Hz sine in the left channel only, played to the browser as the "interface". */
const fake = join(tmpdir(), "rig-left-only.wav");
{
  const rate = 48000;
  const frames = rate * 20;
  const out = Buffer.alloc(44 + frames * 4);
  out.write("RIFF", 0);
  out.writeUInt32LE(36 + frames * 4, 4);
  out.write("WAVEfmt ", 8);
  out.writeUInt32LE(16, 16);
  out.writeUInt16LE(1, 20);
  out.writeUInt16LE(2, 22);
  out.writeUInt32LE(rate, 24);
  out.writeUInt32LE(rate * 4, 28);
  out.writeUInt16LE(4, 32);
  out.writeUInt16LE(16, 34);
  out.write("data", 36);
  out.writeUInt32LE(frames * 4, 40);
  for (let i = 0; i < frames; i++)
    out.writeInt16LE(
      Math.round(0.5 * 32767 * Math.sin((2 * Math.PI * 110 * i) / rate)),
      44 + i * 4,
    );
  writeFileSync(fake, out);
}

test.use({
  launchOptions: {
    args: [
      "--autoplay-policy=no-user-gesture-required",
      "--use-fake-ui-for-media-stream",
      "--use-fake-device-for-media-stream",
      `--use-file-for-fake-audio-capture=${fake}`,
    ],
  },
});

const play = async (page: import("@playwright/test").Page, channel: string) => {
  await page.goto("/");
  await page.getByLabel("Source").selectOption("guitar");
  await page.getByLabel("Channel").selectOption(channel);
  await page.getByRole("button", { name: "Start audio" }).click();
  await page.waitForFunction(() => window.__rig?.ready === true, undefined, { timeout: 30_000 });
  await page.getByRole("button", { name: "Listen here: Output" }).click();
};

test("the picker lists the input and the choice survives a reload", async ({ page }) => {
  await page.goto("/");
  await page.getByLabel("Source").selectOption("guitar");
  const device = page.getByLabel("Input device");
  await expect(device.locator("option")).not.toHaveCount(1); // more than "System default"
  const id = await device.locator("option").nth(1).getAttribute("value");
  await device.selectOption(id ?? "");
  await page.getByLabel("Channel").selectOption("right");
  await page.reload();
  await page.getByLabel("Source").selectOption("guitar");
  await expect(page.getByLabel("Input device")).toHaveValue(id ?? "");
  await expect(page.getByLabel("Channel")).toHaveValue("right");
  await page.screenshot({ path: "test-results/input-picker.png" });
});

test("input 1 plays the jack with the guitar on it", async ({ page }) => {
  await play(page, "left");
  await expect
    .poll(() => page.evaluate(() => window.__rig?.level(110) ?? -200), { timeout: 15_000 })
    .toBeGreaterThan(-60);
});

test("input 2 stays silent when the guitar is on input 1", async ({ page }) => {
  await play(page, "right");
  await page.waitForTimeout(3000);
  expect(await page.evaluate(() => window.__rig?.level(110) ?? -200)).toBeLessThan(-80);
});

test("trim raises the input peak by the dials worth and the clip light holds after 0 dBFS", async ({
  page,
}) => {
  await play(page, "left");
  const peak = () => page.getByTestId("input-peak").innerText().then(Number);
  const trim = page.getByLabel("Input trim");
  await expect.poll(peak).toBeCloseTo(-6, 0); // the file is a 0.5 sine
  await expect(page.getByTestId("input-clip")).toHaveAttribute("data-clipped", "false");
  await trim.fill("6");
  await expect.poll(peak).toBeCloseTo(0, 0);
  await expect(page.getByTestId("input-clip")).toHaveAttribute("data-clipped", "true");
  await page.screenshot({ path: "test-results/input-trim-clip.png" });
  await trim.fill("0");
  await expect(page.getByTestId("input-clip")).toHaveAttribute("data-clipped", "false", {
    timeout: 3000,
  });
});

import { expect, test } from "@playwright/test";

declare global {
  interface Window {
    __midi: { send(bytes: number[]): void; unplug(): void; plug(): void };
  }
}

// A stand-in for a USB keyboard: Chromium has no MIDI device here, so the page gets a fake MIDIAccess.
test.beforeEach(async ({ page }) => {
  await page.addInitScript(() => {
    // biome-ignore lint/suspicious/noExplicitAny: a test double for the Web MIDI API
    const input: any = { id: "kbd", name: "Fake Keys 49", state: "connected", onmidimessage: null };
    // biome-ignore lint/suspicious/noExplicitAny: a test double for the Web MIDI API
    const access: any = { inputs: new Map([["kbd", input]]), onstatechange: null };
    // biome-ignore lint/suspicious/noExplicitAny: a test double for the Web MIDI API
    (navigator as any).requestMIDIAccess = async () => access;
    window.__midi = {
      send: (bytes) => input.onmidimessage?.({ data: Uint8Array.from(bytes) }),
      unplug: () => {
        access.inputs.delete("kbd");
        input.state = "disconnected";
        access.onstatechange?.({ port: input });
      },
      plug: () => {
        input.state = "connected";
        access.inputs.set("kbd", input);
        access.onstatechange?.({ port: input });
      },
    };
  });
});

const start = async (page: import("@playwright/test").Page) => {
  await page.goto("/");
  await page.getByLabel("Source").selectOption("keys");
  await expect(page.getByLabel("MIDI input")).toHaveValue("kbd");
  await page.getByRole("button", { name: "Start audio" }).click();
  await page.waitForFunction(() => window.__rig?.ready === true, undefined, { timeout: 30_000 });
};

test("notes played on the keyboard reach the audio thread and show as held", async ({ page }) => {
  await start(page);
  const held = page.getByTestId("midi-notes");
  await expect(held).toHaveText("-");
  await page.evaluate(() => {
    window.__midi.send([0x90, 60, 100]);
    window.__midi.send([0x90, 64, 90]);
    window.__midi.send([0x90, 67, 80]);
  });
  await expect(held).toHaveText("C4 E4 G4");
  await page.screenshot({ path: "test-results/midi-keys.png" });
  await page.evaluate(() => window.__midi.send([0x80, 64, 0]));
  await expect(held).toHaveText("C4 G4");
});

test("a sustain pedal keeps released notes sounding until it is lifted", async ({ page }) => {
  await start(page);
  await page.evaluate(() => {
    window.__midi.send([0xb0, 64, 127]);
    window.__midi.send([0x90, 60, 100]);
    window.__midi.send([0x80, 60, 0]);
  });
  await expect(page.getByTestId("midi-notes")).toHaveText("C4");
  await page.evaluate(() => window.__midi.send([0xb0, 64, 0]));
  await expect(page.getByTestId("midi-notes")).toHaveText("-");
});

test("unplugging the keyboard lets every held note go", async ({ page }) => {
  await start(page);
  await page.evaluate(() => window.__midi.send([0x90, 60, 100]));
  await expect(page.getByTestId("midi-notes")).toHaveText("C4");
  await page.evaluate(() => window.__midi.unplug());
  await expect(page.getByTestId("midi-notes")).toHaveText("-");
  await expect(page.getByLabel("MIDI input")).toContainText("No MIDI keyboard found");
  await page.evaluate(() => window.__midi.plug());
  await expect(page.getByLabel("MIDI input")).toHaveValue("kbd");
});

test("a note on the keyboard sounds as an electric piano through the board, and dies after release", async ({
  page,
}) => {
  await start(page);
  await page.getByRole("button", { name: "Listen here: Output" }).click();
  const a3 = () => page.evaluate(() => window.__rig?.level(220) ?? -200);
  await expect.poll(a3).toBeLessThan(-80); // nothing yet
  await page.evaluate(() => window.__midi.send([0x90, 57, 110])); // A3, 220 Hz
  await expect.poll(a3, { timeout: 10_000 }).toBeGreaterThan(-50);
  await page.screenshot({ path: "test-results/midi-piano.png" });
  // a chord: the board's clipper adds harmonics, so more than the keys' own fundamentals is heard
  await page.evaluate(() => {
    window.__midi.send([0x90, 61, 110]);
    window.__midi.send([0x90, 64, 110]);
  });
  await expect
    .poll(() => page.evaluate(() => window.__rig?.level(277.18) ?? -200), { timeout: 10_000 })
    .toBeGreaterThan(-55); // C#4
  await page.evaluate(() => {
    for (const n of [57, 61, 64]) window.__midi.send([0x80, n, 0]);
  });
  await expect.poll(a3, { timeout: 10_000 }).toBeLessThan(-70);
});

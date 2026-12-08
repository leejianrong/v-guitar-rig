import { describe, expect, it } from "vitest";
import { Keys, noteName } from "./keys";

const on = (k: Keys, n: number, v = 100) => k.handle(0x90, n, v);
const off = (k: Keys, n: number) => k.handle(0x80, n, 0);

describe("Keys", () => {
  it("holds notes while the keys are down and lets go when they come up", () => {
    const k = new Keys();
    expect(on(k, 64)).toBe(true);
    on(k, 60);
    expect(k.sounding).toEqual([60, 64]);
    expect(k.velocity(64)).toBe(100);
    expect(off(k, 60)).toBe(true);
    expect(k.sounding).toEqual([64]);
  });

  it("treats note-on with velocity 0 as note-off, on any channel", () => {
    const k = new Keys();
    k.handle(0x93, 60, 90);
    expect(k.handle(0x95, 60, 0)).toBe(true);
    expect(k.sounding).toEqual([]);
  });

  it("keeps released notes sounding under the sustain pedal until it lifts", () => {
    const k = new Keys();
    on(k, 60);
    k.handle(0xb0, 64, 127);
    expect(off(k, 60)).toBe(false); // still sounding
    expect(k.sounding).toEqual([60]);
    expect(k.handle(0xb0, 64, 0)).toBe(true);
    expect(k.sounding).toEqual([]);
  });

  it("clears everything on all-notes-off and on a device going away", () => {
    const k = new Keys();
    on(k, 60);
    on(k, 67);
    expect(k.handle(0xb0, 123, 0)).toBe(true);
    expect(k.sounding).toEqual([]);
    on(k, 60);
    k.handle(0xb0, 64, 127);
    off(k, 60);
    k.clear();
    expect(k.sounding).toEqual([]);
  });

  it("ignores messages that are not about notes", () => {
    const k = new Keys();
    expect(k.handle(0xe0, 0, 64)).toBe(false); // pitch bend
    expect(k.handle(0xb0, 1, 50)).toBe(false); // mod wheel
  });

  it("names notes", () => {
    expect([noteName(60), noteName(61), noteName(21), noteName(108)]).toEqual([
      "C4",
      "C#4",
      "A0",
      "C8",
    ]);
  });
});

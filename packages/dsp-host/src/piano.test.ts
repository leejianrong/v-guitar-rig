import { describe, expect, it } from "vitest";
import { type KeyEvent, renderKeys } from "./piano";

const SR = 48000;
const on = (at: number, note: number, vel = 100): KeyEvent => ({
  at,
  status: 0x90,
  d1: note,
  d2: vel,
});
const off = (at: number, note: number): KeyEvent => ({ at, status: 0x80, d1: note, d2: 0 });
const peak = (x: Float32Array, from = 0, to = x.length) =>
  x.subarray(from, to).reduce((m, v) => Math.max(m, Math.abs(v)), 0);

/** Pitch from the time n whole cycles take between upward zero crossings, with linear interpolation. */
function hz(x: Float32Array, from: number, to: number): number {
  const at: number[] = [];
  for (let i = from + 1; i < to; i++) {
    const a = x[i - 1] as number;
    const b = x[i] as number;
    if (a <= 0 && b > 0) at.push(i - 1 + -a / (b - a));
  }
  return ((at.length - 1) * SR) / ((at[at.length - 1] as number) - (at[0] as number));
}
const cents = (a: number, b: number) => 1200 * Math.log2(a / b);

describe("electric piano", () => {
  it("plays each key within 1 cent of its pitch", () => {
    for (const note of [36, 48, 60, 69, 72, 84]) {
      const out = renderKeys([on(0, note)], SR, 2);
      const f = hz(out, SR * 0.8, SR * 1.8); // after the bark has gone
      expect(Math.abs(cents(f, 440 * 2 ** ((note - 69) / 12))), `note ${note}`).toBeLessThan(1);
    }
  });

  it("is silent until a key is struck, and stays finite", () => {
    const out = renderKeys([], SR, 0.2);
    expect(peak(out)).toBe(0);
    const loud = renderKeys([on(0, 60, 127)], SR, 1);
    for (const v of loud) expect(Number.isFinite(v)).toBe(true);
    expect(peak(loud)).toBeGreaterThan(0.1);
  });

  it("is louder when struck harder", () => {
    const soft = renderKeys([on(0, 60, 30)], SR, 0.5);
    const hard = renderKeys([on(0, 60, 120)], SR, 0.5);
    expect(peak(hard)).toBeGreaterThan(2 * peak(soft));
  });

  it("plays eight notes at once without reaching full scale", () => {
    const notes = [36, 43, 48, 55, 60, 64, 67, 72];
    const out = renderKeys(
      notes.map((n) => on(0, n, 127)),
      SR,
      1,
    );
    expect(peak(out)).toBeLessThan(1);
    expect(peak(out)).toBeGreaterThan(0.3);
  });

  it("steals the oldest voice for a ninth note and keeps playing", () => {
    const ev = Array.from({ length: 9 }, (_, i) => on(i * 64, 48 + i * 2));
    const out = renderKeys(ev, SR, 1);
    expect(peak(out)).toBeLessThan(1);
    expect(peak(out, SR * 0.5)).toBeGreaterThan(0.05);
  });

  it("rings after release only briefly, and holds under the sustain pedal", () => {
    const free = renderKeys([on(0, 60), off(SR * 0.3, 60)], SR, 2);
    const held = renderKeys(
      [{ at: 0, status: 0xb0, d1: 64, d2: 127 }, on(0, 60), off(SR * 0.3, 60)],
      SR,
      2,
    );
    expect(peak(free, SR * 1, SR * 2)).toBeLessThan(1e-3);
    expect(peak(held, SR * 1, SR * 2)).toBeGreaterThan(0.005);
    const lifted = renderKeys(
      [
        { at: 0, status: 0xb0, d1: 64, d2: 127 },
        on(0, 60),
        off(SR * 0.3, 60),
        { at: SR * 1, status: 0xb0, d1: 64, d2: 0 },
      ],
      SR,
      2,
    );
    expect(peak(lifted, SR * 1.6, SR * 2)).toBeLessThan(1e-3);
  });

  it("renders the same samples every time", () => {
    const ev = [on(0, 60), on(4800, 64), off(24000, 60)];
    expect(Array.from(renderKeys(ev, SR, 1))).toEqual(Array.from(renderKeys(ev, SR, 1)));
  });
});

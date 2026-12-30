/**
 * Which keys of a MIDI keyboard are sounding. Channel is ignored (omni). Pure state, shared by the
 * worklet and Node, so the same events give the same notes everywhere.
 */
export class Keys {
  private readonly down = new Map<number, number>(); // note -> velocity, while the key is held
  private readonly sustained = new Set<number>(); // released with the pedal down
  private pedal = false;

  /** Notes sounding now (held, or released under the sustain pedal), lowest first. */
  get sounding(): number[] {
    return [...new Set([...this.down.keys(), ...this.sustained])].sort((a, b) => a - b);
  }

  velocity(note: number): number {
    return this.down.get(note) ?? 0;
  }

  /** Apply one MIDI message. Returns true when the set of sounding notes changed. */
  handle(status: number, d1: number, d2: number): boolean {
    const before = this.sounding.join();
    const kind = status & 0xf0;
    if (kind === 0x90 && d2 > 0) {
      this.down.set(d1, d2);
      this.sustained.delete(d1);
    } else if (kind === 0x80 || kind === 0x90) {
      this.release(d1);
    } else if (kind === 0xb0 && d1 === 64) {
      this.pedal = d2 >= 64;
      if (!this.pedal) this.sustained.clear();
    } else if (kind === 0xb0 && (d1 === 120 || d1 === 123)) {
      this.clear();
    }
    return this.sounding.join() !== before;
  }

  /** A device went away: nothing it held may keep sounding. */
  clear(): void {
    this.down.clear();
    this.sustained.clear();
    this.pedal = false;
  }

  private release(note: number): void {
    if (!this.down.delete(note)) return;
    if (this.pedal) this.sustained.add(note);
  }
}

const NAMES = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
/** `60` -> `C4` */
export const noteName = (note: number): string => `${NAMES[note % 12]}${Math.floor(note / 12) - 1}`;

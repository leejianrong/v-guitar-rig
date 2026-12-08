/**
 * A polyphonic electric piano: each note is a struck tine heard through a pickup. The tine is a pair of
 * sine operators (a carrier and a modulator at the same pitch) whose modulation fades fast, so a hard key
 * barks and then rings clean; a faint high partial is the bell of the tine's tip; the pickup adds the
 * even harmonics a real one does. Shared by the worklet and Node (ADR-0001), like the guitar synth.
 */

const TWO_PI = 2 * Math.PI;
const VOICES = 8;
/** A lone full-velocity note peaks near 0.16; eight together stay under full scale (see the test). */
const GAIN = 0.1;

interface Voice {
  note: number;
  vel: number; // 0..1
  active: boolean;
  held: boolean; // key still down
  sustained: boolean; // key up, pedal down
  age: number; // samples since the strike
  c: number; // carrier phase, cycles
  m: number; // modulator phase
  b: number; // bell phase
  amp: number; // ring envelope, 1 at the strike
  rel: number; // release gain, 1 while ringing
  decay: number; // per-sample ring multiplier
  bark: number; // per-sample fade of the modulation index
  idx: number; // current modulation index
  bell: number; // bell level
  hz: number;
  strike: number; // started-at counter, for stealing the oldest
}

const midiHz = (n: number) => 440 * 2 ** ((n - 69) / 12);

export class ElectricPiano {
  private readonly voices: Voice[] = Array.from({ length: VOICES }, () => ({
    note: 0,
    vel: 0,
    active: false,
    held: false,
    sustained: false,
    age: 0,
    c: 0,
    m: 0,
    b: 0,
    amp: 0,
    rel: 1,
    decay: 1,
    bark: 1,
    idx: 0,
    bell: 0,
    hz: 0,
    strike: 0,
  }));
  private pedal = false;
  private counter = 0;
  private readonly relPerSample: number;

  constructor(private readonly sr: number) {
    this.relPerSample = 0.001 ** (1 / (0.18 * sr)); // a 60 dB fall in 180 ms once the key is up
  }

  /** How many voices are ringing. */
  get playing(): number {
    return this.voices.filter((v) => v.active).length;
  }

  /** Apply one MIDI message; the channel is ignored. */
  handle(status: number, d1: number, d2: number): void {
    const kind = status & 0xf0;
    if (kind === 0x90 && d2 > 0) this.noteOn(d1, d2 / 127);
    else if (kind === 0x80 || kind === 0x90) this.noteOff(d1);
    else if (kind === 0xb0 && d1 === 64) this.sustain(d2 >= 64);
    else if (kind === 0xb0 && (d1 === 120 || d1 === 123)) this.allOff();
  }

  private noteOn(note: number, vel: number) {
    // a key struck again retakes its own voice; otherwise a free one, else the oldest is stolen
    const v =
      this.voices.find((x) => x.active && x.note === note) ??
      this.voices.find((x) => !x.active) ??
      this.voices.reduce((a, b) => (b.strike < a.strike ? b : a));
    // low notes ring for seconds, high ones die sooner
    const t60 = Math.max(1.2, 6 - (note - 36) * 0.07);
    v.note = note;
    v.vel = vel;
    v.active = true;
    v.held = true;
    v.sustained = false;
    v.age = 0;
    v.c = 0;
    v.m = 0;
    v.b = 0;
    v.amp = 1;
    v.rel = 1;
    v.hz = midiHz(note);
    v.decay = 0.001 ** (1 / (t60 * this.sr));
    v.bark = Math.exp(-1 / (0.22 * this.sr));
    v.idx = 0.3 + 2.2 * vel * vel; // a soft key is nearly a sine, a hard one barks
    v.bell = 0.05 + 0.25 * vel;
    v.strike = ++this.counter;
  }

  private noteOff(note: number) {
    for (const v of this.voices)
      if (v.active && v.held && v.note === note) {
        v.held = false;
        if (this.pedal) v.sustained = true;
      }
  }

  private sustain(on: boolean) {
    this.pedal = on;
    if (!on) for (const v of this.voices) v.sustained = false;
  }

  private allOff() {
    for (const v of this.voices) {
      v.held = false;
      v.sustained = false;
    }
    this.pedal = false;
  }

  /** Fill `out` with the next samples. */
  process(out: Float32Array): void {
    out.fill(0);
    const attack = 0.002 * this.sr;
    for (const v of this.voices) {
      if (!v.active) continue;
      const step = v.hz / this.sr;
      for (let i = 0; i < out.length; i++) {
        const releasing = !v.held && !v.sustained;
        if (releasing) v.rel *= this.relPerSample;
        const env = v.amp * v.rel * (v.age < attack ? v.age / attack : 1);
        const phase = TWO_PI * v.c;
        const tine = Math.sin(phase + v.idx * Math.sin(TWO_PI * v.m));
        const bell = v.bell * Math.sin(TWO_PI * v.b) * (v.idx / 2.5);
        const y = (tine + bell) * env * v.vel;
        out[i] = (out[i] as number) + GAIN * (y + 0.18 * y * Math.abs(y));
        v.c += step;
        v.m += step;
        v.b += step * 14;
        if (v.c >= 1) v.c -= 1;
        if (v.m >= 1) v.m -= 1;
        if (v.b >= 1) v.b -= 1;
        v.amp *= v.decay;
        v.idx *= v.bark;
        v.age++;
      }
      if (v.rel < 1e-4 || v.amp < 1e-4) v.active = false;
    }
  }
}

/** A MIDI message at a sample position, for offline renders. */
export interface KeyEvent {
  at: number;
  status: number;
  d1: number;
  d2: number;
}

/** Render `events` offline with the same code the worklet runs: `seconds` of mono audio. */
export function renderKeys(events: KeyEvent[], sampleRate: number, seconds: number): Float32Array {
  const piano = new ElectricPiano(sampleRate);
  const out = new Float32Array(Math.round(seconds * sampleRate));
  const sorted = [...events].sort((a, b) => a.at - b.at);
  const block = new Float32Array(128);
  let next = 0;
  for (let at = 0; at < out.length; at += 128) {
    // an event lands at the start of the block it falls in, as in the worklet
    while (next < sorted.length && (sorted[next] as KeyEvent).at < at + 128) {
      const e = sorted[next++] as KeyEvent;
      piano.handle(e.status, e.d1, e.d2);
    }
    piano.process(block);
    out.set(block.subarray(0, Math.min(128, out.length - at)), at);
  }
  return out;
}

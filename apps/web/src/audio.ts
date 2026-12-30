import { BLOCK, Chain, type Fault, type Loudness } from "@rig/dsp-host";
import type { Riff, Slot } from "@rig/shared";
import wasmUrl from "../../../target/wasm32-unknown-unknown/release/rig_core.wasm?url";
import workletUrl from "./worklet.ts?worker&url";

/** Which board engine plays: the TypeScript chain, or the Rust one with `?engine=rust` (ADR-0012). */
export const engine: "ts" | "rust" =
  new URLSearchParams(location.search).get("engine") === "rust" ? "rust" : "ts";

export type Source = "tone" | "guitar" | "riff" | "file" | "keys";

let wasm: Promise<WebAssembly.Module> | null = null;
export const loadWasm = () => {
  wasm ??= WebAssembly.compileStreaming(fetch(wasmUrl));
  return wasm;
};

/**
 * How many times faster than real time one module renders on this machine's main thread. The audio
 * thread has no clock, so a capture's cost (V7) can only be measured here, before it is switched in.
 */
export async function benchmarkSlot(moduleId: string, blocks = 500, passes = 3): Promise<number> {
  const chain = new Chain(await loadWasm());
  chain.setSlots([{ id: "b", module: moduleId, bypass: false, params: {} }]);
  const inp = new Float32Array(BLOCK);
  const out = new Float32Array(BLOCK);
  // best of a few: another thread or tab stealing the CPU only ever makes a pass slower
  let fastest = Number.POSITIVE_INFINITY;
  for (let pass = 0; pass < passes; pass++) {
    const t0 = performance.now();
    for (let b = 0; b < blocks; b++) {
      for (let i = 0; i < BLOCK; i++)
        inp[i] = 0.9 * Math.sin((2 * Math.PI * 110 * (b * BLOCK + i)) / 48000);
      chain.process(inp, out);
    }
    fastest = Math.min(fastest, (performance.now() - t0) / blocks);
    await new Promise((r) => setTimeout(r)); // let the page and audio thread run between passes
  }
  return ((BLOCK / 48000) * 1000) / fastest;
}

/** How many times faster than real time the diode-clipper chain renders, on this machine's main thread. */
export const benchmarkHeadroom = () => benchmarkSlot("diode-clipper@1");

/** The signal going into and coming out of one pedal over the same stretch of time. */
export interface Pair {
  slot: number;
  before: Float32Array;
  after: Float32Array;
}

export interface ProbeResult {
  /** Round trip in ms, or null if no click came back. */
  ms: number | null;
}

/** Which audio input the Guitar source reads, and which of its channels. */
export type GuitarInput = { deviceId?: string; channel: "left" | "right" | "sum" };

/**
 * The audio inputs of this machine. Browsers hide device names until the page has had microphone
 * permission, so this asks once and lets go of the stream straight away.
 */
export async function listInputs(): Promise<{ id: string; label: string }[]> {
  const probe = await navigator.mediaDevices.getUserMedia({ audio: true });
  for (const t of probe.getTracks()) t.stop();
  const all = await navigator.mediaDevices.enumerateDevices();
  return all
    .filter((d) => d.kind === "audioinput" && d.deviceId !== "communications")
    .map((d) => ({ id: d.deviceId, label: d.label || "Audio input" }));
}

/** The live audio graph: source -> level -> worklet (the board) -> limiter -> volume -> speakers. */
export class Rig {
  readonly sampleRate: number;
  readonly latencyMs: number;
  /** Output underruns since start, from the browser's own playback stats; null where it has none. */
  get underruns(): number | null {
    return (
      (this.ctx as unknown as { playbackStats?: { underrunEvents: number } }).playbackStats
        ?.underrunEvents ?? null
    );
  }
  private readonly ctx: AudioContext;
  private tapListeners = new Set<(frame: Float32Array) => void>();
  private pairListeners = new Set<(p: Pair) => void>();
  private faultListeners = new Set<(f: Fault[]) => void>();
  private probeListeners = new Set<(r: ProbeResult) => void>();
  private meterListeners = new Set<(m: Loudness) => void>();
  private keyListeners = new Set<(notes: number[]) => void>();
  private beatListeners = new Set<(b: { beat: number; ended: boolean }) => void>();

  private constructor(
    ctx: AudioContext,
    private readonly node: AudioWorkletNode,
    private readonly level: GainNode,
    private readonly trim: GainNode,
    private readonly peak: AnalyserNode,
    private readonly volume: GainNode,
    private readonly stream: MediaStream | null,
    private readonly synth: boolean,
    private readonly keys: boolean,
  ) {
    this.ctx = ctx;
    this.sampleRate = ctx.sampleRate;
    this.latencyMs = (ctx.baseLatency + (ctx.outputLatency || 0)) * 1000;
    node.port.onmessage = (e) => {
      const m = e.data;
      if (m.type === "tap") for (const l of this.tapListeners) l(m.frame);
      else if (m.type === "pair") for (const l of this.pairListeners) l(m);
      else if (m.type === "meter") for (const l of this.meterListeners) l(m);
      else if (m.type === "beat") for (const l of this.beatListeners) l(m);
      else if (m.type === "keys") for (const l of this.keyListeners) l(m.notes);
      else if (m.type === "faults") for (const l of this.faultListeners) l(m.faults);
      else if (m.type === "probe-result") {
        const d = m.data as Float32Array;
        let peak = 0;
        for (let i = 64; i < d.length; i++) peak = Math.max(peak, Math.abs(d[i] ?? 0));
        const at = peak < 0.02 ? -1 : d.findIndex((v, i) => i > 0 && Math.abs(v) > peak * 0.3);
        for (const l of this.probeListeners) l({ ms: at < 0 ? null : (at / m.sampleRate) * 1000 });
      }
    };
  }

  static async start(
    source: Source,
    slots: Slot[],
    sources: string[],
    level: number,
    volume: number,
    file?: File,
    input: GuitarInput = { channel: "sum" },
  ): Promise<Rig> {
    const ctx = new AudioContext({ sampleRate: 48000, latencyHint: "interactive" });
    await ctx.audioWorklet.addModule(workletUrl);
    const node = new AudioWorkletNode(ctx, "rig-processor", {
      numberOfInputs: 1,
      outputChannelCount: [2],
      channelCount: 1, // a stereo file is mixed down to one signal, not read from its left channel only
      channelCountMode: "explicit",
    });
    const ready = new Promise<void>((resolve) => {
      node.port.onmessage = (e) => e.data.type === "ready" && resolve();
    });
    node.port.postMessage({ type: "modules", sources });
    node.port.postMessage({ type: "init", module: await loadWasm(), slots, engine });
    await ready;

    const gain = ctx.createGain();
    gain.gain.value = level;
    let src: AudioNode;
    let stream: MediaStream | null = null;
    if (source === "guitar") {
      // raw instrument signal: no echo cancellation, noise suppression or auto gain
      stream = await navigator.mediaDevices.getUserMedia({
        audio: {
          deviceId: input.deviceId ? { exact: input.deviceId } : undefined,
          echoCancellation: false,
          noiseSuppression: false,
          autoGainControl: false,
          // an interface has several inputs; take both so one can be picked, a mic stays mono
          channelCount: { ideal: 2 },
        },
      });
      const mic = ctx.createMediaStreamSource(stream);
      const two = (stream.getAudioTracks()[0]?.getSettings().channelCount ?? 1) > 1;
      if (input.channel === "sum" || !two) {
        src = mic;
      } else {
        // one jack of the interface only: the Hi-Z guitar input is left or right, never both
        const split = ctx.createChannelSplitter(2);
        mic.connect(split);
        src = ctx.createGain();
        split.connect(src, input.channel === "left" ? 0 : 1);
      }
    } else if (source === "file") {
      const player = ctx.createBufferSource();
      player.buffer = await ctx.decodeAudioData(await (file as File).arrayBuffer());
      player.loop = true;
      player.start();
      src = player;
    } else if (source === "riff" || source === "keys") {
      src = ctx.createGain(); // silent: the worklet plays the virtual guitar or the keyboard itself
    } else {
      const osc = ctx.createOscillator();
      osc.frequency.value = 110;
      osc.start();
      src = osc;
    }
    node.port.postMessage({
      type: "input",
      synth: source === "riff",
      keys: source === "keys",
      level,
    });
    // trim and peak reader sit first: what clips is the signal as it reaches the board
    const trim = ctx.createGain();
    const peak = ctx.createAnalyser();
    peak.fftSize = 2048; // 43 ms at 48 kHz, longer than the 33 ms between reads, so no peak is missed
    src.connect(trim);
    trim.connect(peak);
    trim.connect(gain);
    gain.connect(node);
    // master limiter (ADR-0004): a hard ceiling before the speakers
    const limiter = ctx.createDynamicsCompressor();
    limiter.threshold.value = -3;
    limiter.knee.value = 0;
    limiter.ratio.value = 20;
    node.connect(limiter);
    // after the limiter, so the volume knob can only turn things down from the ceiling
    const out = ctx.createGain();
    out.gain.value = volume;
    limiter.connect(out);
    out.connect(ctx.destination);
    await ctx.resume();
    return new Rig(ctx, node, gain, trim, peak, out, stream, source === "riff", source === "keys");
  }

  /** Silence everything and release the audio device and microphone. The Rig cannot be restarted. */
  async stop() {
    for (const t of this.stream?.getTracks() ?? []) t.stop();
    await this.ctx.close();
  }

  /** Stored modules' source, compiled inside the worklet. */
  setModules(sources: string[]) {
    this.node.port.postMessage({ type: "modules", sources });
  }
  setSlots(slots: Slot[]) {
    this.node.port.postMessage({ type: "slots", slots });
  }
  selectTap(index: number) {
    this.node.port.postMessage({ type: "tap", index });
  }
  /** Send the input and output of the pedal at `slot` (index in the board), or stop with -1. */
  inspect(slot: number) {
    this.node.port.postMessage({ type: "inspect", slot });
  }
  onPair(l: (p: Pair) => void) {
    this.pairListeners.add(l);
    return () => void this.pairListeners.delete(l);
  }
  private readonly peakBuf = new Float32Array(2048);
  /** Gain applied to the input before the board, in dB. */
  setTrim(db: number) {
    this.trim.gain.value = 10 ** (db / 20);
  }
  /** Highest absolute sample of the trimmed input over the last 43 ms, in dBFS (-120 when silent). */
  inputPeakDb(): number {
    const buf = this.peakBuf;
    this.peak.getFloatTimeDomainData(buf);
    let m = 0;
    for (const v of buf) m = Math.max(m, Math.abs(v));
    return m > 1e-6 ? 20 * Math.log10(m) : -120;
  }
  setLevel(v: number) {
    this.level.gain.value = v;
    this.node.port.postMessage({ type: "input", synth: this.synth, keys: this.keys, level: v });
  }
  /**
   * Play `riff` on the virtual guitar, or stop with null. With `keep` an edited riff replaces the one
   * playing without restarting. Only for the riff source.
   */
  playRiff(riff: Riff | null, loop = true, keep = false) {
    this.node.port.postMessage({ type: "riff", riff, loop, keep });
  }
  /** The loudness of the chain output (before the limiter and volume), about 30 times a second. */
  onMeter(l: (m: Loudness) => void) {
    this.meterListeners.add(l);
    return () => void this.meterListeners.delete(l);
  }
  resetMeter() {
    this.node.port.postMessage({ type: "meter-reset" });
  }
  /** The virtual guitar's playhead, in beats, about 23 times a second while it plays. */
  /** Send one MIDI message (status, data1, data2) to the keyboard voice. */
  midi(status: number, d1: number, d2: number) {
    this.node.port.postMessage({ type: "midi", status, d1, d2 });
  }
  /** The notes sounding on the keyboard, whenever they change. */
  onKeys(l: (notes: number[]) => void) {
    this.keyListeners.add(l);
    return () => void this.keyListeners.delete(l);
  }
  onBeat(l: (b: { beat: number; ended: boolean }) => void) {
    this.beatListeners.add(l);
    return () => void this.beatListeners.delete(l);
  }
  setVolume(v: number) {
    this.volume.gain.value = v;
  }
  probe() {
    this.node.port.postMessage({ type: "probe" });
  }
  onTap(l: (frame: Float32Array) => void) {
    this.tapListeners.add(l);
    return () => void this.tapListeners.delete(l);
  }
  onFaults(l: (f: Fault[]) => void) {
    this.faultListeners.add(l);
    return () => void this.faultListeners.delete(l);
  }
  onProbe(l: (r: ProbeResult) => void) {
    this.probeListeners.add(l);
    return () => void this.probeListeners.delete(l);
  }
}

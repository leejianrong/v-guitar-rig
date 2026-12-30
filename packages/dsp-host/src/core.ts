/** Thin TypeScript wrapper over the rig-core C ABI. Used by the AudioWorklet and by Node (ADR-0001). */

export interface RigExports {
  memory: WebAssembly.Memory;
  rig_alloc(len: number): number;
  rig_free(ptr: number, len: number): void;
  rig_load(ptr: number, len: number, sampleRate: number, oversample: number): number;
  rig_error_len(): number;
  rig_error_copy(out: number): void;
  rig_process(circuit: number, input: number, output: number, n: number): void;
  rig_destroy(circuit: number): void;
  rig_nam_load(header: number, headerLen: number, weights: number, weightsLen: number): number;
  rig_nam_process(nam: number, input: number, output: number, n: number): void;
  rig_nam_destroy(nam: number): void;
  rig_block_frames(): number;
  rig_chain_new(sampleRate: number): number;
  rig_chain_set_board(chain: number, ptr: number, len: number): number;
  rig_chain_set_param(
    chain: number,
    slot: number,
    slotLen: number,
    param: number,
    paramLen: number,
    value: number,
  ): number;
  rig_chain_process(chain: number, input: number, output: number): void;
  rig_chain_tap_count(chain: number): number;
  rig_chain_tap(chain: number, index: number): number;
  rig_chain_faults(chain: number): number;
  rig_chain_destroy(chain: number): void;
}

// AudioWorkletGlobalScope has no TextEncoder/TextDecoder, so encode UTF-8 by hand.
export function utf8Encode(s: string): Uint8Array {
  const out: number[] = [];
  for (const ch of s) {
    const c = ch.codePointAt(0) ?? 0;
    if (c < 0x80) out.push(c);
    else if (c < 0x800) out.push(0xc0 | (c >> 6), 0x80 | (c & 63));
    else if (c < 0x10000) out.push(0xe0 | (c >> 12), 0x80 | ((c >> 6) & 63), 0x80 | (c & 63));
    else
      out.push(0xf0 | (c >> 18), 0x80 | ((c >> 12) & 63), 0x80 | ((c >> 6) & 63), 0x80 | (c & 63));
  }
  return Uint8Array.from(out);
}

function utf8Decode(b: Uint8Array): string {
  let bin = "";
  for (const v of b) bin += String.fromCharCode(v);
  try {
    return decodeURIComponent(escape(bin));
  } catch {
    return bin;
  }
}

export class RigCircuit {
  private readonly x: RigExports;
  private handle: number;
  private readonly inPtr: number;
  private readonly outPtr: number;
  private readonly bytes: number;

  /** @throws Error with the core's message when the netlist is invalid. */
  constructor(
    instance: WebAssembly.Instance,
    netlist: string,
    sampleRate: number,
    oversample: number,
    readonly blockFrames = 128,
  ) {
    this.x = instance.exports as unknown as RigExports;
    const enc = utf8Encode(netlist);
    const p = this.x.rig_alloc(enc.length);
    new Uint8Array(this.x.memory.buffer, p, enc.length).set(enc);
    const h = this.x.rig_load(p, enc.length, sampleRate, oversample);
    this.x.rig_free(p, enc.length);
    if (h === 0) throw new Error(this.lastError());
    this.handle = h;
    this.bytes = blockFrames * 4;
    this.inPtr = this.x.rig_alloc(this.bytes);
    this.outPtr = this.x.rig_alloc(this.bytes);
  }

  private lastError(): string {
    const n = this.x.rig_error_len();
    const p = this.x.rig_alloc(n);
    this.x.rig_error_copy(p);
    const s = utf8Decode(new Uint8Array(this.x.memory.buffer, p, n));
    this.x.rig_free(p, n);
    return s;
  }

  /** Process exactly `blockFrames` samples. No allocation. */
  process(input: Float32Array, output: Float32Array): void {
    const n = this.blockFrames;
    // memory.buffer can be replaced if wasm memory grows, so view it fresh each call
    new Float32Array(this.x.memory.buffer, this.inPtr, n).set(input.subarray(0, n));
    this.x.rig_process(this.handle, this.inPtr, this.outPtr, n);
    output.set(new Float32Array(this.x.memory.buffer, this.outPtr, n));
  }

  destroy(): void {
    if (this.handle === 0) return;
    this.x.rig_destroy(this.handle);
    this.x.rig_free(this.inPtr, this.bytes);
    this.x.rig_free(this.outPtr, this.bytes);
    this.handle = 0;
  }
}

/** A NAM WaveNet capture running in the core (ADR-0009). Same buffer rules as `RigCircuit`. */
export class RigNam {
  private readonly x: RigExports;
  private handle: number;
  private readonly inPtr: number;
  private readonly outPtr: number;
  private readonly bytes: number;

  /** @throws Error with the core's message when the model does not fit its architecture. */
  constructor(
    instance: WebAssembly.Instance,
    model: { header: Int32Array; weights: Float32Array },
    readonly blockFrames = 128,
  ) {
    this.x = instance.exports as unknown as RigExports;
    const hp = this.x.rig_alloc(model.header.byteLength);
    new Int32Array(this.x.memory.buffer, hp, model.header.length).set(model.header);
    const wp = this.x.rig_alloc(model.weights.byteLength);
    new Float32Array(this.x.memory.buffer, wp, model.weights.length).set(model.weights);
    const h = this.x.rig_nam_load(hp, model.header.length, wp, model.weights.length);
    this.x.rig_free(hp, model.header.byteLength);
    this.x.rig_free(wp, model.weights.byteLength);
    if (h === 0) throw new Error(lastError(this.x));
    this.handle = h;
    this.bytes = blockFrames * 4;
    this.inPtr = this.x.rig_alloc(this.bytes);
    this.outPtr = this.x.rig_alloc(this.bytes);
  }

  process(input: Float32Array, output: Float32Array): void {
    const n = this.blockFrames;
    new Float32Array(this.x.memory.buffer, this.inPtr, n).set(input.subarray(0, n));
    this.x.rig_nam_process(this.handle, this.inPtr, this.outPtr, n);
    output.set(new Float32Array(this.x.memory.buffer, this.outPtr, n));
  }

  destroy(): void {
    if (this.handle === 0) return;
    this.x.rig_nam_destroy(this.handle);
    this.x.rig_free(this.inPtr, this.bytes);
    this.x.rig_free(this.outPtr, this.bytes);
    this.handle = 0;
  }
}

export function lastError(x: RigExports): string {
  const n = x.rig_error_len();
  const p = x.rig_alloc(n);
  x.rig_error_copy(p);
  const s = utf8Decode(new Uint8Array(x.memory.buffer, p, n));
  x.rig_free(p, n);
  return s;
}

export const DIODE_CLIPPER = `* diode clipper (2.2k + 10n lowpass into antiparallel 1N4148)
V vin in 0 IN 10
R r1 in out 2.2k
C c1 out 0 10n
D d1 out 0 1N4148
D d2 0 out 1N4148
OUT out 1.4
`;

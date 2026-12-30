/** The Rust board engine (rig-core's `Chain`) behind the C ABI: what the playground's worklet will run (ADR-0012). */
import { lastError, type RigExports, utf8Encode } from "./core";

export class RigChain {
  private readonly x: RigExports;
  private handle: number;
  private readonly inPtr: number;
  private readonly outPtr: number;
  readonly blockFrames: number;

  constructor(instance: WebAssembly.Instance, sampleRate: number) {
    this.x = instance.exports as unknown as RigExports;
    this.handle = this.x.rig_chain_new(sampleRate);
    this.blockFrames = this.x.rig_block_frames();
    this.inPtr = this.x.rig_alloc(this.blockFrames * 4);
    this.outPtr = this.x.rig_alloc(this.blockFrames * 4);
  }

  private text(s: string): [number, number] {
    const enc = utf8Encode(s);
    const p = this.x.rig_alloc(enc.length);
    new Uint8Array(this.x.memory.buffer, p, enc.length).set(enc);
    return [p, enc.length];
  }

  /** Replace the board with a list of slots (the board file's shape). @throws with the core's message. */
  setBoard(slots: unknown): void {
    const [p, n] = this.text(JSON.stringify(slots));
    const ok = this.x.rig_chain_set_board(this.handle, p, n);
    this.x.rig_free(p, n);
    if (ok === 0) throw new Error(lastError(this.x));
  }

  /** Move one knob of a live slot. False when the slot or knob does not exist. */
  setParam(slot: string, param: string, value: number): boolean {
    const [sp, sn] = this.text(slot);
    const [pp, pn] = this.text(param);
    const ok = this.x.rig_chain_set_param(this.handle, sp, sn, pp, pn, value);
    this.x.rig_free(sp, sn);
    this.x.rig_free(pp, pn);
    return ok === 1;
  }

  /** Process exactly `blockFrames` samples. */
  process(input: Float32Array, output: Float32Array): void {
    const n = this.blockFrames;
    // memory.buffer is replaced when wasm memory grows, so view it fresh each call
    new Float32Array(this.x.memory.buffer, this.inPtr, n).set(input.subarray(0, n));
    this.x.rig_chain_process(this.handle, this.inPtr, this.outPtr);
    output.set(new Float32Array(this.x.memory.buffer, this.outPtr, n));
  }

  faultCount(): number {
    return this.x.rig_chain_fault_count(this.handle);
  }

  destroy(): void {
    if (this.handle === 0) return;
    this.x.rig_chain_destroy(this.handle);
    this.x.rig_free(this.inPtr, this.blockFrames * 4);
    this.x.rig_free(this.outPtr, this.blockFrames * 4);
    this.handle = 0;
  }
}

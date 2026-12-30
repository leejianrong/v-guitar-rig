import { RigNam } from "./core";
import type { ModuleDef } from "./modules";
import type { NamModel } from "./nam";

const BLOCK = 128;
const dbToGain = (db: number) => 10 ** (db / 20);

/** A capture as stored in source: weights as base64 little-endian f32 (the worklet has no atob). */
export interface NamPacked {
  header: number[];
  weights: string;
  sampleRate: number;
  loudness: number | null;
  name: string;
}

const B64 = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

export function unpack(p: NamPacked): NamModel {
  const bytes: number[] = [];
  let acc = 0;
  let bits = 0;
  for (const ch of p.weights) {
    const v = B64.indexOf(ch);
    if (v < 0) continue; // padding
    acc = (acc << 6) | v;
    bits += 6;
    if (bits >= 8) {
      bits -= 8;
      bytes.push((acc >> bits) & 255);
    }
  }
  const u8 = Uint8Array.from(bytes);
  return {
    header: Int32Array.from(p.header),
    weights: new Float32Array(u8.buffer, 0, u8.length >> 2),
    sampleRate: p.sampleRate,
    loudness: p.loudness,
    name: p.name,
  };
}

/**
 * A capture as a module (ADR-0003 kind 3). It exposes the same input and level knobs as any amp and
 * runs on the core's WaveNet, in the worklet and in Node alike.
 */
export function captureModule(opts: {
  id: string;
  name: string;
  description: string;
  model: NamPacked;
}): ModuleDef {
  const model = unpack(opts.model);
  return {
    id: opts.id,
    name: opts.name,
    category: "amp",
    description: opts.description,
    sampleRate: model.sampleRate,
    params: [
      { id: "input", label: "Input", min: -12, max: 12, default: 0, unit: "dB", taper: "linear" },
      { id: "level", label: "Level", min: -24, max: 12, default: 0, unit: "dB", taper: "linear" },
    ],
    create(sampleRate, wasm) {
      if (sampleRate !== model.sampleRate)
        throw new Error(
          `capture was trained at ${model.sampleRate} Hz, the rig runs at ${sampleRate} Hz`,
        );
      const nam = new RigNam(new WebAssembly.Instance(wasm, {}), model, BLOCK);
      const tmp = new Float32Array(BLOCK);
      return {
        process(input, output, p) {
          const gi = dbToGain(p.input ?? 0);
          for (let i = 0; i < BLOCK; i++) tmp[i] = (input[i] ?? 0) * gi;
          nam.process(tmp, output);
          const go = dbToGain(p.level ?? 0);
          for (let i = 0; i < BLOCK; i++) output[i] = (output[i] ?? 0) * go;
        },
      };
    },
  };
}

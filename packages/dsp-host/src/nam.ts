/**
 * Reads a Neural Amp Modeler `.nam` file into the flat form the rig-core WaveNet takes (ADR-0009).
 * Pure TypeScript: no TextEncoder, no DOM, so it can run in the AudioWorklet.
 */

const ACTIVATIONS: Record<string, number> = { Tanh: 0, ReLU: 1, Sigmoid: 2 };
const KNOWN_LAYER_KEYS = new Set([
  "input_size",
  "condition_size",
  "head_size",
  "channels",
  "kernel_size",
  "dilations",
  "activation",
  "gated",
  "head_bias",
]);

export interface NamModel {
  /** The header the core expects: see `Wavenet::new` in crates/rig-core/src/nam.rs. */
  header: Int32Array;
  weights: Float32Array;
  /** Sample rate the model was trained at, or 48000 when the file does not say. */
  sampleRate: number;
  /** Output level the capture was trained to, in dB, when the file says. */
  loudness: number | null;
  name: string;
}

/** @throws Error naming what is unsupported, so a user sees why a capture will not load. */
export function parseNam(text: string): NamModel {
  let j: Record<string, unknown>;
  try {
    j = JSON.parse(text);
  } catch {
    throw new Error("not a .nam file: the text is not JSON");
  }
  if (j.architecture !== "WaveNet")
    throw new Error(`NAM architecture "${String(j.architecture)}" is not supported (WaveNet only)`);
  const config = j.config as
    | { layers?: Record<string, unknown>[]; head?: unknown; post_stack_head?: unknown }
    | undefined;
  const layers = config?.layers;
  if (!Array.isArray(layers) || layers.length === 0 || !Array.isArray(j.weights))
    throw new Error("not a .nam file: it has no config.layers or weights");
  if (config?.head != null || config?.post_stack_head != null)
    throw new Error("NAM models with a post-stack head are not supported");
  const h: number[] = [layers.length];
  for (const l of layers) {
    for (const k of Object.keys(l))
      if (!KNOWN_LAYER_KEYS.has(k))
        throw new Error(`NAM layer option "${k}" is not supported (classic WaveNet only)`);
    const act = ACTIVATIONS[String(l.activation)];
    if (act === undefined)
      throw new Error(`NAM activation "${String(l.activation)}" is not supported`);
    const dil = l.dilations as number[];
    h.push(
      l.input_size as number,
      l.condition_size as number,
      l.head_size as number,
      l.channels as number,
      l.kernel_size as number,
      l.head_bias ? 1 : 0,
      l.gated ? 1 : 0,
      act,
      dil.length,
      ...dil,
    );
  }
  const md = (j.metadata ?? {}) as Record<string, unknown>;
  return {
    header: Int32Array.from(h),
    weights: Float32Array.from(j.weights as number[]),
    sampleRate: typeof j.sample_rate === "number" ? j.sample_rate : 48000,
    loudness: typeof md.loudness === "number" ? md.loudness : null,
    name: typeof md.name === "string" ? md.name : "",
  };
}

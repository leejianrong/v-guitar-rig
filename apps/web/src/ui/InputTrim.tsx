import { useEffect, useRef, useState } from "react";
import type { Rig } from "../audio";

const HOLD_MS = 1000;

/** Trim for the signal coming in, with a peak reading and a light that holds for a second after 0 dBFS. */
export function InputTrim({ rig }: { rig: Rig | null }) {
  const [trim, setTrim] = useState(0);
  const [peak, setPeak] = useState(-120);
  const [clipped, setClipped] = useState(false);
  const clipUntil = useRef(0);

  useEffect(() => rig?.setTrim(trim), [rig, trim]);
  useEffect(() => {
    setPeak(-120);
    setClipped(false);
    if (!rig) return;
    const id = setInterval(() => {
      const p = rig.inputPeakDb();
      const now = performance.now();
      if (p >= -0.1) clipUntil.current = now + HOLD_MS;
      setPeak(Math.round(p * 10) / 10);
      setClipped(now < clipUntil.current);
    }, 33);
    return () => clearInterval(id);
  }, [rig]);

  return (
    <span className="trim">
      <label>
        Input trim
        <input
          type="range"
          min="-12"
          max="24"
          step="0.5"
          value={trim}
          onChange={(e) => setTrim(Number(e.target.value))}
        />
      </label>
      <output className="trimval">{trim > 0 ? `+${trim}` : trim} dB</output>
      <output className="trimpeak" data-testid="input-peak">
        {peak <= -100 ? "-" : peak.toFixed(1)}
      </output>
      <output
        className={`cliplight${clipped ? " on" : ""}`}
        data-testid="input-clip"
        data-clipped={clipped}
        title="Input peak (dBFS). Lights at 0 dBFS."
      >
        CLIP
      </output>
    </span>
  );
}

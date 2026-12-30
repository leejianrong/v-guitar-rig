import type { Slot } from "@rig/shared";

const CAPTURE = "nam-test@1";
const MODELLED = new Set(["preamp@1", "poweramp@1", "amp@1"]);

/**
 * A/B between the modelled amp and a NAM capture on the same board. It only flips bypass, so every
 * other pedal and the cab stay as they are. Shown when the board holds both kinds of amp.
 */
export function AmpSwitch({
  slots,
  edit,
}: {
  slots: Slot[];
  edit: (fn: (s: Slot[]) => Slot[]) => void;
}) {
  const capture = slots.find((s) => s.module === CAPTURE);
  if (!capture || !slots.some((s) => MODELLED.has(s.module))) return null;
  const useCapture = !capture.bypass;
  const pick = (cap: boolean) =>
    edit((all) =>
      all.map((s) =>
        s.module === CAPTURE
          ? { ...s, bypass: !cap }
          : MODELLED.has(s.module)
            ? { ...s, bypass: cap }
            : s,
      ),
    );
  return (
    <fieldset className="ampswitch">
      <legend>Amp</legend>
      <button
        type="button"
        aria-pressed={!useCapture}
        className={useCapture ? "" : "on"}
        onClick={() => pick(false)}
      >
        Modelled
      </button>
      <button
        type="button"
        aria-pressed={useCapture}
        className={useCapture ? "on" : ""}
        onClick={() => pick(true)}
      >
        NAM capture
      </button>
    </fieldset>
  );
}

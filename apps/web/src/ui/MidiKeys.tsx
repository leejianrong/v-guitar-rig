import { noteName } from "@rig/dsp-host";
import { useEffect, useState } from "react";
import type { Rig } from "../audio";

interface Port {
  id: string;
  name: string;
}

/**
 * MIDI keyboard input for the Keys source: lists the connected inputs, sends what is played to the
 * audio thread, and shows the notes sounding. Unplugging the keyboard lets every note go.
 */
export function MidiKeys({ rig }: { rig: Rig | null }) {
  const [ports, setPorts] = useState<Port[]>([]);
  const [chosen, setChosen] = useState("");
  const [problem, setProblem] = useState<string | null>(null);
  const [notes, setNotes] = useState<number[]>([]);

  useEffect(() => {
    if (!navigator.requestMIDIAccess) {
      setProblem("This browser has no Web MIDI. Use Chrome or Edge.");
      return;
    }
    let access: MIDIAccess | null = null;
    let live = true;
    const refresh = () => {
      if (!access || !live) return;
      const list = [...access.inputs.values()]
        .filter((i) => i.state === "connected")
        .map((i) => ({ id: i.id, name: i.name ?? "MIDI input" }));
      setPorts(list);
      setChosen((c) => (list.some((p) => p.id === c) ? c : (list[0]?.id ?? "")));
    };
    navigator.requestMIDIAccess().then(
      (a) => {
        access = a;
        a.onstatechange = refresh;
        refresh();
      },
      (e) => setProblem(`MIDI is blocked: ${e instanceof Error ? e.message : String(e)}`),
    );
    return () => {
      live = false;
      if (access) access.onstatechange = null;
    };
  }, []);

  useEffect(() => {
    if (!rig) return;
    const off = rig.onKeys(setNotes);
    return () => {
      off();
      setNotes([]);
    };
  }, [rig]);

  useEffect(() => {
    // a keyboard that vanished while a key was down must not leave the note stuck
    if (rig && !chosen) rig.midi(0xb0, 123, 0);
  }, [rig, chosen]);

  useEffect(() => {
    if (!rig || !chosen || !navigator.requestMIDIAccess) return;
    let input: MIDIInput | undefined;
    let live = true;
    navigator.requestMIDIAccess().then((a) => {
      if (!live) return;
      input = a.inputs.get(chosen);
      if (input)
        input.onmidimessage = (e) => {
          const [s, d1, d2] = e.data ?? [];
          if (s !== undefined) rig.midi(s, d1 ?? 0, d2 ?? 0);
        };
    });
    return () => {
      live = false;
      if (input) input.onmidimessage = null;
      rig.midi(0xb0, 123, 0);
    };
  }, [rig, chosen]);

  return (
    <>
      <label>
        MIDI input
        <select value={chosen} onChange={(e) => setChosen(e.target.value)}>
          {ports.length === 0 && <option value="">No MIDI keyboard found</option>}
          {ports.map((p) => (
            <option key={p.id} value={p.id}>
              {p.name}
            </option>
          ))}
        </select>
      </label>
      {problem && (
        <output className="notice" data-testid="midi-problem">
          {problem}
        </output>
      )}
      <output className="midinotes" data-testid="midi-notes" aria-label="Keys sounding">
        {notes.length ? notes.map(noteName).join(" ") : "-"}
      </output>
    </>
  );
}

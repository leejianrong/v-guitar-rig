import type { Fault } from "@rig/dsp-host";
import type { Riff } from "@rig/shared";
import { useEffect, useRef, useState } from "react";
import {
  benchmarkHeadroom,
  type GuitarInput,
  listInputs,
  loadWasm,
  Rig,
  type Source,
} from "./audio";
import { useBoard } from "./board-state";
import {
  matchesPreset,
  missingModules,
  slotsOf,
  useCatalog,
  usePresets,
  useRiffs,
  withPedal,
} from "./catalog";
import { FrameCounter } from "./frames";
import { renderOffline } from "./offline";
import { AmpSwitch } from "./ui/AmpSwitch";
import { Board, tapLabel } from "./ui/Board";
import { InputTrim } from "./ui/InputTrim";
import { Inspector, pairLevels } from "./ui/Inspector";
import { Library } from "./ui/Library";
import { Meter } from "./ui/Meter";
import { RiffEditor } from "./ui/RiffEditor";
import { levelAt, Scope } from "./ui/Scope";

export function App() {
  const { board, link, notice, changeTick, dismissNotice, edit } = useBoard();
  const { catalog, sources } = useCatalog(link === "connected", changeTick);
  const presets = usePresets(link === "connected", changeTick);
  const riffs = useRiffs(link === "connected", changeTick);
  const [blocked, setBlocked] = useState<string | null>(null);
  const [rig, setRig] = useState<Rig | null>(null);
  const [source, setSource] = useState<Source>("tone");
  const [draft, setDraft] = useState<Riff | undefined>(undefined); // the riff being edited, saved or not
  const [file, setFile] = useState<File | null>(null);
  const [inputs, setInputs] = useState<{ id: string; label: string }[]>([]);
  const [deviceId, setDeviceId] = useState(() => localStorage.getItem("rig.input.device") ?? "");
  const [channel, setChannel] = useState<GuitarInput["channel"]>(
    () => (localStorage.getItem("rig.input.channel") as GuitarInput["channel"]) ?? "sum",
  );
  const [playing, setPlaying] = useState(false);
  const [repeat, setRepeat] = useState(true); // the riff loops
  const [level, setLevel] = useState(0.9);
  const [volume, setVolume] = useState(0.8);
  const [tap, setTap] = useState(1 << 20); // clamped below; starts at the output
  const [faults, setFaults] = useState<Fault[]>([]);
  const [status, setStatus] = useState("Idle");
  const [headroom, setHeadroom] = useState<number | null>(null);
  const [perf, setPerf] = useState<{ fps: number; underruns: number | null }>({
    fps: 0,
    underruns: 0,
  });
  const frames = useRef(new FrameCounter());
  const [loop, setLoop] = useState("not measured (needs a cable from interface output to input)");
  const [selectedId, select] = useState<string | null>(null);
  const slots = board.slots;
  const selectedSlot = slots.find((s) => s.id === selectedId);
  const selectedDef = catalog[selectedSlot?.module ?? ""];
  const tapAt = Math.min(tap, slots.length);

  // modules before slots, so a board that uses a stored module finds it compiled
  useEffect(() => rig?.setModules(sources), [rig, sources]);
  useEffect(() => rig?.setSlots(slots), [rig, slots]);
  useEffect(() => rig?.selectTap(tapAt), [rig, tapAt]);
  const inspected = slots.findIndex((s) => s.id === selectedId);
  useEffect(() => rig?.inspect(inspected), [rig, inspected]);
  useEffect(() => rig?.setLevel(level), [rig, level]);
  // the first riff, once the list is here; after that a riff is picked on purpose
  useEffect(() => {
    if (!draft) setDraft(riffs.find((r) => r.id === "pentatonic-lick"));
  }, [riffs, draft]);

  const last = useRef({ playing: false, riffId: "" });
  useEffect(() => {
    // an edit while playing is swapped in at the playhead; picking or starting begins at the top
    const keep = playing && last.current.playing && last.current.riffId === draft?.id;
    last.current = { playing, riffId: draft?.id ?? "" };
    rig?.playRiff(playing && draft ? draft : null, repeat, keep);
  }, [rig, playing, draft, repeat]);
  useEffect(() => rig?.setVolume(volume), [rig, volume]);
  useEffect(() => {
    if (!rig) return;
    const offs = [
      rig.onBeat((b) => b.ended && setPlaying(false)),
      rig.onFaults(setFaults),
      rig.onProbe((r) =>
        setLoop(
          r.ms === null ? "no click heard: connect output to input" : `${r.ms.toFixed(1)} ms`,
        ),
      ),
    ];
    return () => {
      for (const o of offs) o();
    };
  }, [rig]);

  useEffect(() => {
    if (!rig) return;
    const counter = frames.current;
    counter.start();
    const read = () => ({ fps: counter.fps(), underruns: rig.underruns });
    window.__rigStats = read;
    const t = setInterval(() => setPerf(read()), 1000);
    return () => {
      clearInterval(t);
      counter.stop();
    };
  }, [rig]);

  useEffect(() => {
    window.__rigOffline = async (clip, s) =>
      Array.from(await renderOffline(await loadWasm(), s, Float32Array.from(clip)));
  }, []);

  // device names are hidden until the page has had microphone permission, so ask when Guitar is chosen
  useEffect(() => {
    if (source !== "guitar" || rig) return;
    listInputs()
      .then(setInputs)
      .catch((e) => setStatus(`No audio input: ${e instanceof Error ? e.message : String(e)}`));
  }, [source, rig]);

  async function start() {
    if (source === "file" && !file) return setStatus("Choose an audio file first");
    setStatus("Starting audio...");
    try {
      const r = await Rig.start(source, slots, sources, level, volume, file ?? undefined, {
        deviceId: deviceId || undefined,
        channel,
      });
      setRig(r);
      setPlaying(source === "riff");
      setStatus("Running");
      const h = await benchmarkHeadroom();
      setHeadroom(h);
      window.__rig = { ready: true, headroom: h, level: levelAt, pair: pairLevels };
    } catch (e) {
      setStatus(`Could not start: ${e instanceof Error ? e.message : String(e)}`);
    }
  }

  async function stop() {
    window.__rig = undefined;
    setRig(null);
    setFaults([]);
    setStatus("Stopped");
    await rig?.stop();
  }

  return (
    <main>
      <header className="bar">
        <h1>
          <img className="logo" src="/favicon.svg" alt="" width="34" height="34" />
          Virtual Guitar Rig
        </h1>
        <label>
          Source
          <select
            value={source}
            disabled={!!rig}
            onChange={(e) => setSource(e.target.value as Source)}
          >
            <option value="tone">Test tone (110 Hz)</option>
            <option value="guitar">Guitar input</option>
            <option value="riff">Virtual guitar (riff)</option>
            <option value="file">Audio file</option>
          </select>
        </label>
        {source === "guitar" && (
          <>
            <label>
              Input device
              <select
                value={deviceId}
                disabled={!!rig}
                onChange={(e) => {
                  setDeviceId(e.target.value);
                  localStorage.setItem("rig.input.device", e.target.value);
                }}
              >
                <option value="">System default</option>
                {inputs.map((d) => (
                  <option key={d.id} value={d.id}>
                    {d.label}
                  </option>
                ))}
              </select>
            </label>
            <label>
              Channel
              <select
                value={channel}
                disabled={!!rig}
                onChange={(e) => {
                  setChannel(e.target.value as GuitarInput["channel"]);
                  localStorage.setItem("rig.input.channel", e.target.value);
                }}
              >
                <option value="sum">Both (mono mix)</option>
                <option value="left">Input 1 (left)</option>
                <option value="right">Input 2 (right)</option>
              </select>
            </label>
          </>
        )}
        {source === "file" && (
          <label>
            File
            <input
              type="file"
              accept="audio/*"
              disabled={!!rig}
              onChange={(e) => setFile(e.target.files?.[0] ?? null)}
            />
          </label>
        )}
        <label>
          Input level
          <input
            type="range"
            min="0"
            max="1"
            step="0.01"
            value={level}
            onChange={(e) => setLevel(Number(e.target.value))}
          />
        </label>
        {(source === "guitar" || source === "file") && <InputTrim rig={rig} />}
        <AmpSwitch slots={slots} edit={edit} />
        <label>
          Output volume
          <input
            type="range"
            min="0"
            max="1"
            step="0.01"
            value={volume}
            onChange={(e) => setVolume(Number(e.target.value))}
          />
        </label>
        {rig ? (
          <button type="button" onClick={stop}>
            Stop audio
          </button>
        ) : (
          <button type="button" className="primary" onClick={start}>
            Start audio
          </button>
        )}
        <output className="status">{status}</output>
      </header>

      {blocked && (
        <output className="notice" data-testid="preset-notice">
          {blocked}{" "}
          <button type="button" onClick={() => setBlocked(null)}>
            Dismiss
          </button>
        </output>
      )}

      {notice && (
        <output className="notice">
          {notice}{" "}
          <button type="button" onClick={dismissNotice}>
            Dismiss
          </button>
        </output>
      )}

      <div className="stage">
        <Library
          catalog={catalog}
          presets={presets}
          activeId={presets.find((p) => matchesPreset(slots, p))?.id ?? null}
          onLoad={(p) => {
            const missing = missingModules(p, catalog);
            if (missing.length > 0) {
              setBlocked(`Cannot load ${p.name}: this rig is missing ${missing.join(", ")}.`);
              return;
            }
            setBlocked(null);
            edit(() => slotsOf(p));
            select(null);
          }}
          onAdd={(id) => edit((s) => withPedal(s, id, catalog[id]?.category ?? ""))}
        />
        <div className="work">
          <Board
            catalog={catalog}
            slots={slots}
            faults={faults}
            tap={tapAt}
            selected={selectedDef ? selectedId : null}
            onSelect={select}
            onTap={setTap}
            edit={edit}
          />
          <Meter rig={rig} />
          {selectedDef && selectedSlot && (
            <Inspector def={selectedDef} slot={selectedSlot} rig={rig} />
          )}
          {source === "riff" && draft && (
            <RiffEditor
              draft={draft}
              riffs={riffs}
              connected={link === "connected"}
              rig={rig}
              playing={playing}
              loop={repeat}
              onChange={setDraft}
              onPick={(id) => setDraft(riffs.find((r) => r.id === id) ?? draft)}
              onPlay={() => setPlaying(!playing)}
              onLoop={setRepeat}
            />
          )}
          <Scope rig={rig} label={tapLabel(catalog, slots, tapAt)} />
        </div>
      </div>
      <footer className="engine">
        <dl>
          <dt>Sample rate</dt>
          <dd>{rig ? `${rig.sampleRate} Hz, 128-frame blocks` : "-"}</dd>
          <dt>Browser-reported latency</dt>
          <dd>{rig ? `${rig.latencyMs.toFixed(1)} ms (estimate)` : "-"}</dd>
          <dt>Loopback round trip</dt>
          <dd>
            {loop}{" "}
            <button
              type="button"
              disabled={!rig}
              onClick={() => {
                setLoop("measuring...");
                rig?.probe();
              }}
            >
              Measure
            </button>
          </dd>
          <dt>CPU headroom</dt>
          <dd>{headroom ? `${headroom.toFixed(1)}x real time` : "-"}</dd>
          <dt>Frame rate</dt>
          <dd data-testid="fps">
            {rig
              ? `${perf.fps.toFixed(0)} fps average, ${perf.underruns ?? "?"} audio dropout(s)`
              : "-"}
          </dd>
          <dt>Daemon</dt>
          <dd data-testid="daemon">
            {link === "standalone" && "standalone (no daemon): edits stay in this tab"}
            {link === "connected" &&
              `connected: board "${board.name}" rev ${board.rev}, ${slots.length} pedal(s)`}
            {link === "offline" && "daemon unreachable: edits are not being saved"}
          </dd>
        </dl>
      </footer>
    </main>
  );
}

declare global {
  interface Window {
    __rigStats?: () => { fps: number; underruns: number | null };
    __rigOffline?: (clip: number[], slots: import("@rig/shared").Slot[]) => Promise<number[]>;
    __rig?: {
      ready: boolean;
      headroom: number;
      level: (freq: number) => number;
      pair: typeof pairLevels;
    };
  }
}

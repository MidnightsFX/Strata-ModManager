import { useEffect, useRef, useState } from "react";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { Gamepad2, Loader2, Play, Square } from "lucide-react";
import { errorText } from "../api";
import { timeAgo, useStore } from "../store";
import { confirmAction } from "../components/ui";
import { useValheim } from "./store";
import { FOREIGN, vh, type ServerOptions, type ServerStatus } from "./api";

const PRESETS = ["", "Normal", "Casual", "Easy", "Hard", "Hardcore", "Immersive", "Hammer"];
/** The world modifiers and the settings the game's own world menu offers for each. */
const MODIFIERS: [string, string, string[]][] = [
  ["Combat", "Combat", ["VeryEasy", "Easy", "Hard", "VeryHard"]],
  ["DeathPenalty", "Death penalty", ["Casual", "VeryEasy", "Easy", "Hard", "Hardcore"]],
  ["Resources", "Resources", ["MuchLess", "Less", "More", "MuchMore", "Most"]],
  ["Raids", "Raids", ["None", "MuchLess", "Less", "More", "MuchMore"]],
  ["Portals", "Portals", ["Casual", "Hard", "VeryHard"]],
];
const MAX_LOG = 400_000;

export function ServerPage() {
  const v = useValheim();
  const shell = useStore();
  const p = v.profile;
  const [draft, setDraft] = useState<ServerOptions | null>(p?.server ?? null);
  const [status, setStatus] = useState<ServerStatus | null>(null);
  const [command, setCommand] = useState("");
  const [log, setLog] = useState("");
  const [busy, setBusy] = useState(false);
  const next = useRef(0);
  const logRef = useRef<HTMLPreElement>(null);

  useEffect(() => setDraft(p?.server ?? null), [p?.id, p?.server]);
  useEffect(() => {
    if (!p) return;
    vh.serverCommand(p.id)
      .then(setCommand)
      .catch((e) => setCommand(errorText(e)));
  }, [p, p?.server]);

  useEffect(() => {
    let live = true;
    next.current = 0;
    setLog("");
    const tick = async () => {
      try {
        const s = await vh.serverStatus();
        if (!live) return;
        setStatus(s);
        const chunk = await vh.serverLog(next.current);
        if (!live) return;
        if (chunk.next < next.current) setLog(chunk.text);
        else if (chunk.text) setLog((l) => (l + chunk.text).slice(-MAX_LOG));
        next.current = chunk.next;
      } catch {
        /* the next tick tries again */
      }
    };
    tick();
    const t = window.setInterval(tick, 1000);
    return () => {
      live = false;
      window.clearInterval(t);
    };
  }, []);
  useEffect(() => {
    const el = logRef.current;
    if (el && el.scrollHeight - el.scrollTop - el.clientHeight < 80) el.scrollTop = el.scrollHeight;
  }, [log]);

  if (!p || !draft) return null;
  const changed = JSON.stringify(draft) !== JSON.stringify(p.server);
  const set = (patch: Partial<ServerOptions>) => setDraft({ ...draft, ...patch });
  const runningHere = status?.running && status.profile === p.id;

  const saveOptions = async () => {
    const r = await shell.run("Saving…", () => vh.updateProfile(p.id, p.launch, draft, p.notes));
    if (r) v.setProfile(r);
    return !!r;
  };

  const start = async () => {
    if (changed && !(await saveOptions())) return;
    setBusy(true);
    try {
      let s;
      try {
        s = await vh.serverStart(p.id, false);
      } catch (e) {
        const msg = errorText(e);
        if (!msg.startsWith(FOREIGN)) throw e;
        const ok = await confirmAction(
          "Replace files in the server folder?",
          `To load this profile, the server folder needs this profile's copy of ${msg.slice(FOREIGN.length).split("\n").join(", ")}. The ones there were not put there by this app; they are kept as .strata-backup.`,
          "Replace",
        );
        if (!ok) return;
        s = await vh.serverStart(p.id, true);
      }
      next.current = 0;
      setLog("");
      setStatus(s);
      shell.toast("success", `The server is starting with ${p.name}. It takes a minute before players can join.`);
    } catch (e) {
      shell.toast("error", errorText(e));
    } finally {
      setBusy(false);
    }
  };

  const stop = async (force = false) => {
    setBusy(true);
    try {
      setStatus(await vh.serverStop(force));
      shell.toast("success", force ? "The server was stopped." : "The server saved the world and stopped.");
    } catch (e) {
      const msg = errorText(e);
      if (!force && (await confirmAction("Stop the server by force?", `${msg} Anything since the last save is lost.`, "Stop by force", true))) {
        setBusy(false);
        await stop(true);
        return;
      }
      shell.toast("error", msg);
    } finally {
      setBusy(false);
    }
  };

  const browse = async () => {
    const picked = await openDialog({ directory: true, multiple: false, title: "Where the server keeps its worlds" });
    if (typeof picked === "string") set({ saveDir: picked });
  };

  return (
    <>
      <div className="toolbar">
        <h1>Dedicated server</h1>
        <span className="dim">{p.name}'s mods, on the Valheim Dedicated Server</span>
        <span className="grow" />
        {status?.running ? (
          <>
            <span className="chip good">Running{status.started ? ` since ${timeAgo(status.started)}` : ""}</span>
            <button className="btn" disabled={busy || !v.env?.exe} onClick={() => v.launch(false, true)} title="Start the game with this profile and join this server">
              <Gamepad2 size={14} /> Join from the game
            </button>
            <button className="btn danger" disabled={busy} onClick={() => stop(false)}>
              {busy ? <Loader2 size={14} className="spin" /> : <Square size={13} />} Stop
            </button>
          </>
        ) : (
          <button className="btn primary" disabled={busy || !status?.serverDir} onClick={start}>
            {busy ? <Loader2 size={14} className="spin" /> : <Play size={13} />} Start server
          </button>
        )}
      </div>
      {!status?.serverDir && status && (
        <div className="banner">
          <span className="grow">The Valheim Dedicated Server is not installed. Install it from Steam (Library → Tools), or set its folder in Settings.</span>
        </div>
      )}
      {status?.running && !runningHere && <div className="banner">The running server uses another profile.</div>}
      <div className="vh-body server">
        <div className="pane details">
          <div className="details-body">
            <div className="form-grid">
              <label>Server name</label>
              <input className="input" value={draft.name} onChange={(e) => set({ name: e.target.value })} />
              <label>World</label>
              <input className="input" value={draft.world} onChange={(e) => set({ world: e.target.value })} />
              <label>Port</label>
              <input className="input num" value={draft.port} onChange={(e) => set({ port: Math.min(65535, parseInt(e.target.value, 10) || 0) })} />
              <label>Password</label>
              <input className="input" type="password" value={draft.password} placeholder="5 characters or more" onChange={(e) => set({ password: e.target.value })} />
              <label>Visibility</label>
              <div className="col" style={{ gap: 4 }}>
                <label className="check">
                  <input type="checkbox" checked={draft.public} onChange={(e) => set({ public: e.target.checked })} />
                  <span>Listed in the game's server list</span>
                </label>
                <label className="check">
                  <input type="checkbox" checked={draft.crossplay} onChange={(e) => set({ crossplay: e.target.checked })} />
                  <span>Crossplay (Xbox and Game Pass players can join)</span>
                </label>
              </div>
              <label>Worlds folder</label>
              <div className="row">
                <input className="input grow mono" value={draft.saveDir} placeholder="The profile's own server folder" onChange={(e) => set({ saveDir: e.target.value })} />
                <button className="btn" onClick={browse}>
                  Browse…
                </button>
              </div>
              <label>World preset</label>
              <select className="select" value={draft.preset} onChange={(e) => set({ preset: e.target.value })}>
                {PRESETS.map((x) => (
                  <option key={x} value={x}>
                    {x || "None (the world's own settings)"}
                  </option>
                ))}
              </select>
              {MODIFIERS.map(([key, label, values]) => (
                <div key={key} style={{ display: "contents" }}>
                  <label>{label}</label>
                  <select
                    className="select"
                    value={draft.modifiers[key] ?? ""}
                    onChange={(e) => {
                      const m = { ...draft.modifiers };
                      if (e.target.value) m[key] = e.target.value;
                      else delete m[key];
                      set({ modifiers: m });
                    }}
                  >
                    <option value="">Default</option>
                    {values.map((x) => (
                      <option key={x} value={x}>
                        {x.replace(/([a-z])([A-Z])/g, "$1 $2")}
                      </option>
                    ))}
                  </select>
                </div>
              ))}
              <label>Save every</label>
              <div className="row">
                <input className="input num" value={draft.saveInterval || ""} placeholder="1800" onChange={(e) => set({ saveInterval: parseInt(e.target.value, 10) || 0 })} />
                <span className="faint">seconds; keep</span>
                <input className="input num" value={draft.backups || ""} placeholder="4" onChange={(e) => set({ backups: parseInt(e.target.value, 10) || 0 })} />
                <span className="faint">backups</span>
              </div>
              <label>More options</label>
              <input className="input mono" value={draft.extraArgs} placeholder="e.g. -instanceid 2" onChange={(e) => set({ extraArgs: e.target.value })} />
            </div>
            <div className="row">
              <span className="grow" />
              <button className="btn ghost" disabled={!changed} onClick={() => setDraft(p.server)}>
                Discard
              </button>
              <button className="btn primary" disabled={!changed} onClick={saveOptions}>
                Save
              </button>
            </div>
            <div>
              <div className="label">Starts as</div>
              <div className="command-preview mono">{command}</div>
            </div>
          </div>
        </div>
        <div className="pane server-log-pane">
          <div className="pane-head">
            Server log
            <span className="grow" />
            <span className="faint mono" style={{ fontWeight: 400, fontSize: 11.5 }}>
              {status?.log ?? ""}
            </span>
          </div>
          <pre className="server-log" ref={logRef}>
            {log || (status?.running ? "Waiting for the server…" : "The log appears here while the server runs.")}
          </pre>
        </div>
      </div>
    </>
  );
}

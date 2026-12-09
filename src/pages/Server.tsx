import { useEffect, useRef, useState } from "react";
import { Toolbar } from "../components/Toolbar";
import { listen } from "@tauri-apps/api/event";
import { Download, Loader2, Play, Square } from "lucide-react";
import { api, errorText, FOREIGN, type ServerOptions, type ServerStatus } from "../api";
import { timeAgo } from "../format";
import { useShell } from "../shell/store";
import { useUnsaved } from "../shell/unsaved";
import { confirmAction } from "../components/ui";
import { gameUi } from "../games/registry";

const MAX_LOG = 400_000;

const chosenKey = (game: string) => `strata.serverProfile.${game}`;

/** A game's dedicated server: the profile it runs with, that profile's server options, start and stop, and its log. */
export function ServerPage() {
  const game = useShell((s) => s.game);
  const ui = gameUi(game);
  const server = ui.server!;
  const shell = useShell();
  const { profiles, current: inUse } = ui.profiles.useProfiles();
  // The server's profile is its own choice, kept apart from the profile the game uses.
  const [chosen, setChosen] = useState(() => localStorage.getItem(chosenKey(game)));
  const picked = useRef(false);
  const current = profiles.some((p) => p.id === chosen) ? chosen : inUse;
  const profile = profiles.find((p) => p.id === current);
  const [saved, setSaved] = useState<ServerOptions | null>(null);
  const [draft, setDraft] = useState<ServerOptions | null>(null);
  const [status, setStatus] = useState<ServerStatus | null>(null);
  const [command, setCommand] = useState("");
  const [log, setLog] = useState("");
  const [busy, setBusy] = useState(false);
  const next = useRef(0);
  const logRef = useRef<HTMLPreElement>(null);

  useEffect(() => {
    if (!current) return;
    let live = true;
    api
      .serverOptions(game, current)
      .then((o) => {
        if (!live) return;
        setSaved(o);
        setDraft(o);
      })
      .catch((e) => useShell.getState().toast("error", errorText(e)));
    return () => {
      live = false;
    };
  }, [game, current]);

  useEffect(() => {
    if (!current || !saved) return;
    api
      .serverCommand(game, current)
      .then(setCommand)
      .catch((e) => setCommand(errorText(e)));
  }, [game, current, saved, status?.serverDir]);

  useEffect(() => {
    let live = true;
    next.current = 0;
    setLog("");
    const tick = async () => {
      try {
        const s = await api.serverStatus(game);
        if (!live) return;
        setStatus(s);
        useShell.getState().setServerRunning(game, s.running);
        if (s.running && s.profile && !picked.current) setChosen(s.profile);
        const chunk = await api.serverLog(game, next.current);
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
  }, [game]);
  useEffect(() => {
    const el = logRef.current;
    if (el && el.scrollHeight - el.scrollTop - el.clientHeight < 80) el.scrollTop = el.scrollHeight;
  }, [log]);

  const changed = !!draft && !!saved && JSON.stringify(draft) !== JSON.stringify(saved);
  const saveOptions = async () => {
    if (!current || !draft) return false;
    const r = await shell.run("Saving…", () => api.serverSetOptions(game, current, draft));
    if (r) {
      setSaved(r);
      setDraft(r);
    }
    return !!r;
  };
  useUnsaved(changed ? "the server options" : null, saveOptions, () => setDraft(saved));

  const choose = async (id: string) => {
    if (!(await useShell.getState().leavePage())) return;
    picked.current = true;
    localStorage.setItem(chosenKey(game), id);
    setChosen(id);
  };

  if (!profile || !draft || !saved) return null;
  const runningHere = status?.running && status.profile === profile.id;
  const runningName = profiles.find((p) => p.id === status?.profile)?.name ?? "another profile";

  const start = async () => {
    if (changed && !(await saveOptions())) return;
    setBusy(true);
    try {
      let s;
      try {
        s = await api.serverStart(game, profile.id, false);
      } catch (e) {
        const msg = errorText(e);
        if (!msg.startsWith(FOREIGN)) throw e;
        const ok = await confirmAction(
          "Replace files in the server folder?",
          `To load this profile, the server folder needs this profile's copy of ${msg.slice(FOREIGN.length).split("\n").join(", ")}. The ones there were not put there by this app; they are kept as .strata-backup.`,
          "Replace",
        );
        if (!ok) return;
        s = await api.serverStart(game, profile.id, true);
      }
      next.current = 0;
      setLog("");
      setStatus(s);
      shell.toast("success", `The server is starting with ${profile.name}. It takes a minute before players can join.`);
    } catch (e) {
      shell.toast("error", errorText(e));
    } finally {
      setBusy(false);
    }
  };

  const stop = async (force = false) => {
    setBusy(true);
    try {
      setStatus(await api.serverStop(game, force));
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

  const install = async () => {
    const update = !!status?.ownCopy;
    const s = await shell.run(update ? "Updating the server…" : `Installing the ${server.name}…`, async (job) => {
      const unlisten = await listen<{ line: string }>("steamcmd-line", (e) => job.update({ detail: e.payload.line }));
      try {
        return await api.serverInstall(game);
      } finally {
        unlisten();
      }
    });
    if (s) {
      setStatus(s);
      shell.toast("success", update ? "The server is up to date." : `The ${server.name} is installed.`);
    }
  };

  return (
    <>
      <Toolbar>
        <h1>Dedicated server</h1>
        <select className="select" value={profile.id} onChange={(e) => choose(e.target.value)} title="The profile whose mods and options the server runs with">
          {profiles.map((p) => (
            <option key={p.id} value={p.id}>
              {p.id === inUse ? `${p.name} (in use)` : p.name}
            </option>
          ))}
        </select>
        <span className="dim">on the {server.name}</span>
        <span className="grow" />
        {status?.ownCopy && !status.running && (
          <button className="btn" disabled={busy || !!shell.busy} onClick={install} title="Download the latest server with SteamCMD">
            <Download size={14} /> Update server
          </button>
        )}
        {status?.running ? (
          <>
            <span className="chip good">Running{status.started ? ` since ${timeAgo(status.started)}` : ""}</span>
            {server.Running && status.profile && <server.Running busy={busy} profile={status.profile} />}
            <button className="btn danger" disabled={busy} onClick={() => stop(false)}>
              {busy ? <Loader2 size={14} className="spin" /> : <Square size={13} />} Stop
            </button>
          </>
        ) : (
          <button className="btn primary" disabled={busy || !status?.serverDir} onClick={start}>
            {busy ? <Loader2 size={14} className="spin" /> : <Play size={13} />} Start server
          </button>
        )}
      </Toolbar>
      {status && !status.serverDir && (
        <div className="banner">
          <span className="grow">
            The {server.name} is not installed. {status.installable ? "Strata can install a copy of its own with SteamCMD, or" : "Install it from Steam (Library → Tools), or"} set its folder in Settings.
          </span>
          {status.installable && (
            <button className="btn small primary" disabled={!!shell.busy} onClick={install}>
              Install with SteamCMD
            </button>
          )}
        </div>
      )}
      {status?.running && !runningHere && <div className="banner">The server is running with {runningName}. Stop it to start it with {profile.name}.</div>}
      <div className="split-body server">
        <div className="pane details">
          <div className="details-body">
            <server.Options options={draft} set={(patch) => setDraft({ ...draft, ...patch })} />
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

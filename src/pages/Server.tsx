import { useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { Download, Loader2, Play, Square } from "lucide-react";
import { api, errorText, FOREIGN, type ServerOptions, type ServerStatus } from "../api";
import { timeAgo } from "../format";
import { useShell } from "../shell/store";
import { confirmAction } from "../components/ui";
import { gameUi } from "../games/registry";

const MAX_LOG = 400_000;

/** A game's dedicated server, run with the profile in use: its options, start and stop, and its log. */
export function ServerPage() {
  const game = useShell((s) => s.game);
  const ui = gameUi(game);
  const server = ui.server!;
  const shell = useShell();
  const { profiles, current } = ui.profiles.useProfiles();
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

  if (!profile || !draft || !saved) return null;
  const changed = JSON.stringify(draft) !== JSON.stringify(saved);
  const runningHere = status?.running && status.profile === profile.id;

  const saveOptions = async () => {
    const r = await shell.run("Saving…", () => api.serverSetOptions(game, profile.id, draft));
    if (r) {
      setSaved(r);
      setDraft(r);
    }
    return !!r;
  };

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
    const unlisten = await listen<{ line: string }>("steamcmd-line", (e) => useShell.setState({ busy: e.payload.line.slice(0, 140) }));
    try {
      const s = await shell.run(update ? "Updating the server…" : `Installing the ${server.name}…`, () => api.serverInstall(game));
      if (s) {
        setStatus(s);
        shell.toast("success", update ? "The server is up to date." : `The ${server.name} is installed.`);
      }
    } finally {
      unlisten();
    }
  };

  return (
    <>
      <div className="toolbar">
        <h1>Dedicated server</h1>
        <span className="dim">
          {profile.name}'s mods, on the {server.name}
        </span>
        <span className="grow" />
        {status?.ownCopy && !status.running && (
          <button className="btn" disabled={busy || !!shell.busy} onClick={install} title="Download the latest server with SteamCMD">
            <Download size={14} /> Update server
          </button>
        )}
        {status?.running ? (
          <>
            <span className="chip good">Running{status.started ? ` since ${timeAgo(status.started)}` : ""}</span>
            {server.Running && <server.Running busy={busy} />}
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
      {status?.running && !runningHere && <div className="banner">The running server uses another profile.</div>}
      <div className="split-body server">
        <div className="pane details">
          <div className="details-body">
            <server.Options options={draft} set={(patch) => setDraft({ ...draft, ...patch })} />
            <div className="row">
              <span className="grow" />
              <button className="btn ghost" disabled={!changed} onClick={() => setDraft(saved)}>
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

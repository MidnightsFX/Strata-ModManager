import { useEffect, useRef, useState } from "react";
import { create } from "zustand";
import { ExternalLink } from "lucide-react";
import { api, errorText, type GameId, type LogSpot, type LogView } from "../api";
import { Modal } from "../components/ui";
import { useShell } from "../shell/store";

interface Shown {
  game: GameId;
  profile: string;
  spot: LogSpot;
}

const useLog = create<{ shown: Shown | null }>(() => ({ shown: null }));

/** Shows the log a problem was found in, at the line it was found on. */
export function showLog(game: GameId, profile: string, spot: LogSpot) {
  useLog.setState({ shown: { game, profile, spot } });
}

export function LogHost() {
  const shown = useLog((s) => s.shown);
  const [view, setView] = useState<LogView | null>(null);
  const [error, setError] = useState<string | null>(null);
  const target = useRef<HTMLDivElement>(null);

  useEffect(() => {
    setView(null);
    setError(null);
    if (!shown) return;
    let live = true;
    api
      .logsView(shown.game, shown.profile, shown.spot.path, shown.spot.line)
      .then((v) => live && setView(v))
      .catch((e) => live && setError(errorText(e)));
    return () => {
      live = false;
    };
  }, [shown]);

  // WebView2's scrollIntoView returns a promise, which React would take for the cleanup.
  useEffect(() => {
    target.current?.scrollIntoView({ block: "center" });
  }, [view]);

  if (!shown) return null;
  const { game, profile, spot } = shown;
  const close = () => useLog.setState({ shown: null });
  const open = () => api.logsOpen(game, profile, spot.path).catch((e) => useShell.getState().toast("error", errorText(e)));
  const last = spot.line + spot.excerpt.split("\n").length - 1;
  return (
    <Modal
      wide
      title={`${spot.label}, line ${spot.line}`}
      onClose={close}
      footer={
        <>
          <span className="faint mono ellipsis grow" title={spot.path}>
            {spot.path}
          </span>
          <button className="btn" onClick={open}>
            <ExternalLink size={14} /> Open in editor
          </button>
          <button className="btn primary" onClick={close}>
            Close
          </button>
        </>
      }
    >
      {error && <div className="banner error">{error}</div>}
      {!view && !error && <div className="dim">Reading the log…</div>}
      {view && (
        <div className="log-view">
          {view.lines.map((text, i) => {
            const n = view.first + i;
            const hit = n >= spot.line && n <= last;
            return (
              <div key={n} ref={n === spot.line ? target : undefined} className={`log-line${hit ? " hit" : ""}`}>
                <span className="log-no">{n}</span>
                <span className="log-text">{text}</span>
              </div>
            );
          })}
        </div>
      )}
    </Modal>
  );
}

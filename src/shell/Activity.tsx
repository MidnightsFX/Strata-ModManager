import { useState } from "react";
import { CheckCircle2, History, Info, Loader2, X, XCircle } from "lucide-react";
import { useShell, type Toast } from "./store";
import { Modal } from "../components/ui";

const SHOWN_MESSAGES = 3;

function MessageIcon({ kind }: { kind: Toast["kind"] }) {
  if (kind === "success") return <CheckCircle2 size={14} className="sev-ok" />;
  if (kind === "error") return <XCircle size={14} className="sev-error" />;
  return <Info size={14} className="sev-info" />;
}

/** Above Launch: what the app is doing and what it has to say. The sidebar is never covered by
 * the Workshop page, unlike the rest of the window. */
export function Activity() {
  const jobs = useShell((s) => s.jobs);
  const toasts = useShell((s) => s.toasts);
  const dismiss = useShell((s) => s.dismissToast);
  const [log, setLog] = useState(false);
  const running = jobs.filter((j) => j.shown);
  const recent = toasts.slice(-SHOWN_MESSAGES);
  const older = toasts.length - recent.length;
  return (
    <>
      {(running.length > 0 || toasts.length > 0) && (
        <div className="activity">
          {running.map((j) => (
            <div key={j.id} className="activity-job" title={[j.label, j.detail].filter(Boolean).join("\n")}>
              <div className="activity-line">
                <Loader2 size={13} className="spin" />
                <span className="ellipsis grow">{j.label}</span>
                {j.progress != null && <span className="faint">{Math.round(j.progress * 100)}%</span>}
              </div>
              {j.detail && <div className="activity-detail ellipsis">{j.detail}</div>}
              {j.progress != null && (
                <div className="activity-bar">
                  <span style={{ width: `${Math.min(100, j.progress * 100)}%` }} />
                </div>
              )}
            </div>
          ))}
          {older > 0 && (
            <button className="activity-more" onClick={() => setLog(true)}>
              {older} more message{older === 1 ? "" : "s"}
            </button>
          )}
          {recent.map((t) => (
            <div key={t.id} className={`activity-msg ${t.kind}`}>
              <MessageIcon kind={t.kind} />
              <span className="activity-text selectable">{t.text}</span>
              <button className="activity-close" title="Dismiss" onClick={() => dismiss(t.id)}>
                <X size={12} />
              </button>
            </div>
          ))}
        </div>
      )}
      {log && <MessageLog onClose={() => setLog(false)} />}
    </>
  );
}

/** Opens the list of recent messages. */
export function MessageLogButton() {
  const any = useShell((s) => s.history.length > 0);
  const [open, setOpen] = useState(false);
  if (!any) return null;
  return (
    <>
      <button className="btn ghost icon small" title="Recent messages" onClick={() => setOpen(true)}>
        <History size={13} />
      </button>
      {open && <MessageLog onClose={() => setOpen(false)} />}
    </>
  );
}

function MessageLog({ onClose }: { onClose: () => void }) {
  const history = useShell((s) => s.history);
  const clear = useShell((s) => s.clearMessages);
  const time = (at: number) => new Date(at).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
  return (
    <Modal
      title="Recent messages"
      wide
      onClose={onClose}
      footer={
        <>
          <button className="btn ghost" disabled={!history.length} onClick={clear}>
            Clear
          </button>
          <button className="btn primary" onClick={onClose}>
            Close
          </button>
        </>
      }
    >
      {history.length === 0 && <div className="faint">No messages.</div>}
      <div className="message-log">
        {history.map((t) => (
          <div key={t.id} className="message-log-row">
            <MessageIcon kind={t.kind} />
            <span className="grow selectable">{t.text}</span>
            <span className="faint mono">{time(t.at)}</span>
          </div>
        ))}
      </div>
    </Modal>
  );
}

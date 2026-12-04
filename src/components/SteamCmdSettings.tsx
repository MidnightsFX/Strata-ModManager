import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { Download, Loader2 } from "lucide-react";
import { api, errorText, type SteamCmdInfo } from "../api";
import { useShell } from "../shell/store";

/** SteamCMD, which every game shares. Changes apply at once. `onChange` hears the new state, and
 *  whether another program is now used. */
export function SteamCmdSettings({ card, purpose, onChange }: { card?: boolean; purpose: string; onChange?: (info: SteamCmdInfo, programChanged: boolean) => void }) {
  const shell = useShell();
  const [info, setInfo] = useState<SteamCmdInfo | null>(null);
  const [path, setPath] = useState("");
  const [log, setLog] = useState<string[]>([]);
  const [settingUp, setSettingUp] = useState(false);

  const show = (i: SteamCmdInfo) => {
    setInfo(i);
    setPath(i.chosen ? i.path : "");
  };
  useEffect(() => {
    api.steamcmdInfo().then(show).catch(() => {});
    const un = listen<{ line: string }>("steamcmd-line", (e) => setLog((l) => [...l.slice(-300), e.payload.line]));
    return () => {
      un.then((f) => f());
    };
  }, []);
  if (!info) return null;

  const usePath = async (p: string | null) => {
    const next = await shell.run("Saving…", () => api.steamcmdSetPath(p));
    if (!next) return;
    show(next);
    onChange?.(next, next.path !== info.path);
  };
  const browse = async () => {
    const picked = await openDialog({ directory: false, multiple: false, title: "Choose the SteamCMD program" });
    if (typeof picked === "string") await usePath(picked);
  };
  const setUp = async () => {
    setSettingUp(true);
    setLog([]);
    try {
      const next = await api.steamcmdSetup();
      show(next);
      onChange?.(next, next.path !== info.path);
      shell.toast("success", "SteamCMD is ready.");
    } catch (e) {
      shell.toast("error", errorText(e));
    } finally {
      setSettingUp(false);
    }
  };

  const fields = (
    <>
      <div className="field">
        <div className="field-label">Status</div>
        <div className="dim">
          {info.installed ? "Ready" : "Not set up"} · {purpose}
        </div>
      </div>
      <div className="field">
        <div className="field-label">SteamCMD program</div>
        <div className="col" style={{ gap: 4 }}>
          <div className="row">
            <input
              className="input grow mono"
              value={path}
              placeholder={info.chosen ? "" : info.path}
              onChange={(e) => setPath(e.target.value)}
              onKeyDown={(e) => e.key === "Enter" && usePath(path || null)}
            />
            <button className="btn" onClick={browse}>
              Browse…
            </button>
            {path !== (info.chosen ? info.path : "") && (
              <button className="btn primary" onClick={() => usePath(path || null)}>
                Use
              </button>
            )}
          </div>
          <div className="field-help">Leave empty to use the copy this app sets up.</div>
        </div>
      </div>
      {!info.chosen && (
        <div className="row" style={{ margin: "6px 0 12px" }}>
          <button className="btn" onClick={setUp} disabled={settingUp}>
            {settingUp ? <Loader2 size={14} className="spin" /> : <Download size={14} />}
            {info.installed ? "Update SteamCMD" : "Set up SteamCMD"}
          </button>
        </div>
      )}
      {log.length > 0 && (
        <div className="log" style={{ marginBottom: 12 }}>
          {log.join("\n")}
        </div>
      )}
    </>
  );

  return (
    <section className="settings-section">
      <h2>
        SteamCMD <span className="faint" style={{ fontWeight: 400 }}>· every game</span>
      </h2>
      {card ? (
        <div className="card" style={{ padding: "4px 16px" }}>
          {fields}
        </div>
      ) : (
        fields
      )}
    </section>
  );
}

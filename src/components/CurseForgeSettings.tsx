import { useEffect, useState } from "react";
import { ExternalLink, KeyRound } from "lucide-react";
import { api } from "../api";
import { useShell } from "../shell/store";
import { confirmAction } from "./ui";
import { SettingsSection } from "../pages/Settings";

const KEY_PAGE = "https://console.curseforge.com/";

/** The CurseForge API key, which every game on CurseForge shares. */
export function CurseForgeSettings({ note }: { note?: string }) {
  const shell = useShell();
  const [hasKey, setHasKey] = useState<boolean | null>(null);
  const [key, setKey] = useState("");
  useEffect(() => {
    api
      .curseforgeStatus(false)
      .then(setHasKey)
      .catch(() => {});
  }, []);
  if (hasKey === null) return null;

  const save = async () => {
    const ok = await shell.run("Checking the key with CurseForge…", () => api.curseforgeSetKey(key));
    if (ok === undefined) return;
    setHasKey(ok);
    setKey("");
    shell.toast("success", "CurseForge accepted the key.");
  };
  const check = async () => {
    if ((await shell.run("Checking the key…", () => api.curseforgeStatus(true))) !== undefined) shell.toast("success", "CurseForge still accepts the key.");
  };
  const forget = async () => {
    if (!(await confirmAction("Remove the CurseForge key?", "Browsing and downloading from CurseForge need a key again.", "Remove", true))) return;
    const ok = await shell.run("Removing…", () => api.curseforgeSetKey(null));
    if (ok !== undefined) setHasKey(ok);
  };

  return (
    <SettingsSection title="CurseForge" note={note}>
      <div className="field">
        <div className="field-label">API key</div>
        <div className="col" style={{ gap: 4 }}>
          {hasKey ? (
            <div className="row">
              <span className="chip good">
                <KeyRound size={11} /> Saved
              </span>
              <button className="btn small" onClick={check}>
                Check
              </button>
              <button className="btn small ghost danger" onClick={forget}>
                Remove
              </button>
            </div>
          ) : (
            <div className="row">
              <input className="input grow mono" type="password" value={key} placeholder="Your CurseForge for Studios API key" onChange={(e) => setKey(e.target.value)} />
              <button className="btn primary" disabled={!key.trim()} onClick={save}>
                Save
              </button>
            </div>
          )}
          <div className="field-help">
            Needed to browse and download mods of games on CurseForge. Kept in Windows' Credential Manager.{" "}
            <a href="#" onClick={(e) => (e.preventDefault(), api.openUrl(KEY_PAGE))}>
              Get a key <ExternalLink size={11} />
            </a>
          </div>
        </div>
      </div>
    </SettingsSection>
  );
}

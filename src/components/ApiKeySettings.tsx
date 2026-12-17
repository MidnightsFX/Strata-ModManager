import { useEffect, useState, type ReactNode } from "react";
import { ExternalLink, KeyRound } from "lucide-react";
import { api } from "../api";
import { useShell } from "../shell/store";
import { confirmAction } from "./ui";
import { SettingsSection } from "../pages/Settings";

interface KeyProps {
  title: string;
  /** Who checks the key, as in "Checking the key with CurseForge…". */
  site: string;
  placeholder: string;
  help: ReactNode;
  /** What stops working without the key, said when removing it. */
  needs: string;
  keyPage: string;
  status: (check: boolean) => Promise<boolean>;
  setKey: (key: string | null) => Promise<boolean>;
  note?: string;
}

/** An API key that every game shares. */
function ApiKeySettings({ title, site, placeholder, help, needs, keyPage, status, setKey, note }: KeyProps) {
  const shell = useShell();
  const [hasKey, setHasKey] = useState<boolean | null>(null);
  const [key, setDraft] = useState("");
  useEffect(() => {
    status(false)
      .then(setHasKey)
      .catch(() => {});
  }, [status]);
  if (hasKey === null) return null;

  const save = async () => {
    const ok = await shell.run(`Checking the key with ${site}…`, () => setKey(key));
    if (ok === undefined) return;
    setHasKey(ok);
    setDraft("");
    shell.toast("success", `${site} accepted the key.`);
  };
  const check = async () => {
    if ((await shell.run("Checking the key…", () => status(true))) !== undefined) shell.toast("success", `${site} still accepts the key.`);
  };
  const forget = async () => {
    if (!(await confirmAction(`Remove the ${title} key?`, needs, "Remove", true))) return;
    const ok = await shell.run("Removing…", () => setKey(null));
    if (ok !== undefined) setHasKey(ok);
  };

  return (
    <SettingsSection title={title} note={note}>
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
              <input className="input grow mono" type="password" value={key} placeholder={placeholder} onChange={(e) => setDraft(e.target.value)} />
              <button className="btn primary" disabled={!key.trim()} onClick={save}>
                Save
              </button>
            </div>
          )}
          <div className="field-help">
            {help} Kept in Windows' Credential Manager.{" "}
            <a href="#" onClick={(e) => (e.preventDefault(), api.openUrl(keyPage))}>
              Get a key <ExternalLink size={11} />
            </a>
          </div>
        </div>
      </div>
    </SettingsSection>
  );
}

export function CurseForgeSettings({ note }: { note?: string }) {
  return (
    <ApiKeySettings
      title="CurseForge"
      site="CurseForge"
      placeholder="Your CurseForge for Studios API key"
      help="Needed to browse and download mods of games on CurseForge."
      needs="Browsing and downloading from CurseForge need a key again."
      keyPage="https://console.curseforge.com/"
      status={api.curseforgeStatus}
      setKey={api.curseforgeSetKey}
      note={note}
    />
  );
}

export function SteamKeySettings({ note }: { note?: string }) {
  return (
    <ApiKeySettings
      title="Steam Web API"
      site="Steam"
      placeholder="Your Steam Web API key"
      help="Lets strata-cli search the Workshop, and find the items a Workshop mod requires without Steam running."
      needs="Searching the Workshop from strata-cli needs a key again."
      keyPage="https://steamcommunity.com/dev/apikey"
      status={api.steamKeyStatus}
      setKey={api.steamSetKey}
      note={note}
    />
  );
}

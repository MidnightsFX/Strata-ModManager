import { useEffect, useState } from "react";
import { ExternalLink, KeyRound } from "lucide-react";
import { api, type ModrinthStatus } from "../api";
import { useShell } from "../shell/store";
import { confirmAction } from "./ui";
import { SettingsSection } from "../pages/Settings";

const TOKEN_PAGE = "https://modrinth.com/settings/pats";

/** The Modrinth personal access token, which every game on Modrinth shares. */
export function ModrinthSettings({ note }: { note?: string }) {
  const shell = useShell();
  const [status, setStatus] = useState<ModrinthStatus | null>(null);
  const [token, setToken] = useState("");
  useEffect(() => {
    api
      .modrinthStatus(false)
      .then(setStatus)
      .catch(() => {});
  }, []);
  if (!status) return null;

  const save = async () => {
    const s = await shell.run("Checking the token with Modrinth…", () => api.modrinthSetToken(token));
    if (!s) return;
    setStatus(s);
    setToken("");
    shell.toast("success", `Modrinth knows the token as ${s.user}.`);
  };
  const check = async () => {
    const s = await shell.run("Checking the token…", () => api.modrinthStatus(true));
    if (s) setStatus(s);
  };
  const forget = async () => {
    if (!(await confirmAction("Remove the Modrinth token?", "Following projects from Strata needs a token again.", "Remove", true))) return;
    const s = await shell.run("Removing…", () => api.modrinthSetToken(null));
    if (s) setStatus(s);
  };

  return (
    <SettingsSection title="Modrinth" note={note}>
      <div className="field">
        <div className="field-label">Access token</div>
        <div className="col" style={{ gap: 4 }}>
          {status.hasToken ? (
            <div className="row">
              <span className="chip good">
                <KeyRound size={11} /> {status.user ? `Saved · ${status.user}` : "Saved"}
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
              <input className="input grow mono" type="password" value={token} placeholder="A Modrinth personal access token" onChange={(e) => setToken(e.target.value)} />
              <button className="btn primary" disabled={!token.trim()} onClick={save}>
                Save
              </button>
            </div>
          )}
          <div className="field-help">
            Lets the thumbs-up in a mod's details follow its project on Modrinth. Give the token the Read user data and Write user data
            scopes. Browsing and installing need no token. Kept in Windows' Credential Manager.{" "}
            <a href="#" onClick={(e) => (e.preventDefault(), api.openUrl(TOKEN_PAGE))}>
              Create a token <ExternalLink size={11} />
            </a>
          </div>
        </div>
      </div>
    </SettingsSection>
  );
}

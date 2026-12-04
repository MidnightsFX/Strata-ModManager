import { useEffect, useState } from "react";
import { ExternalLink, KeyRound } from "lucide-react";
import { api, type NexusStatus } from "../api";
import { useShell } from "../shell/store";
import { confirmAction } from "./ui";

const KEY_PAGE = "https://www.nexusmods.com/users/myaccount?tab=api%20access";

/** The Nexus Mods key and link handling, which every game on Nexus Mods shares. */
export function NexusSettings() {
  const shell = useShell();
  const [status, setStatus] = useState<NexusStatus | null>(null);
  const [key, setKey] = useState("");
  useEffect(() => {
    api.nexusStatus(false)
      .then(setStatus)
      .catch(() => {});
  }, []);
  if (!status) return null;

  const save = async () => {
    const s = await shell.run("Checking the key with Nexus Mods…", () => api.nexusSetKey(key));
    if (!s) return;
    setStatus(s);
    setKey("");
    shell.toast("success", `Nexus Mods knows you as ${s.account?.name}${s.account?.premium ? " (Premium)" : ""}.`);
  };
  const check = async () => {
    const s = await shell.run("Checking the key…", () => api.nexusStatus(true));
    if (s) setStatus(s);
  };
  const forget = async () => {
    if (!(await confirmAction("Remove the Nexus Mods key?", "Browsing Nexus Mods keeps working; downloading needs a key again.", "Remove", true))) return;
    const s = await shell.run("Removing…", () => api.nexusSetKey(null));
    if (s) setStatus(s);
  };
  const links = async (on: boolean) => {
    if (on && !(await confirmAction("Open Nexus Mods links with this app?", "The site's Mod Manager Download button will send files here, installed into the active profile of the game they are for. If Vortex or another manager had these links, turning this off later gives them back.", "Use this app")))
      return;
    const s = await shell.run("Changing the link handler…", () => api.nexusSetLinks(on));
    if (s) setStatus(s);
  };

  const rate = status.rate;
  return (
    <div className="settings-section">
      <h2>
        Nexus Mods <span className="faint" style={{ fontWeight: 400 }}>· every game</span>
      </h2>
      <div className="field">
        <div className="field-label">API key</div>
        <div className="col" style={{ gap: 4 }}>
          {status.hasKey ? (
            <div className="row">
              <span className="chip good">
                <KeyRound size={11} /> Saved
              </span>
              {status.account && (
                <span>
                  {status.account.name}
                  {status.account.premium ? " · Premium" : " · free account"}
                </span>
              )}
              <button className="btn small" onClick={check}>
                Check
              </button>
              <button className="btn small ghost danger" onClick={forget}>
                Remove
              </button>
            </div>
          ) : (
            <div className="row">
              <input className="input grow mono" type="password" value={key} placeholder="Your personal API key" onChange={(e) => setKey(e.target.value)} />
              <button className="btn primary" disabled={!key.trim()} onClick={save}>
                Save
              </button>
            </div>
          )}
          <div className="field-help">
            Needed to download from Nexus Mods; browsing works without one. Kept in Windows' Credential Manager.{" "}
            <a href="#" onClick={(e) => (e.preventDefault(), api.openUrl(KEY_PAGE))}>
              Get your key <ExternalLink size={11} />
            </a>
          </div>
        </div>
      </div>
      <div className="field">
        <div className="field-label">Download links</div>
        <div className="col" style={{ gap: 4 }}>
          <label className="check">
            <input type="checkbox" checked={status.links} onChange={(e) => links(e.target.checked)} />
            <span>Open the site's Mod Manager Download links with this app</span>
          </label>
          <div className="field-help">Free accounts download through these links: Nexus Mods only lets Premium members download from the app directly.</div>
        </div>
      </div>
      {(rate.dailyRemaining != null || rate.hourlyRemaining != null) && (
        <div className="field">
          <div className="field-label">Requests left</div>
          <div className="faint">
            {rate.dailyRemaining ?? "?"} today, {rate.hourlyRemaining ?? "?"} this hour
          </div>
        </div>
      )}
    </div>
  );
}

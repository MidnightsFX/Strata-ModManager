import { useEffect, useState } from "react";
import { api, errorText, type ModhostServer } from "../api";
import { useShell } from "../shell/store";
import { confirmAction } from "./ui";
import { SettingsSection } from "../pages/Settings";
import { useAuthor } from "../modpacks/publish";

/** The Strata Mod Host servers every game looks for modpacks on, and the sign-ins that publish to them. */
export function ModhostSettings() {
  const shell = useShell();
  const accounts = useAuthor((s) => s.accounts);
  const [servers, setServers] = useState<ModhostServer[] | null>(null);
  const [address, setAddress] = useState("");
  const load = () =>
    api
      .modhostServers()
      .then(setServers)
      .catch((e) => shell.toast("error", errorText(e)));
  useEffect(() => {
    load();
  }, [accounts]);
  if (!servers) return null;

  const add = async () => {
    const games = await shell.run("Checking the server…", () => api.modhostAddServer(address.trim()));
    if (!games) return;
    setAddress("");
    shell.toast("success", games.length ? `Added ${address.trim()}. It has modpacks for ${games.join(", ")}.` : `Added ${address.trim()}. It has no modpacks for games Strata manages yet.`);
    await load();
  };
  const signOut = async (server: string) => {
    if (await shell.run("Signing out…", () => api.modhostSignOut(server).then(() => true))) await useAuthor.getState().loadAccounts();
  };
  const remove = async (s: ModhostServer) => {
    const out = s.account ? " and signs you out of it" : "";
    if (!(await confirmAction(`Remove ${s.server}?`, `Strata stops looking for modpacks there${out}. Profiles that follow its modpacks keep following them.`, "Remove", true))) return;
    if (await shell.run("Removing…", () => api.modhostRemoveServer(s.server).then(() => true))) await useAuthor.getState().loadAccounts();
  };

  return (
    <SettingsSection title="Strata Mod Host" note="shared by every game">
      <div className="field">
        <div className="field-label">Servers</div>
        <div className="col" style={{ gap: 8 }}>
          {servers.map((s) => (
            <div key={s.server} className="row">
              <span className="mono grow ellipsis">{s.server}</span>
              {s.account ? (
                <>
                  <span className="chip good">Signed in as {s.account.name}</span>
                  <button className="btn small ghost" onClick={() => signOut(s.server)}>
                    Sign out
                  </button>
                </>
              ) : (
                <button className="btn small" onClick={() => useAuthor.getState().startSignIn(s.server)}>
                  Sign in
                </button>
              )}
              <button className="btn small ghost danger" onClick={() => remove(s)}>
                Remove
              </button>
            </div>
          ))}
          <div className="row">
            <input className="input grow mono" value={address} placeholder="https://mods.example.com" onChange={(e) => setAddress(e.target.value)} onKeyDown={(e) => e.key === "Enter" && address.trim() && add()} />
            <button className="btn" disabled={!address.trim()} onClick={add}>
              Add server
            </button>
          </div>
          <div className="field-help">
            The Modpacks page of every game lists the modpacks on these servers. Following a modpack adds its server here; sign in to publish your own.
          </div>
        </div>
      </div>
    </SettingsSection>
  );
}

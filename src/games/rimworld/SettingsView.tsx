import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { Download, FolderOpen, Loader2, RefreshCw } from "lucide-react";
import { api, errorText } from "../../api";
import { rw, type Settings } from "./api";
import { formatDate } from "../../format";
import { useRimWorld } from "./store";
import { AppearanceSettings } from "../../components/AppearanceSettings";
import { useShell } from "../../shell/store";

const shell = () => useShell.getState();

type PathKey = "gameDir" | "workshopDir" | "configDir" | "steamcmdPath";

export function SettingsView() {
  const s = useRimWorld();
  const [draft, setDraft] = useState<Settings | null>(s.settings);
  const [log, setLog] = useState<string[]>([]);
  const [settingUp, setSettingUp] = useState(false);
  const [updatingRules, setUpdatingRules] = useState(false);

  useEffect(() => setDraft(s.settings), [s.settings]);
  useEffect(() => {
    const un = listen<{ line: string }>("steamcmd-line", (e) => setLog((l) => [...l.slice(-300), e.payload.line]));
    return () => {
      un.then((f) => f());
    };
  }, []);

  if (!draft || !s.settings) return null;
  const env = s.env;
  const pathsChanged = (["gameDir", "workshopDir", "configDir", "steamcmdPath"] as PathKey[]).some(
    (k) => (draft[k] ?? "") !== (s.settings![k] ?? ""),
  );
  const changed = JSON.stringify(draft) !== JSON.stringify(s.settings);
  const dismissed = Object.values(draft.versionWarningsDismissed ?? {});
  const dismissedNow = dismissed.filter((v) => v === env?.version).length;
  const dismissedAny = dismissed.length;

  const save = async () => {
    await s.setSettings(draft);
    if (pathsChanged) await s.init();
  };

  const browse = async (key: PathKey, directory: boolean) => {
    const picked = await openDialog({ directory, multiple: false, title: "Choose" });
    if (typeof picked === "string") setDraft({ ...draft, [key]: picked });
  };

  const pathField = (key: PathKey, label: string, detected: string | null | undefined, help: string, directory = true) => (
    <div className="field">
      <div>
        <div className="field-label">{label}</div>
      </div>
      <div className="col" style={{ gap: 4 }}>
        <div className="row">
          <input
            className="input grow mono"
            value={draft[key] ?? ""}
            placeholder={detected ? `Detected: ${detected}` : "Not found"}
            onChange={(e) => setDraft({ ...draft, [key]: e.target.value || null })}
          />
          <button className="btn" onClick={() => browse(key, directory)}>
            Browse…
          </button>
          {detected && (
            <button className="btn ghost icon" title="Open folder" onClick={() => api.openFolder(draft[key] || detected).catch(() => {})}>
              <FolderOpen size={14} />
            </button>
          )}
        </div>
        <div className="field-help">{help}</div>
      </div>
    </div>
  );

  const setupSteamCmd = async () => {
    setSettingUp(true);
    setLog([]);
    try {
      s.setSteamCmd(await rw.steamcmdSetup());
      shell().toast("success", "SteamCMD is ready.");
    } catch (e) {
      shell().toast("error", errorText(e));
    } finally {
      setSettingUp(false);
    }
  };

  const updateRules = async () => {
    setUpdatingRules(true);
    try {
      s.setRules(await rw.updateCommunityRules());
      shell().toast("success", "Community rules updated.");
    } catch (e) {
      shell().toast("error", errorText(e));
    } finally {
      setUpdatingRules(false);
    }
  };

  return (
    <>
      <div className="toolbar">
        <h1>Settings</h1>
        <span className="grow" />
        <button className="btn ghost" disabled={!changed} onClick={() => setDraft(s.settings)}>
          Discard
        </button>
        <button className="btn primary" disabled={!changed} onClick={save}>
          Save settings
        </button>
      </div>
      <div className="page">
        <div className="page-narrow">
          <AppearanceSettings card />

          <section className="settings-section">
            <h2>RimWorld</h2>
            <div className="card" style={{ padding: "4px 16px" }}>
              {pathField("gameDir", "Game folder", env?.gameDir, "Leave empty to find it through Steam.")}
              {pathField("workshopDir", "Workshop folder", env?.workshopDir, "Where Steam downloads subscribed mods.")}
              {pathField(
                "configDir",
                "Game data folder",
                env?.configDir,
                "Holds Config/ModsConfig.xml, mod settings and saves for profiles that use the game's data.",
              )}
              <div className="field">
                <div className="field-label">Version</div>
                <div className="dim">{env?.versionFull ?? "Unknown"}</div>
              </div>
            </div>
            {env && env.problems.length > 0 && (
              <div className="col" style={{ marginTop: 8 }}>
                {env.problems.map((p) => (
                  <div key={p} className="sev-warning">
                    {p}
                  </div>
                ))}
              </div>
            )}
          </section>

          <section className="settings-section">
            <h2>Mod list and launching</h2>
            <div className="card" style={{ padding: "4px 16px" }}>
              <div className="field">
                <div className="field-label">Auto-sort</div>
                <select
                  className="select"
                  value={draft.sortMethod}
                  onChange={(e) => setDraft({ ...draft, sortMethod: e.target.value as Settings["sortMethod"] })}
                >
                  <option value="alphabetical">Alphabetical within the rules (like RimSort)</option>
                  <option value="keepOrder">Keep my order, move only what the rules require</option>
                </select>
              </div>
              <div className="field">
                <div className="field-label">Saving</div>
                <label className="check">
                  <input type="checkbox" checked={draft.applyOnSave} onChange={(e) => setDraft({ ...draft, applyOnSave: e.target.checked })} />
                  <span>
                    Write the mod list to the game on every save
                    <div className="field-help">Otherwise it is written when you launch from here.</div>
                  </span>
                </label>
              </div>
              <div className="field">
                <div className="field-label">Launch options</div>
                <div className="col" style={{ gap: 4 }}>
                  <input
                    className="input mono"
                    value={draft.launchArgs}
                    placeholder="e.g. -popupwindow"
                    onChange={(e) => setDraft({ ...draft, launchArgs: e.target.value })}
                  />
                  <div className="field-help">Added to every launch, before the profile's own options.</div>
                </div>
              </div>
              <div className="field">
                <div className="field-label">Version warnings</div>
                <div className="col" style={{ gap: 6 }}>
                  <div className="dim">
                    {dismissedNow === 0
                      ? "None dismissed."
                      : `Dismissed for ${dismissedNow} mod${dismissedNow === 1 ? "" : "s"} on RimWorld ${env?.version}.`}
                    <div className="field-help">
                      When a mod works although it isn't marked for your game version, dismiss its warning from the problem
                      list or its right-click menu. Warnings come back when the game moves to a new version.
                    </div>
                  </div>
                  {dismissedAny > 0 && (
                    <div>
                      <button className="btn small" onClick={() => setDraft({ ...draft, versionWarningsDismissed: {} })}>
                        Warn about all of them again
                      </button>
                    </div>
                  )}
                </div>
              </div>
            </div>
          </section>

          <section className="settings-section">
            <h2>Load order rules</h2>
            <div className="card" style={{ padding: "4px 16px" }}>
              <div className="field">
                <div className="field-label">Community rules</div>
                <div className="col" style={{ gap: 6 }}>
                  <label className="check">
                    <input
                      type="checkbox"
                      checked={draft.useCommunityRules}
                      onChange={(e) => setDraft({ ...draft, useCommunityRules: e.target.checked })}
                    />
                    <span>
                      Use RimSort's community rules
                      <div className="field-help">
                        {s.rules?.communityCount ?? 0} mods covered · {s.rules?.communityFromDownload ? "downloaded" : "shipped with the app"},{" "}
                        {formatDate(s.rules?.communityTimestamp)}
                      </div>
                    </span>
                  </label>
                  <div>
                    <button className="btn small" onClick={updateRules} disabled={updatingRules}>
                      {updatingRules ? <Loader2 size={13} className="spin" /> : <RefreshCw size={13} />} Update from GitHub
                    </button>
                  </div>
                </div>
              </div>
              <div className="field">
                <div className="field-label">Your rules</div>
                <div className="dim">
                  {s.rules?.userCount ?? 0} {s.rules?.userCount === 1 ? "mod has" : "mods have"} your own rules. Set them from a
                  mod's details with <b>Rules</b>.
                </div>
              </div>
            </div>
          </section>

          <section className="settings-section">
            <h2>SteamCMD</h2>
            <div className="card" style={{ padding: "4px 16px 12px" }}>
              <div className="field" style={{ borderBottom: 0 }}>
                <div className="field-label">Status</div>
                <div className="dim">
                  {s.steamcmd?.installed ? "Ready" : "Not set up"} · downloads Workshop mods without subscribing to them.
                </div>
              </div>
              {pathField("steamcmdPath", "SteamCMD program", s.steamcmd?.path, "Leave empty to use the copy this app sets up.", false)}
              <div className="row" style={{ marginTop: 6 }}>
                <button className="btn" onClick={setupSteamCmd} disabled={settingUp}>
                  {settingUp ? <Loader2 size={14} className="spin" /> : <Download size={14} />}
                  {s.steamcmd?.installed ? "Update SteamCMD" : "Set up SteamCMD"}
                </button>
              </div>
              {log.length > 0 && (
                <div className="log" style={{ marginTop: 10 }}>
                  {log.join("\n")}
                </div>
              )}
            </div>
          </section>
        </div>
      </div>
    </>
  );
}

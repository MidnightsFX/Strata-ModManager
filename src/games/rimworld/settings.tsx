import { useState } from "react";
import { Loader2, RefreshCw } from "lucide-react";
import { errorText } from "../../api";
import { rw, type Settings } from "./api";
import { formatDate } from "../../format";
import { useRimWorld } from "./store";
import { useShell } from "../../shell/store";
import { PathField, SettingsSection } from "../../pages/Settings";
import type { SettingsUi } from "../registry";

type PathKey = "gameDir" | "workshopDir" | "configDir";
const PATHS: PathKey[] = ["gameDir", "workshopDir", "configDir"];

function Sections({ draft, set }: { draft: Settings; set: (s: Settings) => void }) {
  const s = useRimWorld();
  const [updatingRules, setUpdatingRules] = useState(false);
  const env = s.env;
  const dismissed = Object.values(draft.versionWarningsDismissed ?? {});
  const dismissedNow = dismissed.filter((v) => v === env?.version).length;
  const path = (key: PathKey, label: string, detected: string | null | undefined, help: string) => (
    <PathField label={label} value={draft[key]} detected={detected} help={help} onChange={(v) => set({ ...draft, [key]: v })} />
  );

  const updateRules = async () => {
    setUpdatingRules(true);
    try {
      s.setRules(await rw.updateCommunityRules());
      useShell.getState().toast("success", "Community rules updated.");
    } catch (e) {
      useShell.getState().toast("error", errorText(e));
    } finally {
      setUpdatingRules(false);
    }
  };

  return (
    <>
      <SettingsSection title="RimWorld">
        {path("gameDir", "Game folder", env?.gameDir, "Leave empty to find it through Steam.")}
        {path("workshopDir", "Workshop folder", env?.workshopDir, "Where Steam downloads subscribed mods.")}
        {path("configDir", "Game data folder", env?.configDir, "Holds Config/ModsConfig.xml, mod settings and saves for profiles that use the game's data.")}
        <div className="field">
          <div className="field-label">Version</div>
          <div className="dim">{env?.versionFull ?? "Unknown"}</div>
        </div>
        {env?.problems.map((p) => (
          <div key={p} className="sev-warning" style={{ marginBottom: 8 }}>
            {p}
          </div>
        ))}
      </SettingsSection>

      <SettingsSection title="Mod list and launching">
        <div className="field">
          <div className="field-label">Auto-sort</div>
          <select className="select" value={draft.sortMethod} onChange={(e) => set({ ...draft, sortMethod: e.target.value as Settings["sortMethod"] })}>
            <option value="alphabetical">Alphabetical within the rules (like RimSort)</option>
            <option value="keepOrder">Keep my order, move only what the rules require</option>
          </select>
        </div>
        <div className="field">
          <div className="field-label">Saving</div>
          <label className="check">
            <input type="checkbox" checked={draft.applyOnSave} onChange={(e) => set({ ...draft, applyOnSave: e.target.checked })} />
            <span>
              Write the mod list to the game on every save
              <div className="field-help">Otherwise it is written when you launch from here.</div>
            </span>
          </label>
        </div>
        <div className="field">
          <div className="field-label">Launch options</div>
          <div className="col" style={{ gap: 4 }}>
            <input className="input mono" value={draft.launchArgs} placeholder="e.g. -popupwindow" onChange={(e) => set({ ...draft, launchArgs: e.target.value })} />
            <div className="field-help">Added to every launch, before the profile's own options.</div>
          </div>
        </div>
        <div className="field">
          <div className="field-label">Version warnings</div>
          <div className="col" style={{ gap: 6 }}>
            <div className="dim">
              {dismissedNow === 0 ? "None dismissed." : `Dismissed for ${dismissedNow} mod${dismissedNow === 1 ? "" : "s"} on RimWorld ${env?.version}.`}
              <div className="field-help">
                When a mod works although it isn't marked for your game version, dismiss its warning from the problem list or its right-click menu. Warnings come
                back when the game moves to a new version.
              </div>
            </div>
            {dismissed.length > 0 && (
              <div>
                <button className="btn small" onClick={() => set({ ...draft, versionWarningsDismissed: {} })}>
                  Warn about all of them again
                </button>
              </div>
            )}
          </div>
        </div>
      </SettingsSection>

      <SettingsSection title="Load order rules">
        <div className="field">
          <div className="field-label">Community rules</div>
          <div className="col" style={{ gap: 6 }}>
            <label className="check">
              <input type="checkbox" checked={draft.useCommunityRules} onChange={(e) => set({ ...draft, useCommunityRules: e.target.checked })} />
              <span>
                Use RimSort's community rules
                <div className="field-help">
                  {s.rules?.communityCount ?? 0} mods covered · {s.rules?.communityFromDownload ? "downloaded" : "shipped with the app"}, {formatDate(s.rules?.communityTimestamp)}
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
            {s.rules?.userCount ?? 0} {s.rules?.userCount === 1 ? "mod has" : "mods have"} your own rules. Set them from a mod's details with <b>Rules</b>.
          </div>
        </div>
      </SettingsSection>
    </>
  );
}

export const settingsUi: SettingsUi<Settings> = {
  useSaved: () => useRimWorld((s) => s.settings),
  save: async (draft, saved) => {
    const s = useRimWorld.getState();
    if (!(await s.setSettings(draft))) return false;
    if (PATHS.some((k) => (draft[k] ?? "") !== (saved[k] ?? ""))) await s.init();
    return true;
  },
  Sections,
  steamcmd: {
    purpose: "downloads Workshop mods without subscribing to them.",
    onChange: (info, programChanged) => {
      useRimWorld.getState().setSteamCmd(info);
      if (programChanged) void useRimWorld.getState().init();
    },
  },
};

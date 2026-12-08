import { RefreshCw } from "lucide-react";
import { PathField, SettingsSection } from "../../pages/Settings";
import { useShell } from "../../shell/store";
import type { SettingsUi } from "../registry";
import type { ConanSettings } from "./api";
import { useConan } from "./store";

const count = (n: number) => `${n} mod${n === 1 ? "" : "s"}`;

function Sections({ draft, set }: { draft: ConanSettings; set: (s: ConanSettings) => void }) {
  const s = useConan();
  const busy = useShell((x) => x.busy);
  const env = s.env;
  const rules = draft.loadFirst.length + draft.loadLast.length;
  return (
    <>
      <SettingsSection title="Conan Exiles">
        <PathField label="Game folder" value={draft.gameDir} detected={env?.gameDir} help="Leave empty to find it through Steam." onChange={(v) => set({ ...draft, gameDir: v ?? "" })} />
        <div className="field">
          <div className="field-label">Edition</div>
          <div className="dim">
            {env?.edition === "legacy" ? "Legacy (the conan-exiles-legacy beta)" : "Enhanced"}
            {env?.build && <span className="faint"> · build {env.build}</span>}
          </div>
        </div>
        <div className="field">
          <div className="field-label">Workshop folder</div>
          <div className="dim mono" style={{ fontSize: 12 }}>
            {env?.workshopDir ?? "Unknown"}
          </div>
        </div>
        {env?.problems.map((p) => (
          <div key={p} className="sev-warning" style={{ marginBottom: 8 }}>
            {p}
          </div>
        ))}
      </SettingsSection>

      <SettingsSection title="Required mods">
        <div className="field">
          <div className="field-label">From Steam</div>
          <div className="col" style={{ gap: 6 }}>
            <div className="dim">
              Steam says which Workshop items each mod requires. Strata asks when a mod is new or updated, while Steam is running.
              {s.requiredError && <div className="sev-warning">{s.requiredError}</div>}
            </div>
            <div>
              <button className="btn small" disabled={!!busy} onClick={() => s.required(true)}>
                <RefreshCw size={13} /> Ask again for every mod
              </button>
            </div>
          </div>
        </div>
      </SettingsSection>

      <SettingsSection title="Load order">
        <div className="field">
          <div className="field-label">Your rules</div>
          <div className="col" style={{ gap: 6 }}>
            <div className="dim">
              {rules
                ? `${count(draft.loadFirst.length)} set to load first, ${count(draft.loadLast.length)} set to load last. Auto-sort on the Mods page puts them in place.`
                : "None. Right-click a mod on the Mods page to have it always load first or last."}
            </div>
            {rules > 0 && (
              <div>
                <button className="btn small" onClick={() => set({ ...draft, loadFirst: [], loadLast: [] })}>
                  Clear all
                </button>
              </div>
            )}
          </div>
        </div>
      </SettingsSection>

      <SettingsSection title="Dedicated server">
        <PathField
          label="Server folder"
          value={draft.serverDir}
          detected={env?.serverDir}
          help="Leave empty to use Steam's install, or the one the Server page installs."
          onChange={(v) => set({ ...draft, serverDir: v ?? "" })}
        />
      </SettingsSection>
    </>
  );
}

export const settingsUi: SettingsUi<ConanSettings> = {
  useSaved: () => useConan((s) => s.settings),
  save: async (draft, saved) => {
    const s = useConan.getState();
    if (!(await s.setSettings(draft))) return false;
    if (draft.gameDir !== saved.gameDir) await s.init();
    return true;
  },
  Sections,
  steamcmd: {
    purpose: "downloads Workshop mods without subscribing to them, and installs and updates the dedicated server.",
    onChange: (info) => useConan.getState().setSteamCmd(info),
  },
};

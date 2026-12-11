import { useEffect } from "react";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { Download, ExternalLink, FolderOpen, RotateCcw } from "lucide-react";
import { api } from "../../api";
import { DeployFields } from "../../deploy/settings";
import { SettingsSection } from "../../pages/Settings";
import { useShell } from "../../shell/store";
import type { SettingsUi } from "../registry";
import type { Edition, SkyrimSettings } from "./api";
import { useLoot, type Skyrim } from "./store";

const RUNTIME = "https://learn.microsoft.com/cpp/windows/latest-supported-vc-redist";

function Loot() {
  const info = useLoot((s) => s.info);
  const busy = useShell((x) => x.busy);
  useEffect(() => {
    void useLoot.getState().refresh();
  }, []);
  const choose = async () => {
    const picked = await openDialog({ multiple: false, title: "Choose LOOT.exe", filters: [{ name: "LOOT", extensions: ["exe"] }] });
    if (typeof picked === "string") await useLoot.getState().setPath(picked);
  };
  return (
    <SettingsSection title="LOOT" note="Sorts plugins by what it knows of thousands of mods. Strata runs it as a separate program; these changes apply at once.">
      <div className="field">
        <div className="field-label">Program</div>
        <div className="col" style={{ gap: 6 }}>
          <div className="row">
            <span className="grow mono ellipsis" title={info?.path ?? ""}>
              {info?.installed ? `${info.path}${info.version ? ` (${info.version})` : ""}` : "Not set up"}
            </span>
            {info?.path && (
              <button className="btn ghost icon" title="Open its folder" onClick={() => api.openFolder(info.path!.replace(/[\\/][^\\/]*$/, "")).catch(() => {})}>
                <FolderOpen size={15} />
              </button>
            )}
          </div>
          <div className="row">
            {!info?.chosen && (
              <button className="btn" disabled={!!busy} onClick={() => useLoot.getState().setup()} title="Downloads LOOT's newest release from GitHub into Strata's folder">
                <Download size={14} /> {info?.own ? "Update LOOT" : "Set up LOOT"}
              </button>
            )}
            <button className="btn" onClick={choose}>
              Use another LOOT.exe…
            </button>
            {info?.chosen && (
              <button className="btn ghost" onClick={() => useLoot.getState().setPath(null)}>
                <RotateCcw size={14} /> Use Strata's own
              </button>
            )}
          </div>
          {info?.installed && !info.runtime && (
            <div className="sev-warning">
              LOOT needs the Microsoft Visual C++ runtime, which this PC does not have.{" "}
              <a href="#" onClick={(ev) => (ev.preventDefault(), api.openUrl(RUNTIME))}>
                Download it <ExternalLink size={11} />
              </a>
            </div>
          )}
          <div className="field-help">Auto-sort on the Plugins page uses LOOT when it is set up. Without it, plugins are sorted by their masters only.</div>
        </div>
      </div>
    </SettingsSection>
  );
}

export function settingsUi({ useGame }: Skyrim, e: Edition): SettingsUi<SkyrimSettings> {
  function Sections({ draft, set }: { draft: SkyrimSettings; set: (s: SkyrimSettings) => void }) {
    const env = useGame((s) => s.env);
    return (
      <>
        <SettingsSection title={e.name}>
          <DeployFields draft={draft} set={set} env={env} gameHelp={`The folder with ${e.game === "skyrim" ? "TESV.exe" : "SkyrimSE.exe"}. Leave empty to use the one Steam, GOG or Epic installed.`}>
            <label className="check" style={{ margin: "12px 0" }}>
              <input type="checkbox" checked={draft.skipScriptExtender} onChange={(ev) => set({ ...draft, skipScriptExtender: ev.target.checked })} />
              <span>Start the game without {e.scriptExtender}, even when it is installed</span>
            </label>
          </DeployFields>
        </SettingsSection>
        <Loot />
      </>
    );
  }

  return {
    useSaved: () => useGame((s) => s.settings),
    save: (draft) => useGame.getState().setSettings(draft),
    Sections,
  };
}

import { useEffect } from "react";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { Download, ExternalLink, FolderOpen, RotateCcw } from "lucide-react";
import { api } from "../../api";
import { PathField, SettingsSection } from "../../pages/Settings";
import { useShell } from "../../shell/store";
import type { SettingsUi } from "../registry";
import { loot, type Edition, type SkyrimSettings } from "./api";
import type { Skyrim } from "./store";

const RUNTIME = "https://learn.microsoft.com/cpp/windows/latest-supported-vc-redist";

export function settingsUi(k: Skyrim, e: Edition): SettingsUi<SkyrimSettings> {
  const { useSkyrim } = k;

  function Loot() {
    const info = useSkyrim((s) => s.loot);
    const busy = useShell((x) => x.busy);
    useEffect(() => {
      // Both editions share LOOT; the other one may have set it up since this one loaded.
      loot
        .info()
        .then((l) => useSkyrim.setState({ loot: l }))
        .catch(() => {});
    }, []);
    const choose = async () => {
      const picked = await openDialog({ multiple: false, title: "Choose LOOT.exe", filters: [{ name: "LOOT", extensions: ["exe"] }] });
      if (typeof picked === "string") await useSkyrim.getState().setLootPath(picked);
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
                <button className="btn" disabled={!!busy} onClick={() => useSkyrim.getState().setupLoot()} title="Downloads LOOT's newest release from GitHub into Strata's folder">
                  <Download size={14} /> {info?.own ? "Update LOOT" : "Set up LOOT"}
                </button>
              )}
              <button className="btn" onClick={choose}>
                Use another LOOT.exe…
              </button>
              {info?.chosen && (
                <button className="btn ghost" onClick={() => useSkyrim.getState().setLootPath(null)}>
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

  function Sections({ draft, set }: { draft: SkyrimSettings; set: (s: SkyrimSettings) => void }) {
    const env = useSkyrim((s) => s.env);
    return (
      <>
        <SettingsSection title={e.name}>
          <PathField
            label="Game folder"
            value={draft.gameDir}
            detected={env?.gameDir}
            help={`The folder with ${e.game === "skyrim" ? "TESV.exe" : "SkyrimSE.exe"}. Leave empty to use the one Steam, GOG or Epic installed.`}
            onChange={(v) => set({ ...draft, gameDir: v ?? "" })}
          />
          <PathField
            label="Mods folder"
            value={draft.modsDir}
            detected={env?.modsDir}
            help="Where installed mods are kept, once each for every profile. On the game's drive, mods go into the game folder as links, which takes no time or space. Changing it moves the mods."
            onChange={(v) => set({ ...draft, modsDir: v ?? "" })}
          />
          {env && env.gameDir && !env.links && <div className="sev-warning" style={{ marginBottom: 8 }}>The mods folder is on another drive than the game, so mods are copied into the game folder.</div>}
          <label className="check" style={{ margin: "12px 0" }}>
            <input type="checkbox" checked={draft.skipScriptExtender} onChange={(ev) => set({ ...draft, skipScriptExtender: ev.target.checked })} />
            <span>Start the game without {e.scriptExtender}, even when it is installed</span>
          </label>
          {env?.problems.map((p) => (
            <div key={p} className="sev-warning" style={{ marginBottom: 8 }}>
              {p}
            </div>
          ))}
        </SettingsSection>
        <Loot />
      </>
    );
  }

  return {
    useSaved: () => useSkyrim((s) => s.settings),
    save: (draft) => useSkyrim.getState().setSettings(draft),
    Sections,
  };
}

import { RefreshCw } from "lucide-react";
import { useShell } from "../../shell/store";
import type { ModFilter, ModsUi } from "../registry";
import { SOURCE_NAMES, SOURCE_SHORT } from "./api";
import { useMinecraft, useMinecraftMods } from "./store";

function Toolbar() {
  const s = useMinecraft();
  const busy = useShell((x) => x.busy);
  return (
    <button className="btn" disabled={!!busy} onClick={() => s.checkUpdates()} title="Asks Modrinth and CurseForge for newer versions for this profile's Minecraft version and loader">
      <RefreshCw size={14} /> Check for updates
    </button>
  );
}

function Banners() {
  const s = useMinecraft();
  const setView = useShell((x) => x.setView);
  return (
    <>
      {s.profile && !s.profile.setup.version && (
        <div className="banner">
          <span className="grow">This profile has no Minecraft version yet.</span>
          <button className="btn small primary" onClick={() => s.edit(s.profile!.id)}>
            Choose version and loader
          </button>
        </div>
      )}
      {s.env?.problems.map((p) => (
        <div key={p} className="banner">
          <span className="grow">{p}</span>
          <button className="btn small" onClick={() => setView("settings")}>
            Settings
          </button>
        </div>
      ))}
    </>
  );
}

const inFolder = (value: string, label: string): ModFilter => ({ value, label, test: (m) => m?.folders[0] === value });

export const modsUi: ModsUi = {
  store: useMinecraftMods,
  sourceName: (id) => SOURCE_NAMES[id] ?? id,
  sourceShort: (id) => SOURCE_SHORT[id] ?? id,
  Toolbar,
  Banners,
  filters: [inFolder("mods", "Mods"), inFolder("resourcepacks", "Resource packs"), inFolder("shaderpacks", "Shader packs")],
  fix: (i) => {
    const s = useMinecraft.getState();
    if (i.kind === "loaderMissing" && s.profile) return { label: "Choose a loader", run: () => s.edit(s.profile!.id) };
    if (i.kind === "missingDependency" && i.fetch) {
      const f = i.fetch;
      return { label: "Install", run: () => useMinecraftMods.getState().install([{ source: f.source, fullName: f.id }], `Install ${i.other ?? f.id}`) };
    }
    return null;
  },
};

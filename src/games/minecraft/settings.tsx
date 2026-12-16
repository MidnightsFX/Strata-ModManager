import { PathField, SettingsSection } from "../../pages/Settings";
import type { SettingsUi } from "../registry";
import type { MinecraftSettings } from "./api";
import { useMinecraft } from "./store";

function Sections({ draft, set }: { draft: MinecraftSettings; set: (s: MinecraftSettings) => void }) {
  const env = useMinecraft((s) => s.env);
  const launcher = env?.launcher === "store" ? "The Minecraft Launcher from the Microsoft Store or Xbox app" : env?.launcher?.program;
  return (
    <SettingsSection title="Minecraft">
      <PathField
        label=".minecraft folder"
        value={draft.minecraftDir}
        detected={env?.minecraftDir}
        help="The launcher's own folder, with its installations and game versions. Profiles keep their mods and worlds in Strata's folder."
        onChange={(v) => set({ ...draft, minecraftDir: v ?? "" })}
      />
      <PathField
        label="Launcher"
        value={draft.launcherPath}
        detected={launcher}
        help="Leave empty to use the Minecraft Launcher that is installed."
        file={{ name: "launcher program", extensions: ["exe", "app"] }}
        onChange={(v) => set({ ...draft, launcherPath: v ?? "" })}
      />
      {env?.problems.map((p) => (
        <div key={p} className="sev-warning" style={{ marginBottom: 8 }}>
          {p}
        </div>
      ))}
    </SettingsSection>
  );
}

export const settingsUi: SettingsUi<MinecraftSettings> = {
  useSaved: () => useMinecraft((s) => s.settings),
  save: (draft) => useMinecraft.getState().setSettings(draft),
  Sections,
};

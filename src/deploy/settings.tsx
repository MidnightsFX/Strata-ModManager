import type { ReactNode } from "react";
import type { SettingsUi } from "../games/registry";
import { PathField, SettingsSection } from "../pages/Settings";
import type { DeployLocation, DeploySettings } from "./api";
import type { Deploy } from "./store";

/** The game and mods folder fields; `children` go after them, above the problems. */
export function DeployFields<S extends DeploySettings>(p: { draft: S; set: (s: S) => void; env: DeployLocation | null; gameHelp: string; children?: ReactNode }) {
  const { draft, set, env } = p;
  return (
    <>
      <PathField label="Game folder" value={draft.gameDir} detected={env?.gameDir} help={p.gameHelp} onChange={(v) => set({ ...draft, gameDir: v ?? "" })} />
      <PathField
        label="Mods folder"
        value={draft.modsDir}
        detected={env?.modsDir}
        help="Where installed mods are kept, once each for every profile. On the game's drive, mods go into the game folder as links, which takes no time or space. Changing it moves the mods."
        onChange={(v) => set({ ...draft, modsDir: v ?? "" })}
      />
      {env && env.gameDir && !env.links && <div className="sev-warning" style={{ marginBottom: 8 }}>The mods folder is on another drive than the game, so mods are copied into the game folder.</div>}
      {p.children}
      {env?.problems.map((problem) => (
        <div key={problem} className="sev-warning" style={{ marginBottom: 8 }}>
          {problem}
        </div>
      ))}
    </>
  );
}

/** The Settings page's part for a game with only the settings every such game has. */
export function deploySettingsUi<S extends DeploySettings, E extends DeployLocation>({ useGame }: Deploy<S, E>, title: string, gameHelp: string): SettingsUi<S> {
  function Sections({ draft, set }: { draft: S; set: (s: S) => void }) {
    const env = useGame((s) => s.env);
    return (
      <SettingsSection title={title}>
        <DeployFields draft={draft} set={set} env={env} gameHelp={gameHelp} />
      </SettingsSection>
    );
  }

  return {
    useSaved: () => useGame((s) => s.settings),
    save: (draft) => useGame.getState().setSettings(draft),
    Sections,
  };
}

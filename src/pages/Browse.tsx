import { create } from "zustand";
import type { GameId } from "../api";
import { useShell } from "../shell/store";
import { gameUi, useSourcesOn } from "../games/registry";
import { CURSEFORGE_TAB, MODRINTH_TAB } from "./RemoteBrowse";
import { WORKSHOP_TAB } from "./Workshop";

/** The tab each game had open. */
const useTab = create<Partial<Record<GameId, string>>>(() => ({}));

/** Finding mods to install: a tab for each place they come from. */
export function BrowsePage() {
  const game = useShell((s) => s.game);
  const on = useSourcesOn();
  const own = gameUi(game).browse?.useTabs() ?? [];
  const tabs = [...own, WORKSHOP_TAB, MODRINTH_TAB, CURSEFORGE_TAB].filter((t) => !t.source || on.includes(t.source));
  const chosen = useTab((s) => s[game]);
  const tab = tabs.find((t) => t.id === chosen) ?? tabs[0];
  if (!tab) return null;
  return (
    <>
      <div className="source-tabs">
        {tabs.map((t) => (
          <button key={t.id} className={`source-tab${t.id === tab.id ? " active" : ""}`} title={t.title} onClick={() => useTab.setState({ [game]: t.id })}>
            {t.label}
          </button>
        ))}
      </div>
      <tab.Panel key={`${game}:${tab.id}`} tab={tab.id} />
    </>
  );
}

import { create } from "zustand";
import type { GameId } from "../api";
import { useShell } from "../shell/store";
import { gameUi, type BrowseTab } from "../games/registry";
import { CurseForgeBrowse } from "./CurseForgeBrowse";

const CURSEFORGE: BrowseTab = { id: "curseforge", label: "CurseForge", Panel: CurseForgeBrowse };

/** The tab each game had open. */
const useTab = create<Partial<Record<GameId, string>>>(() => ({}));

/** Finding mods to install: a tab for each place they come from. */
export function BrowsePage() {
  const game = useShell((s) => s.game);
  const curseforge = useShell((s) => s.games.find((g) => g.id === s.game)?.curseforge);
  const own = gameUi(game).browse?.useTabs() ?? [];
  const tabs = curseforge ? [...own, CURSEFORGE] : own;
  const chosen = useTab((s) => s[game]);
  const tab = tabs.find((t) => t.id === chosen) ?? tabs[0];
  if (!tab) return null;
  const bar = (
    <div className="source-tabs">
      {tabs.map((t) => (
        <button key={t.id} className={`source-tab${t.id === tab.id ? " active" : ""}`} title={t.title} onClick={() => useTab.setState({ [game]: t.id })}>
          {t.label}
        </button>
      ))}
    </div>
  );
  return <tab.Panel tab={tab.id} tabs={bar} />;
}

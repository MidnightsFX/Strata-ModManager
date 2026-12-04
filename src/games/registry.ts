import type { ComponentType, ReactNode } from "react";
import type { GameId } from "../api";
import type { MenuItem } from "../components/ui";
import { useShell } from "../shell/store";
import { rimworld } from "./rimworld";
import { valheim } from "./valheim";

export interface Page {
  id: string;
  label: string;
  icon: ReactNode;
  Component: ComponentType;
}

/** What the sidebar shows of the active game. */
export interface SidebarParts {
  profiles: { id: string; name: string; modCount: number }[];
  profile: { id: string; name: string } | null;
  /** Under the profile's name, e.g. "164 active · unsaved". */
  profileMeta: string;
  switchProfile: (id: string) => void;
  /** Shown next to a page's name, by page id. */
  badges: Record<string, ReactNode>;
  launch: { label: string; title: string; disabled: boolean; run: () => void };
  /** Beside Launch: a single item is a button of its own, more make a menu. */
  launchMore: MenuItem[];
  footNote: string;
  /** Dialogs the sidebar opened. */
  dialogs?: ReactNode;
  /** Follows the game's name in the game picker's tooltip. */
  version?: string;
}

export interface GameUi {
  id: GameId;
  /** In nav order; the first is shown when switching to the game. */
  pages: Page[];
  useLoaded: () => { ready: boolean; error: string | null };
  load: () => Promise<void>;
  loadingText: string;
  useSidebar: () => SidebarParts;
  /** Shown with the pages once the game is loaded: dialog hosts, listeners and overlays. */
  Hosts?: ComponentType;
  keys?: (e: KeyboardEvent) => void;
  /** Asked before switching to another game; false stays. */
  canLeave?: () => Promise<boolean>;
  /** Why closing the app now needs a warning, if it does. */
  closeWarning?: () => Promise<string | null>;
  /** Takes the links waiting for this game. */
  takeLinks?: () => Promise<void>;
  /** Reloads the game's data, if it was loaded, after something else changed it. */
  reload?: () => Promise<void>;
}

export const GAMES: GameUi[] = [rimworld, valheim];

export function gameUi(id: GameId): GameUi {
  return GAMES.find((g) => g.id === id) ?? GAMES[0];
}

/** Makes `id` the active game, showing its first page. */
export function switchGame(id: GameId) {
  return useShell.getState().switchGame(id, gameUi(id).pages[0].id);
}

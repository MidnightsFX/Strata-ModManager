import type { ComponentType, ReactNode } from "react";
import type { GameId, Issue, ModRow, PackSource, ProfileSummary } from "../api";
import type { MenuItem } from "../components/ui";
import type { ModsStore } from "../mods/store";
import type { OpenDialog, Options } from "../pages/Profiles";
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
  /** Under the profile's name, e.g. "164 active · unsaved". */
  profileMeta: string;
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

/** What the Profiles page and the sidebar's profile switcher need from a game. */
export interface ProfilesUi {
  useProfiles: () => { profiles: ProfileSummary[]; current: string | null; canLaunch: boolean };
  /** The profile in use, outside React. */
  active: () => ProfileSummary | null;
  setProfiles: (list: ProfileSummary[]) => void;
  /** Makes `id` the profile in use and loads it, asking nothing. */
  switchTo: (id: string) => Promise<void>;
  /** Starts the game with the profile in use. */
  launch: () => Promise<void>;
  /** Under the Profiles page's title. */
  blurb: string;
  /** What a profile's mod count counts, e.g. "mods". */
  unit: string;
  namePlaceholder: string;
  /** What a new profile can start from besides a copy of another, sent as `options.start`. */
  starts: { value: string; label: string }[];
  /** Follows "A copy of <name>" among those choices. */
  copyNote?: string;
  /** Shown while a new profile that copies nothing is made. */
  creating: string;
  /** The game's own fields in the new-profile dialog, and their first values. */
  newOptions?: { defaults: Options; Component: ComponentType<{ options: Options; setOptions: (o: Options) => void }> };
  chips?: (p: ProfileSummary) => ReactNode;
  /** The game's own items in a profile's menu. */
  menu?: (p: ProfileSummary, open: OpenDialog) => MenuItem[];
  /** What deleting the profile does, for the confirmation. */
  deleteText: (p: ProfileSummary) => string;
  Import: ComponentType<{ onClose: () => void }>;
  LaunchOptions: ComponentType<{ profileId: string; onClose: () => void }>;
}

/** What the modpack pages, bars and dialogs need from a game. */
export interface ModpacksUi {
  /** The Mod Host community the game's modpacks are in. */
  community: string;
  /** After a modpack changed a profile: reloads the profile list, and the profile if it is in use. */
  changed: (profile: string) => Promise<void>;
  /** Adds the custom mod sources a modpack's mods come from; false when they were not added. */
  addSources: (sources: PackSource[]) => Promise<boolean>;
  /** Opens a Nexus Mods file's page, for a modpack mod that has to be downloaded there. */
  openNexus: (modId: number, fileId: number) => Promise<void>;
}

/** What the Mods page needs from a game whose mods are turned on and off, in no order. */
export interface ModsUi {
  store: ModsStore;
  /** A mod source's name, for a mod's details. */
  sourceName: (source: string) => string;
  /** A mod source's short label, for the list. */
  sourceShort: (source: string) => string;
  /** Installs the mod loader into the profile in use. */
  installLoader?: () => Promise<void>;
  /** Whether a dependency names the mod loader, which is no mod of the list. */
  isLoader?: (key: string) => boolean;
  /** The game's own buttons in the toolbar, before Get mods. */
  Toolbar?: ComponentType;
  /** Under the toolbar. */
  Banners?: ComponentType;
  /** The game's own items in a mod's menu. */
  menu?: (m: ModRow) => MenuItem[];
  /** A button for an issue that needs the game to fix it. */
  fix?: (i: Issue) => { label: string; run: () => void } | null;
  /** Among a mod's actions in its details. */
  Actions?: ComponentType<{ mod: ModRow }>;
  /** An installed mod's README or changelog as safe HTML. */
  readme?: (profile: string, key: string, doc: "readme" | "changelog") => Promise<string | null>;
}

export interface ConfigUi {
  /** The settings folder inside a profile, with a trailing "/": a modpack names its files from the profile. */
  packDir: string;
}

export interface GameUi {
  id: GameId;
  /** In nav order; the first is shown when switching to the game. */
  pages: Page[];
  useLoaded: () => { ready: boolean; error: string | null };
  load: () => Promise<void>;
  loadingText: string;
  useSidebar: () => SidebarParts;
  profiles: ProfilesUi;
  mods?: ModsUi;
  modpacks?: ModpacksUi;
  config?: ConfigUi;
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

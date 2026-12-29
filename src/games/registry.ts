import type { ComponentType, ReactNode } from "react";
import type { GameId, Issue, ModRef, ModRow, PackSource, ProfileSummary, ServerOptions, SharedSource, ShareRequest, SteamCmdInfo } from "../api";
import type { MenuItem } from "../components/ui";
import type { ModsStore } from "../mods/store";
import type { ListEntry, ListName, OrderedStore } from "../mods/ordered";
import type { WorkshopStore } from "../mods/workshop";
import type { RowLook } from "../mods/OrderedList";
import type { Options } from "../pages/Profiles";
import type { Compat } from "../pages/RemoteBrowse";
import type { Fitting } from "../bindings/Fitting";
import { useShell } from "../shell/store";
import type { Summary } from "../shell/summary";
import { conan } from "./conan";
import { grounded2 } from "./grounded2";
import { hades2 } from "./hades2";
import { minecraft } from "./minecraft";
import { rimworld } from "./rimworld";
import { skyrim, skyrimse } from "./skyrim";
import { valheim } from "./valheim";
import { vrising } from "./vrising";

export interface Page {
  id: string;
  label: string;
  icon: ReactNode;
  Component: ComponentType;
  /** Shown only while this source is on. */
  source?: SharedSource;
  /** What its badge counts, when the game's problems are on more than its Mods page. */
  useBadge?: () => Summary | null;
}

/** What the sidebar shows of the active game. */
export interface SidebarParts {
  /** Under the profile's name, e.g. "164 active · unsaved". */
  profileMeta: string;
  launch: { label: string; title: string; disabled: boolean; run: () => void };
  /** Beside Launch: a single item is a button of its own, more make a menu. */
  launchMore: MenuItem[];
  footNote: string;
  /** Dialogs the sidebar opened. */
  dialogs?: ReactNode;
  /** Under the game's name at the top of the sidebar. */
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
  /** The game's own fields in the new-profile dialog and their first values; `start` is the choice under "Start with". */
  newOptions?: { defaults: Options; Component: ComponentType<{ options: Options; setOptions: (o: Options) => void; start: string }> };
  chips?: (p: ProfileSummary) => ReactNode;
  /** The game's own items in a profile's menu. */
  menu?: (p: ProfileSummary) => MenuItem[];
  /** What deleting the profile does, for the confirmation. */
  deleteText: (p: ProfileSummary) => string;
  /** The game's own ways to import a profile, each a tab of the import dialog. It draws the whole dialog, with `tabs` at the top of its body. */
  imports?: { label: string; Component: ComponentType<{ tabs: ReactNode; onClose: () => void }> }[];
  /** Codes of another kind that the import dialog takes beside Strata's, and the dialog that makes one; `run` is false when the import failed. */
  otherCodes?: { what: string; about: string; is: (code: string) => boolean; run: (code: string, name: string) => Promise<boolean>; Make?: ComponentType<MakeCodeProps> };
  LaunchOptions?: ComponentType<{ profileId: string; onClose: () => void }>;
}

/** What the share dialog hands to the one that makes another kind of code; `note` is its warning about the chosen files. */
export interface MakeCodeProps {
  name: string;
  request: ShareRequest;
  note: ReactNode;
  onBack: () => void;
  onClose: () => void;
}

/** What the modpack pages, bars and dialogs need from a game. */
export interface ModpacksUi {
  /** The Mod Host community the game's modpacks are in. */
  community: string;
  /** What the profile in use holds, as saved: a change to it may be something to publish. */
  useContent: () => unknown;
  /** Where else modpacks for the game can be found, for the Modpacks page. */
  elsewhere?: string;
  /** After a modpack changed a profile: reloads the profile list, and the profile if it is in use. */
  changed: (profile: string) => Promise<void>;
  /** Adds the custom mod sources a modpack's mods come from; false when they were not added. */
  addSources: (sources: PackSource[]) => Promise<boolean>;
  /** What the files a modpack carries for the profile itself are, by path. */
  fileNames?: Record<string, string>;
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
  /** After "All mods". */
  filters?: ModFilter[];
  /** The game's own items in a mod's menu. */
  menu?: (m: ModRow) => MenuItem[];
  /** A button for an issue that needs the game to fix it. */
  fix?: (i: Issue) => { label: string; run: () => void } | null;
  /** Among a mod's actions in its details. */
  Actions?: ComponentType<{ mod: ModRow }>;
  /** An installed mod's README or changelog as safe HTML. */
  readme?: (profile: string, key: string, doc: "readme" | "changelog") => Promise<string | null>;
}

export interface ModFilter {
  value: string;
  label: string;
  /** `m` is missing for a list entry that is not installed. */
  test: (m: ModRow | undefined, issues: Issue[] | undefined) => boolean;
}

/** What the Mods page needs from a game whose profile is an ordered list of mods. */
export interface OrderedModsUi {
  store: OrderedStore;
  /** What the list holds, when it is not mods. */
  noun?: { one: string; many: string };
  /** Between "All mods" and "With problems". */
  filters: ModFilter[];
  /** More text a search finds a mod by, such as its Workshop id. */
  searchText?: (m: ModRow) => string;
  save: () => Promise<boolean>;
  rescan: (quiet?: boolean) => Promise<void>;
  /** For a game whose load order sorts: the button's tooltip, and the other ways to sort once. */
  sort?: { title: string; methods: { value: string; label: string }[] };
  useLook?: () => RowLook;
  /** Under the toolbar. */
  Banners?: ComponentType;
  /** The selected mod. */
  Details: ComponentType;
  /** The game's own items in the menu of the mods `ids`. */
  menu?: (ids: string[], list: ListName) => MenuItem[];
  /** Buttons in the problem list's head. */
  IssuesBar?: ComponentType;
  /** A button for one problem. */
  IssueActions?: ComponentType<{ issue: Issue }>;
}

/** What Browse's Workshop tab and the Mods page's updates need from a game whose mods come from the Steam Workshop. */
export interface WorkshopUi {
  store: WorkshopStore;
  /** The Workshop item an entry of the profile's list is, when it is one. */
  entryItem: (e: ListEntry) => string | null;
  /** Said once a mod is switched on from the Workshop tab. */
  activated?: string;
}

/** What the Server page needs from a game with a dedicated server. */
export interface ServerUi {
  /** Such as "Valheim Dedicated Server". */
  name: string;
  /** The form of a profile's server options. */
  Options: ComponentType<{ options: ServerOptions; set: (patch: ServerOptions) => void }>;
  /** Beside Stop while the server runs, given the profile it runs with. */
  Running?: ComponentType<{ busy: boolean; profile: string }>;
}

export interface ConfigUi {
  /** The settings folder inside a profile, with a trailing "/": a modpack names its files from the profile.
   * Not set when the page's files are outside the profile, so that no modpack has them. */
  packDir?: string;
}

/** The game's part of the Settings page, which edits a draft of its settings. */
export interface SettingsUi<S extends { disabledSources: string[] }> {
  useSaved: () => S | null;
  /** False when it was not saved. */
  save: (draft: S, saved: S) => Promise<boolean>;
  Sections: ComponentType<{ draft: S; set: (s: S) => void }>;
  /** The game's own sources in the Mod sources section, with `shared`, the rows of the sources
   * any game can have, placed among them. */
  Sources?: ComponentType<{ draft: S; set: (s: S) => void; shared: ReactNode }>;
  /** What SteamCMD does for the game, if it uses it. */
  steamcmd?: { purpose: string; onChange?: (info: SteamCmdInfo, programChanged: boolean) => void };
}

/** A tab of the Browse page: one place mods come from. */
export interface BrowseTab {
  id: string;
  label: ReactNode;
  title?: string;
  /** Shown only while this source is on. */
  source?: SharedSource;
  /** Its toolbar and list, under the tabs. */
  Panel: ComponentType<{ tab: string }>;
}

export interface BrowseUi {
  /** The game's own tabs, such as its package indexes. */
  useTabs: () => BrowseTab[];
  /** Installs a CurseForge or Modrinth project into the profile in use, the version `file` names or
   * else the newest that fits; without it they are only browsed. */
  install?: (file: ModRef, name: string) => Promise<void>;
  /** What CurseForge and Modrinth searches keep to. */
  useCompat?: () => Compat | null;
  /** The only kinds of content (CurseForge class ids) offered, in this order, when the game installs no others. */
  curseforgeKinds?: string[];
  /** A CurseForge or Modrinth project's versions that fit the profile, listed while `useCompat`'s filter is on. */
  versions?: (project: ModRef) => Promise<Fitting>;
}

export interface GameUi {
  id: GameId;
  /** The game's own icon, taken from its executable, for the game strip. */
  logo: string;
  /** What Strata does for the game, in a line, for the welcome setup. */
  about: string;
  /** In nav order; the first is shown the first time the game is. */
  pages: Page[];
  useLoaded: () => { ready: boolean; error: string | null };
  load: () => Promise<void>;
  loadingText: string;
  useSidebar: () => SidebarParts;
  /** The profile in use's problems and updates, for the badges; null until the game has loaded. */
  useSummary: () => Summary | null;
  profiles: ProfilesUi;
  mods?: ModsUi;
  ordered?: OrderedModsUi;
  workshop?: WorkshopUi;
  modpacks?: ModpacksUi;
  config?: ConfigUi;
  server?: ServerUi;
  /** Each game has its own settings type. */
  settings: SettingsUi<any>;
  browse?: BrowseUi;
  /** Shown with the pages once the game is loaded: dialog hosts, listeners and overlays. */
  Hosts?: ComponentType;
  keys?: (e: KeyboardEvent) => void;
  /** Asked before switching to another game; false stays. */
  canLeave?: () => Promise<boolean>;
  /** Why closing the app now needs a warning, if it does. */
  closeWarning?: () => Promise<string | null>;
  /** Opens the game's add-source and nxm:// links; the shell opens modpack links itself. */
  handleLinks?: (links: string[]) => Promise<void>;
  /** Reloads the game's data, if it was loaded, after something else changed it. */
  reload?: () => Promise<void>;
}

export const GAMES: GameUi[] = [rimworld, valheim, conan, minecraft, skyrimse, skyrim, grounded2, vrising, hades2];

export function gameUi(id: GameId): GameUi {
  return GAMES.find((g) => g.id === id) ?? GAMES[0];
}

/** What closing the app now would lose or leave running, in any game. */
export async function closeWarnings(): Promise<string[]> {
  const unsaved = useShell.getState().unsaved;
  const warnings = unsaved ? [`Your changes to ${unsaved.what} are not saved.`] : [];
  for (const g of GAMES) {
    const w = await g.closeWarning?.();
    if (w) warnings.push(w);
  }
  return warnings;
}

/** The sources the game shown uses that its saved settings leave on. */
export function useSourcesOn(): SharedSource[] {
  const game = useShell((s) => s.game);
  const used = useShell((s) => s.games.find((g) => g.id === s.game)?.sources);
  const off = gameUi(game).settings.useSaved()?.disabledSources;
  return (used ?? []).filter((id) => !off?.includes(id));
}

/** The game's pages, without those of sources turned off. */
export function usePages(ui: GameUi): Page[] {
  const on = useSourcesOn();
  return ui.pages.filter((p) => !p.source || on.includes(p.source));
}

/** The page the game shows: the one asked for, or its first when that is not among `pages`. */
export function pageOf(pages: Page[], view: string): Page | undefined {
  return pages.find((p) => p.id === view) ?? pages[0];
}

/** Makes `id` the active game, on the page it showed last, once the page and the game shown can be left. */
export async function switchGame(id: GameId) {
  const shell = useShell.getState();
  if (id === shell.game || !(await shell.leavePage())) return;
  const leave = gameUi(shell.game).canLeave;
  if (leave && !(await leave())) return;
  await shell.switchGame(id, pageOf(gameUi(id).pages, shell.views[id] ?? "")!.id);
}

// Typed wrappers around the Rust commands. Field names mirror the Rust structs (camelCase).

import { invoke } from "@tauri-apps/api/core";

export type GameId = "rimworld" | "valheim";

export interface GameInfo {
  id: GameId;
  name: string;
  installed: boolean;
  dir?: string | null;
}

export interface AppInfo {
  active: GameId;
  games: GameInfo[];
  version: string;
}

/** A Gale or r2modman profile that can be imported. */
export interface ImportCandidate {
  game: GameId;
  gameName: string;
  manager: string;
  name: string;
  path: string;
  plugins: number;
  size: number;
  /** Made by ValheimAutoTest for test runs. */
  test: boolean;
}

export interface GameImport {
  game: GameId;
  imported: { id: string; name: string; managed: number }[];
  /** [name, why] */
  failed: [string, string][];
  replacedStarter: boolean;
}

export type ModSource = "core" | "dlc" | "local" | "workshop" | "steamCmd";

export interface Dependency {
  id: string;
  name?: string | null;
  workshopId?: string | null;
  url?: string | null;
  alternatives?: string[];
}

export interface ModInfo {
  id: string;
  packageId: string;
  name: string;
  authors: string[];
  description: string;
  url?: string | null;
  modVersion?: string | null;
  supportedVersions: string[];
  supportsCurrent: boolean;
  source: ModSource;
  path: string;
  folder: string;
  workshopId?: string | null;
  preview?: string | null;
  icon?: string | null;
  dependencies: Dependency[];
  loadAfter: string[];
  loadBefore: string[];
  incompatibleWith: string[];
  timeUpdated?: number | null;
  size?: number | null;
  problem?: string | null;
}

export interface ScanResult {
  mods: ModInfo[];
  problems: { path: string; message: string }[];
  millis: number;
}

export interface ProfileEntry {
  id: string;
  workshopId?: string | null;
  name?: string | null;
}

export interface Profile {
  id: string;
  name: string;
  mods: ProfileEntry[];
  isolated: boolean;
  launchArgs: string;
  notes: string;
  created: number;
  modified: number;
  lastLaunched?: number | null;
}

export interface ProfileSummary {
  id: string;
  name: string;
  modCount: number;
  isolated: boolean;
  modified: number;
  lastLaunched?: number | null;
}

export interface GameEnv {
  steamRoot?: string | null;
  gameDir?: string | null;
  workshopDir?: string | null;
  configDir?: string | null;
  versionFull?: string | null;
  version: string;
  exe?: string | null;
  problems: string[];
}

export type SortMethod = "alphabetical" | "keepOrder";

export interface Settings {
  gameDir?: string | null;
  workshopDir?: string | null;
  configDir?: string | null;
  steamcmdPath?: string | null;
  activeProfile?: string | null;
  sortMethod: SortMethod;
  useCommunityRules: boolean;
  launchArgs: string;
  applyOnSave: boolean;
  /** Lowercase package id → the game version its "not marked for this version" warning was dismissed for. */
  versionWarningsDismissed: Record<string, string>;
}

export interface RulesInfo {
  communityCount: number;
  communityTimestamp: number;
  communityFromDownload: boolean;
  userCount: number;
  useCommunity: boolean;
}

export interface Rule {
  loadAfter: string[];
  loadBefore: string[];
  incompatibleWith: string[];
  loadTop: boolean;
  loadBottom: boolean;
}

export type Severity = "info" | "warning" | "error";
export type IssueKind =
  | "notInstalled"
  | "missingDependency"
  | "incompatible"
  | "loadOrder"
  | "wrongVersion"
  | "duplicate"
  | "unusable";
export type RuleSource = "community" | "dependency" | "about" | "user" | "builtin";

export interface Issue {
  severity: Severity;
  kind: IssueKind;
  modId: string;
  otherId?: string | null;
  installed: boolean;
  workshopId?: string | null;
  source?: RuleSource | null;
  message: string;
}

export interface IgnoredRule {
  before: string;
  after: string;
  source: RuleSource;
  cycle: string[];
}

export interface SortResult {
  order: string[];
  moved: number;
  ignored: IgnoredRule[];
}

export interface WorkshopItem {
  id: string;
  found: boolean;
  title: string;
  previewUrl?: string | null;
  timeUpdated?: number | null;
  timeCreated?: number | null;
  fileSize?: number | null;
  subscriptions?: number | null;
  favorited?: number | null;
  appId?: number | null;
  tags: string[];
  description: string;
}

export interface SteamCmdInfo {
  path: string;
  installed: boolean;
}

export interface DownloadOutcome {
  id: string;
  ok: boolean;
  message: string;
}

export interface SteamOutcome {
  id: string;
  ok: boolean;
  installed: boolean;
  message: string;
}

export interface SubscribedItem {
  id: string;
  installed: boolean;
  needsUpdate: boolean;
  downloading: boolean;
}

/** Progress from the Steam worker, relayed as `steam-progress` events. */
export type SteamEvent =
  | { event: "ready" | "done" }
  | { event: "error"; message: string }
  | { event: "result"; id: string; ok: boolean; message: string }
  | { event: "progress"; id: string; downloaded: number; total: number }
  | { event: "installed"; id: string; folder: string }
  | { event: "pending"; id: string }
  | { event: "item"; id: string; installed: boolean; needsUpdate: boolean; downloading: boolean };

export interface InitData {
  env: GameEnv;
  settings: Settings;
  scan: ScanResult;
  profiles: ProfileSummary[];
  profile: Profile;
  rules: RulesInfo;
  gameList?: string[] | null;
  steamcmd: SteamCmdInfo;
}

export interface ProfileChange {
  profile: Profile;
  profiles: ProfileSummary[];
  appliedTo?: string | null;
}

export interface SaveSummary {
  path: string;
  /** The file name without `.rws`; the game names saves after the colony. */
  name: string;
  /** The isolated profile whose folder holds the save; none for the game's own folder. */
  profileId?: string | null;
  size: number;
  modified?: number | null;
  gameVersion?: string | null;
  modCount: number;
  scenario?: string | null;
  storyteller?: string | null;
  difficulty?: string | null;
  days?: number | null;
  playSeconds?: number | null;
  /** A screenshot taken by the RimSaves mod. */
  preview?: string | null;
  problem?: string | null;
}

export interface SaveList {
  saves: SaveSummary[];
  folders: { profileId?: string | null; path: string }[];
}

export interface SaveDetails {
  save: SaveSummary;
  /** The save's mod list in load order, matched to the mods installed now. */
  mods: ProfileEntry[];
}

export interface CreateProfileRequest {
  name: string;
  /** "base", "game" or a profile id to copy. Ignored when `save` is set. */
  from: string;
  isolated: boolean;
  copySettings: boolean;
  /** A save whose mod list the profile starts with. */
  save?: string;
  /** Copy that save into the new isolated profile. */
  copySave?: boolean;
}

export const api = {
  appInfo: () => invoke<AppInfo>("app_info"),
  setActiveGame: (game: GameId) => invoke<void>("set_active_game", { game }),
  takePendingLinks: () => invoke<string[]>("take_pending_links"),
  importCandidates: (newOnly: boolean) => invoke<ImportCandidate[]>("app_import_candidates", { newOnly }),
  importProfiles: (items: { game: GameId; path: string; name: string; manager: string }[], offered: string[]) =>
    invoke<GameImport[]>("app_import_profiles", { items, offered }),
  importNever: () => invoke<void>("app_import_never"),
  init: () => invoke<InitData>("init"),
  rescan: () => invoke<ScanResult>("rescan"),
  readGameList: () => invoke<string[] | null>("read_game_list"),
  checkOrder: (ids: string[]) => invoke<Issue[]>("check_order", { ids }),
  dismissVersionWarning: (ids: string[], dismiss: boolean) => invoke<Settings>("dismiss_version_warning", { ids, dismiss }),
  autoSort: (ids: string[], method?: SortMethod) => invoke<SortResult>("auto_sort", { ids, method }),
  rulesInfo: () => invoke<RulesInfo>("rules_info"),
  updateCommunityRules: () => invoke<RulesInfo>("update_community_rules"),
  getUserRule: (id: string) => invoke<Rule>("get_user_rule", { id }),
  setUserRule: (id: string, rule: Rule) => invoke<RulesInfo>("set_user_rule", { id, rule }),
  getProfile: (id: string) => invoke<Profile>("get_profile", { id }),
  saveProfile: (profile: Profile) => invoke<ProfileChange>("save_profile", { profile }),
  applyProfile: (id: string) => invoke<string>("apply_profile", { id }),
  launchGame: (id: string) => invoke<string>("launch_game", { id }),
  createProfile: (req: CreateProfileRequest) => invoke<ProfileChange>("create_profile", { req }),
  renameProfile: (id: string, name: string) => invoke<ProfileChange>("rename_profile", { id, name }),
  deleteProfile: (id: string) => invoke<ProfileSummary[]>("delete_profile", { id }),
  setActiveProfile: (id: string) => invoke<ProfileChange>("set_active_profile", { id }),
  exportProfileCode: (id: string) => invoke<string>("export_profile_code", { id }),
  exportProfileFile: (id: string, path: string) => invoke<void>("export_profile_file", { id, path }),
  importProfile: (req: { kind: "code" | "file" | "collection"; value: string; name?: string; isolated: boolean }) =>
    invoke<ProfileChange>("import_profile", { req }),
  openProfileFolder: (id: string) => invoke<void>("open_profile_folder", { id }),
  setProfileLaunchArgs: (id: string, args: string) => invoke<Profile>("set_profile_launch_args", { id, args }),
  listSaves: () => invoke<SaveList>("list_saves"),
  readSave: (path: string) => invoke<SaveDetails>("read_save", { path }),
  saveSettings: (settings: Settings) => invoke<void>("save_settings", { settings }),
  detectPaths: () => invoke<GameEnv>("detect_paths"),
  workshopDetails: (ids: string[], refresh = false) => invoke<WorkshopItem[]>("workshop_details", { ids, refresh }),
  workshopShow: (x: number, y: number, width: number, height: number, url?: string) =>
    invoke<void>("workshop_show", { game: "rimworld", x, y, width, height, url }),
  workshopHide: () => invoke<void>("workshop_hide"),
  workshopNavigate: (url: string) => invoke<void>("workshop_navigate", { url }),
  workshopHistory: (action: "back" | "forward" | "reload") => invoke<void>("workshop_history", { action }),
  openInSteam: (workshopId: string) => invoke<void>("open_in_steam", { workshopId }),
  openUrl: (url: string) => invoke<void>("open_url", { url }),
  openFolder: (path: string) => invoke<void>("open_folder", { path }),
  steamcmdSetup: () => invoke<SteamCmdInfo>("steamcmd_setup"),
  steamcmdDownload: (ids: string[]) => invoke<DownloadOutcome[]>("steamcmd_download", { ids }),
  steamcmdInfo: () => invoke<SteamCmdInfo>("steamcmd_info"),
  steamStatus: () => invoke<SubscribedItem[]>("steam_status", { game: "rimworld" }),
  steamSubscribe: (ids: string[]) => invoke<SteamOutcome[]>("steam_subscribe", { game: "rimworld", ids }),
  steamUnsubscribe: (ids: string[]) => invoke<SteamOutcome[]>("steam_unsubscribe", { game: "rimworld", ids }),
  steamUpdate: (ids: string[]) => invoke<SteamOutcome[]>("steam_update", { game: "rimworld", ids }),
};

export const workshopUrl = (id: string) => `https://steamcommunity.com/sharedfiles/filedetails/?id=${id}`;

export function errorText(e: unknown): string {
  if (typeof e === "string") return e;
  if (e instanceof Error) return e.message;
  return JSON.stringify(e);
}

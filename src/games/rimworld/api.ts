// RimWorld's commands. The Steam commands every Workshop game shares are bound to RimWorld here.

import { invoke } from "@tauri-apps/api/core";
import { api, type SteamOutcome, type SubscribedItem } from "../../api";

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

export interface SteamCmdInfo {
  path: string;
  installed: boolean;
}

export interface DownloadOutcome {
  id: string;
  ok: boolean;
  message: string;
}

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

export const rw = {
  init: () => invoke<InitData>("rimworld_init"),
  rescan: () => invoke<ScanResult>("rimworld_rescan"),
  readGameList: () => invoke<string[] | null>("rimworld_read_game_list"),
  checkOrder: (ids: string[]) => invoke<Issue[]>("rimworld_check_order", { ids }),
  dismissVersionWarning: (ids: string[], dismiss: boolean) => invoke<Settings>("rimworld_dismiss_version_warning", { ids, dismiss }),
  autoSort: (ids: string[], method?: SortMethod) => invoke<SortResult>("rimworld_auto_sort", { ids, method }),
  rulesInfo: () => invoke<RulesInfo>("rimworld_rules_info"),
  updateCommunityRules: () => invoke<RulesInfo>("rimworld_update_community_rules"),
  getUserRule: (id: string) => invoke<Rule>("rimworld_get_user_rule", { id }),
  setUserRule: (id: string, rule: Rule) => invoke<RulesInfo>("rimworld_set_user_rule", { id, rule }),
  getProfile: (id: string) => invoke<Profile>("rimworld_get_profile", { id }),
  saveProfile: (profile: Profile) => invoke<ProfileChange>("rimworld_save_profile", { profile }),
  applyProfile: (id: string) => invoke<string>("rimworld_apply_profile", { id }),
  launchGame: (id: string) => invoke<string>("rimworld_launch_game", { id }),
  createProfile: (req: CreateProfileRequest) => invoke<ProfileChange>("rimworld_create_profile", { req }),
  renameProfile: (id: string, name: string) => invoke<ProfileChange>("rimworld_rename_profile", { id, name }),
  deleteProfile: (id: string) => invoke<ProfileSummary[]>("rimworld_delete_profile", { id }),
  setActiveProfile: (id: string) => invoke<ProfileChange>("rimworld_set_active_profile", { id }),
  exportProfileCode: (id: string) => invoke<string>("rimworld_export_profile_code", { id }),
  exportProfileFile: (id: string, path: string) => invoke<void>("rimworld_export_profile_file", { id, path }),
  importProfile: (req: { kind: "code" | "file" | "collection"; value: string; name?: string; isolated: boolean }) =>
    invoke<ProfileChange>("rimworld_import_profile", { req }),
  openProfileFolder: (id: string) => invoke<void>("rimworld_open_profile_folder", { id }),
  setProfileLaunchArgs: (id: string, args: string) => invoke<Profile>("rimworld_set_profile_launch_args", { id, args }),
  listSaves: () => invoke<SaveList>("rimworld_list_saves"),
  readSave: (path: string) => invoke<SaveDetails>("rimworld_read_save", { path }),
  saveSettings: (settings: Settings) => invoke<void>("rimworld_save_settings", { settings }),
  detectPaths: () => invoke<GameEnv>("rimworld_detect_paths"),
  steamcmdSetup: () => invoke<SteamCmdInfo>("rimworld_steamcmd_setup"),
  steamcmdDownload: (ids: string[]) => invoke<DownloadOutcome[]>("rimworld_steamcmd_download", { ids }),
  steamcmdInfo: () => invoke<SteamCmdInfo>("rimworld_steamcmd_info"),
  workshopShow: (x: number, y: number, width: number, height: number, url?: string) => api.workshopShow("rimworld", x, y, width, height, url),
  steamStatus: (): Promise<SubscribedItem[]> => api.steamStatus("rimworld"),
  steamSubscribe: (ids: string[]): Promise<SteamOutcome[]> => api.steamSubscribe("rimworld", ids),
  steamUnsubscribe: (ids: string[]): Promise<SteamOutcome[]> => api.steamUnsubscribe("rimworld", ids),
  steamUpdate: (ids: string[]): Promise<SteamOutcome[]> => api.steamUpdate("rimworld", ids),
};

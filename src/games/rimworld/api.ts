// RimWorld's commands. The Steam commands every Workshop game shares are bound to RimWorld here.

import { invoke } from "@tauri-apps/api/core";
import { api, type ProfileSummary, type SteamCmdInfo, type SteamOutcome, type SubscribedItem } from "../../api";
import type { Dependency } from "../../bindings/Dependency";
import type { Issue } from "../../bindings/Issue";
import type { IssueKind } from "../../bindings/IssueKind";
import type { ModRef } from "../../bindings/ModRef";
import type { ModRow } from "../../bindings/ModRow";
import type { RuleSource } from "../../bindings/RuleSource";
import type { Severity } from "../../bindings/Severity";

export type { Dependency, Issue, IssueKind, ModRef, ModRow, RuleSource, Severity };

/** Where a mod's files come from, for its icon and label. */
export type ModSource = "core" | "dlc" | "local" | "workshop" | "steamCmd";

export function sourceOf(m: ModRow): ModSource {
  switch (m.installedBy) {
    case "game":
      return m.key === "ludeon.rimworld" ? "core" : "dlc";
    case "steam":
      return "workshop";
    case "strata":
      return "steamCmd";
    default:
      return "local";
  }
}

/** The Workshop item a mod, dependency or issue can be fetched as. */
export function workshopId(x: { fetch: ModRef | null }): string | null {
  return x.fetch?.source === "workshop" ? x.fetch.id : null;
}

export const isOfficial = (m: ModRow) => m.installedBy === "game";

export interface ScanResult {
  mods: ModRow[];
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
  exportProfileCode: (id: string) => invoke<string>("rimworld_export_profile_code", { id }),
  exportProfileFile: (id: string, path: string) => invoke<void>("rimworld_export_profile_file", { id, path }),
  importProfile: (req: { kind: "code" | "file" | "collection"; value: string; name?: string; isolated: boolean }) =>
    invoke<ProfileChange>("rimworld_import_profile", { req }),
  setProfileLaunchArgs: (id: string, args: string) => invoke<Profile>("rimworld_set_profile_launch_args", { id, args }),
  listSaves: () => invoke<SaveList>("rimworld_list_saves"),
  readSave: (path: string) => invoke<SaveDetails>("rimworld_read_save", { path }),
  saveSettings: (settings: Settings) => invoke<void>("rimworld_save_settings", { settings }),
  detectPaths: () => invoke<GameEnv>("rimworld_detect_paths"),
  steamcmdDownload: (ids: string[]) => invoke<DownloadOutcome[]>("rimworld_steamcmd_download", { ids }),
  workshopShow: (x: number, y: number, width: number, height: number, url?: string) => api.workshopShow("rimworld", x, y, width, height, url),
  steamStatus: (): Promise<SubscribedItem[]> => api.steamStatus("rimworld"),
  steamSubscribe: (ids: string[]): Promise<SteamOutcome[]> => api.steamSubscribe("rimworld", ids),
  steamUnsubscribe: (ids: string[]): Promise<SteamOutcome[]> => api.steamUnsubscribe("rimworld", ids),
  steamUpdate: (ids: string[]): Promise<SteamOutcome[]> => api.steamUpdate("rimworld", ids),
};

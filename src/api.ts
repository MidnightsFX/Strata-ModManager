// Typed wrappers around the Rust commands. Field names mirror the Rust structs (camelCase).

import { invoke } from "@tauri-apps/api/core";
import type { AppUpdate } from "./bindings/AppUpdate";
import type { AuthorStatus } from "./bindings/AuthorStatus";
import type { FileChange } from "./bindings/FileChange";
import type { FileEdit } from "./bindings/FileEdit";
import type { ModChange } from "./bindings/ModChange";
import type { ModEdit } from "./bindings/ModEdit";
import type { CodeFile } from "./bindings/CodeFile";
import type { CodeFound } from "./bindings/CodeFound";
import type { CodeFrom } from "./bindings/CodeFrom";
import type { CodePreview } from "./bindings/CodePreview";
import type { ShareOptions } from "./bindings/ShareOptions";
import type { ShareRequest } from "./bindings/ShareRequest";
import type { Origin } from "./bindings/Origin";
import type { Pending } from "./bindings/Pending";
import type { PackApplied } from "./bindings/PackApplied";
import type { PackContents } from "./bindings/PackContents";
import type { PackMakeup } from "./bindings/PackMakeup";
import type { PackLinkInfo } from "./bindings/PackLinkInfo";
import type { PackListing } from "./bindings/PackListing";
import type { PackPlan } from "./bindings/PackPlan";
import type { PackServer } from "./bindings/PackServer";
import type { PackSource } from "./bindings/PackSource";
import type { PackStatus } from "./bindings/PackStatus";
import type { PackSummary } from "./bindings/PackSummary";
import type { PublishRequest } from "./bindings/PublishRequest";
import type { PushOutcome } from "./bindings/PushOutcome";
import type { SettingChange } from "./bindings/SettingChange";
import type { SettingEntry } from "./bindings/SettingEntry";
import type { SettingRef } from "./bindings/SettingRef";
import type { ConfigContent } from "./bindings/ConfigContent";
import type { CurseForgeClass } from "./bindings/CurseForgeClass";
import type { CurseForgePage } from "./bindings/CurseForgePage";
import type { CurseForgeQuery } from "./bindings/CurseForgeQuery";
import type { ModrinthPage } from "./bindings/ModrinthPage";
import type { ModrinthQuery } from "./bindings/ModrinthQuery";
import type { ConfigFile } from "./bindings/ConfigFile";
import type { ConfigList } from "./bindings/ConfigList";
import type { Dependency } from "./bindings/Dependency";
import type { Doc } from "./bindings/Doc";
import type { InstallProgress } from "./bindings/InstallProgress";
import type { InstallRequest } from "./bindings/InstallRequest";
import type { InstallResult } from "./bindings/InstallResult";
import type { Launched } from "./bindings/Launched";
import type { LogChunk } from "./bindings/LogChunk";
import type { LogSpot } from "./bindings/LogSpot";
import type { LogView } from "./bindings/LogView";
import type { LaunchRequest } from "./bindings/LaunchRequest";
import type { Issue } from "./bindings/Issue";
import type { LoaderInfo } from "./bindings/LoaderInfo";
import type { ModhostAccount } from "./bindings/ModhostAccount";
import type { ModLike } from "./bindings/ModLike";
import type { ModrinthStatus } from "./bindings/ModrinthStatus";
import type { ModhostServer } from "./bindings/ModhostServer";
import type { AppLink } from "./bindings/AppLink";
import type { ModRef } from "./bindings/ModRef";
import type { ModRow } from "./bindings/ModRow";
import type { NewProfile } from "./bindings/NewProfile";
import type { NexusStatus } from "./bindings/NexusStatus";
import type { Plan } from "./bindings/Plan";
import type { PlanItem } from "./bindings/PlanItem";
import type { ProfileCreated } from "./bindings/ProfileCreated";
import type { ProfileSummary } from "./bindings/ProfileSummary";
import type { Scan } from "./bindings/Scan";
import type { ServerStatus } from "./bindings/ServerStatus";
import type { SourceMod } from "./bindings/SourceMod";
import type { SourceUpdate } from "./bindings/SourceUpdate";
import type { SortResult } from "./bindings/SortResult";
import type { SourceVersion } from "./bindings/SourceVersion";
import type { SteamCmdInfo } from "./bindings/SteamCmdInfo";
import type { UpdateProgress } from "./bindings/UpdateProgress";

export type {
  AppUpdate,
  AuthorStatus,
  CodeFile,
  CodeFound,
  CodeFrom,
  CodePreview,
  ShareOptions,
  ShareRequest,
  FileChange,
  FileEdit,
  ModChange,
  ModEdit,
  Origin,
  PackApplied,
  Pending,
  PackContents,
  PackMakeup,
  PackLinkInfo,
  PackListing,
  PackPlan,
  PackServer,
  PackSource,
  PackStatus,
  PackSummary,
  PublishRequest,
  PushOutcome,
  SettingChange,
  SettingEntry,
  SettingRef,
  ConfigContent,
  ConfigFile,
  CurseForgeClass,
  CurseForgePage,
  CurseForgeQuery,
  ModLike,
  ModrinthPage,
  ModrinthQuery,
  ModrinthStatus,
  ConfigList,
  Dependency,
  Doc,
  InstallProgress,
  InstallRequest,
  InstallResult,
  Issue,
  Launched,
  LaunchRequest,
  LoaderInfo,
  LogChunk,
  LogSpot,
  LogView,
  ModhostAccount,
  ModhostServer,
  AppLink,
  ModRef,
  ModRow,
  NexusStatus,
  Plan,
  PlanItem,
  ProfileSummary,
  Scan,
  ServerStatus,
  SortResult,
  SourceMod,
  SourceUpdate,
  SourceVersion,
  SteamCmdInfo,
  UpdateProgress,
};

export type GameId = "rimworld" | "valheim" | "conan" | "minecraft" | "skyrim" | "skyrimse" | "grounded2" | "vrising" | "hades2";

/** The mod sources any game can have, by id. */
export type SharedSource = "workshop" | "nexus" | "curseforge" | "modrinth";

export interface GameInfo {
  id: GameId;
  name: string;
  installed: boolean;
  dir?: string | null;
  /** The ones it uses. */
  sources: SharedSource[];
  /** The Steam app whose Workshop holds its mods. */
  workshop?: number | null;
  /** Not turned off by the user: it has a button in the game strip. */
  enabled: boolean;
}

export interface AppInfo {
  active: GameId;
  games: GameInfo[];
  version: string;
  /** The app has not run before: the welcome setup shows. */
  onboarding: boolean;
  /** This copy can update itself from GitHub. */
  updates: boolean;
  cli: CliInfo;
}

export interface CliInfo {
  /** strata-cli beside this program, when it is there. */
  path: string | null;
  os: string;
  /** Running from an AppImage, whose folder lasts only while it runs. */
  appimage: boolean;
}

/** Another mod manager's profile that can be imported. */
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

export const api = {
  appInfo: () => invoke<AppInfo>("app_info"),
  setActiveGame: (game: GameId) => invoke<void>("set_active_game", { game }),
  /** Turns the games `disabled` off and the rest on. */
  setGames: (disabled: GameId[]) => invoke<void>("app_set_games", { disabled }),
  onboardingDone: () => invoke<void>("app_onboarding_done"),
  /** The links waiting for `game`, or with null the app's own. */
  takePendingLinks: (game: GameId | null) => invoke<AppLink[]>("take_pending_links", { game }),
  importCandidates: (newOnly: boolean) => invoke<ImportCandidate[]>("app_import_candidates", { newOnly }),
  importProfiles: (items: { game: GameId; path: string; name: string; manager: string }[], offered: string[]) =>
    invoke<GameImport[]>("app_import_profiles", { items, offered }),
  importNever: () => invoke<void>("app_import_never"),
  openUrl: (url: string) => invoke<void>("open_url", { url }),
  openFolder: (path: string) => invoke<void>("open_folder", { path }),
  /** A newer version on GitHub, if there is one. */
  updateCheck: () => invoke<AppUpdate | null>("app_update_check"),
  /** Installs what `updateCheck` found and restarts; sends `app-update-progress` events while it downloads. */
  updateInstall: () => invoke<void>("app_update_install"),
  profiles: (game: GameId) => invoke<ProfileSummary[]>("profile_list", { game }),
  createProfile: (game: GameId, req: NewProfile) => invoke<ProfileCreated>("profile_create", { game, req }),
  renameProfile: (game: GameId, id: string, name: string) => invoke<ProfileSummary[]>("profile_rename", { game, id, name }),
  deleteProfile: (game: GameId, id: string) => invoke<ProfileSummary[]>("profile_delete", { game, id }),
  /** Returns where the profile's mod list was written for the game, if it was. */
  switchProfile: (game: GameId, id: string) => invoke<string | null>("profile_switch", { game, id }),
  openProfileFolder: (game: GameId, id: string) => invoke<void>("profile_open_folder", { game, id }),
  modsScan: (game: GameId, profile: string) => invoke<Scan>("mods_scan", { game, profile }),
  modsSetEnabled: (game: GameId, profile: string, keys: string[], enabled: boolean) => invoke<Scan>("mods_set_enabled", { game, profile, keys, enabled }),
  modsRemove: (game: GameId, profile: string, keys: string[]) => invoke<Scan>("mods_remove", { game, profile, keys }),
  modsPlan: (game: GameId, profile: string, requests: InstallRequest[]) => invoke<Plan>("mods_plan", { game, profile, requests }),
  /** Updates for `keys`, or for every mod when it is null. */
  modsPlanUpdates: (game: GameId, profile: string, keys: string[] | null = null) => invoke<Plan>("mods_plan_updates", { game, profile, keys }),
  /** Sends `mods-progress` events while it downloads. */
  modsInstall: (game: GameId, profile: string, items: PlanItem[]) => invoke<InstallResult>("mods_install", { game, profile, items }),
  /** Installs a mod from a file the user downloaded. */
  modsInstallFile: (game: GameId, profile: string, fetch: ModRef, path: string) => invoke<InstallResult>("mods_install_file", { game, profile, fetch, path }),
  /** Changes when one of the profile's logs does. */
  logsStamp: (game: GameId, profile: string) => invoke<string>("logs_stamp", { game, profile }),
  logsView: (game: GameId, profile: string, path: string, line: number) => invoke<LogView>("logs_view", { game, profile, path, line }),
  /** Opens the log in the program the system opens such files with. */
  logsOpen: (game: GameId, profile: string, path: string) => invoke<void>("logs_open", { game, profile, path }),
  /** Hides a problem a log shows: with `ignore`, in every profile from now on; otherwise until the game runs again. */
  logsHide: (game: GameId, profile: string, path: string, message: string, ignore: boolean) => invoke<void>("logs_hide", { game, profile, path, message, ignore }),
  logsUnhide: (game: GameId, message: string) => invoke<void>("logs_unhide", { game, message }),
  packCheck: (game: GameId, profile: string) => invoke<PackStatus | null>("pack_check", { game, profile }),
  packApply: (game: GameId, profile: string, revision: string, choices: Record<string, boolean>) =>
    invoke<PackApplied>("pack_apply", { game, profile, revision, choices }),
  packSubscribe: (game: GameId, origin: Origin, name: string) => invoke<PackApplied>("pack_subscribe", { game, origin, name }),
  packLinkInfo: (game: GameId, link: string) => invoke<PackLinkInfo>("pack_link_info", { game, link }),
  packServers: (game: GameId) => invoke<PackServer[]>("pack_servers", { game }),
  packBrowse: (game: GameId, server: string, text: string, page: number) => invoke<PackListing>("pack_browse", { game, query: { server, text, page } }),
  packSummary: (origin: Origin) => invoke<PackSummary | null>("pack_summary", { origin }),
  packSetOptions: (game: GameId, profile: string, auto: boolean, mirror: boolean) => invoke<void>("pack_set_options", { game, profile, auto, mirror }),
  packUnlink: (game: GameId, profile: string) => invoke<void>("pack_unlink", { game, profile }),
  packContents: (game: GameId, profile: string) => invoke<PackContents>("pack_contents", { game, profile }),
  packMakeup: (game: GameId, profile: string) => invoke<PackMakeup | null>("pack_makeup", { game, profile }),
  packAuthorStatus: (game: GameId, profile: string) => invoke<AuthorStatus | null>("pack_author_status", { game, profile }),
  packPublish: (game: GameId, request: PublishRequest) => invoke<PushOutcome>("pack_publish", { game, request }),
  packPush: (game: GameId, profile: string, changelog: string, overwrite: boolean) => invoke<PushOutcome>("pack_push", { game, profile, changelog, overwrite }),
  packSetReadme: (game: GameId, profile: string, path: string) => invoke<void>("pack_set_readme", { game, profile, path }),
  packSetIcon: (game: GameId, profile: string, path: string) => invoke<void>("pack_set_icon", { game, profile, path }),
  packSetExclusions: (game: GameId, profile: string, excludeMods: string[], excludeFiles: string[], excludeSettings: SettingRef[]) =>
    invoke<void>("pack_set_exclusions", { game, profile, excludeMods, excludeFiles, excludeSettings }),
  packFollowInstead: (game: GameId, profile: string) => invoke<void>("pack_follow_instead", { game, profile }),
  /** What a profile could put in a code, and what of it starts left out. */
  codeOptions: (game: GameId, profile: string) => invoke<ShareOptions>("code_options", { game, profile }),
  codeMake: (game: GameId, request: ShareRequest) => invoke<string>("code_make", { game, request }),
  codeSave: (game: GameId, request: ShareRequest, path: string) => invoke<void>("code_save", { game, request, path }),
  /** What importing the shared profile would bring; writes nothing. */
  codeRead: (game: GameId, from: CodeFrom) => invoke<CodeFound>("code_read", { game, from }),
  codeImport: (game: GameId, from: CodeFrom, name: string) => invoke<PackApplied>("code_import", { game, from, name }),
  configFiles: (game: GameId, profile: string) => invoke<ConfigList>("config_files", { game, profile }),
  configRead: (game: GameId, profile: string, path: string) => invoke<ConfigContent>("config_read", { game, profile, path }),
  /** Saves `changes` (section, key, value), or the whole `text`. */
  configWrite: (game: GameId, profile: string, path: string, changes: [string, string, string][], text?: string | null) =>
    invoke<ConfigContent>("config_write", { game, profile, path, changes, text }),
  orderCheck: (game: GameId, keys: string[]) => invoke<Issue[]>("order_check", { game, keys }),
  /** Without `method`, the way the user chose in the game's settings. */
  orderSort: (game: GameId, keys: string[], method?: string) => invoke<SortResult>("order_sort", { game, keys, method }),
  serverStatus: (game: GameId) => invoke<ServerStatus>("server_status", { game }),
  serverCommand: (game: GameId, profile: string) => invoke<string>("server_command", { game, profile }),
  serverStart: (game: GameId, profile: string, replaceForeign: boolean) => invoke<ServerStatus>("server_start", { game, profile, replaceForeign }),
  /** Asks the server to save and quit, or with `force` kills it. */
  serverStop: (game: GameId, force: boolean) => invoke<ServerStatus>("server_stop", { game, force }),
  serverLog: (game: GameId, from: number) => invoke<LogChunk>("server_log", { game, from }),
  /** Installs or updates Strata's own copy; SteamCMD's output comes as `steamcmd-line` events. */
  serverInstall: (game: GameId) => invoke<ServerStatus>("server_install", { game }),
  serverOptions: (game: GameId, profile: string) => invoke<ServerOptions>("server_options", { game, profile }),
  /** Returns the options as saved. */
  serverSetOptions: (game: GameId, profile: string, options: ServerOptions) => invoke<ServerOptions>("server_set_options", { game, profile, options }),
  /** What `req` leaves out is off. */
  launch: (game: GameId, profile: string, req: Partial<LaunchRequest> = {}) => invoke<Launched>("launch", { game, profile, req }),
  sourceDetails: (game: GameId, fetch: ModRef) => invoke<SourceMod | null>("source_details", { game, fetch }),
  /** The mod's page on its source's site; the author's website may be somewhere else. */
  sourcePage: (game: GameId, fetch: ModRef) => invoke<string | null>("source_page", { game, fetch }),
  sourceLike: (game: GameId, fetch: ModRef) => invoke<ModLike>("source_like", { game, fetch }),
  /** Likes the mod on its source's site, or with `on` false takes it back; `version` is the installed one. */
  sourceSetLike: (game: GameId, fetch: ModRef, version: string | null, on: boolean) => invoke<ModLike>("source_set_like", { game, fetch, version, on }),
  /** A version's README or changelog as safe HTML. */
  sourceDocument: (game: GameId, fetch: ModRef, doc: Doc) => invoke<string | null>("source_document", { game, fetch, doc }),
  /** A description in the Workshop's BBCode, such as a RimWorld mod's, as safe HTML. */
  workshopDescriptionHtml: (text: string) => invoke<string>("workshop_description_html", { text }),
  sourceUpdates: (game: GameId, installed: ModRef[]) => invoke<SourceUpdate[]>("source_updates", { game, installed }),
  /** For each item, the file in the Downloads folder that is it, if there is one yet. */
  sourcePendingFind: (items: Pending[]) => invoke<(string | null)[]>("source_pending_find", { items }),
  curseforgeSearch: (game: GameId, query: Partial<CurseForgeQuery>) => invoke<CurseForgePage>("curseforge_search", { game, query }),
  curseforgeClasses: (game: GameId) => invoke<CurseForgeClass[]>("curseforge_classes", { game }),
  modrinthSearch: (game: GameId, query: Partial<ModrinthQuery>) => invoke<ModrinthPage>("modrinth_search", { game, query }),
  workshopDetails: (ids: string[], refresh = false) => invoke<WorkshopItem[]>("workshop_details", { ids, refresh }),
  workshopShow: (game: GameId, x: number, y: number, width: number, height: number, url?: string) =>
    invoke<void>("workshop_show", { game, x, y, width, height, url }),
  workshopHide: () => invoke<void>("workshop_hide"),
  workshopNavigate: (url: string) => invoke<void>("workshop_navigate", { url }),
  workshopHistory: (action: "back" | "forward" | "reload") => invoke<void>("workshop_history", { action }),
  openInSteam: (workshopId: string) => invoke<void>("open_in_steam", { workshopId }),
  steamStatus: (game: GameId) => invoke<SubscribedItem[]>("steam_status", { game }),
  steamSubscribe: (game: GameId, ids: string[]) => invoke<SteamOutcome[]>("steam_subscribe", { game, ids }),
  steamUnsubscribe: (game: GameId, ids: string[]) => invoke<SteamOutcome[]>("steam_unsubscribe", { game, ids }),
  steamUpdate: (game: GameId, ids: string[]) => invoke<SteamOutcome[]>("steam_update", { game, ids }),
  /** With `check`, asks Nexus Mods whose key it is. */
  nexusStatus: (check: boolean) => invoke<NexusStatus>("nexus_status", { check }),
  nexusSetKey: (key: string | null) => invoke<NexusStatus>("nexus_set_key", { key }),
  nexusSetLinks: (on: boolean) => invoke<NexusStatus>("nexus_set_links", { on }),
  /** Whether a CurseForge key is saved; with `check`, fails when CurseForge no longer takes it. */
  curseforgeStatus: (check: boolean) => invoke<boolean>("curseforge_status", { check }),
  curseforgeSetKey: (key: string | null) => invoke<boolean>("curseforge_set_key", { key }),
  steamKeyStatus: (check: boolean) => invoke<boolean>("steam_key_status", { check }),
  steamSetKey: (key: string | null) => invoke<boolean>("steam_set_key", { key }),
  /** With `check`, asks Modrinth whose token it is. */
  modrinthStatus: (check: boolean) => invoke<ModrinthStatus>("modrinth_status", { check }),
  modrinthSetToken: (token: string | null) => invoke<ModrinthStatus>("modrinth_set_token", { token }),
  modhostAccounts: () => invoke<ModhostAccount[]>("modhost_accounts"),
  /** Opens the server's approval page; returns the sign-in's state. */
  modhostSignIn: (server: string) => invoke<string>("modhost_sign_in", { server }),
  /** `code` is the code the page showed, or its strata://auth link. */
  modhostFinishSignIn: (state: string | null, code: string) => invoke<ModhostAccount>("modhost_finish_sign_in", { state, code }),
  modhostSetToken: (server: string, token: string) => invoke<ModhostAccount>("modhost_set_token", { server, token }),
  modhostSignOut: (server: string) => invoke<void>("modhost_sign_out", { server }),
  modhostServers: () => invoke<ModhostServer[]>("modhost_servers"),
  /** Returns the games the server has modpacks for. */
  modhostAddServer: (server: string) => invoke<string[]>("modhost_add_server", { server }),
  modhostRemoveServer: (server: string) => invoke<void>("modhost_remove_server", { server }),
  steamcmdInfo: () => invoke<SteamCmdInfo>("steamcmd_info"),
  /** Downloads or updates the app's own copy; its output comes as `steamcmd-line` events. */
  steamcmdSetup: () => invoke<SteamCmdInfo>("steamcmd_setup"),
  /** null goes back to the app's own copy. */
  steamcmdSetPath: (path: string | null) => invoke<SteamCmdInfo>("steamcmd_set_path", { path }),
};

/** `p` with the name the list now gives it, after a rename. */
export function withListedName<P extends { id: string; name: string }>(p: P | null, list: ProfileSummary[]): P | null {
  const name = p && list.find((x) => x.id === p.id)?.name;
  return p && name && name !== p.name ? { ...p, name } : p;
}

export const workshopUrl =(id: string) => `https://steamcommunity.com/sharedfiles/filedetails/?id=${id}`;

/** Prefix of the error that lists loader files in a game or server folder that Strata did not put there. */
export const FOREIGN = "FOREIGN_FILES:";

/** A profile's server options, in the shape its game's form edits. */
export type ServerOptions = Record<string, unknown>;

export function errorText(e: unknown): string {
  if (typeof e === "string") return e;
  if (e instanceof Error) return e.message;
  return JSON.stringify(e);
}

/** The backend's answer to a save that would overwrite a list strata-cli changed since the page loaded it. */
const STALE = "This profile changed outside this window.";

/** Runs `save`; when it is refused for that, reloads before passing the error on. */
export async function unlessStale<T>(save: () => Promise<T>, reload: () => Promise<void>): Promise<T> {
  try {
    return await save();
  } catch (e) {
    if (errorText(e) === STALE) await reload();
    throw e;
  }
}

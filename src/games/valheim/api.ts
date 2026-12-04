// Typed wrappers around the Valheim commands (src-tauri/src/valheim/commands.rs).

import { invoke } from "@tauri-apps/api/core";
import type { InstallResult, ProfileSummary, Scan } from "../../api";
import type { Issue } from "../../bindings/Issue";
import type { ModRow } from "../../bindings/ModRow";
import type { Origin } from "../../bindings/Origin";

export type { Issue, ModRow, Origin };

export type LaunchMode = "steam" | "direct";
export type WindowMode = "default" | "fullscreen" | "borderless" | "windowed";
export type Graphics = "default" | "vulkan" | "d3d11" | "d3d12";

/** In a profile, a field left null inherits the game's default from Settings. */
export interface LaunchOptions {
  mode?: LaunchMode | null;
  console?: boolean | null;
  windowMode?: WindowMode | null;
  width?: number | null;
  height?: number | null;
  monitor?: number | null;
  graphics?: Graphics | null;
  connect?: string | null;
  password?: string | null;
  extraArgs?: string | null;
}

export interface ServerOptions {
  name: string;
  port: number;
  world: string;
  password: string;
  public: boolean;
  crossplay: boolean;
  saveDir: string;
  preset: string;
  modifiers: Record<string, string>;
  saveInterval: number;
  backups: number;
  extraArgs: string;
}

export interface SourceConfig {
  id: string;
  name: string;
  listingUrl: string;
  apiBase: string;
}

export interface VSettings {
  gameDir?: string | null;
  serverDir?: string | null;
  activeProfile?: string | null;
  launch: LaunchOptions;
  sources: SourceConfig[];
  disabledSources: string[];
  localFolders: string[];
  showNsfw: boolean;
  showDeprecated: boolean;
}

export interface VEnv {
  steamRoot?: string | null;
  gameDir?: string | null;
  exe?: string | null;
  serverDir?: string | null;
  serverExe?: string | null;
  problems: string[];
}

export interface InstalledMod {
  fullName: string;
  version: string;
  source: string;
  enabled: boolean;
  installedAt: number;
  displayName?: string | null;
  nexus?: { modId: number; fileId: number } | null;
  linkedPath?: string | null;
  files?: string[];
}

export interface VProfile {
  id: string;
  name: string;
  mods: InstalledMod[];
  launch: LaunchOptions;
  server: ServerOptions;
  notes: string;
  created: number;
  modified: number;
  lastLaunched?: number | null;
  modpack?: PackLink | null;
}

/** A profile's tie to a modpack (without the merge base the backend keeps). */
export interface PackLink {
  origin: Origin;
  author: boolean;
  applied: string;
  auto: boolean;
  mirror: boolean;
}

export interface SourceStatus {
  id: string;
  name: string;
  listingUrl: string;
  custom: boolean;
  enabled: boolean;
  packages: number;
  fetched: number;
  loading: boolean;
  error?: string | null;
}

export interface VInit {
  env: VEnv;
  settings: VSettings;
  profiles: ProfileSummary[];
  profile: VProfile;
  scan: Scan;
  sources: SourceStatus[];
  dataDir: string;
}

export interface ProfileView {
  profile: VProfile;
  profiles: ProfileSummary[];
}

export type Sort = "relevance" | "downloads" | "rating" | "updated" | "created" | "name";
export type BrowseFilter = "all" | "installed" | "notInstalled" | "updates";

export interface Query {
  source?: string | null;
  text: string;
  sort: Sort;
  categories: string[];
  nsfw: boolean;
  deprecated: boolean;
  filter: BrowseFilter;
  offset: number;
  limit: number;
}

export interface Hit {
  fullName: string;
  owner: string;
  name: string;
  description: string;
  icon: string;
  version: string;
  downloads: number;
  rating: number;
  updated: number;
  created: number;
  deprecated: boolean;
  nsfw: boolean;
  categories: string[];
  source: string;
  sources: string[];
  installed?: string | null;
  update?: string | null;
}

export interface Page {
  total: number;
  hits: Hit[];
  categories: string[];
}

export type LocalKind = "folder" | "zip" | "dlls";

export interface LocalPackage {
  path: string;
  kind: LocalKind;
  name: string;
  version?: string | null;
  description: string;
  icon?: string | null;
  dlls: string[];
  modified: number;
}

export interface LocalFolder {
  folder: string;
  packages: LocalPackage[];
  error?: string | null;
}

export interface Inspection {
  name: string;
  version?: string | null;
  description: string;
  thunderstore: boolean;
  layout: string[];
  fileCount: number;
}

export interface SourceTest {
  listingUrl: string;
  apiBase: string;
  packages: number;
}

/** A strata://add-source link, read and checked. */
export interface SourceLinkInfo {
  url: string;
  community: string;
  name: string;
  existing?: { id: string; name: string; enabled: boolean } | null;
  found?: SourceTest | null;
}

export interface OtherProfile {
  manager: string;
  name: string;
  path: string;
  plugins: number;
}

export interface Imported {
  view: ProfileView;
  problems: string[];
  configs: number;
}

export interface NexusMod {
  modId: number;
  name: string;
  summary: string;
  author: string;
  version: string;
  endorsements: number;
  downloads: number;
  pictureUrl?: string | null;
  thumbnailUrl?: string | null;
  updatedAt?: string | null;
  createdAt?: string | null;
  adultContent: boolean;
  modCategory?: { name: string } | null;
}

export interface LinkInfo {
  link: { game: string; modId: number; fileId: number; key?: string | null; expires?: number | null };
  modName: string;
  fileName: string;
  version: string;
}

/** Prefix of the launch error listing game-folder files the app did not put there. */
export const FOREIGN = "FOREIGN_FILES:";

export const vh = {
  init: () => invoke<VInit>("valheim_init"),
  refreshSources: (force: boolean) => invoke<SourceStatus[]>("valheim_refresh_sources", { force }),
  saveSettings: (settings: VSettings) => invoke<VEnv>("valheim_save_settings", { settings }),
  updateProfile: (id: string, launch: LaunchOptions, server: ServerOptions, notes: string) =>
    invoke<VProfile>("valheim_update_profile", { id, launch, server, notes }),
  installLoader: (id: string) => invoke<InstallResult>("valheim_install_loader", { id }),
  search: (id: string, query: Query) => invoke<Page>("valheim_search", { id, query }),
  localReadme: (id: string, key: string, kind: "readme" | "changelog") => invoke<string | null>("valheim_local_readme", { id, key, kind }),
  cleanCache: () => invoke<[number, number]>("valheim_clean_cache"),
  launchCommand: (id: string, vanilla: boolean, own?: LaunchOptions | null, defaults?: LaunchOptions | null) =>
    invoke<string>("valheim_launch_command", { id, vanilla, own, defaults }),
  getProfile: (id: string) => invoke<VProfile>("valheim_get_profile", { id }),
  restoreVanilla: () => invoke<string[]>("valheim_restore_vanilla"),
  bepinexConsole: (id: string) => invoke<boolean | null>("valheim_bepinex_console", { id }),
  setBepinexConsole: (id: string, on: boolean) => invoke<void>("valheim_set_bepinex_console", { id, on }),
  localPackages: () => invoke<LocalFolder[]>("valheim_local_packages"),
  linkLocal: (id: string, req: { path: string; kind: LocalKind; name: string; version?: string | null; dlls?: string[] }) =>
    invoke<InstallResult>("valheim_link_local", { id, req }),
  syncLinked: (id: string) => invoke<{ synced: string[]; scan: Scan }>("valheim_sync_linked", { id }),
  inspectFile: (path: string) => invoke<Inspection>("valheim_inspect_file", { path }),
  installFile: (id: string, path: string) => invoke<InstallResult>("valheim_install_file", { id, path }),
  adopt: (id: string, key: string) => invoke<Scan>("valheim_adopt", { id, key }),
  testSource: (base: string, community: string) => invoke<SourceTest>("valheim_test_source", { base, community }),
  sourceLinkInfo: (link: string) => invoke<SourceLinkInfo>("valheim_source_link_info", { link }),
  otherProfiles: () => invoke<OtherProfile[]>("valheim_other_profiles"),
  importFolder: (path: string, name: string) => invoke<ProfileView>("valheim_import_folder", { path, name }),
  importR2z: (path: string, name: string) => invoke<Imported>("valheim_import_r2z", { path, name }),
  importCode: (code: string, name: string) => invoke<Imported>("valheim_import_code", { code, name }),
  exportR2z: (id: string, path: string) => invoke<number>("valheim_export_r2z", { id, path }),
  nexusSearch: (text: string, sort: string, offset: number, adult: boolean) => invoke<{ total: number; mods: NexusMod[] }>("valheim_nexus_search", { text, sort, offset, adult }),
  nexusOpenDownload: (modId: number, fileId: number) => invoke<void>("valheim_nexus_open_download", { modId, fileId }),
  nexusLinkInfo: (link: string) => invoke<LinkInfo>("valheim_nexus_link_info", { link }),
  nexusInstall: (id: string, modId: number, fileId: number, link?: string | null) => invoke<InstallResult>("valheim_nexus_install", { id, modId, fileId, link }),
};

export function nexusOf(m: ModRow): { modId: number; fileId: number } | null {
  return m.fetch?.source === "nexus" ? { modId: Number(m.fetch.id), fileId: Number(m.fetch.version) } : null;
}

export function formatCount(n: number): string {
  if (n >= 1e6) return `${(n / 1e6).toFixed(n >= 1e7 ? 0 : 1)}M`;
  if (n >= 1e3) return `${(n / 1e3).toFixed(n >= 1e4 ? 0 : 1)}k`;
  return String(n);
}

export const SOURCE_SHORT: Record<string, string> = { thunderstore: "TS", hexium: "HX", nexus: "NX", local: "Local" };

/** An id for a new custom source, from its name. "nexus" and "local" are taken: installed mods
 * name them as their source. */
export function sourceId(name: string, taken: Iterable<string>): string {
  const used = new Set(["nexus", "local", ...taken]);
  const slug = name.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "") || "source";
  let id = slug;
  for (let n = 2; used.has(id); n++) id = `${slug}-${n}`;
  return id;
}

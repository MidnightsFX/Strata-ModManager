// Typed wrappers around the Valheim commands (src-tauri/src/valheim/commands.rs).

import { invoke } from "@tauri-apps/api/core";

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
}

export interface VProfileSummary {
  id: string;
  name: string;
  modCount: number;
  modified: number;
  lastLaunched?: number | null;
}

export interface ModRow {
  key: string;
  fullName: string;
  name: string;
  owner: string;
  version?: string | null;
  source: string;
  managed: boolean;
  enabled: boolean;
  description: string;
  website: string;
  icon?: string | null;
  dependencies: string[];
  folders: string[];
  dlls: string[];
  installedAt: number;
  linkedPath?: string | null;
  nexus?: { modId: number; fileId: number } | null;
  latest?: string | null;
  deprecated: boolean;
}

export type Severity = "error" | "warning" | "info";

export type Issue = { severity: Severity; key?: string | null; message: string } & (
  | { kind: "loaderMissing" }
  | { kind: "missingDependency"; dependency: string }
  | { kind: "dependencyDisabled"; dependency: string }
  | { kind: "dependencyTooOld"; dependency: string; have: string }
  | { kind: "duplicateDll"; dll: string; other: string }
  | { kind: "updateAvailable"; latest: string }
  | { kind: "deprecated" }
);

export interface LoaderInfo {
  present: boolean;
  version?: string | null;
  doorstop: number;
  managed: boolean;
}

export interface Scan {
  mods: ModRow[];
  loader: LoaderInfo;
  issues: Issue[];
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
  profiles: VProfileSummary[];
  profile: VProfile;
  scan: Scan;
  sources: SourceStatus[];
  dataDir: string;
}

export interface ProfileView {
  profile: VProfile;
  profiles: VProfileSummary[];
  scan: Scan;
}

export interface PlanItem {
  fullName: string;
  version: string;
  source: string;
  url: string;
  size: number;
  reason: "requested" | "dependency" | "update";
  replaces?: string | null;
}

export interface Plan {
  items: PlanItem[];
  missing: string[];
}

export interface Request {
  source: string;
  fullName: string;
  version?: string | null;
}

export interface InstallResult {
  scan: Scan;
  profile: VProfile;
  errors: string[];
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

export interface VersionInfo {
  version: string;
  date: number;
  downloads: number;
  size: number;
  dependencies: string[];
}

export interface Details {
  fullName: string;
  owner: string;
  name: string;
  description: string;
  icon: string;
  website: string;
  page: string;
  categories: string[];
  created: number;
  updated: number;
  rating: number;
  downloads: number;
  deprecated: boolean;
  nsfw: boolean;
  source: string;
  sources: string[];
  versions: VersionInfo[];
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

export interface ConfigFile {
  path: string;
  size: number;
  modified: number;
  owner?: string | null;
}

export interface CfgEntry {
  key: string;
  value: string;
  description: string;
  kind: string;
  default?: string | null;
  options: string[];
  flags: boolean;
  min?: number | null;
  max?: number | null;
}

export interface CfgSection {
  name: string;
  entries: CfgEntry[];
}

export interface ConfigContent {
  text: string;
  sections: CfgSection[];
}

export interface ServerStatus {
  running: boolean;
  pid?: number | null;
  profile?: string | null;
  started?: number | null;
  log?: string | null;
  serverDir?: string | null;
}

export interface NexusStatus {
  hasKey: boolean;
  account?: { name: string; premium: boolean } | null;
  links: boolean;
  rate: { dailyRemaining?: number | null; hourlyRemaining?: number | null };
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

export interface NexusFile {
  fileId: number;
  name: string;
  version: string;
  category: string;
  sizeInBytes?: string | null;
  date: number;
  description: string;
  uri: string;
}

export interface NexusDetails extends NexusMod {
  description: string;
  files: NexusFile[];
  page: string;
}

export interface NexusUpdate {
  key: string;
  name: string;
  modId: number;
  fileId: number;
  version: string;
}

export interface LinkInfo {
  link: { game: string; modId: number; fileId: number; key?: string | null; expires?: number | null };
  modName: string;
  fileName: string;
  version: string;
}

export interface Launched {
  commandLine: string;
  warnings: string[];
}

export interface Progress {
  fullName: string;
  stage: "download" | "install" | "done";
  done: number;
  total?: number | null;
}

/** Prefix of the launch error listing game-folder files the app did not put there. */
export const FOREIGN = "FOREIGN_FILES:";

export const vh = {
  init: () => invoke<VInit>("vh_init"),
  refreshSources: (force: boolean) => invoke<SourceStatus[]>("vh_refresh_sources", { force }),
  saveSettings: (settings: VSettings) => invoke<VEnv>("vh_save_settings", { settings }),
  createProfile: (name: string, from?: string | null) => invoke<ProfileView>("vh_create_profile", { name, from }),
  renameProfile: (id: string, name: string) => invoke<ProfileView>("vh_rename_profile", { id, name }),
  deleteProfile: (id: string) => invoke<VProfileSummary[]>("vh_delete_profile", { id }),
  switchProfile: (id: string) => invoke<ProfileView>("vh_switch_profile", { id }),
  updateProfile: (id: string, launch: LaunchOptions, server: ServerOptions, notes: string) =>
    invoke<VProfile>("vh_update_profile", { id, launch, server, notes }),
  openProfileFolder: (id: string) => invoke<void>("vh_open_profile_folder", { id }),
  scan: (id: string) => invoke<Scan>("vh_scan", { id }),
  setEnabled: (id: string, keys: string[], enabled: boolean) => invoke<Scan>("vh_set_enabled", { id, keys, enabled }),
  remove: (id: string, keys: string[]) => invoke<Scan>("vh_remove", { id, keys }),
  plan: (id: string, requests: Request[]) => invoke<Plan>("vh_plan", { id, requests }),
  planUpdates: (id: string, keys?: string[] | null) => invoke<Plan>("vh_plan_updates", { id, keys }),
  install: (id: string, items: PlanItem[]) => invoke<InstallResult>("vh_install", { id, items }),
  installLoader: (id: string) => invoke<InstallResult>("vh_install_loader", { id }),
  search: (id: string, query: Query) => invoke<Page>("vh_search", { id, query }),
  package: (source: string, fullName: string) => invoke<Details | null>("vh_package", { source, fullName }),
  readme: (source: string, fullName: string, version: string, kind: "readme" | "changelog") =>
    invoke<string | null>("vh_readme", { source, fullName, version, kind }),
  localReadme: (id: string, key: string, kind: "readme" | "changelog") => invoke<string | null>("vh_local_readme", { id, key, kind }),
  cleanCache: () => invoke<[number, number]>("vh_clean_cache"),
  launchCommand: (id: string, vanilla: boolean, own?: LaunchOptions | null, defaults?: LaunchOptions | null) =>
    invoke<string>("vh_launch_command", { id, vanilla, own, defaults }),
  getProfile: (id: string) => invoke<VProfile>("vh_get_profile", { id }),
  launch: (id: string, vanilla: boolean, replaceForeign: boolean, join = false) => invoke<Launched>("vh_launch", { id, vanilla, replaceForeign, join }),
  restoreVanilla: () => invoke<string[]>("vh_restore_vanilla"),
  bepinexConsole: (id: string) => invoke<boolean | null>("vh_bepinex_console", { id }),
  setBepinexConsole: (id: string, on: boolean) => invoke<void>("vh_set_bepinex_console", { id, on }),
  localPackages: () => invoke<LocalFolder[]>("vh_local_packages"),
  linkLocal: (id: string, req: { path: string; kind: LocalKind; name: string; version?: string | null; dlls?: string[] }) =>
    invoke<InstallResult>("vh_link_local", { id, req }),
  syncLinked: (id: string) => invoke<{ synced: string[]; scan: Scan }>("vh_sync_linked", { id }),
  inspectFile: (path: string) => invoke<Inspection>("vh_inspect_file", { path }),
  installFile: (id: string, path: string) => invoke<InstallResult>("vh_install_file", { id, path }),
  adopt: (id: string, key: string) => invoke<Scan>("vh_adopt", { id, key }),
  testSource: (base: string, community: string) => invoke<SourceTest>("vh_test_source", { base, community }),
  sourceLinkInfo: (link: string) => invoke<SourceLinkInfo>("vh_source_link_info", { link }),
  otherProfiles: () => invoke<OtherProfile[]>("vh_other_profiles"),
  importFolder: (path: string, name: string) => invoke<ProfileView>("vh_import_folder", { path, name }),
  importR2z: (path: string, name: string) => invoke<Imported>("vh_import_r2z", { path, name }),
  importCode: (code: string, name: string) => invoke<Imported>("vh_import_code", { code, name }),
  exportR2z: (id: string, path: string) => invoke<number>("vh_export_r2z", { id, path }),
  configFiles: (id: string) => invoke<ConfigFile[]>("vh_config_files", { id }),
  configRead: (id: string, path: string) => invoke<ConfigContent>("vh_config_read", { id, path }),
  configWrite: (id: string, path: string, changes: [string, string, string][], text?: string | null) =>
    invoke<ConfigContent>("vh_config_write", { id, path, changes, text }),
  serverStatus: () => invoke<ServerStatus>("vh_server_status"),
  serverCommand: (id: string) => invoke<string>("vh_server_command", { id }),
  serverStart: (id: string, replaceForeign: boolean) => invoke<ServerStatus>("vh_server_start", { id, replaceForeign }),
  serverStop: (force: boolean) => invoke<ServerStatus>("vh_server_stop", { force }),
  serverLog: (from: number) => invoke<{ text: string; next: number }>("vh_server_log", { from }),
  nexusStatus: (check: boolean) => invoke<NexusStatus>("vh_nexus_status", { check }),
  nexusSetKey: (key: string | null) => invoke<NexusStatus>("vh_nexus_set_key", { key }),
  nexusSetLinks: (on: boolean) => invoke<NexusStatus>("vh_nexus_set_links", { on }),
  nexusSearch: (text: string, sort: string, offset: number, adult: boolean) => invoke<{ total: number; mods: NexusMod[] }>("vh_nexus_search", { text, sort, offset, adult }),
  nexusDetails: (modId: number) => invoke<NexusDetails>("vh_nexus_details", { modId }),
  nexusOpenDownload: (modId: number, fileId: number) => invoke<void>("vh_nexus_open_download", { modId, fileId }),
  nexusLinkInfo: (link: string) => invoke<LinkInfo>("vh_nexus_link_info", { link }),
  nexusInstall: (id: string, modId: number, fileId: number, link?: string | null) => invoke<InstallResult>("vh_nexus_install", { id, modId, fileId, link }),
  nexusUpdates: (id: string) => invoke<NexusUpdate[]>("vh_nexus_updates", { id }),
};

/** "Owner-Name-1.2.3" → ["Owner-Name", "1.2.3"]. */
export function splitDependency(dep: string): [string, string] {
  const i = dep.lastIndexOf("-");
  return i > 0 ? [dep.slice(0, i), dep.slice(i + 1)] : [dep, ""];
}

export function compareVersions(a: string, b: string): number {
  const pa = a.split(/[-+]/)[0].split(".").map((x) => parseInt(x, 10) || 0);
  const pb = b.split(/[-+]/)[0].split(".").map((x) => parseInt(x, 10) || 0);
  for (let i = 0; i < 3; i++) {
    const d = (pa[i] ?? 0) - (pb[i] ?? 0);
    if (d) return d;
  }
  return 0;
}

export function formatCount(n: number): string {
  if (n >= 1e6) return `${(n / 1e6).toFixed(n >= 1e7 ? 0 : 1)}M`;
  if (n >= 1e3) return `${(n / 1e3).toFixed(n >= 1e4 ? 0 : 1)}k`;
  return String(n);
}

export const SOURCE_SHORT: Record<string, string> = { thunderstore: "TS", hexium: "HX", nexus: "NX", local: "Local" };

/** "Owner-Package_Name" → "Package Name". Owners may contain dashes; package names may not. */
/** An id for a new custom source, from its name. "nexus" and "local" are taken: installed mods
 * name them as their source. */
export function sourceId(name: string, taken: Iterable<string>): string {
  const used = new Set(["nexus", "local", ...taken]);
  const slug = name.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "") || "source";
  let id = slug;
  for (let n = 2; used.has(id); n++) id = `${slug}-${n}`;
  return id;
}

export function packageName(fullName: string): string {
  const i = fullName.lastIndexOf("-");
  return (i >= 0 ? fullName.slice(i + 1) : fullName).replace(/_/g, " ");
}

export function packageOwner(fullName: string): string {
  const i = fullName.lastIndexOf("-");
  return i >= 0 ? fullName.slice(0, i) : "";
}

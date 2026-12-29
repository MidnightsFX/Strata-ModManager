import { invoke } from "@tauri-apps/api/core";
import type { GameId, InstallResult, ProfileSummary, Scan, ShareRequest } from "../api";
import type { Issue } from "../bindings/Issue";
import type { ModRow } from "../bindings/ModRow";
import type { Origin } from "../bindings/Origin";
import type { ShareMod } from "../bindings/ShareMod";
import type { NexusPage } from "../mods/NexusBrowse";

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

export interface SourceConfig {
  id: string;
  name: string;
  listingUrl: string;
  apiBase: string;
}

export interface BepSettings {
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

export interface BepEnv {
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

export interface BepProfile {
  id: string;
  name: string;
  mods: InstalledMod[];
  launch: LaunchOptions;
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

export interface BepInit {
  env: BepEnv;
  settings: BepSettings;
  profiles: ProfileSummary[];
  profile: BepProfile;
  scan: Scan;
  sources: SourceStatus[];
  dataDir: string;
}

export interface ProfileView {
  profile: BepProfile;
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

/** What making an r2modman or Gale code would upload. */
export interface R2CodePlan {
  host: string;
  mods: number;
  files: number;
  leftOut: ShareMod[];
  onlyHexium: string[];
}

export interface LinkInfo {
  link: { game: string; modId: number; fileId: number; key?: string | null; expires?: number | null };
  modName: string;
  fileName: string;
  version: string;
}

/** The commands of a BepInEx game. */
export function bepApi(game: GameId) {
  return {
    init: () => invoke<BepInit>("bepinex_init", { game }),
    refreshSources: (force: boolean) => invoke<SourceStatus[]>("bepinex_refresh_sources", { game, force }),
    saveSettings: (settings: BepSettings) => invoke<BepEnv>("bepinex_save_settings", { game, settings }),
    updateProfile: (id: string, launch: LaunchOptions, notes: string) => invoke<BepProfile>("bepinex_update_profile", { game, id, launch, notes }),
    installLoader: (id: string) => invoke<InstallResult>("bepinex_install_loader", { game, id }),
    search: (id: string, query: Query) => invoke<Page>("bepinex_search", { game, id, query }),
    localReadme: (id: string, key: string, kind: "readme" | "changelog") => invoke<string | null>("bepinex_local_readme", { game, id, key, kind }),
    cleanCache: () => invoke<[number, number]>("bepinex_clean_cache", { game }),
    launchCommand: (id: string, vanilla: boolean, own?: LaunchOptions | null, defaults?: LaunchOptions | null) =>
      invoke<string>("bepinex_launch_command", { game, id, vanilla, own, defaults }),
    getProfile: (id: string) => invoke<BepProfile>("bepinex_get_profile", { game, id }),
    restoreVanilla: () => invoke<string[]>("bepinex_restore_vanilla", { game }),
    loaderConsole: (id: string) => invoke<boolean | null>("bepinex_console", { game, id }),
    setLoaderConsole: (id: string, on: boolean) => invoke<void>("bepinex_set_console", { game, id, on }),
    localPackages: () => invoke<LocalFolder[]>("bepinex_local_packages", { game }),
    linkLocal: (id: string, req: { path: string; kind: LocalKind; name: string; version?: string | null; dlls?: string[] }) =>
      invoke<InstallResult>("bepinex_link_local", { game, id, req }),
    syncLinked: (id: string) => invoke<{ synced: string[]; scan: Scan }>("bepinex_sync_linked", { game, id }),
    inspectFile: (path: string) => invoke<Inspection>("bepinex_inspect_file", { game, path }),
    installFile: (id: string, path: string) => invoke<InstallResult>("bepinex_install_file", { game, id, path }),
    adopt: (id: string, key: string) => invoke<Scan>("bepinex_adopt", { game, id, key }),
    testSource: (base: string, community: string) => invoke<SourceTest>("bepinex_test_source", { base, community }),
    sourceLinkInfo: (link: string) => invoke<SourceLinkInfo>("bepinex_source_link_info", { game, link }),
    otherProfiles: () => invoke<OtherProfile[]>("bepinex_other_profiles", { game }),
    importFolder: (path: string, name: string) => invoke<ProfileView>("bepinex_import_folder", { game, path, name }),
    importR2z: (path: string, name: string) => invoke<Imported>("bepinex_import_r2z", { game, path, name }),
    importCode: (code: string, name: string) => invoke<Imported>("bepinex_import_code", { game, code, name }),
    exportR2z: (id: string, path: string) => invoke<number>("bepinex_export_r2z", { game, id, path }),
    r2CodePlan: (request: ShareRequest) => invoke<R2CodePlan>("bepinex_r2_code_plan", { game, request }),
    makeR2Code: (request: ShareRequest) => invoke<string>("bepinex_make_r2_code", { game, request }),
    nexusSearch: (text: string, sort: string, offset: number, adult: boolean) => invoke<NexusPage>("nexus_search", { game, text, sort, offset, adult }),
    nexusOpenDownload: (modId: number, fileId: number) => invoke<void>("nexus_open_download", { game, modId, fileId }),
    nexusLinkInfo: (link: string) => invoke<LinkInfo>("bepinex_nexus_link_info", { game, link }),
    nexusInstall: (id: string, modId: number, fileId: number, link?: string | null) => invoke<InstallResult>("bepinex_nexus_install", { game, id, modId, fileId, link }),
  };
}

export type BepApi = ReturnType<typeof bepApi>;

/** What the pages need of a mod loader, `ModLoader` in the backend. */
export interface BepLoader {
  name: string;
  /** Its packages in each game's community, in lowercase. */
  packages: string[];
  /** Its settings folder in a profile, with a trailing "/". */
  configDir: string;
  /** What a launch copies into the game folder. */
  files: string;
  /** The folders of a mod archive it takes apart. */
  folders: string;
  /** It loads DLLs into Unity games, which take window and graphics options. */
  unity?: boolean;
}

export const BEPINEX: BepLoader = {
  name: "BepInEx",
  packages: ["denikson-bepinexpack_valheim", "1f31a-bepinex_valheim_full", "bepinex-bepinexpack_v_rising"],
  configDir: "BepInEx/config/",
  files: "winhttp.dll and doorstop files",
  folders: "plugins, patchers, config",
  unity: true,
};

export function nexusOf(m: ModRow): { modId: number; fileId: number } | null {
  return m.fetch?.source === "nexus" ? { modId: Number(m.fetch.id), fileId: Number(m.fetch.version) } : null;
}

export const SOURCE_SHORT: Record<string, string> = { thunderstore: "TS", hexium: "HX", nexus: "NX", local: "Local" };

/** An id for a new custom source, from its name. The ids of other sources and "local" are taken:
 * installed mods name them as their source, and turned-off sources are listed by id. */
export function sourceId(name: string, taken: Iterable<string>): string {
  const used = new Set(["workshop", "nexus", "curseforge", "local", ...taken]);
  const slug = name.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "") || "source";
  let id = slug;
  for (let n = 2; used.has(id); n++) id = `${slug}-${n}`;
  return id;
}

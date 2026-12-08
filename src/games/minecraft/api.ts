import { invoke } from "@tauri-apps/api/core";
import type { ProfileSummary, Scan } from "../../api";
import type { Fitting } from "../../bindings/Fitting";
import type { MinecraftEnv } from "../../bindings/MinecraftEnv";
import type { MinecraftLoader } from "../../bindings/MinecraftLoader";
import type { MinecraftLoaderVersion } from "../../bindings/MinecraftLoaderVersion";
import type { MinecraftSettings } from "../../bindings/MinecraftSettings";
import type { MinecraftSetup } from "../../bindings/MinecraftSetup";
import type { MinecraftVersion } from "../../bindings/MinecraftVersion";

export type { MinecraftEnv, MinecraftLoader, MinecraftLoaderVersion, MinecraftSettings, MinecraftSetup, MinecraftVersion };

export interface InitData {
  env: MinecraftEnv;
  settings: MinecraftSettings;
  profiles: ProfileSummary[];
  active: string;
}

export const mc = {
  init: () => invoke<InitData>("minecraft_init"),
  saveSettings: (settings: MinecraftSettings) => invoke<MinecraftEnv>("minecraft_save_settings", { settings }),
  getSetup: (id: string) => invoke<MinecraftSetup>("minecraft_get_setup", { id }),
  setSetup: (id: string, setup: MinecraftSetup) => invoke<ProfileSummary[]>("minecraft_set_setup", { id, setup }),
  versions: () => invoke<MinecraftVersion[]>("minecraft_versions"),
  loaderVersions: (loader: MinecraftLoader, version: string) => invoke<MinecraftLoaderVersion[]>("minecraft_loader_versions", { loader, version }),
  checkUpdates: (id: string) => invoke<Scan>("minecraft_check_updates", { id }),
  versionsFor: (profile: string, source: string, id: string) => invoke<Fitting>("minecraft_versions_for", { profile, source, id }),
};

export const LOADERS: { value: MinecraftLoader; label: string }[] = [
  { value: "fabric", label: "Fabric" },
  { value: "quilt", label: "Quilt" },
  { value: "neoforge", label: "NeoForge" },
  { value: "forge", label: "Forge" },
  { value: "vanilla", label: "No mod loader" },
];

/** The loaders whose version files Strata writes for the launcher. */
export const writesLoader = (l: MinecraftLoader) => l === "fabric" || l === "quilt" || l === "vanilla";

export const loaderName = (l: MinecraftLoader) => LOADERS.find((x) => x.value === l)?.label ?? l;

/** Such as "1.21.4 · Fabric". */
export function setupText(s: MinecraftSetup | null | undefined): string {
  if (!s?.version) return "No Minecraft version";
  return s.loader === "vanilla" ? s.version : `${s.version} · ${loaderName(s.loader)}`;
}

/** What a profile runs, from its summary. */
export const setupOf = (p: ProfileSummary | null | undefined) => p?.extra.setup as MinecraftSetup | undefined;

export const SOURCE_NAMES: Record<string, string> = { modrinth: "Modrinth", curseforge: "CurseForge" };
export const SOURCE_SHORT: Record<string, string> = { modrinth: "MR", curseforge: "CF" };

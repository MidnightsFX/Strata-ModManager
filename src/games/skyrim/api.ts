import { invoke } from "@tauri-apps/api/core";
import type { InstallResult, Scan } from "../../api";
import type { FomodChoice } from "../../bindings/FomodChoice";
import type { FomodView } from "../../bindings/FomodView";
import type { FomodWaiting } from "../../bindings/FomodWaiting";
import type { LootInfo } from "../../bindings/LootInfo";
import type { SkyrimDeployed } from "../../bindings/SkyrimDeployed";
import type { SkyrimEnv } from "../../bindings/SkyrimEnv";
import type { SkyrimInit } from "../../bindings/SkyrimInit";
import type { SkyrimLinkInfo } from "../../bindings/SkyrimLinkInfo";
import type { SkyrimPlugin } from "../../bindings/SkyrimPlugin";
import type { SkyrimPlugins } from "../../bindings/SkyrimPlugins";
import type { SkyrimSettings } from "../../bindings/SkyrimSettings";
import type { NexusPage } from "../../mods/NexusBrowse";

export type { FomodChoice, FomodView, FomodWaiting, LootInfo, SkyrimDeployed, SkyrimEnv, SkyrimInit, SkyrimLinkInfo, SkyrimPlugin, SkyrimPlugins, SkyrimSettings };

export type SkyrimGame = "skyrim" | "skyrimse";

/** What sets one edition's pages apart from the other's. */
export interface Edition {
  game: SkyrimGame;
  name: string;
  /** For the Launch button, which has no room for "Special Edition". */
  short: string;
  scriptExtender: string;
  /** The script extender's mod on Nexus Mods. */
  scriptExtenderMod: number;
  /** Light plugins (.esl) exist. */
  lightPlugins: boolean;
}

/** The installer's choices: for each "step.group", the options picked by index. */
export type Selections = Record<string, number[]>;

/** The `skyrim_*` commands, which both editions answer, bound to one of them. */
export function skyrimApi(game: SkyrimGame) {
  return {
    init: () => invoke<SkyrimInit>("skyrim_init", { game }),
    saveSettings: (settings: SkyrimSettings) => invoke<SkyrimEnv>("skyrim_save_settings", { game, settings }),
    orderMods: (profile: string, keys: string[]) => invoke<Scan>("skyrim_order_mods", { game, profile, keys }),
    plugins: (profile: string) => invoke<SkyrimPlugins>("skyrim_plugins", { game, profile }),
    savePlugins: (profile: string, active: string[]) => invoke<SkyrimPlugins>("skyrim_save_plugins", { game, profile, active }),
    checkUpdates: (profile: string) => invoke<Scan>("skyrim_check_updates", { game, profile }),
    installFile: (profile: string, path: string) => invoke<InstallResult>("skyrim_install_file", { game, profile, path }),
    reinstall: (profile: string, key: string) => invoke<InstallResult>("skyrim_reinstall", { game, profile, key }),
    deploy: () => invoke<SkyrimDeployed>("skyrim_deploy", { game }),
    purge: () => invoke<SkyrimDeployed>("skyrim_purge", { game }),
    fomodWaiting: () => invoke<FomodWaiting[]>("skyrim_fomod_waiting", { game }),
    fomodView: (session: number, selections: Selections) => invoke<FomodView>("skyrim_fomod_view", { game, session, selections }),
    fomodAnswer: (session: number, selections: Selections | null) => invoke<void>("skyrim_fomod_answer", { game, session, selections }),
    nexusSearch: (text: string, sort: string, offset: number, adult: boolean) => invoke<NexusPage>("skyrim_nexus_search", { game, text, sort, offset, adult }),
    nexusOpenDownload: (modId: number, fileId: number) => invoke<void>("skyrim_nexus_open_download", { game, modId, fileId }),
    nexusLinkInfo: (link: string) => invoke<SkyrimLinkInfo>("skyrim_nexus_link_info", { game, link }),
    nexusInstall: (profile: string, modId: number, fileId: number, link?: string | null) => invoke<InstallResult>("skyrim_nexus_install", { game, profile, modId, fileId, link }),
  };
}

export type SkyrimApi = ReturnType<typeof skyrimApi>;

/** LOOT is one program for both editions. */
export const loot = {
  info: () => invoke<LootInfo>("skyrim_loot_info"),
  setup: () => invoke<LootInfo>("skyrim_loot_setup"),
  setPath: (path: string | null) => invoke<LootInfo>("skyrim_loot_set_path", { path }),
};

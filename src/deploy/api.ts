import { invoke } from "@tauri-apps/api/core";
import type { GameId, InstallResult, Scan } from "../api";
import type { DeployInit } from "../bindings/DeployInit";
import type { DeployLocation } from "../bindings/DeployLocation";
import type { DeploySettings } from "../bindings/DeploySettings";
import type { Deployed } from "../bindings/Deployed";
import type { FomodView } from "../bindings/FomodView";
import type { FomodWaiting } from "../bindings/FomodWaiting";
import type { NexusLinkInfo } from "../bindings/NexusLinkInfo";
import type { NexusPage } from "../mods/NexusBrowse";

export type { DeployLocation, DeploySettings, Deployed, FomodView, FomodWaiting, NexusLinkInfo };

/** The installer's choices: for each "step.group", the options picked by index. */
export type Selections = Record<string, number[]>;

/** The commands of a game whose mods Strata keeps in a mods folder and puts into the game folder. */
export function deployApi<S extends DeploySettings, E extends DeployLocation>(game: GameId) {
  return {
    init: () => invoke<Omit<DeployInit, "settings" | "env"> & { settings: S; env: E }>("deploy_init", { game }),
    saveSettings: (settings: S) => invoke<E>("deploy_save_settings", { game, settings }),
    orderMods: (profile: string, keys: string[]) => invoke<Scan>("deploy_order_mods", { game, profile, keys }),
    checkUpdates: (profile: string) => invoke<Scan>("deploy_check_updates", { game, profile }),
    installFile: (profile: string, path: string) => invoke<InstallResult>("deploy_install_file", { game, profile, path }),
    reinstall: (profile: string, key: string) => invoke<InstallResult>("deploy_reinstall", { game, profile, key }),
    deploy: () => invoke<Deployed>("deploy_apply", { game }),
    purge: () => invoke<Deployed>("deploy_purge", { game }),
    fomodWaiting: () => invoke<FomodWaiting[]>("fomod_waiting", { game }),
    fomodView: (session: number, selections: Selections) => invoke<FomodView>("fomod_view", { game, session, selections }),
    fomodAnswer: (session: number, selections: Selections | null) => invoke<void>("fomod_answer", { game, session, selections }),
    nexusSearch: (text: string, sort: string, offset: number, adult: boolean) => invoke<NexusPage>("nexus_search", { game, text, sort, offset, adult }),
    nexusOpenDownload: (modId: number, fileId: number) => invoke<void>("nexus_open_download", { game, modId, fileId }),
    nexusLinkInfo: (link: string) => invoke<NexusLinkInfo>("nexus_link_info", { game, link }),
    nexusInstall: (profile: string, modId: number, fileId: number, link?: string | null) => invoke<InstallResult>("nexus_install", { game, profile, modId, fileId, link }),
  };
}

export type DeployApi<S extends DeploySettings = DeploySettings, E extends DeployLocation = DeployLocation> = ReturnType<typeof deployApi<S, E>>;

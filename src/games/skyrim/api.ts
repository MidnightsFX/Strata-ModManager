import { invoke } from "@tauri-apps/api/core";
import type { LootInfo } from "../../bindings/LootInfo";
import type { SkyrimEnv } from "../../bindings/SkyrimEnv";
import type { SkyrimPlugin } from "../../bindings/SkyrimPlugin";
import type { SkyrimPlugins } from "../../bindings/SkyrimPlugins";
import type { SkyrimSettings } from "../../bindings/SkyrimSettings";

export type { LootInfo, SkyrimEnv, SkyrimPlugin, SkyrimPlugins, SkyrimSettings };

export type SkyrimGame = "skyrim" | "skyrimse";

/** What sets one edition's pages apart from the other's. */
export interface Edition {
  game: SkyrimGame;
  /** Its community on Strata Mod Host. */
  community: string;
  name: string;
  /** For the Launch button, which has no room for "Special Edition". */
  short: string;
  scriptExtender: string;
  /** The script extender's mod on Nexus Mods. */
  scriptExtenderMod: number;
  /** Light plugins (.esl) exist. */
  lightPlugins: boolean;
}

/** The `skyrim_*` commands of the Plugins page, which both editions answer, bound to one of them. */
export function pluginsApi(game: SkyrimGame) {
  return {
    plugins: (profile: string) => invoke<SkyrimPlugins>("skyrim_plugins", { game, profile }),
    savePlugins: (profile: string, active: string[], revision?: number) => invoke<SkyrimPlugins>("skyrim_save_plugins", { game, profile, active, revision }),
  };
}

/** LOOT is one program for both editions. */
export const loot = {
  info: () => invoke<LootInfo>("skyrim_loot_info"),
  setup: () => invoke<LootInfo>("skyrim_loot_setup"),
  setPath: (path: string | null) => invoke<LootInfo>("skyrim_loot_set_path", { path }),
};

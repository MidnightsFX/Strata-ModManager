import { invoke } from "@tauri-apps/api/core";
import type { ProfileSummary, SteamCmdInfo } from "../../api";
import type { DownloadOutcome } from "../../mods/workshop";
import type { ConanEnv } from "../../bindings/ConanEnv";
import type { ConanServerOptions } from "../../bindings/ConanServerOptions";
import type { ConanSettings } from "../../bindings/ConanSettings";
import type { ModRow } from "../../bindings/ModRow";

export type { ConanEnv, ConanServerOptions, ConanSettings };

/** A mod in a profile's list: its Workshop id, or `local:<file>` for a pak in the game's Mods folder. */
export interface Entry {
  id: string;
  name?: string | null;
}

export interface Profile {
  id: string;
  name: string;
  notes: string;
  created: number;
  modified: number;
  lastLaunched?: number | null;
  /** In load order: a later mod overrides an earlier one. */
  mods: Entry[];
  server: ConanServerOptions;
  /** Sent back with a save of the list. */
  revision?: number;
}

export interface InitData {
  env: ConanEnv;
  settings: ConanSettings;
  mods: ModRow[];
  profiles: ProfileSummary[];
  profile: Profile;
  /** The keys in the game's own mod list. */
  gameList: string[] | null;
  steamcmd: SteamCmdInfo;
}

export interface ProfileChange {
  profile: Profile;
  profiles: ProfileSummary[];
  appliedTo: string | null;
}

export interface RequiredResult {
  mods: ModRow[];
  /** Workshop items Steam did not answer for. */
  failed: string[];
}

export const conan = {
  init: () => invoke<InitData>("conan_init"),
  rescan: () => invoke<ModRow[]>("conan_rescan"),
  required: (refresh: boolean) => invoke<RequiredResult>("conan_required", { refresh }),
  getProfile: (id: string) => invoke<Profile>("conan_get_profile", { id }),
  saveProfile: (id: string, mods: Entry[], revision?: number) => invoke<ProfileChange>("conan_save_profile", { id, mods, revision }),
  readGameList: () => invoke<string[] | null>("conan_read_game_list"),
  saveSettings: (settings: ConanSettings) => invoke<ConanEnv>("conan_save_settings", { settings }),
  steamcmdDownload: (ids: string[]) => invoke<DownloadOutcome[]>("conan_steamcmd_download", { ids }),
};

/** The Workshop item a list entry is, when it is one. */
export const entryItem = (e: Entry) => (/^\d+$/.test(e.id) ? e.id : null);

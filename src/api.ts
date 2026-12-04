// Typed wrappers around the Rust commands. Field names mirror the Rust structs (camelCase).

import { invoke } from "@tauri-apps/api/core";

export type GameId = "rimworld" | "valheim";

export interface GameInfo {
  id: GameId;
  name: string;
  installed: boolean;
  dir?: string | null;
}

export interface AppInfo {
  active: GameId;
  games: GameInfo[];
  version: string;
}

/** A Gale or r2modman profile that can be imported. */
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
  takePendingLinks: (game: GameId) => invoke<string[]>("take_pending_links", { game }),
  importCandidates: (newOnly: boolean) => invoke<ImportCandidate[]>("app_import_candidates", { newOnly }),
  importProfiles: (items: { game: GameId; path: string; name: string; manager: string }[], offered: string[]) =>
    invoke<GameImport[]>("app_import_profiles", { items, offered }),
  importNever: () => invoke<void>("app_import_never"),
  openUrl: (url: string) => invoke<void>("open_url", { url }),
  openFolder: (path: string) => invoke<void>("open_folder", { path }),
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
};

export const workshopUrl = (id: string) => `https://steamcommunity.com/sharedfiles/filedetails/?id=${id}`;

export function errorText(e: unknown): string {
  if (typeof e === "string") return e;
  if (e instanceof Error) return e.message;
  return JSON.stringify(e);
}

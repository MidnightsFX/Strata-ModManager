import { create } from "zustand";
import { api, errorText, type GameId, type GameInfo } from "../api";

export interface Toast {
  id: number;
  kind: "info" | "success" | "error";
  text: string;
}

interface State {
  /** The app knows which game is active. */
  booted: boolean;
  bootError: string | null;
  games: GameInfo[];
  game: GameId;
  appVersion: string;
  /** The active game's page that is showing. */
  view: string;
  /** Open dialogs. The native Workshop webview hides while any are open. */
  modals: number;
  toasts: Toast[];
  busy: string | null;
}

interface Actions {
  boot: () => Promise<void>;
  /** Makes `game` the active game, showing its page `view`. */
  switchGame: (game: GameId, view: string) => Promise<void>;
  setView: (v: string) => void;
  toast: (kind: Toast["kind"], text: string) => void;
  dismissToast: (id: number) => void;
  modalOpened: () => void;
  modalClosed: () => void;
  run: <T>(label: string, f: () => Promise<T>) => Promise<T | undefined>;
}

export type Shell = State & Actions;

let toastId = 1;

export const useShell = create<Shell>((set, get) => ({
  booted: false,
  bootError: null,
  games: [],
  game: "rimworld",
  appVersion: "",
  view: "mods",
  modals: 0,
  toasts: [],
  busy: null,

  boot: async () => {
    try {
      const info = await api.appInfo();
      set({ booted: true, bootError: null, games: info.games, game: info.active, appVersion: info.version });
    } catch (e) {
      set({ bootError: errorText(e) });
    }
  },

  switchGame: async (game, view) => {
    if (game === get().game) return;
    const ok = await get().run("Switching game…", async () => {
      await api.setActiveGame(game);
      return true;
    });
    if (!ok) return;
    set({ game, view });
  },

  setView: (view) => set({ view }),

  toast: (kind, text) => {
    const id = toastId++;
    set({ toasts: [...get().toasts, { id, kind, text }] });
    window.setTimeout(() => get().dismissToast(id), kind === "error" ? 9000 : 4500);
  },
  dismissToast: (id) => set({ toasts: get().toasts.filter((t) => t.id !== id) }),

  modalOpened: () => set({ modals: get().modals + 1 }),
  modalClosed: () => set({ modals: Math.max(0, get().modals - 1) }),

  run: async (label, f) => {
    set({ busy: label });
    try {
      return await f();
    } catch (e) {
      get().toast("error", errorText(e));
      return undefined;
    } finally {
      if (get().busy === label) set({ busy: null });
    }
  },
}));

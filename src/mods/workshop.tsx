import { listen } from "@tauri-apps/api/event";
import type { StoreApi, UseBoundStore } from "zustand";
import { ArrowUpCircle, Trash2 } from "lucide-react";
import { api, errorText, type GameId, type ModRef, type ModRow, type SteamCmdInfo, type SteamEvent, type SteamOutcome } from "../api";
import { confirmAction, type MenuItem } from "../components/ui";
import { useShell } from "../shell/store";
import type { ListEntry, OrderedList } from "./ordered";

/** The Workshop item a mod, dependency or issue can be fetched as. */
export function workshopId(x: { fetch: ModRef | null }): string | null {
  return x.fetch?.source === "workshop" ? x.fetch.id : null;
}

export interface DownloadOutcome {
  id: string;
  ok: boolean;
  message: string;
}

export interface WorkshopState {
  steamcmd: SteamCmdInfo | null;
  /** Mods (by key) with a newer version on the Workshop than the one downloaded. */
  workshopUpdates: string[];
  /** Mods (by key) whose Workshop page is gone or private. */
  workshopRemoved: string[];
}

export interface WorkshopActions {
  /** Finds the installed mods again. */
  rescan: (quiet?: boolean) => Promise<void>;
  /**
   * Subscribes to Workshop items through Steam and waits for the downloads. With `activate`,
   * the installed mods are switched on (at `at` in the list, or at the end). `names` labels
   * items that are not installed yet.
   */
  subscribe: (ids: string[], opts?: { names?: Record<string, string>; activate?: boolean; at?: number }) => Promise<SteamOutcome[] | undefined>;
  /** Unsubscribes from installed Workshop mods and takes them off the list. Ask first. */
  unsubscribe: (keys: string[]) => Promise<void>;
  /** Asks Steam to download the latest version of Workshop items now. */
  updateItems: (ids: string[]) => Promise<void>;
  /** Downloads Workshop items with SteamCMD, without subscribing. */
  download: (ids: string[]) => Promise<void>;
  /** Asks the Workshop which downloaded mods have updates; `refresh` asks again about mods already asked about. */
  checkWorkshop: (refresh?: boolean) => Promise<void>;
  /** Updates the mods `keys`, or every mod with an update: subscriptions through Steam, SteamCMD downloads with SteamCMD. */
  updateWorkshop: (keys?: string[]) => Promise<void>;
  setSteamCmd: (s: SteamCmdInfo) => void;
}

/** The store of a game whose profile is an ordered list of mods from the Workshop. */
export type WorkshopList<E extends ListEntry = ListEntry> = OrderedList<E> & WorkshopState & WorkshopActions;
export type WorkshopStore = UseBoundStore<StoreApi<WorkshopList>>;

const shell = () => useShell.getState();

/**
 * Subscribing, unsubscribing, updating and SteamCMD downloads, for a game's own store to spread
 * into itself next to `orderedSlice`. `entryItem` is the Workshop item a list entry is, if any.
 */
export function workshopSlice<E extends ListEntry>(
  game: GameId,
  set: (patch: Partial<WorkshopList<E>>) => void,
  get: () => WorkshopList<E>,
  entryItem: (e: E) => string | null,
  steamcmdDownload: (ids: string[]) => Promise<DownloadOutcome[]>,
): WorkshopState & Omit<WorkshopActions, "rescan"> {
  /** A Workshop item's name from the installed mods or the profile, for messages. */
  const nameOfItem = (ws: string, names?: Record<string, string>) => {
    const st = get();
    return (
      names?.[ws] ??
      st.mods.find((m) => workshopId(m) === ws)?.name ??
      [...st.entryInfo.values()].find((e) => entryItem(e) === ws)?.name ??
      `Workshop item ${ws}`
    );
  };

  /** Runs a Steam worker job, showing its progress in the activity area. */
  const steamJob = async (op: "subscribe" | "unsubscribe" | "update", ids: string[], nameOf: (ws: string) => string): Promise<SteamOutcome[] | undefined> => {
    const verb = op === "subscribe" ? "Subscribing to" : op === "unsubscribe" ? "Unsubscribing from" : "Updating";
    const job = shell().startJob(`${verb} ${ids.length === 1 ? nameOf(ids[0]) : `${ids.length} mods`}…`);
    let installed = 0;
    const of = () => (ids.length > 1 ? ` · ${installed} of ${ids.length} done` : "");
    const unlisten = await listen<SteamEvent>("steam-progress", (e) => {
      const p = e.payload;
      if (p.event === "progress" && p.total > 0) {
        job.update({ detail: `Downloading ${nameOf(p.id)}${of()}`, progress: (installed + p.downloaded / p.total) / ids.length });
      } else if (p.event === "installed") {
        installed++;
        job.update({ detail: `${nameOf(p.id)} installed${of()}`, progress: installed / ids.length });
      } else if (p.event === "result" && p.ok && op === "subscribe") {
        job.update({ detail: `Waiting for Steam to download ${nameOf(p.id)}` });
      }
    });
    const call = op === "subscribe" ? api.steamSubscribe : op === "unsubscribe" ? api.steamUnsubscribe : api.steamUpdate;
    try {
      return await call(game, ids);
    } catch (e) {
      shell().toast("error", errorText(e));
      return undefined;
    } finally {
      unlisten();
      job.end();
    }
  };

  return {
    steamcmd: null,
    workshopUpdates: [],
    workshopRemoved: [],
    setSteamCmd: (steamcmd) => set({ steamcmd } as Partial<WorkshopList<E>>),

    checkWorkshop: async (refresh = false) => {
      const mods = get().mods.filter((m) => workshopId(m) && (m.installedBy === "steam" || m.installedBy === "strata"));
      if (!mods.length) return set({ workshopUpdates: [], workshopRemoved: [] } as Partial<WorkshopList<E>>);
      try {
        const items = new Map((await api.workshopDetails(mods.map((m) => workshopId(m)!), refresh)).map((i) => [i.id, i]));
        const updates: string[] = [];
        const removed: string[] = [];
        for (const m of mods) {
          const d = items.get(workshopId(m)!);
          if (!d) continue;
          if (!d.found) removed.push(m.key);
          else if (d.timeUpdated && m.updated && d.timeUpdated > m.updated + 60) updates.push(m.key);
        }
        set({ workshopUpdates: updates, workshopRemoved: removed } as Partial<WorkshopList<E>>);
      } catch (e) {
        if (refresh) shell().toast("error", errorText(e));
      }
    },

    updateWorkshop: async (keys) => {
      const mods = (keys ?? get().workshopUpdates).map((k) => get().byId.get(k)).filter((m) => !!m && workshopId(m));
      const subscribed = mods.filter((m) => m!.installedBy === "steam").map((m) => workshopId(m!)!);
      const own = mods.filter((m) => m!.installedBy === "strata").map((m) => workshopId(m!)!);
      if (subscribed.length) await get().updateItems(subscribed);
      if (own.length) await get().download(own);
    },

    subscribe: async (ids, opts = {}) => {
      if (!ids.length) return undefined;
      const r = await steamJob("subscribe", ids, (ws) => nameOfItem(ws, opts.names));
      if (!r) return undefined;
      await get().rescan(true);
      const ok = r.filter((o) => o.ok);
      const failed = r.filter((o) => !o.ok);
      if (opts.activate) {
        const st = get();
        const keys = ok.map((o) => st.mods.find((m) => workshopId(m) === o.id && !m.problem)?.key).filter((x): x is string => !!x);
        if (keys.length) st.activate(keys, opts.at);
      }
      const waiting = ok.filter((o) => !o.installed).length;
      const parts = [
        ok.length ? `Subscribed to ${ok.length === 1 ? nameOfItem(ok[0].id, opts.names) : `${ok.length} mods`}.` : "",
        waiting ? `Steam is still downloading ${waiting}; press F5 when it is done.` : "",
        failed.length ? `Failed: ${failed.map((f) => `${nameOfItem(f.id, opts.names)} (${f.message})`).join(", ")}` : "",
      ];
      shell().toast(failed.length ? "error" : "success", parts.filter(Boolean).join(" "));
      return r;
    },

    unsubscribe: async (keys) => {
      const st = get();
      const mods = keys.map((k) => st.byId.get(k)).filter((m) => !!m && m.installedBy === "steam" && !!workshopId(m)).map((m) => m!);
      if (!mods.length) return;
      // Names are taken now: once unsubscribed, the mods are no longer there to ask.
      const names: Record<string, string> = Object.fromEntries(mods.map((m) => [workshopId(m)!, m.name]));
      const r = await steamJob(
        "unsubscribe",
        mods.map((m) => workshopId(m)!),
        (ws) => nameOfItem(ws, names),
      );
      if (!r) return;
      const gone = new Set(r.filter((o) => o.ok).map((o) => o.id));
      const drop = new Set(mods.filter((m) => gone.has(workshopId(m)!)).map((m) => m.key));
      const wasActive = get().active.filter((id) => drop.has(id));
      if (wasActive.length) get().setActive(get().active.filter((id) => !drop.has(id)));
      await get().rescan(true);
      const failed = r.filter((o) => !o.ok);
      shell().toast(
        failed.length ? "error" : "success",
        [
          gone.size ? `Unsubscribed from ${gone.size === 1 ? nameOfItem([...gone][0], names) : `${gone.size} mods`}.` : "",
          wasActive.length ? "It was taken off this profile's list; save to keep that." : "",
          failed.length ? `Failed: ${failed.map((f) => f.message).join(", ")}` : "",
        ]
          .filter(Boolean)
          .join(" "),
      );
    },

    updateItems: async (ids) => {
      const r = await steamJob("update", ids, (ws) => nameOfItem(ws));
      if (!r) return;
      await get().rescan(true);
      const waiting = r.filter((o) => !o.installed).length;
      shell().toast("success", waiting ? `Steam is updating ${r.length} mods; ${waiting} still downloading.` : `Updated ${r.length} mod${r.length > 1 ? "s" : ""}.`);
    },

    download: async (ids) => {
      const label = ids.length === 1 ? nameOfItem(ids[0]) : `${ids.length} mods`;
      const r = await shell().run(`Downloading ${label} with SteamCMD…`, () => steamcmdDownload(ids));
      if (!r) return;
      const failed = r.filter((o) => !o.ok);
      shell().toast(
        failed.length ? "error" : "success",
        failed.length ? `Downloaded ${r.length - failed.length} of ${r.length}. Failed: ${failed.map((f) => `${nameOfItem(f.id)} (${f.message})`).join(", ")}` : `Downloaded ${label}.`,
      );
      await get().rescan(true);
    },
  };
}

/** A mod menu's Workshop items for the mods `ids`: Update and Unsubscribe. */
export function workshopMenu(st: WorkshopList, ids: string[]): MenuItem[] {
  const busy = !!shell().busy;
  const updates = ids.filter((x) => st.workshopUpdates.includes(x));
  const subscribed = ids.filter((x) => st.byId.get(x)?.installedBy === "steam");
  const items: MenuItem[] = [];
  if (updates.length) {
    items.push({ label: updates.length === 1 ? "Update" : `Update ${updates.length} mods`, icon: <ArrowUpCircle size={14} />, disabled: busy, onClick: () => st.updateWorkshop(updates) });
  }
  if (subscribed.length) {
    items.push({
      label: subscribed.length === 1 ? "Unsubscribe…" : `Unsubscribe from ${subscribed.length} mods…`,
      icon: <Trash2 size={14} />,
      danger: true,
      disabled: busy,
      onClick: () => confirmUnsubscribe(st, subscribed),
    });
  }
  return items.length ? [{ separator: true }, ...items] : [];
}

/** A downloaded Workshop mod's buttons in its details: Update when one is waiting, and Unsubscribe. */
export function WorkshopButtons({ store, mod }: { store: WorkshopStore; mod: ModRow }) {
  const s = store();
  const busy = useShell((x) => x.busy);
  if (!workshopId(mod)) return null;
  return (
    <>
      {s.workshopUpdates.includes(mod.key) && (
        <button className="btn primary" disabled={!!busy} onClick={() => s.updateWorkshop([mod.key])} title="Download the newer version from the Workshop">
          <ArrowUpCircle size={14} /> Update
        </button>
      )}
      {mod.installedBy === "steam" && (
        <button className="btn ghost danger" disabled={!!busy} onClick={() => confirmUnsubscribe(s, [mod.key])} title="Unsubscribe through Steam">
          <Trash2 size={14} /> Unsubscribe
        </button>
      )}
    </>
  );
}

/** Among a mod's chips: that an update is waiting on the Workshop, or that its page is gone. */
export function WorkshopChip({ store, mod }: { store: WorkshopStore; mod: ModRow }) {
  const update = store((x) => x.workshopUpdates.includes(mod.key));
  const removed = store((x) => x.workshopRemoved.includes(mod.key));
  if (update) return <span className="chip accent">Update on the Workshop</span>;
  if (removed) return <span className="chip bad" title="Its Workshop page is gone or private">Removed from the Workshop</span>;
  return null;
}

/** Asks, then unsubscribes from the Workshop mods among `keys`. */
export async function confirmUnsubscribe(s: WorkshopList, keys: string[]) {
  const mods = keys.map((k) => s.byId.get(k)).filter((m) => m?.installedBy === "steam" && workshopId(m));
  if (!mods.length) return;
  const what = mods.length === 1 ? mods[0]!.name : `${mods.length} mods`;
  const active = mods.filter((m) => s.active.includes(m!.key)).length;
  const ok = await confirmAction(
    `Unsubscribe from ${what}?`,
    `Steam removes the files from your computer.${active ? " It is also taken off this profile's list." : ""} You can subscribe again at any time.`,
    "Unsubscribe",
    true,
  );
  if (ok) await s.unsubscribe(mods.map((m) => m!.key));
}

/** Fetches the Workshop items the list misses: subscribing, or with SteamCMD without. `then`
 * runs once some were subscribed to. */
export function MissingItems({ store, then, title }: { store: WorkshopStore; then?: () => Promise<void>; title: string }) {
  const s = store();
  const busy = useShell((x) => x.busy);
  const missing = [
    ...new Set(
      s.issues
        .filter((i) => i.kind === "notInstalled" || i.kind === "missingDependency")
        .map(workshopId)
        .filter((ws): ws is string => !!ws),
    ),
  ];
  if (!missing.length) return null;
  return (
    <>
      <button
        className="btn small primary"
        title={title}
        disabled={!!busy}
        onClick={async () => {
          const r = await s.subscribe(missing, { activate: true });
          if (then && r?.some((o) => o.ok)) await then();
        }}
      >
        Subscribe to {missing.length} missing
      </button>
      {s.steamcmd?.installed && (
        <button className="btn small" title="Download the missing mods with SteamCMD, without subscribing" disabled={!!busy} onClick={() => s.download(missing)}>
          SteamCMD
        </button>
      )}
    </>
  );
}

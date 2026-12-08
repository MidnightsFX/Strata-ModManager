import type { StoreApi, UseBoundStore } from "zustand";
import { api, type GameId, type Issue, type ModRow } from "../api";
import { useShell } from "../shell/store";
import { choose } from "../components/ui";

export type ListName = "active" | "inactive";

/** What a profile keeps of an entry of its list, which outlives the mod being installed. */
export interface ListEntry {
  id: string;
  name?: string | null;
}

export interface OrderedState<E extends ListEntry = ListEntry> {
  mods: ModRow[];
  byId: Map<string, ModRow>;
  /** Active mod keys in load order: the working copy being edited. */
  active: string[];
  /** The order as last saved to the profile. */
  saved: string[];
  entryInfo: Map<string, E>;
  history: string[][];
  future: string[][];
  issues: Issue[];
  issuesByMod: Map<string, Issue[]>;
  selected: Set<string>;
  selList: ListName;
  anchor: string | null;
  focused: string | null;
  search: string;
  filter: string;
}

export interface OrderedActions<E extends ListEntry = ListEntry> {
  setMods: (mods: ModRow[]) => void;
  /** Starts editing a saved list afresh: no undo history and nothing selected. */
  loadList: (entries: E[]) => void;
  /** The working copy was saved as `entries`. */
  markSaved: (entries: E[]) => void;
  /** Shows the saved list as a modpack left it. Unsaved changes to the list stay if the user
   * says so; Revert then goes back to the modpack's list. */
  takeList: (profileName: string, entries: E[]) => Promise<void>;
  /** Checks the working copy again, after something it depends on changed. */
  recheck: () => void;
  setSearch: (s: string) => void;
  setFilter: (f: string) => void;
  setActive: (ids: string[]) => void;
  activate: (ids: string[], at?: number) => void;
  deactivate: (ids: string[]) => void;
  move: (ids: string[], at: number) => void;
  replace: (oldId: string, newId: string) => void;
  /** Replaces the whole working list, e.g. with a save's mods. Undoable; not saved yet. */
  replaceList: (entries: E[]) => void;
  undo: () => void;
  redo: () => void;
  revert: () => void;
  /** Sorts with the game's load order; without `method`, the way the user chose. */
  sort: (method?: string) => Promise<void>;
  select: (list: ListName, id: string, mode: "single" | "toggle" | "range", visible: string[]) => void;
  setSelection: (list: ListName, ids: string[]) => void;
  focus: (id: string | null) => void;
}

export type OrderedList<E extends ListEntry = ListEntry> = OrderedState<E> & OrderedActions<E>;
export type OrderedStore = UseBoundStore<StoreApi<OrderedList>>;

const sameList = (a: string[], b: string[]) => a.length === b.length && a.every((x, i) => x === b[i]);
const shell = () => useShell.getState();

export const isDirty = (s: OrderedState) => !sameList(s.active, s.saved);

/**
 * The working copy of a profile's ordered list, for a game's own store to spread into itself.
 * `check` finds the list's problems; by default the game's load order does. `noun` is what the
 * list holds, for messages.
 */
export function orderedSlice<E extends ListEntry>(
  game: GameId,
  set: (patch: Partial<OrderedList<E>>) => void,
  get: () => OrderedList<E>,
  check: (ids: string[]) => Promise<Issue[]> = (ids) => api.orderCheck(game, ids),
  noun = { one: "mod", many: "mods" },
): OrderedList<E> {
  let timer: number | undefined;

  const recheck = () => {
    window.clearTimeout(timer);
    timer = window.setTimeout(async () => {
      const ids = get().active;
      try {
        const issues = await check(ids);
        if (get().active !== ids) return;
        const byMod = new Map<string, Issue[]>();
        for (const i of issues) {
          const key = i.key ?? "";
          const list = byMod.get(key);
          if (list) list.push(i);
          else byMod.set(key, [i]);
        }
        set({ issues, issuesByMod: byMod });
      } catch (e) {
        console.error(e);
      }
    }, 30);
  };

  const commit = (next: string[]) => {
    const { active, history } = get();
    if (sameList(active, next)) return;
    set({ active: next, history: [...history.slice(-99), active], future: [] });
    recheck();
  };

  const entries = (list: E[]) => new Map(list.map((e) => [e.id, e]));

  return {
    mods: [],
    byId: new Map(),
    active: [],
    saved: [],
    entryInfo: new Map(),
    history: [],
    future: [],
    issues: [],
    issuesByMod: new Map(),
    selected: new Set(),
    selList: "inactive",
    anchor: null,
    focused: null,
    search: "",
    filter: "all",

    setMods: (mods) => set({ mods, byId: new Map(mods.map((m) => [m.key, m])) }),
    loadList: (list) => {
      const ids = list.map((e) => e.id);
      set({ active: ids, saved: ids, entryInfo: entries(list), history: [], future: [], selected: new Set(), focused: null });
      recheck();
    },
    markSaved: (list) => {
      const ids = list.map((e) => e.id);
      set({ saved: ids, active: ids, entryInfo: entries(list) });
    },
    takeList: async (profileName, list) => {
      const ids = list.map((e) => e.id);
      if (sameList(ids, get().saved)) return recheck();
      const keep =
        isDirty(get()) &&
        (await choose("The modpack changed this profile", `The modpack just changed the mod list of ${profileName}, which has unsaved changes. If you keep them, saving them undoes the modpack's.`, [
          { label: "Keep my changes", value: "keep" },
          { label: "Load the new list", value: "load", kind: "primary" },
        ])) !== "load";
      if (!keep) return get().loadList(list);
      set({ saved: ids, entryInfo: new Map([...get().entryInfo, ...entries(list)]) });
      recheck();
    },
    recheck,
    setSearch: (search) => set({ search }),
    setFilter: (filter) => set({ filter }),
    setActive: commit,

    activate: (ids, at) => {
      const { active } = get();
      const present = new Set(active);
      const adding = ids.filter((id) => !present.has(id));
      if (!adding.length) return;
      const index = at === undefined ? active.length : Math.max(0, Math.min(at, active.length));
      commit([...active.slice(0, index), ...adding, ...active.slice(index)]);
      set({ selList: "active", selected: new Set(adding) });
    },

    deactivate: (ids) => {
      const drop = new Set(ids);
      commit(get().active.filter((id) => !drop.has(id)));
      set({ selList: "inactive", selected: new Set(ids.filter((id) => get().byId.has(id))) });
    },

    move: (ids, at) => {
      const { active } = get();
      const moving = new Set(ids);
      const ordered = active.filter((id) => moving.has(id));
      const before = active.slice(0, at).filter((id) => !moving.has(id));
      const after = active.slice(at).filter((id) => !moving.has(id));
      commit([...before, ...ordered, ...after]);
    },

    replace: (oldId, newId) => {
      const { active } = get();
      if (active.includes(newId)) commit(active.filter((id) => id !== oldId));
      else commit(active.map((id) => (id === oldId ? newId : id)));
    },

    replaceList: (list) => {
      // What is already known of an entry stays, so a mod that is not installed keeps what it
      // can be fetched by.
      const info = new Map(get().entryInfo);
      for (const e of list) {
        const known = Object.fromEntries(Object.entries(e).filter(([, v]) => v != null));
        info.set(e.id, { ...info.get(e.id), ...known } as E);
      }
      set({ entryInfo: info, selected: new Set(), focused: null });
      commit([...new Set(list.map((e) => e.id))]);
    },

    undo: () => {
      const { history, active, future } = get();
      const prev = history[history.length - 1];
      if (!prev) return;
      set({ active: prev, history: history.slice(0, -1), future: [active, ...future] });
      recheck();
    },

    redo: () => {
      const { history, active, future } = get();
      const next = future[0];
      if (!next) return;
      set({ active: next, history: [...history, active], future: future.slice(1) });
      recheck();
    },

    revert: () => commit(get().saved),

    sort: async (method) => {
      const r = await shell().run("Sorting…", () => api.orderSort(game, get().active, method));
      if (!r) return;
      commit(r.order);
      const name = (id: string) => get().byId.get(id)?.name ?? id;
      if (r.ignored.length) {
        const first = r.ignored[0];
        shell().toast(
          "info",
          `Sorted. ${r.ignored.length} conflicting rule${r.ignored.length > 1 ? "s were" : " was"} skipped, e.g. "${name(first.before)} before ${name(first.after)}" (${first.source}).`,
        );
      } else {
        shell().toast("success", r.moved ? `Sorted: ${r.moved} ${r.moved > 1 ? noun.many : noun.one} moved.` : "Already in order.");
      }
    },

    select: (list, id, mode, visible) => {
      const { selected, selList, anchor } = get();
      if (mode === "single" || list !== selList) {
        set({ selList: list, selected: new Set([id]), anchor: id, focused: id });
        return;
      }
      if (mode === "toggle") {
        const next = new Set(selected);
        if (next.has(id)) next.delete(id);
        else next.add(id);
        set({ selected: next, anchor: id, focused: id });
        return;
      }
      const a = anchor ? visible.indexOf(anchor) : -1;
      const b = visible.indexOf(id);
      if (a < 0 || b < 0) {
        set({ selected: new Set([id]), anchor: id, focused: id });
        return;
      }
      const [lo, hi] = a < b ? [a, b] : [b, a];
      set({ selected: new Set(visible.slice(lo, hi + 1)), focused: id });
    },

    setSelection: (list, ids) => set({ selList: list, selected: new Set(ids), focused: ids[ids.length - 1] ?? null }),
    focus: (id) => set({ focused: id }),
  };
}

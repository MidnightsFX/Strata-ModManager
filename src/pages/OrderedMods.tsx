import { useMemo, useState } from "react";
import {
  ArrowDownToLine,
  ArrowUpToLine,
  ChevronDown,
  ChevronUp,
  FolderOpen,
  Minus,
  Plus,
  Redo2,
  RefreshCw,
  RotateCcw,
  Save,
  Search,
  Sparkles,
  Undo2,
} from "lucide-react";
import { api } from "../api";
import type { DragState } from "../mods/drag";
import { isDirty, type ListName } from "../mods/ordered";
import { DragGhost, fullIndex, ModList } from "../mods/OrderedList";
import { gameUi, type ModFilter, type OrderedModsUi } from "../games/registry";
import { Dropdown, openContextMenu, SeverityIcon, type MenuItem } from "../components/ui";
import { useShell } from "../shell/store";

const NO_LOOK = {};
const ALL: ModFilter = { value: "all", label: "All mods", test: () => true };
const PROBLEMS: ModFilter = {
  value: "issues",
  label: "With problems",
  test: (m, issues) => !m || !!m.problem || !!issues?.some((i) => i.severity !== "info"),
};

/** The Mods page of a game whose profile is an ordered list: inactive mods, the load order, and the selected mod. */
export function OrderedModsPage() {
  const ui = gameUi(useShell((s) => s.game)).ordered!;
  const store = ui.store;
  const s = store();
  const look = ui.useLook?.() ?? NO_LOOK;
  const dirty = isDirty(s);
  const filters = useMemo(() => [ALL, ...ui.filters, PROBLEMS], [ui]);

  const activeSet = useMemo(() => new Set(s.active), [s.active]);
  const positions = useMemo(() => new Map(s.active.map((id, i) => [id, i])), [s.active]);
  const sortedMods = useMemo(() => [...s.mods].sort((a, b) => a.name.localeCompare(b.name, undefined, { sensitivity: "base" })), [s.mods]);

  const matches = useMemo(() => {
    const q = s.search.trim().toLowerCase();
    const filter = filters.find((f) => f.value === s.filter) ?? filters[0];
    return (id: string) => {
      const m = s.byId.get(id);
      if (q) {
        const name = m?.name ?? s.entryInfo.get(id)?.name ?? "";
        const hay = `${name} ${id} ${m?.authors.join(" ") ?? ""} ${(m && ui.searchText?.(m)) ?? ""}`.toLowerCase();
        if (!hay.includes(q)) return false;
      }
      return filter.test(m, s.issuesByMod.get(id));
    };
  }, [s.search, s.filter, s.byId, s.entryInfo, s.issuesByMod, filters, ui]);

  const inactiveIds = useMemo(() => sortedMods.filter((m) => !activeSet.has(m.key) && matches(m.key)).map((m) => m.key), [sortedMods, activeSet, matches]);
  const activeIds = useMemo(() => s.active.filter(matches), [s.active, matches]);

  const onDrop = (d: DragState) => {
    if (d.over === "active") {
      const at = fullIndex(store.getState().active, d.index);
      if (d.from === "active") s.move(d.ids, at);
      else s.activate(d.ids, at);
    } else if (d.over === "inactive" && d.from === "active") {
      s.deactivate(d.ids);
    }
  };

  const rowMenu = (e: React.MouseEvent, id: string, list: ListName) => {
    const st = store.getState();
    if (!(st.selList === list && st.selected.has(id))) st.setSelection(list, [id]);
    const sel = store.getState().selected;
    const ids = (list === "active" ? st.active : inactiveIds).filter((x) => sel.has(x));
    const m = ids.length === 1 ? st.byId.get(id) : undefined;
    const items: MenuItem[] =
      list === "active"
        ? [
            { label: ids.length === 1 ? "Deactivate" : `Deactivate ${ids.length} mods`, icon: <Minus size={14} />, onClick: () => st.deactivate(ids) },
            { label: "Move to top", icon: <ArrowUpToLine size={14} />, onClick: () => st.move(ids, 0) },
            { label: "Move to bottom", icon: <ArrowDownToLine size={14} />, onClick: () => st.move(ids, st.active.length) },
          ]
        : [{ label: ids.length === 1 ? "Activate" : `Activate ${ids.length} mods`, icon: <Plus size={14} />, onClick: () => st.activate(ids) }];
    if (m?.folders[0]) items.push({ separator: true }, { label: "Open folder", icon: <FolderOpen size={14} />, onClick: () => api.openFolder(m.folders[0]) });
    const more = ui.menu?.(ids, list) ?? [];
    if (more.length) items.push({ separator: true }, ...more);
    openContextMenu(e, items);
  };

  const activeKeys = (e: React.KeyboardEvent, sel: string[]) => {
    if (!sel.length) return false;
    if (e.key === "Delete" || e.key === "Backspace") {
      s.deactivate(sel);
      return true;
    }
    if (e.altKey && (e.key === "ArrowUp" || e.key === "ArrowDown")) {
      const first = s.active.indexOf(sel[0]);
      const last = s.active.indexOf(sel[sel.length - 1]);
      s.move(sel, e.key === "ArrowUp" ? Math.max(0, first - 1) : Math.min(s.active.length, last + 2));
      return true;
    }
    return false;
  };

  const counts = useMemo(() => {
    const c = { error: 0, warning: 0, info: 0 };
    for (const i of s.issues) c[i.severity]++;
    return c;
  }, [s.issues]);

  const narrowed = s.search || s.filter !== "all";
  return (
    <>
      <div className="toolbar">
        <div className="search">
          <Search size={14} />
          <input
            id="page-search"
            className="input"
            placeholder="Search mods, authors, ids…"
            value={s.search}
            onChange={(e) => s.setSearch(e.target.value)}
            onKeyDown={(e) => e.key === "Escape" && s.setSearch("")}
          />
        </div>
        <select className="select" value={s.filter} onChange={(e) => s.setFilter(e.target.value)}>
          {filters.map((f) => (
            <option key={f.value} value={f.value}>
              {f.label}
            </option>
          ))}
        </select>
        <span className="grow" />
        <button className="btn ghost icon" title="Undo (Ctrl+Z)" disabled={!s.history.length} onClick={s.undo}>
          <Undo2 size={16} />
        </button>
        <button className="btn ghost icon" title="Redo (Ctrl+Y)" disabled={!s.future.length} onClick={s.redo}>
          <Redo2 size={16} />
        </button>
        <button className="btn ghost icon" title="Rescan mod folders (F5)" onClick={() => ui.rescan()}>
          <RefreshCw size={15} />
        </button>
        {ui.sort && (
          <>
            <span className="sep" />
            <div className="btn-group">
              <button className="btn" onClick={() => s.sort()} title={ui.sort.title}>
                <Sparkles size={15} /> Auto-sort
              </button>
              {ui.sort.methods.length > 0 && (
                <Dropdown
                  align="right"
                  button={(toggle) => (
                    <button className="btn" onClick={toggle} title="Sort options">
                      <ChevronDown size={14} />
                    </button>
                  )}
                  items={[{ heading: "Sort once" }, ...ui.sort.methods.map((m) => ({ label: m.label, onClick: () => s.sort(m.value) }))]}
                />
              )}
            </div>
          </>
        )}
        <button className="btn ghost" disabled={!dirty} onClick={s.revert} title="Undo all changes since the last save">
          <RotateCcw size={14} /> Revert
        </button>
        <button className={`btn${dirty ? " primary" : ""}`} disabled={!dirty} onClick={() => ui.save()} title="Save (Ctrl+S)">
          <Save size={14} /> {dirty ? "Save" : "Saved"}
        </button>
      </div>
      {ui.Banners && <ui.Banners />}
      <div className="mods-body">
        <div className="pane">
          <div className="pane-head">
            Inactive <span className="count">{inactiveIds.length}</span>
          </div>
          <ModList
            store={store}
            name="inactive"
            ids={inactiveIds}
            look={look}
            empty={narrowed ? "No inactive mods match." : "Every installed mod is active."}
            onDrop={onDrop}
            onActivate={(ids) => s.activate(ids)}
            onContextMenu={(e, id) => rowMenu(e, id, "inactive")}
          />
        </div>
        <div className="pane">
          <div className="pane-head">
            Active <span className="count">{s.active.length}</span>
            {dirty && <span className="dirty-dot" title="Unsaved changes" />}
            <span className="grow" />
            <span className="row" style={{ gap: 10, fontWeight: 400, fontSize: 12 }}>
              {(["error", "warning"] as const).map(
                (sev) =>
                  counts[sev] > 0 && (
                    <span key={sev} className="row" style={{ gap: 4 }}>
                      <SeverityIcon severity={sev} size={13} /> {counts[sev]}
                    </span>
                  ),
              )}
            </span>
          </div>
          <ModList
            store={store}
            name="active"
            ids={activeIds}
            positions={positions}
            look={look}
            empty={narrowed ? "No active mods match." : "Drag mods here or double-click them to activate."}
            onDrop={onDrop}
            onActivate={(ids) => s.deactivate(ids)}
            onContextMenu={(e, id) => rowMenu(e, id, "active")}
            onKey={activeKeys}
          />
          <IssuesPanel ui={ui} counts={counts} />
        </div>
        <div className="pane details">
          <ui.Details />
        </div>
      </div>
      <DragGhost />
    </>
  );
}

function IssuesPanel({ ui, counts }: { ui: OrderedModsUi; counts: { error: number; warning: number; info: number } }) {
  const s = ui.store();
  const [open, setOpen] = useState(true);
  const [showInfo, setShowInfo] = useState(false);
  const shown = s.issues.filter((i) => showInfo || i.severity !== "info");
  const fixable = s.issues.filter((i) => i.kind === "dependencyDisabled" && i.other);
  const total = counts.error + counts.warning;

  const fixAll = async () => {
    s.activate([...new Set(fixable.map((i) => i.other!))]);
    if (ui.sort) await ui.store.getState().sort();
  };

  if (!s.issues.length) {
    return (
      <div className="issues">
        <div className="issues-head" style={{ cursor: "default" }}>
          <span style={{ color: "var(--success)" }}>●</span>
          <span className="dim">No problems found in this load order.</span>
        </div>
      </div>
    );
  }
  const stop = (f: () => void) => (e: React.MouseEvent) => {
    e.stopPropagation();
    f();
  };
  return (
    <div className="issues" style={{ maxHeight: open ? "34%" : undefined }}>
      <div className="issues-head" onClick={() => setOpen(!open)}>
        {open ? <ChevronDown size={14} /> : <ChevronUp size={14} />}
        <span style={{ fontWeight: 600 }}>{total ? `${total} problem${total > 1 ? "s" : ""}` : "No problems"}</span>
        {counts.info > 0 && (
          <span className="faint" style={{ fontSize: 12 }}>
            · {counts.info} suggestion{counts.info > 1 ? "s" : ""}
          </span>
        )}
        <span className="grow" />
        {ui.IssuesBar && (
          <span className="row" style={{ gap: 6 }} onClick={(e) => e.stopPropagation()}>
            <ui.IssuesBar />
          </span>
        )}
        {fixable.length > 0 && (
          <button className="btn small" onClick={stop(fixAll)}>
            {ui.sort ? "Activate missing & sort" : "Activate missing"}
          </button>
        )}
        {counts.info > 0 && (
          <button
            className="btn ghost small"
            onClick={stop(() => {
              setShowInfo(!showInfo);
              setOpen(true);
            })}
          >
            {showInfo ? "Hide suggestions" : "Show suggestions"}
          </button>
        )}
      </div>
      {open && (
        <div className="issues-list">
          {shown.map((i, n) => {
            const key = i.key ?? "";
            const name = s.byId.get(key)?.name ?? s.entryInfo.get(key)?.name ?? key;
            return (
              <div key={n} className="issue" onClick={() => s.setSelection(s.active.includes(key) ? "active" : "inactive", [key])}>
                <SeverityIcon severity={i.severity} />
                <div className="issue-text">
                  <span className="issue-mod">{name}</span> <span className="dim">{i.message}</span>
                </div>
                {ui.IssueActions && (
                  <span onClick={(e) => e.stopPropagation()}>
                    <ui.IssueActions issue={i} />
                  </span>
                )}
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}

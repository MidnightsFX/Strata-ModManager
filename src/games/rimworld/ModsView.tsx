import { useMemo, useRef, useState } from "react";
import {
  ArrowDownToLine,
  ArrowUpToLine,
  Bell,
  BellOff,
  ChevronDown,
  ChevronUp,
  Copy,
  ExternalLink,
  FolderOpen,
  ListOrdered,
  Minus,
  Plus,
  Redo2,
  RefreshCw,
  RotateCcw,
  Save,
  Search,
  Sparkles,
  Trash2,
  Undo2,
} from "lucide-react";
import { api, workshopUrl } from "../../api";
import { rw, type ModInfo } from "./api";
import type { DragState } from "./drag";
import { isDirty, useRimWorld, versionWarned, type Filter } from "./store";
import { fullIndex, ModList } from "./ModList";
import { confirmUnsubscribe, IssueActions, ModDetails } from "./ModDetails";
import { RulesDialog } from "./RulesDialog";
import { Dropdown, openContextMenu, SeverityIcon, type MenuItem } from "../../components/ui";
import { useShell } from "../../shell/store";

const shell = () => useShell.getState();

const FILTERS: { value: Filter; label: string }[] = [
  { value: "all", label: "All mods" },
  { value: "workshop", label: "Steam Workshop" },
  { value: "local", label: "Local & SteamCMD" },
  { value: "official", label: "Game & expansions" },
  { value: "issues", label: "With problems" },
  { value: "outdated", label: "Not marked for this version" },
];

export function ModsView() {
  const s = useRimWorld();
  const dirty = isDirty(s);
  const searchRef = useRef<HTMLInputElement>(null);
  const [rulesFor, setRulesFor] = useState<ModInfo | null>(null);

  const activeSet = useMemo(() => new Set(s.active), [s.active]);
  const positions = useMemo(() => new Map(s.active.map((id, i) => [id, i])), [s.active]);
  const sortedMods = useMemo(
    () => [...s.mods].sort((a, b) => a.name.localeCompare(b.name, undefined, { sensitivity: "base" })),
    [s.mods],
  );

  const matches = useMemo(() => {
    const q = s.search.trim().toLowerCase();
    const filter = s.filter;
    return (id: string) => {
      const m = s.byId.get(id);
      if (q) {
        const name = m?.name ?? s.entryInfo.get(id)?.name ?? "";
        const hay = `${name} ${id} ${m?.authors.join(" ") ?? ""} ${m?.workshopId ?? ""}`.toLowerCase();
        if (!hay.includes(q)) return false;
      }
      switch (filter) {
        case "workshop":
          return m?.source === "workshop";
        case "local":
          return m?.source === "local" || m?.source === "steamCmd";
        case "official":
          return m?.source === "core" || m?.source === "dlc";
        case "issues":
          return !m || !!m.problem || (s.issuesByMod.get(id)?.some((i) => i.severity !== "info") ?? false);
        case "outdated":
          return !!m && !m.supportsCurrent;
        default:
          return true;
      }
    };
  }, [s.search, s.filter, s.byId, s.entryInfo, s.issuesByMod]);

  const inactiveIds = useMemo(
    () => sortedMods.filter((m) => !activeSet.has(m.id) && matches(m.id)).map((m) => m.id),
    [sortedMods, activeSet, matches],
  );
  const activeIds = useMemo(() => s.active.filter(matches), [s.active, matches]);

  const onDrop = (d: DragState) => {
    if (d.over === "active") {
      const at = fullIndex(useRimWorld.getState().active, d.index);
      if (d.from === "active") s.move(d.ids, at);
      else s.activate(d.ids, at);
    } else if (d.over === "inactive" && d.from === "active") {
      s.deactivate(d.ids);
    }
  };

  const gameDiffers = useMemo(() => {
    if (!s.profile || s.profile.isolated || !s.gameList) return false;
    const usable = (ids: string[]) => ids.filter((id) => s.byId.has(id) && !s.byId.get(id)!.problem);
    const a = usable(s.gameList);
    const b = usable(s.saved);
    return a.length !== b.length || a.some((x, i) => x !== b[i]);
  }, [s.profile, s.gameList, s.saved, s.byId]);

  const rowMenu = (e: React.MouseEvent, id: string, list: "active" | "inactive") => {
    const st = useRimWorld.getState();
    if (!(st.selList === list && st.selected.has(id))) st.setSelection(list, [id]);
    const sel = useRimWorld.getState().selected;
    const ids = (list === "active" ? st.active : inactiveIds).filter((x) => sel.has(x));
    const m = st.byId.get(id);
    const one = ids.length === 1;
    const items: MenuItem[] =
      list === "active"
        ? [
            { label: one ? "Deactivate" : `Deactivate ${ids.length} mods`, icon: <Minus size={14} />, onClick: () => st.deactivate(ids) },
            { label: "Move to top", icon: <ArrowUpToLine size={14} />, onClick: () => st.move(ids, 0) },
            { label: "Move to bottom", icon: <ArrowDownToLine size={14} />, onClick: () => st.move(ids, st.active.length) },
          ]
        : [{ label: one ? "Activate" : `Activate ${ids.length} mods`, icon: <Plus size={14} />, onClick: () => st.activate(ids) }];
    if (one && m) {
      items.push(
        { separator: true },
        { label: "Your load order rules…", icon: <ListOrdered size={14} />, onClick: () => setRulesFor(m) },
        { label: "Open folder", icon: <FolderOpen size={14} />, onClick: () => api.openFolder(m.path) },
      );
      if (m.workshopId) {
        items.push({ label: "Open Workshop page", icon: <ExternalLink size={14} />, onClick: () => api.openUrl(workshopUrl(m.workshopId!)) });
      }
      items.push({ label: "Copy package id", icon: <Copy size={14} />, onClick: () => navigator.clipboard.writeText(m.packageId) });
    }
    const notMarked = ids
      .map((x) => st.byId.get(x))
      .filter((x): x is ModInfo => !!x && !x.supportsCurrent && x.source !== "core" && x.source !== "dlc");
    if (notMarked.length) {
      const warned = notMarked.filter((x) => versionWarned(st, x));
      items.push(
        { separator: true },
        warned.length
          ? {
              label: warned.length === 1 ? "Dismiss the version warning" : `Dismiss ${warned.length} version warnings`,
              icon: <BellOff size={14} />,
              onClick: () => st.dismissVersionWarning(warned.map((x) => x.id), true),
            }
          : {
              label: notMarked.length === 1 ? "Warn about the game version again" : `Warn about ${notMarked.length} mods' game version again`,
              icon: <Bell size={14} />,
              onClick: () => st.dismissVersionWarning(notMarked.map((x) => x.id), false),
            },
      );
    }
    const workshop = ids.filter((x) => st.byId.get(x)?.source === "workshop");
    if (workshop.length) {
      items.push(
        { separator: true },
        {
          label: workshop.length === 1 ? "Unsubscribe…" : `Unsubscribe from ${workshop.length} mods…`,
          icon: <Trash2 size={14} />,
          danger: true,
          disabled: !!useShell.getState().busy,
          onClick: () => confirmUnsubscribe(workshop),
        },
      );
    }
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
    let error = 0;
    let warning = 0;
    let info = 0;
    for (const i of s.issues) {
      if (i.severity === "error") error++;
      else if (i.severity === "warning") warning++;
      else info++;
    }
    return { error, warning, info };
  }, [s.issues]);

  return (
    <>
      <div className="toolbar">
        <div className="search">
          <Search size={14} />
          <input
            ref={searchRef}
            id="mod-search"
            className="input"
            placeholder="Search mods, authors, ids…"
            value={s.search}
            onChange={(e) => s.setSearch(e.target.value)}
            onKeyDown={(e) => e.key === "Escape" && s.setSearch("")}
          />
        </div>
        <select className="select" value={s.filter} onChange={(e) => s.setFilter(e.target.value as Filter)}>
          {FILTERS.map((f) => (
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
        <button className="btn ghost icon" title="Rescan mod folders (F5)" onClick={() => s.rescan()}>
          <RefreshCw size={15} />
        </button>
        <span className="sep" />
        <div className="btn-group">
          <button className="btn" onClick={() => s.autoSort()} title="Sort by dependencies and load order rules">
            <Sparkles size={15} /> Auto-sort
          </button>
          <Dropdown
            align="right"
            button={(toggle) => (
              <button className="btn" onClick={toggle} title="Sort options">
                <ChevronDown size={14} />
              </button>
            )}
            items={[
              { heading: "Sort once" },
              { label: "Alphabetical within the rules", onClick: () => s.autoSort("alphabetical") },
              { label: "Keep my order, fix only what's needed", onClick: () => s.autoSort("keepOrder") },
            ]}
          />
        </div>
        <button className="btn ghost" disabled={!dirty} onClick={s.revert} title="Undo all changes since the last save">
          <RotateCcw size={14} /> Revert
        </button>
        <button className={`btn${dirty ? " primary" : ""}`} disabled={!dirty} onClick={() => s.save()} title="Save (Ctrl+S)">
          <Save size={14} /> {dirty ? "Save" : "Saved"}
        </button>
      </div>
      {gameDiffers && (
        <div className="banner">
          <span className="grow">
            RimWorld's mod list differs from this profile. It was changed in the game or by another tool.
          </span>
          <button className="btn small" onClick={() => s.gameList && s.setActive(s.gameList)}>
            Take the game's list
          </button>
          <button
            className="btn small"
            onClick={async () => {
              if (!s.profile) return;
              await shell().run("Writing mod list…", () => rw.applyProfile(s.profile!.id));
              await s.refreshGameList();
            }}
          >
            Write this profile to the game
          </button>
        </div>
      )}
      {s.env && s.env.problems.length > 0 && (
        <div className="banner error">
          <span className="grow">{s.env.problems[0]}</span>
          <button className="btn small" onClick={() => shell().setView("settings")}>
            Open settings
          </button>
        </div>
      )}
      <div className="mods-body">
        <div className="pane">
          <div className="pane-head">
            Inactive <span className="count">{inactiveIds.length}</span>
          </div>
          <ModList
            name="inactive"
            ids={inactiveIds}
            empty={s.search || s.filter !== "all" ? "No inactive mods match." : "Every installed mod is active."}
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
              {counts.error > 0 && (
                <span className="row" style={{ gap: 4 }}>
                  <SeverityIcon severity="error" size={13} /> {counts.error}
                </span>
              )}
              {counts.warning > 0 && (
                <span className="row" style={{ gap: 4 }}>
                  <SeverityIcon severity="warning" size={13} /> {counts.warning}
                </span>
              )}
            </span>
          </div>
          <ModList
            name="active"
            ids={activeIds}
            positions={positions}
            empty={s.search || s.filter !== "all" ? "No active mods match." : "Drag mods here or double-click them to activate."}
            onDrop={onDrop}
            onActivate={(ids) => s.deactivate(ids)}
            onContextMenu={(e, id) => rowMenu(e, id, "active")}
            onKey={activeKeys}
          />
          <IssuesPanel counts={counts} />
        </div>
        <div className="pane details">
          <ModDetails />
        </div>
      </div>
      {rulesFor && <RulesDialog mod={rulesFor} onClose={() => setRulesFor(null)} />}
    </>
  );
}

function IssuesPanel({ counts }: { counts: { error: number; warning: number; info: number } }) {
  const s = useRimWorld();
  const busy = useShell((x) => x.busy);
  const [open, setOpen] = useState(true);
  const [showInfo, setShowInfo] = useState(false);
  const shown = s.issues.filter((i) => showInfo || i.severity !== "info");
  const fixable = s.issues.filter((i) => i.kind === "missingDependency" && i.installed && i.otherId);
  const downloadable = [
    ...new Set(
      s.issues
        .filter((i) => (i.kind === "notInstalled" || (i.kind === "missingDependency" && !i.installed)) && i.workshopId)
        .map((i) => i.workshopId!),
    ),
  ];
  const total = counts.error + counts.warning;

  const fixAll = async () => {
    const ids = [...new Set(fixable.map((i) => i.otherId!))];
    s.activate(ids);
    await s.autoSort();
  };

  const downloadMissing = async () => {
    const r = await shell().run(`Downloading ${downloadable.length} mods with SteamCMD…`, () => rw.steamcmdDownload(downloadable));
    if (!r) return;
    const failed = r.filter((o) => !o.ok);
    shell().toast(failed.length ? "error" : "success", `Downloaded ${r.length - failed.length} of ${r.length}.${failed.length ? ` Failed: ${failed.map((f) => f.id).join(", ")}` : ""}`);
    await s.rescan();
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
        {downloadable.length > 0 && (
          <button
            className="btn small primary"
            title="Subscribe through Steam, wait for the downloads, then activate and sort"
            disabled={!!busy}
            onClick={async (e) => {
              e.stopPropagation();
              const r = await s.subscribe(downloadable, { activate: true });
              if (r?.some((o) => o.ok)) await s.autoSort();
            }}
          >
            Subscribe to {downloadable.length} missing
          </button>
        )}
        {downloadable.length > 0 && s.steamcmd?.installed && (
          <button
            className="btn small"
            title="Download the missing mods with SteamCMD, without subscribing"
            disabled={!!busy}
            onClick={(e) => {
              e.stopPropagation();
              downloadMissing();
            }}
          >
            SteamCMD
          </button>
        )}
        {fixable.length > 0 && (
          <button
            className="btn small"
            onClick={(e) => {
              e.stopPropagation();
              fixAll();
            }}
          >
            Activate missing & sort
          </button>
        )}
        {counts.info > 0 && (
          <button
            className="btn ghost small"
            onClick={(e) => {
              e.stopPropagation();
              setShowInfo(!showInfo);
              setOpen(true);
            }}
          >
            {showInfo ? "Hide suggestions" : "Show suggestions"}
          </button>
        )}
      </div>
      {open && (
        <div className="issues-list">
          {shown.map((i, n) => {
            const name = s.byId.get(i.modId)?.name ?? s.entryInfo.get(i.modId)?.name ?? i.modId;
            return (
              <div
                key={n}
                className="issue"
                onClick={() => s.setSelection(s.active.includes(i.modId) ? "active" : "inactive", [i.modId])}
              >
                <SeverityIcon severity={i.severity} />
                <div className="issue-text">
                  <span className="issue-mod">{name}</span> <span className="dim">{i.message}</span>
                </div>
                <span onClick={(e) => e.stopPropagation()}>
                  <IssueActions issue={i} />
                </span>
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}

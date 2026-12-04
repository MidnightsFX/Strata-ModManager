import { memo, useEffect, useRef } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import { convertFileSrc } from "@tauri-apps/api/core";
import { Clock, CloudDownload, Crown, Folder, Gem, HardDriveDownload, HelpCircle } from "lucide-react";
import { sourceOf, type Issue, type ModRow, type ModSource } from "./api";
import { beginDrag, registerList, rowHeight, useDrag, visibleOf, type DragState } from "./drag";
import { useAppearance } from "../../appearance";
import { useRimWorld, versionWarned, type ListName } from "./store";
import { SeverityIcon } from "../../components/ui";

export function SourceIcon({ source, size = 14 }: { source?: ModSource; size?: number }) {
  switch (source) {
    case "core":
      return <Crown size={size} />;
    case "dlc":
      return <Gem size={size} />;
    case "local":
      return <Folder size={size} />;
    case "workshop":
      return <CloudDownload size={size} />;
    case "steamCmd":
      return <HardDriveDownload size={size} />;
    default:
      return <HelpCircle size={size} />;
  }
}

export const sourceLabel: Record<ModSource, string> = {
  core: "Base game",
  dlc: "Expansion",
  local: "Local mod",
  workshop: "Steam Workshop",
  steamCmd: "SteamCMD download",
};

function worst(issues?: Issue[]): Issue["severity"] | null {
  if (!issues?.length) return null;
  if (issues.some((i) => i.severity === "error")) return "error";
  if (issues.some((i) => i.severity === "warning")) return "warning";
  return "info";
}

interface RowProps {
  id: string;
  mod?: ModRow;
  fallbackName?: string | null;
  index?: number;
  top: number;
  /** Rows are zoomed, so `top` is divided back by the zoom to land at the virtualizer's offset. */
  scale: number;
  selected: boolean;
  focused: boolean;
  dragging: boolean;
  issues?: Issue[];
  list: ListName;
  /** Not marked for the installed game version, and the warning isn't dismissed. */
  outdated: boolean;
  onPointerDown: (e: React.PointerEvent, id: string) => void;
  onClick: (e: React.MouseEvent, id: string) => void;
  onDoubleClick: (id: string) => void;
  onContextMenu: (e: React.MouseEvent, id: string) => void;
}

const Row = memo(function Row(p: RowProps) {
  const sev = worst(p.issues);
  const m = p.mod;
  const cls = ["mod-row", p.selected && "selected", p.focused && "focused", p.dragging && "dragging", !m && "missing"]
    .filter(Boolean)
    .join(" ");
  return (
    <div
      className={cls}
      style={{ top: p.top / p.scale, zoom: p.scale }}
      onPointerDown={(e) => p.onPointerDown(e, p.id)}
      onClick={(e) => p.onClick(e, p.id)}
      onDoubleClick={() => p.onDoubleClick(p.id)}
      onContextMenu={(e) => p.onContextMenu(e, p.id)}
      title={p.issues?.map((i) => i.message).join("\n") || undefined}
    >
      {p.index !== undefined && <span className="mod-index">{p.index + 1}</span>}
      <span className="mod-icon">
        {m?.icon ? <img src={convertFileSrc(m.icon)} loading="lazy" draggable={false} alt="" /> : <SourceIcon source={m && sourceOf(m)} />}
      </span>
      <span className="mod-name">{m?.name ?? p.fallbackName ?? p.id}</span>
      {m && m.authors.length > 0 && <span className="mod-author">{m.authors.join(", ")}</span>}
      <span className="flags">
        {m && p.outdated && p.list === "inactive" && (
          <span title={`Made for ${m.supportedVersions.join(", ") || "unknown versions"}`} className="faint">
            <Clock size={13} />
          </span>
        )}
        {sev && <SeverityIcon severity={sev} size={14} />}
      </span>
    </div>
  );
});

export function ModList(props: {
  name: ListName;
  ids: string[];
  /** Position of each id in the full active list (for numbering), if this is the active list. */
  positions?: Map<string, number>;
  empty: React.ReactNode;
  onDrop: (d: DragState) => void;
  onActivate: (ids: string[]) => void;
  onContextMenu: (e: React.MouseEvent, id: string) => void;
  onKey?: (e: React.KeyboardEvent, ids: string[]) => boolean;
}) {
  const { name, ids } = props;
  const ref = useRef<HTMLDivElement>(null);
  const idsRef = useRef(ids);
  idsRef.current = ids;

  const byId = useRimWorld((s) => s.byId);
  const entryInfo = useRimWorld((s) => s.entryInfo);
  const issuesByMod = useRimWorld((s) => s.issuesByMod);
  const settings = useRimWorld((s) => s.settings);
  const env = useRimWorld((s) => s.env);
  const selected = useRimWorld((s) => (s.selList === name ? s.selected : null));
  const focused = useRimWorld((s) => (s.selList === name ? s.focused : null));
  const select = useRimWorld((s) => s.select);
  const setSelection = useRimWorld((s) => s.setSelection);
  const drag = useDrag((s) => s.drag);
  const scale = useAppearance((a) => a.installedScale);

  const virt = useVirtualizer({
    count: ids.length,
    getScrollElement: () => ref.current,
    estimateSize: rowHeight,
    overscan: 16,
  });

  useEffect(() => {
    if (!ref.current) return;
    return registerList(name, { el: ref.current, visible: () => idsRef.current });
  }, [name]);

  // Keep the focused row in view when it changes from the keyboard or another list.
  useEffect(() => {
    if (!focused) return;
    const i = idsRef.current.indexOf(focused);
    if (i >= 0) virt.scrollToIndex(i, { align: "auto" });
  }, [focused, virt]);

  const selectedIds = () => {
    const s = useRimWorld.getState();
    return idsRef.current.filter((id) => s.selList === name && s.selected.has(id));
  };

  const onPointerDown = (e: React.PointerEvent, id: string) => {
    if (e.button !== 0) return;
    ref.current?.focus({ preventScroll: true });
    const s = useRimWorld.getState();
    const inSelection = s.selList === name && s.selected.has(id);
    beginDrag(
      e,
      name,
      () => {
        if (!inSelection) {
          setSelection(name, [id]);
          return [id];
        }
        return selectedIds();
      },
      (dragged) => (dragged.length === 1 ? (byId.get(dragged[0])?.name ?? dragged[0]) : `${dragged.length} mods`),
      props.onDrop,
    );
  };

  const onClick = (e: React.MouseEvent, id: string) => {
    const mode = e.shiftKey ? "range" : e.ctrlKey || e.metaKey ? "toggle" : "single";
    select(name, id, mode, idsRef.current);
  };

  const onKeyDown = (e: React.KeyboardEvent) => {
    const list = idsRef.current;
    if (!list.length) return;
    const sel = selectedIds();
    if (props.onKey?.(e, sel)) {
      e.preventDefault();
      return;
    }
    const cur = focused ? list.indexOf(focused) : -1;
    const go = (i: number) => {
      const target = list[Math.max(0, Math.min(list.length - 1, i))];
      select(name, target, e.shiftKey ? "range" : "single", list);
    };
    switch (e.key) {
      case "ArrowDown":
        go(cur + 1);
        break;
      case "ArrowUp":
        go(cur < 0 ? 0 : cur - 1);
        break;
      case "PageDown":
        go(cur + 15);
        break;
      case "PageUp":
        go(cur - 15);
        break;
      case "Home":
        go(0);
        break;
      case "End":
        go(list.length - 1);
        break;
      case "Enter":
        if (sel.length) props.onActivate(sel);
        break;
      case "a":
        if (e.ctrlKey || e.metaKey) setSelection(name, list);
        else return;
        break;
      default:
        return;
    }
    e.preventDefault();
  };

  const draggingIds = drag && drag.from === name ? new Set(drag.ids) : null;
  const showLine = drag && drag.over === name && name === "active";
  const isTarget = drag && drag.over === name && drag.from !== name;

  return (
    <div
      ref={ref}
      className={`list${isTarget ? " drop-target" : ""}`}
      tabIndex={0}
      onKeyDown={onKeyDown}
      onContextMenu={(e) => e.preventDefault()}
    >
      {ids.length === 0 && <div className="list-empty">{props.empty}</div>}
      <div style={{ height: virt.getTotalSize(), position: "relative" }}>
        {virt.getVirtualItems().map((v) => {
          const id = ids[v.index];
          const mod = byId.get(id);
          return (
            <Row
              key={id}
              id={id}
              mod={mod}
              outdated={!!mod && versionWarned({ settings, env }, mod)}
              fallbackName={entryInfo.get(id)?.name}
              index={props.positions?.get(id)}
              top={v.start}
              scale={scale}
              selected={!!selected?.has(id)}
              focused={focused === id}
              dragging={!!draggingIds?.has(id)}
              issues={issuesByMod.get(id)}
              list={name}
              onPointerDown={onPointerDown}
              onClick={onClick}
              onDoubleClick={(rowId) => props.onActivate(selected?.has(rowId) ? selectedIds() : [rowId])}
              onContextMenu={props.onContextMenu}
            />
          );
        })}
        {showLine && <div className="drop-line" style={{ top: Math.min(drag.index, ids.length) * rowHeight() - 1 }} />}
      </div>
    </div>
  );
}

export function DragGhost() {
  const drag = useDrag((s) => s.drag);
  if (!drag) return null;
  return (
    <div className="drag-ghost" style={{ left: drag.x + 14, top: drag.y + 10 }}>
      {drag.label}
    </div>
  );
}

/** Maps an insertion index among visible rows to an index in the full active list. */
export function fullIndex(active: string[], visibleIndex: number): number {
  const visible = visibleOf("active");
  if (visibleIndex < visible.length) {
    const i = active.indexOf(visible[visibleIndex]);
    return i < 0 ? active.length : i;
  }
  if (!visible.length) return active.length;
  return active.indexOf(visible[visible.length - 1]) + 1;
}

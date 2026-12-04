// Pointer-driven drag and drop between the two mod lists. Rows have a fixed height, so the
// drop position comes straight from the pointer's y offset, which works with virtualized lists.

import { create } from "zustand";
import type { ListName } from "./store";
import { useAppearance } from "../../appearance";

const ROW = 32;

/** A row's height on screen: rows are drawn at ROW and zoomed by the installed list's scale. */
export const rowHeight = () => ROW * useAppearance.getState().installedScale;

interface ListReg {
  el: HTMLElement;
  /** Ids currently shown in the list, in display order. */
  visible: () => string[];
}

const lists = new Map<ListName, ListReg>();

export function registerList(name: ListName, reg: ListReg) {
  lists.set(name, reg);
  return () => {
    if (lists.get(name) === reg) lists.delete(name);
  };
}

export interface DragState {
  ids: string[];
  from: ListName;
  label: string;
  x: number;
  y: number;
  over: ListName | null;
  /** Insertion index among the visible rows of `over`. */
  index: number;
}

export const useDrag = create<{ drag: DragState | null }>(() => ({ drag: null }));

function locate(x: number, y: number): { over: ListName | null; index: number } {
  for (const [name, reg] of lists) {
    const r = reg.el.getBoundingClientRect();
    if (x >= r.left && x <= r.right && y >= r.top && y <= r.bottom) {
      const count = reg.visible().length;
      const index = Math.max(0, Math.min(count, Math.round((y - r.top + reg.el.scrollTop) / rowHeight())));
      return { over: name, index };
    }
  }
  return { over: null, index: 0 };
}

/**
 * Starts tracking a possible drag from a pointerdown. The drag begins once the pointer moves a
 * few pixels; `onDrop` gets the target list and the insertion index among its visible rows.
 */
export function beginDrag(
  e: React.PointerEvent,
  from: ListName,
  ids: () => string[],
  label: (ids: string[]) => string,
  onDrop: (d: DragState) => void,
) {
  const startX = e.clientX;
  const startY = e.clientY;
  let started = false;
  let raf = 0;

  const scrollLoop = () => {
    const d = useDrag.getState().drag;
    if (!d) return;
    for (const reg of lists.values()) {
      const r = reg.el.getBoundingClientRect();
      if (d.x < r.left || d.x > r.right) continue;
      const edge = 40;
      if (d.y < r.top + edge && d.y > r.top - 20) reg.el.scrollTop -= Math.ceil((r.top + edge - d.y) / 3);
      else if (d.y > r.bottom - edge && d.y < r.bottom + 20) reg.el.scrollTop += Math.ceil((d.y - (r.bottom - edge)) / 3);
    }
    const loc = locate(d.x, d.y);
    if (loc.over !== d.over || loc.index !== d.index) useDrag.setState({ drag: { ...d, ...loc } });
    raf = requestAnimationFrame(scrollLoop);
  };

  const move = (ev: PointerEvent) => {
    if (!started) {
      if (Math.abs(ev.clientX - startX) + Math.abs(ev.clientY - startY) < 5) return;
      started = true;
      const dragged = ids();
      useDrag.setState({ drag: { ids: dragged, from, label: label(dragged), x: ev.clientX, y: ev.clientY, ...locate(ev.clientX, ev.clientY) } });
      raf = requestAnimationFrame(scrollLoop);
      document.body.style.cursor = "grabbing";
      return;
    }
    const d = useDrag.getState().drag;
    if (d) useDrag.setState({ drag: { ...d, x: ev.clientX, y: ev.clientY, ...locate(ev.clientX, ev.clientY) } });
  };

  const end = (ev: PointerEvent) => {
    window.removeEventListener("pointermove", move);
    window.removeEventListener("pointerup", end);
    window.removeEventListener("keydown", cancel);
    cancelAnimationFrame(raf);
    document.body.style.cursor = "";
    const d = useDrag.getState().drag;
    useDrag.setState({ drag: null });
    if (started && d && ev.type === "pointerup") onDrop({ ...d, ...locate(ev.clientX, ev.clientY) });
  };

  const cancel = (ev: KeyboardEvent) => {
    if (ev.key === "Escape") end(new PointerEvent("pointercancel"));
  };

  window.addEventListener("pointermove", move);
  window.addEventListener("pointerup", end);
  window.addEventListener("keydown", cancel);
}

export function visibleOf(name: ListName): string[] {
  return lists.get(name)?.visible() ?? [];
}

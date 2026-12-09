import { MoreHorizontal } from "lucide-react";
import { useCallback, useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { useShell } from "../shell/store";
import { dropdownItems, MenuList, useDismiss, type MenuItem } from "./ui";

/** Set on a toolbar item that is moved into the "…" menu. */
const MOVED = "data-overflow";

type Tone = "" | "primary" | "primary-outline";

interface Overflow {
  moved: Element[];
  tone: Tone;
  /** What the moved items show, so the menu is drawn again when that changes. */
  look: string;
}

const NONE: Overflow = { moved: [], tone: "", look: "" };

/**
 * A page's top bar. When its items do not fit, the ones after its `.grow` spacer move into a "…"
 * menu at its end, the last one first. The menu clicks the moved buttons themselves, so their own
 * state, dialogs and menus work as usual. The "…" button is orange when it holds an orange action.
 */
export function Toolbar({ children }: { children: ReactNode }) {
  const row = useRef<HTMLDivElement>(null);
  const more = useRef<HTMLDivElement>(null);
  const [overflow, setOverflow] = useState<Overflow>(NONE);
  const [open, setOpen] = useState(false);
  const close = useCallback(() => setOpen(false), []);

  useLayoutEffect(() => {
    const el = row.current!;
    const fit = () => {
      const next = measure(el, more.current!);
      const same = (prev: Overflow) => prev.look === next.look && prev.tone === next.tone && prev.moved.length === next.moved.length && prev.moved.every((e, i) => e === next.moved[i]);
      setOverflow((prev) => (same(prev) ? prev : next));
    };
    fit();
    const resized = new ResizeObserver(fit);
    resized.observe(el);
    // Labels, buttons coming and going, and primary buttons turning orange all change what fits.
    const changed = new MutationObserver(fit);
    changed.observe(el, { subtree: true, childList: true, characterData: true, attributes: true, attributeFilter: ["class", "disabled"] });
    return () => {
      resized.disconnect();
      changed.disconnect();
    };
  }, []);

  useEffect(() => {
    if (!overflow.moved.length) setOpen(false);
  }, [overflow.moved.length]);

  return (
    <div ref={row} className="toolbar">
      {children}
      <div ref={more} className="toolbar-more">
        <button className={`btn icon ${overflow.tone || "ghost"}`} title="More" aria-label="More actions" onClick={() => setOpen((o) => !o)}>
          <MoreHorizontal size={16} />
        </button>
        {open && <OverflowMenu anchor={more} items={menuItems(overflow.moved)} onClose={close} />}
      </div>
    </div>
  );
}

function OverflowMenu({ anchor, items, onClose }: { anchor: React.RefObject<HTMLDivElement | null>; items: MenuItem[]; onClose: () => void }) {
  useDismiss(anchor, onClose);
  // The Workshop's site is a window of its own over the page, which would cover the menu.
  useEffect(() => {
    const { modalOpened, modalClosed } = useShell.getState();
    modalOpened();
    return modalClosed;
  }, []);
  return (
    <div className="menu" style={{ right: 0, top: "calc(100% + 4px)" }}>
      <MenuList items={items} onDone={onClose} />
    </div>
  );
}

/** Puts every item back, then moves items into the menu from the end until the row fits. */
function measure(row: HTMLElement, more: HTMLElement): Overflow {
  // Dialogs that toolbar items open are drawn inside the row but float over the page.
  const items = [...row.children].filter((c) => c !== more && !["fixed", "absolute"].includes(getComputedStyle(c).position));
  for (const c of items) c.removeAttribute(MOVED);
  more.removeAttribute("data-shown");
  const start = items.findIndex((c) => c.classList.contains("grow")) + 1;
  if (start === 0 || !spills(row, items)) return NONE;

  more.setAttribute("data-shown", "");
  const shown = [...items, more];
  let first = items.length;
  while (first > start && movable(items[first - 1]) && spills(row, shown)) items[--first].setAttribute(MOVED, "");
  // A separator is not left at the end of the row.
  while (first > start && items[first - 1].classList.contains("sep")) items[--first].setAttribute(MOVED, "");
  const moved = items.slice(first);
  if (!menuItems(moved).length) {
    for (const c of moved) c.removeAttribute(MOVED);
    more.removeAttribute("data-shown");
    return NONE;
  }

  const has = (cls: string) => moved.some((c) => c.matches(`${cls}:not(:disabled)`) || c.querySelector(`${cls}:not(:disabled)`));
  const tone: Tone = has(".btn.primary") ? "primary" : has(".btn.primary-outline") ? "primary-outline" : "";
  return { moved, tone, look: moved.map((c) => c.outerHTML).join("") };
}

/** Whether a shown item reaches past the row's content edge. */
function spills(row: HTMLElement, items: Element[]): boolean {
  const edge = row.getBoundingClientRect().right - parseFloat(getComputedStyle(row).paddingRight);
  return items.some((c) => c.getBoundingClientRect().right > edge + 0.5);
}

/** Fields stay in the row (they narrow instead); buttons, menus and notes can move. */
function movable(el: Element): boolean {
  return !el.matches(".search, select, input, label.check");
}

function menuItems(moved: Element[]): MenuItem[] {
  const out: MenuItem[] = [];
  const add = (el: Element) => {
    if (el.classList.contains("sep")) {
      out.push({ separator: true });
    } else if (dropdownItems.has(el)) {
      const items = dropdownItems.get(el)!;
      out.push({ separator: true }, ...(items[0]?.heading ? [] : [{ heading: name(el.querySelector("button")) }]), ...items, { separator: true });
    } else if (el instanceof HTMLButtonElement) {
      const svg = el.querySelector("svg");
      out.push({
        label: name(el),
        icon: svg ? <span className="menu-icon" dangerouslySetInnerHTML={{ __html: svg.outerHTML }} /> : undefined,
        disabled: el.disabled,
        danger: el.classList.contains("danger"),
        accent: el.classList.contains("primary") || el.classList.contains("primary-outline"),
        onClick: () => el.click(),
      });
    } else if (el.querySelector("button")) {
      for (const c of el.children) add(c);
    } else if (el.textContent?.trim()) {
      out.push({ note: el.textContent.trim() });
    }
  };
  for (const el of moved) add(el);
  const items: MenuItem[] = [];
  for (const it of out) if (!it.separator || (items.length && !items[items.length - 1].separator)) items.push(it);
  if (items[items.length - 1]?.separator) items.pop();
  return items;
}

/** A button's text, or what its tooltip says for an icon button. */
function name(el: Element | null): string {
  if (!el) return "";
  return el.textContent?.trim() || el.getAttribute("title") || el.getAttribute("aria-label") || "";
}

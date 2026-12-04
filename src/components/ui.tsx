import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { create } from "zustand";
import { AlertTriangle, CheckCircle2, Info, Loader2, XCircle } from "lucide-react";
import { useShell } from "../shell/store";

// ---- Modal --------------------------------------------------------------------------------------

export function Modal(props: {
  title: ReactNode;
  children: ReactNode;
  footer?: ReactNode;
  onClose: () => void;
  wide?: boolean;
}) {
  // Callers pass a new onClose on every render; keep the latest in a ref so the open/close
  // bookkeeping below runs once per dialog, not on every render.
  const onCloseRef = useRef(props.onClose);
  onCloseRef.current = props.onClose;
  useEffect(() => {
    const { modalOpened, modalClosed } = useShell.getState();
    modalOpened();
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onCloseRef.current();
    };
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("keydown", onKey);
      modalClosed();
    };
  }, []);
  return (
    <div className="overlay" onMouseDown={(e) => e.target === e.currentTarget && onCloseRef.current()}>
      <div className={`dialog${props.wide ? " wide" : ""}`} role="dialog">
        <div className="dialog-head">{props.title}</div>
        <div className="dialog-body">{props.children}</div>
        {props.footer && <div className="dialog-foot">{props.footer}</div>}
      </div>
    </div>
  );
}

// ---- Promise-based confirm / choice / prompt dialogs -------------------------------------------

interface Choice {
  label: string;
  value: string;
  kind?: "primary" | "danger";
}

type Pending =
  | { type: "choice"; title: string; message: ReactNode; choices: Choice[]; resolve: (v: string | null) => void }
  | { type: "prompt"; title: string; label: string; initial: string; resolve: (v: string | null) => void };

const useDialogQueue = create<{ pending: Pending | null }>(() => ({ pending: null }));

export function choose(title: string, message: ReactNode, choices: Choice[]): Promise<string | null> {
  return new Promise((resolve) => useDialogQueue.setState({ pending: { type: "choice", title, message, choices, resolve } }));
}

export async function confirmAction(title: string, message: ReactNode, confirm = "OK", danger = false): Promise<boolean> {
  return (await choose(title, message, [{ label: confirm, value: "yes", kind: danger ? "danger" : "primary" }])) === "yes";
}

export function prompt(title: string, label: string, initial = ""): Promise<string | null> {
  return new Promise((resolve) => useDialogQueue.setState({ pending: { type: "prompt", title, label, initial, resolve } }));
}

export function DialogHost() {
  const pending = useDialogQueue((s) => s.pending);
  const [text, setText] = useState("");
  useEffect(() => {
    if (pending?.type === "prompt") setText(pending.initial);
  }, [pending]);
  if (!pending) return null;
  const done = (v: string | null) => {
    useDialogQueue.setState({ pending: null });
    pending.resolve(v);
  };
  if (pending.type === "prompt") {
    return (
      <Modal
        title={pending.title}
        onClose={() => done(null)}
        footer={
          <>
            <button className="btn ghost" onClick={() => done(null)}>
              Cancel
            </button>
            <button className="btn primary" disabled={!text.trim()} onClick={() => done(text.trim())}>
              OK
            </button>
          </>
        }
      >
        <div>
          <div className="label">{pending.label}</div>
          <input
            className="input"
            style={{ width: "100%" }}
            autoFocus
            value={text}
            onChange={(e) => setText(e.target.value)}
            onKeyDown={(e) => e.key === "Enter" && text.trim() && done(text.trim())}
          />
        </div>
      </Modal>
    );
  }
  return (
    <Modal
      title={pending.title}
      onClose={() => done(null)}
      footer={
        <>
          <button className="btn ghost" onClick={() => done(null)}>
            Cancel
          </button>
          {pending.choices.map((c, i) => (
            <button
              key={c.value}
              autoFocus={i === pending.choices.length - 1}
              className={`btn ${c.kind === "primary" ? "primary" : c.kind === "danger" ? "danger" : ""}`}
              onClick={() => done(c.value)}
            >
              {c.label}
            </button>
          ))}
        </>
      }
    >
      <div className="dim">{pending.message}</div>
    </Modal>
  );
}

// ---- Menus ------------------------------------------------------------------------------------

export interface MenuItem {
  label?: string;
  icon?: ReactNode;
  onClick?: () => void;
  disabled?: boolean;
  danger?: boolean;
  separator?: boolean;
  heading?: string;
}

export function MenuList({ items, onDone }: { items: MenuItem[]; onDone: () => void }) {
  return (
    <>
      {items.map((it, i) =>
        it.separator ? (
          <div key={i} className="menu-sep" />
        ) : it.heading ? (
          <div key={i} className="menu-label">
            {it.heading}
          </div>
        ) : (
          <button
            key={i}
            className={`menu-item${it.danger ? " danger" : ""}`}
            disabled={it.disabled}
            onClick={() => {
              onDone();
              it.onClick?.();
            }}
          >
            {it.icon}
            {it.label}
          </button>
        ),
      )}
    </>
  );
}

function useDismiss(ref: React.RefObject<HTMLElement | null>, onClose: () => void) {
  useEffect(() => {
    const down = (e: MouseEvent) => {
      if (ref.current && !ref.current.contains(e.target as Node)) onClose();
    };
    const key = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("mousedown", down, true);
    window.addEventListener("keydown", key);
    window.addEventListener("blur", onClose);
    return () => {
      window.removeEventListener("mousedown", down, true);
      window.removeEventListener("keydown", key);
      window.removeEventListener("blur", onClose);
    };
  }, [ref, onClose]);
}

/** A menu opened from a button. */
export function Dropdown(props: {
  button: (open: () => void) => ReactNode;
  items: MenuItem[];
  align?: "left" | "right";
  up?: boolean;
  block?: boolean;
}) {
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLDivElement>(null);
  const close = useCallback(() => setOpen(false), []);
  return (
    <div ref={ref} style={{ position: "relative", display: props.block ? "flex" : "inline-flex", width: props.block ? "100%" : undefined }}>
      {props.button(() => setOpen((o) => !o))}
      {open && <DropdownPanel anchor={ref} items={props.items} align={props.align} up={props.up} onClose={close} />}
    </div>
  );
}

function DropdownPanel(props: {
  anchor: React.RefObject<HTMLDivElement | null>;
  items: MenuItem[];
  align?: "left" | "right";
  up?: boolean;
  onClose: () => void;
}) {
  useDismiss(props.anchor, props.onClose);
  const style: React.CSSProperties = props.up ? { bottom: "calc(100% + 4px)" } : { top: "calc(100% + 4px)" };
  if (props.align === "right") style.right = 0;
  else style.left = 0;
  return (
    <div className="menu" style={style}>
      <MenuList items={props.items} onDone={props.onClose} />
    </div>
  );
}

const useContextMenu = create<{ x: number; y: number; items: MenuItem[] } | null>(() => null);

export function openContextMenu(e: React.MouseEvent, items: MenuItem[]) {
  e.preventDefault();
  useContextMenu.setState({ x: e.clientX, y: e.clientY, items }, true);
}

export function ContextMenuHost() {
  const menu = useContextMenu();
  const ref = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState<{ left: number; top: number } | null>(null);
  const close = () => useContextMenu.setState(null, true);
  useDismiss(ref, close);
  useEffect(() => {
    if (!menu || !ref.current) return setPos(null);
    const r = ref.current.getBoundingClientRect();
    setPos({
      left: Math.min(menu.x, window.innerWidth - r.width - 8),
      top: Math.min(menu.y, window.innerHeight - r.height - 8),
    });
  }, [menu]);
  if (!menu) return null;
  return (
    <div
      ref={ref}
      className="menu"
      style={{ position: "fixed", left: pos?.left ?? menu.x, top: pos?.top ?? menu.y, visibility: pos ? "visible" : "hidden" }}
      onContextMenu={(e) => e.preventDefault()}
    >
      <MenuList items={menu.items} onDone={close} />
    </div>
  );
}

// ---- Toasts and busy indicator ------------------------------------------------------------------

export function Toasts() {
  const toasts = useShell((s) => s.toasts);
  const dismiss = useShell((s) => s.dismissToast);
  return (
    <div className="toasts">
      {toasts.map((t) => (
        <div key={t.id} className="toast" onClick={() => dismiss(t.id)}>
          {t.kind === "success" ? (
            <CheckCircle2 size={16} className="sev-success" color="var(--success)" />
          ) : t.kind === "error" ? (
            <XCircle size={16} className="sev-error" />
          ) : (
            <Info size={16} className="sev-info" />
          )}
          <div className="selectable">{t.text}</div>
        </div>
      ))}
    </div>
  );
}

export function Busy() {
  const busy = useShell((s) => s.busy);
  if (!busy) return null;
  return (
    <div className="busy">
      <Loader2 size={14} className="spin" />
      {busy}
    </div>
  );
}

// ---- Split panes -------------------------------------------------------------------------------

const LIST_MIN = 320;
const SIDE_MIN = 300;

/**
 * A list with a pane on its right. Dragging the line between them sets the pane's width, which is
 * kept between runs under `id`; double-clicking the line puts it back. Without a pane the list
 * takes the whole width.
 */
export function SplitPanes({ id, className, initial, side, children }: { id: string; className: string; initial: number; side: ReactNode; children: ReactNode }) {
  const key = `split.${id}`;
  const [width, setWidth] = useState(() => Number(localStorage.getItem(key)) || initial);

  const drag = (e: React.PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0) return;
    const handle = e.currentTarget;
    const box = handle.parentElement!.getBoundingClientRect();
    let w = width;
    const move = (m: PointerEvent) => {
      w = Math.round(Math.min(Math.max(box.right - m.clientX, SIDE_MIN), box.width - LIST_MIN));
      setWidth(w);
    };
    const up = () => {
      handle.removeEventListener("pointermove", move);
      handle.removeEventListener("pointerup", up);
      handle.removeEventListener("pointercancel", up);
      document.body.classList.remove("resizing");
      localStorage.setItem(key, String(w));
    };
    handle.setPointerCapture(e.pointerId);
    handle.addEventListener("pointermove", move);
    handle.addEventListener("pointerup", up);
    handle.addEventListener("pointercancel", up);
    document.body.classList.add("resizing");
  };
  const reset = () => {
    setWidth(initial);
    localStorage.removeItem(key);
  };

  return (
    <div className={className} style={{ gridTemplateColumns: side ? `minmax(${LIST_MIN}px, 1fr) 0 min(${width}px, calc(100% - ${LIST_MIN}px))` : "1fr" }}>
      {children}
      {side && <div className="splitter" onPointerDown={drag} onDoubleClick={reset} />}
      {side}
    </div>
  );
}

export function SeverityIcon({ severity, size = 14 }: { severity: "error" | "warning" | "info" | "ok"; size?: number }) {
  if (severity === "ok") return <CheckCircle2 size={size} className="sev-ok" />;
  if (severity === "error") return <XCircle size={size} className="sev-error" />;
  if (severity === "warning") return <AlertTriangle size={size} className="sev-warning" />;
  return <Info size={size} className="sev-info" />;
}

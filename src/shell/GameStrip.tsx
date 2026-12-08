import { useEffect, useMemo, useRef, useState } from "react";
import { create } from "zustand";
import { ArrowDown, ArrowUp, MoreHorizontal } from "lucide-react";
import logo from "../assets/logo.png";
import { api, type GameId, type GameInfo } from "../api";
import { useShell } from "./store";
import { SummaryBadge, summaryText, type Summary } from "./summary";
import { Dropdown, openContextMenu, type MenuItem } from "../components/ui";
import { gameUi, GAMES, switchGame, type GameUi } from "../games/registry";

/** How many games have a button of their own; the rest are under "…". */
const SHOWN = 5;
const POLL_MS = 5000;
const ORDER = "strata.gameOrder";
const SUMMARIES = "strata.summaries";

function readSaved<T>(key: string, fallback: T): T {
  try {
    return JSON.parse(localStorage.getItem(key) ?? "") ?? fallback;
  } catch {
    return fallback;
  }
}

const useOrder = create<{ order: GameId[] }>(() => ({ order: readSaved(ORDER, []) }));

// A game not loaded since the app started shows what it had the last time it was.
const useSummaries = create<Partial<Record<GameId, Summary>>>(() => readSaved(SUMMARIES, {}));

/** The games in the user's order; games new to it go last. */
function arranged(order: GameId[], games: GameInfo[]): GameInfo[] {
  const known = order.flatMap((id) => games.filter((g) => g.id === id));
  return [...known, ...games.filter((g) => !order.includes(g.id))];
}

/** The games turned on, in the user's order: those the strip shows. */
function stripGames(): GameInfo[] {
  return arranged(useOrder.getState().order, useShell.getState().games.filter((g) => g.enabled));
}

/** Puts `id` at `to` among the games shown; games turned off keep their places for when they are turned on again. */
function moveGame(id: GameId, to: number) {
  const ids = arranged(useOrder.getState().order, useShell.getState().games)
    .map((g) => g.id)
    .filter((x) => x !== id);
  const before = stripGames().filter((g) => g.id !== id)[to]?.id;
  ids.splice(before ? ids.indexOf(before) : ids.length, 0, id);
  useOrder.setState({ order: ids });
  localStorage.setItem(ORDER, JSON.stringify(ids));
}

function useLiveSummary(ui: GameUi): Summary | null {
  const live = ui.useSummary();
  const saved = useSummaries((s) => s[ui.id]);
  useEffect(() => {
    const old = useSummaries.getState()[ui.id];
    if (!live || (old && old.errors === live.errors && old.warnings === live.warnings && old.updates === live.updates)) return;
    useSummaries.setState({ [ui.id]: live });
    localStorage.setItem(SUMMARIES, JSON.stringify(useSummaries.getState()));
  }, [live, ui.id]);
  return live ?? saved ?? null;
}

/** Left of the sidebar: a button for each game, with its problems or updates and whether its server runs. */
export function GameStrip() {
  const games = useShell((s) => s.games);
  const active = useShell((s) => s.game);
  const order = useOrder((s) => s.order);
  const list = useMemo(() => arranged(order, games.filter((g) => g.enabled)), [order, games]);
  const shown = list.slice(0, SHOWN);
  const hidden = list.slice(SHOWN);
  const strip = useRef<HTMLElement>(null);
  const [dragging, setDragging] = useState<GameId | null>(null);
  const dragged = useRef(false);

  // The game shown keeps a button of its own, however it was switched to.
  useEffect(() => {
    if (list.findIndex((g) => g.id === active) >= SHOWN) moveGame(active, SHOWN - 1);
  }, [active, list]);

  useEffect(() => {
    const withServer = GAMES.filter((g) => g.server).map((g) => g.id);
    const tick = () => {
      const on = useShell.getState().games.filter((g) => g.enabled).map((g) => g.id);
      for (const id of withServer.filter((x) => on.includes(x))) {
        api.serverStatus(id).then(
          (s) => useShell.getState().setServerRunning(id, s.running),
          () => {},
        );
      }
    };
    tick();
    const t = window.setInterval(tick, POLL_MS);
    return () => window.clearInterval(t);
  }, []);

  // Buttons swap places as the pointer passes their middle; pointer events, because Tauri's file
  // drop handling keeps HTML drag and drop from working in the window.
  const startDrag = (e: React.PointerEvent, id: GameId) => {
    if (e.button !== 0) return;
    const startY = e.clientY;
    let moving = false;
    const move = (ev: PointerEvent) => {
      if (!moving) {
        if (Math.abs(ev.clientY - startY) < 5) return;
        moving = true;
        setDragging(id);
        document.body.style.cursor = "grabbing";
      }
      const others = [...strip.current!.querySelectorAll<HTMLElement>("[data-game]")].filter((b) => b.dataset.game !== id);
      const to = others.filter((b) => {
        const r = b.getBoundingClientRect();
        return r.top + r.height / 2 < ev.clientY;
      }).length;
      const at = stripGames().findIndex((g) => g.id === id);
      if (at !== to) moveGame(id, to);
    };
    const end = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", end);
      window.removeEventListener("pointercancel", end);
      if (!moving) return;
      document.body.style.cursor = "";
      setDragging(null);
      // The click that ends a drag is not a switch.
      dragged.current = true;
      setTimeout(() => (dragged.current = false));
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", end);
    window.addEventListener("pointercancel", end);
  };

  const menu = (e: React.MouseEvent, id: GameId, at: number) =>
    openContextMenu(e, [
      { label: "Move up", icon: <ArrowUp size={14} />, disabled: at === 0, onClick: () => moveGame(id, at - 1) },
      { label: "Move down", icon: <ArrowDown size={14} />, disabled: at >= shown.length - 1, onClick: () => moveGame(id, at + 1) },
      ...(hidden.length
        ? [{ label: "Move under More games", icon: <MoreHorizontal size={14} />, disabled: id === active, onClick: () => moveGame(id, SHOWN) }]
        : []),
    ]);

  return (
    <nav className="game-strip" aria-label="Games" ref={strip}>
      <img className="strip-logo" src={logo} alt="Strata" draggable={false} />
      {shown.map((g, i) => (
        <GameButton
          key={g.id}
          info={g}
          ui={gameUi(g.id)}
          active={g.id === active}
          dragging={g.id === dragging}
          onPointerDown={(e) => startDrag(e, g.id)}
          onClick={() => !dragged.current && switchGame(g.id)}
          onContextMenu={(e) => menu(e, g.id, i)}
        />
      ))}
      {hidden.length > 0 && <MoreGames games={hidden} />}
      {hidden.map((g) => (
        <SummaryWatch key={g.id} ui={gameUi(g.id)} />
      ))}
    </nav>
  );
}

function GameButton(props: {
  info: GameInfo;
  ui: GameUi;
  active: boolean;
  dragging: boolean;
  onPointerDown: (e: React.PointerEvent) => void;
  onClick: () => void;
  onContextMenu: (e: React.MouseEvent) => void;
}) {
  const { info, ui } = props;
  const summary = useLiveSummary(ui);
  const running = useShell((s) => !!s.servers[info.id]);
  const title = [info.installed ? info.name : `${info.name} (not found)`, summary && summaryText(summary), running && "Its server is running"].filter(Boolean).join("\n");
  const cls = ["game-button", props.active && "active", !info.installed && "missing", props.dragging && "dragging"].filter(Boolean).join(" ");
  return (
    <button
      className={cls}
      data-game={info.id}
      title={title}
      aria-label={info.name}
      onPointerDown={props.onPointerDown}
      onClick={props.onClick}
      onContextMenu={props.onContextMenu}
    >
      <img src={ui.logo} alt="" draggable={false} />
      <SummaryBadge summary={summary} className="strip-badge" />
      {running && <span className="strip-dot" />}
    </button>
  );
}

/** Keeps a game's summary saved while it has no button. */
function SummaryWatch({ ui }: { ui: GameUi }) {
  useLiveSummary(ui);
  return null;
}

/**
 * The games past the strip's own; picking one switches to it, which gives it a button. The menu
 * stays as narrow as the sidebar: past it, the Workshop's native webview would cover it.
 */
function MoreGames({ games }: { games: GameInfo[] }) {
  const summaries = useSummaries();
  const servers = useShell((s) => s.servers);
  const items: MenuItem[] = [
    { heading: "More games" },
    ...games.map((g) => ({
      label: g.name,
      icon: (
        <span className={`menu-game${g.installed ? "" : " missing"}`}>
          <img src={gameUi(g.id).logo} alt="" draggable={false} />
          <SummaryBadge summary={summaries[g.id] ?? null} className="strip-badge" />
          {servers[g.id] && <span className="strip-dot" />}
        </span>
      ),
      onClick: () => switchGame(g.id),
    })),
  ];
  return (
    <Dropdown
      side
      items={items}
      button={(toggle) => (
        <button className="game-button more" title="More games" aria-label="More games" onClick={toggle}>
          <MoreHorizontal size={18} />
          {games.some((g) => servers[g.id]) && <span className="strip-dot" />}
        </button>
      )}
    />
  );
}

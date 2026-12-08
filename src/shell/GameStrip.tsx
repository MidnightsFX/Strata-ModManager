import { useEffect } from "react";
import logo from "../assets/logo.png";
import { api, type GameId, type GameInfo } from "../api";
import { useShell } from "./store";
import { SummaryBadge, summaryText, type Summary } from "./summary";
import { gameUi, GAMES, switchGame, type GameUi } from "../games/registry";

const SAVED = "strata.summaries";
const POLL_MS = 5000;

// A game not loaded since the app started shows what it had the last time it was.
const saved: Partial<Record<GameId, Summary>> = (() => {
  try {
    return JSON.parse(localStorage.getItem(SAVED) ?? "{}");
  } catch {
    return {};
  }
})();

function remember(id: GameId, s: Summary) {
  const old = saved[id];
  if (old && old.errors === s.errors && old.warnings === s.warnings && old.updates === s.updates) return;
  saved[id] = s;
  localStorage.setItem(SAVED, JSON.stringify(saved));
}

/** Left of the sidebar: a button for each game, with its problems or updates and whether its server runs. */
export function GameStrip() {
  const games = useShell((s) => s.games);
  const active = useShell((s) => s.game);

  useEffect(() => {
    const withServer = GAMES.filter((g) => g.server).map((g) => g.id);
    const tick = () => {
      for (const id of withServer) {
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

  return (
    <nav className="game-strip" aria-label="Games">
      <img className="strip-logo" src={logo} alt="Strata" draggable={false} />
      {games.map((g) => (
        <GameButton key={g.id} info={g} ui={gameUi(g.id)} active={g.id === active} />
      ))}
    </nav>
  );
}

function GameButton({ info, ui, active }: { info: GameInfo; ui: GameUi; active: boolean }) {
  const live = ui.useSummary();
  const running = useShell((s) => !!s.servers[info.id]);
  useEffect(() => {
    if (live) remember(info.id, live);
  }, [live, info.id]);
  const summary = live ?? saved[info.id] ?? null;
  const title = [info.installed ? info.name : `${info.name} (not found)`, summary && summaryText(summary), running && "Its server is running"].filter(Boolean).join("\n");
  return (
    <button className={`game-button${active ? " active" : ""}${info.installed ? "" : " missing"}`} title={title} aria-label={info.name} onClick={() => switchGame(info.id)}>
      <ui.Icon size={20} />
      <SummaryBadge summary={summary} className="strip-badge" />
      {running && <span className="strip-dot" />}
    </button>
  );
}

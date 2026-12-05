import { useEffect } from "react";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { ask } from "@tauri-apps/plugin-dialog";
import { Loader2 } from "lucide-react";
import logo from "../assets/logo.png";
import type { GameId } from "../api";
import { useShell } from "./store";
import { Sidebar } from "./Sidebar";
import { ImportWelcome } from "./ImportWelcome";
import { Busy, ContextMenuHost, DialogHost, Toasts } from "../components/ui";
import { GAMES, gameUi, switchGame, usePages, type GameUi } from "../games/registry";
import { PlanDialogHost } from "../mods/PlanDialog";
import { PendingHost } from "../mods/PendingDialog";

export default function App() {
  const booted = useShell((s) => s.booted);
  const bootError = useShell((s) => s.bootError);
  const game = useShell((s) => s.game);
  const boot = useShell((s) => s.boot);

  useEffect(() => {
    boot();
  }, [boot]);

  // The backend says which game a link is for; that game takes it once it has loaded.
  useEffect(() => {
    const un = listen<GameId>("app-link", (e) => switchGame(e.payload));
    return () => {
      un.then((f) => f());
    };
  }, []);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => gameUi(useShell.getState().game).keys?.(e);
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  // Ask before closing with unsaved changes or a server still running, in any game.
  useEffect(() => {
    const win = getCurrentWindow();
    const un = win.onCloseRequested(async (e) => {
      const warnings: string[] = [];
      for (const g of GAMES) {
        const w = await g.closeWarning?.();
        if (w) warnings.push(w);
      }
      if (!warnings.length) return;
      const leave = await ask(`${warnings.join("\n")}\nClose anyway?`, {
        title: "Close Strata?",
        kind: "warning",
        okLabel: "Close",
        cancelLabel: "Keep open",
      });
      if (!leave) e.preventDefault();
    });
    return () => {
      un.then((f) => f());
    };
  }, []);

  if (bootError) {
    return (
      <div className="splash">
        <div>
          <img src={logo} alt="" />
          <div className="splash-name">Strata</div>
          <div style={{ color: "var(--error)", maxWidth: 520 }}>{bootError}</div>
          <button className="btn" style={{ marginTop: 14 }} onClick={boot}>
            Try again
          </button>
        </div>
      </div>
    );
  }
  if (!booted) return <Loading text="Starting…" />;

  return (
    <div className="app">
      <Sidebar />
      <main className="main">
        <GameMain key={game} ui={gameUi(game)} />
      </main>
      <ContextMenuHost />
      <DialogHost />
      <ImportWelcome />
      <Toasts />
      <Busy />
    </div>
  );
}

function GameMain({ ui }: { ui: GameUi }) {
  const { ready, error } = ui.useLoaded();
  const view = useShell((s) => s.view);
  const pages = usePages(ui);

  useEffect(() => {
    if (!ready && !error) ui.load();
    // Only on first show.
  }, []);

  useEffect(() => {
    if (!ready || !ui.takeLinks) return;
    ui.takeLinks();
    const un = listen<GameId>("app-link", (e) => e.payload === ui.id && ui.takeLinks?.());
    return () => {
      un.then((f) => f());
    };
  }, [ready]);

  if (error) {
    return (
      <div className="splash inline">
        <div>
          <div style={{ color: "var(--error)", maxWidth: 520 }}>{error}</div>
          <button className="btn" style={{ marginTop: 14 }} onClick={() => ui.load()}>
            Try again
          </button>
        </div>
      </div>
    );
  }
  if (!ready) return <Loading text={ui.loadingText} inline />;
  const { Component } = pages.find((p) => p.id === view) ?? pages[0];
  const Hosts = ui.Hosts;
  return (
    <>
      <Component />
      {ui.mods && <PlanDialogHost mods={ui.mods} />}
      {ui.mods && <PendingHost />}
      {Hosts && <Hosts />}
    </>
  );
}

function Loading({ text, inline }: { text: string; inline?: boolean }) {
  return (
    <div className={`splash${inline ? " inline" : ""}`}>
      <div>
        {!inline && (
          <>
            <img src={logo} alt="" />
            <div className="splash-name">Strata</div>
          </>
        )}
        <div className="row" style={{ justifyContent: "center" }}>
          <Loader2 size={16} className="spin" /> {text}
        </div>
      </div>
    </div>
  );
}

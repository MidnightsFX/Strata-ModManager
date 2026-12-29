import { useEffect } from "react";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { ask } from "@tauri-apps/plugin-dialog";
import { Loader2 } from "lucide-react";
import logo from "../assets/logo.png";
import { api, type GameId } from "../api";
import { useShell } from "./store";
import { Sidebar } from "./Sidebar";
import { GameStrip } from "./GameStrip";
import { ImportWelcome } from "./ImportWelcome";
import { Onboarding } from "./Onboarding";
import { UnsavedBar } from "./unsaved";
import { UpdateButton, UpdateHost, useUpdate, useUpdateChecks } from "./update";
import { ContextMenuHost, DialogHost } from "../components/ui";
import { closeWarnings, gameUi, pageOf, switchGame, usePages, type GameUi } from "../games/registry";
import { PlanDialogHost } from "../mods/PlanDialog";
import { PendingHost } from "../mods/PendingDialog";
import { LogHost } from "../mods/LogDialog";
import { ModpackWatch, PackReviewHost } from "../modpacks/PackUpdate";
import { AuthorHost, SignInHost } from "../modpacks/PublishDialogs";
import { SharingHost } from "../sharing";
import { usePacks } from "../modpacks/follow";
import { useAuthor } from "../modpacks/publish";
import { isDirty } from "../mods/ordered";

/** Opens the links that are the app's own: Mod Host sign-ins, and links nothing can open. */
async function takeAppLinks() {
  const links = await api.takePendingLinks(null).catch(() => []);
  for (const l of links) {
    if (l.problem) useShell.getState().toast("error", l.problem);
    else await useAuthor.getState().finishSignIn(l.link);
  }
}

/** Opens the links waiting for a game: modpacks here, the rest by the game. */
async function takeGameLinks(ui: GameUi) {
  const links = (await api.takePendingLinks(ui.id).catch(() => [])).map((l) => l.link);
  const theirs: string[] = [];
  for (const link of links) {
    if (/^strata:\/\/modpack\b/i.test(link.trim())) await usePacks.getState().offerModpack(link);
    else theirs.push(link);
  }
  if (theirs.length) await ui.handleLinks?.(theirs);
}

export default function App() {
  const booted = useShell((s) => s.booted);
  const bootError = useShell((s) => s.bootError);
  const game = useShell((s) => s.game);
  const boot = useShell((s) => s.boot);
  const onboarding = useShell((s) => !!s.onboarding);
  const updateShown = useUpdate((s) => !!s.found);
  useUpdateChecks();

  useEffect(() => {
    boot();
  }, [boot]);

  // The backend says which game a link is for (null for the app's own); that game takes it once it has loaded.
  useEffect(() => {
    if (!booted) return;
    takeAppLinks();
    const un = listen<GameId | null>("app-link", (e) => {
      takeAppLinks();
      if (e.payload) switchGame(e.payload);
    });
    return () => {
      un.then((f) => f());
    };
  }, [booted]);

  // strata-cli changed a game. Reloading would throw away a list's unsaved order, so that waits.
  useEffect(() => {
    if (!booted) return;
    const un = listen<GameId>("profiles-changed", (e) => {
      const ui = gameUi(e.payload);
      const list = ui.ordered?.store.getState();
      if (list && isDirty(list)) {
        const name = useShell.getState().games.find((g) => g.id === e.payload)?.name ?? "A game";
        useShell.getState().toast("info", `${name} changed outside this window. Save or discard your changes to see it.`);
      } else {
        void ui.reload?.();
      }
    });
    return () => {
      un.then((f) => f());
    };
  }, [booted]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const { game, unsaved, onboarding } = useShell.getState();
      if (onboarding) return;
      if (unsaved && (e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "s") {
        e.preventDefault();
        void unsaved.save();
        return;
      }
      gameUi(game).keys?.(e);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  // Ask before closing with unsaved changes or a server still running, in any game.
  useEffect(() => {
    const win = getCurrentWindow();
    const un = win.onCloseRequested(async (e) => {
      const warnings = await closeWarnings();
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
  if (onboarding) return <Onboarding />;

  return (
    <div className="app">
      <GameStrip />
      <Sidebar />
      <main className={`main${updateShown ? " has-update" : ""}`}>
        <GameMain key={game} ui={gameUi(game)} />
        <UnsavedBar />
        <UpdateButton />
      </main>
      <ContextMenuHost />
      <DialogHost />
      <SignInHost />
      <UpdateHost />
      <ImportWelcome />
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
    if (!ready) return;
    takeGameLinks(ui);
    const un = listen<GameId | null>("app-link", (e) => e.payload === ui.id && takeGameLinks(ui));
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
  const { Component } = pageOf(pages, view)!;
  const Hosts = ui.Hosts;
  return (
    <>
      <Component />
      {ui.mods && <PlanDialogHost mods={ui.mods} />}
      {ui.mods && <PendingHost />}
      {ui.mods && <LogHost />}
      {ui.modpacks && <ModpackHosts content={ui.modpacks.useContent} />}
      {Hosts && <Hosts />}
    </>
  );
}

function ModpackHosts({ content }: { content: () => unknown }) {
  return (
    <>
      <ModpackWatch content={content()} />
      <PackReviewHost />
      <AuthorHost />
      <SharingHost />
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

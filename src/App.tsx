import { useEffect } from "react";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { ask } from "@tauri-apps/plugin-dialog";
import { Loader2 } from "lucide-react";
import logo from "./assets/logo.png";
import { isDirty, useStore } from "./store";
import { Sidebar } from "./components/Sidebar";
import { ModsView } from "./components/ModsView";
import { WorkshopView } from "./components/WorkshopView";
import { ProfilesView } from "./components/ProfilesView";
import { SavesView } from "./components/SavesView";
import { SettingsView } from "./components/SettingsView";
import { DragGhost } from "./components/ModList";
import { Busy, ContextMenuHost, DialogHost, Toasts } from "./components/ui";
import { ImportWelcome } from "./components/ImportWelcome";
import { ValheimMain, valheimKeys, valheimCloseWarning } from "./valheim/ValheimApp";

export default function App() {
  const booted = useStore((s) => s.booted);
  const bootError = useStore((s) => s.bootError);
  const game = useStore((s) => s.game);
  const boot = useStore((s) => s.boot);

  useEffect(() => {
    boot();
  }, [boot]);

  // Links are for Valheim; its page takes them once it has loaded.
  useEffect(() => {
    const un = listen("app-link", () => useStore.getState().switchGame("valheim"));
    return () => {
      un.then((f) => f());
    };
  }, []);

  useEffect(() => {
    if (!booted || game !== "rimworld") return;
    const s = useStore.getState();
    if (!s.ready && !s.loadError) s.init();
  }, [booted, game]);

  // Global shortcuts.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const s = useStore.getState();
      if (s.game === "valheim") {
        valheimKeys(e);
        return;
      }
      if (!s.ready) return;
      const inField = e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement;
      const mod = e.ctrlKey || e.metaKey;
      if (mod && e.key.toLowerCase() === "s") {
        e.preventDefault();
        if (isDirty(s)) s.save();
      } else if (mod && e.key.toLowerCase() === "f") {
        e.preventDefault();
        s.setView("mods");
        setTimeout(() => document.getElementById("mod-search")?.focus(), 0);
      } else if (e.key === "F5") {
        e.preventDefault();
        s.rescan();
      } else if (!inField && mod && e.key.toLowerCase() === "z") {
        e.preventDefault();
        if (e.shiftKey) s.redo();
        else s.undo();
      } else if (!inField && mod && e.key.toLowerCase() === "y") {
        e.preventDefault();
        s.redo();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  // Ask before closing with unsaved changes or a server still running.
  useEffect(() => {
    const win = getCurrentWindow();
    const un = win.onCloseRequested(async (e) => {
      const s = useStore.getState();
      const warnings: string[] = [];
      if (s.ready && isDirty(s)) warnings.push(`${s.profile?.name ?? "This RimWorld profile"} has unsaved changes.`);
      const server = await valheimCloseWarning();
      if (server) warnings.push(server);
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
      <main className="main">{game === "rimworld" ? <RimWorldMain /> : <ValheimMain />}</main>
      <DragGhost />
      <ContextMenuHost />
      <DialogHost />
      <ImportWelcome />
      <Toasts />
      <Busy />
    </div>
  );
}

function RimWorldMain() {
  const ready = useStore((s) => s.ready);
  const loadError = useStore((s) => s.loadError);
  const view = useStore((s) => s.view);
  const init = useStore((s) => s.init);
  if (loadError) {
    return (
      <div className="splash inline">
        <div>
          <div style={{ color: "var(--error)", maxWidth: 520 }}>{loadError}</div>
          <button className="btn" style={{ marginTop: 14 }} onClick={init}>
            Try again
          </button>
        </div>
      </div>
    );
  }
  if (!ready) return <Loading text="Reading your mods…" inline />;
  return (
    <>
      {view === "mods" && <ModsView />}
      {view === "saves" && <SavesView />}
      {view === "workshop" && <WorkshopView />}
      {view === "profiles" && <ProfilesView />}
      {view === "settings" && <SettingsView />}
    </>
  );
}

export function Loading({ text, inline }: { text: string; inline?: boolean }) {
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

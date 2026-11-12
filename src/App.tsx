import { useEffect } from "react";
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

export default function App() {
  const ready = useStore((s) => s.ready);
  const loadError = useStore((s) => s.loadError);
  const view = useStore((s) => s.view);
  const init = useStore((s) => s.init);

  useEffect(() => {
    init();
  }, [init]);

  // Global shortcuts.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const s = useStore.getState();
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

  // Ask before closing with unsaved changes.
  useEffect(() => {
    const win = getCurrentWindow();
    const un = win.onCloseRequested(async (e) => {
      const s = useStore.getState();
      if (!isDirty(s)) return;
      const leave = await ask(`${s.profile?.name ?? "This profile"} has unsaved changes. Close anyway?`, {
        title: "Unsaved changes",
        kind: "warning",
        okLabel: "Close without saving",
        cancelLabel: "Keep editing",
      });
      if (!leave) e.preventDefault();
    });
    return () => {
      un.then((f) => f());
    };
  }, []);

  if (loadError) {
    return (
      <div className="splash">
        <div>
          <img src={logo} alt="" />
          <div style={{ color: "var(--error)", maxWidth: 520 }}>{loadError}</div>
          <button className="btn" style={{ marginTop: 14 }} onClick={init}>
            Try again
          </button>
        </div>
      </div>
    );
  }
  if (!ready) {
    return (
      <div className="splash">
        <div>
          <img src={logo} alt="" />
          <div className="row" style={{ justifyContent: "center" }}>
            <Loader2 size={16} className="spin" /> Reading your mods…
          </div>
        </div>
      </div>
    );
  }

  return (
    <div className="app">
      <Sidebar />
      <main className="main">
        {view === "mods" && <ModsView />}
        {view === "saves" && <SavesView />}
        {view === "workshop" && <WorkshopView />}
        {view === "profiles" && <ProfilesView />}
        {view === "settings" && <SettingsView />}
      </main>
      <DragGhost />
      <ContextMenuHost />
      <DialogHost />
      <Toasts />
      <Busy />
    </div>
  );
}

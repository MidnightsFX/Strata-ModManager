import { useEffect, useMemo, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { Boxes, Compass, FileCog, Layers, Server, Settings2, Users } from "lucide-react";
import type { GameUi, SidebarParts } from "../registry";
import { useShell } from "../../shell/store";
import { Modal } from "../../components/ui";
import { useValheim } from "./store";
import { ModsPage } from "./ModsPage";
import { BrowsePage } from "./BrowsePage";
import { ProfilesPage } from "./ProfilesPage";
import { SettingsPage } from "./SettingsPage";
import { LaunchDialog } from "./LaunchDialog";
import { ConfigPage } from "./ConfigPage";
import { ServerPage } from "./ServerPage";
import { ModpacksPage } from "./ModpacksPage";
import { PackReviewHost, usePackWatch } from "./PackUpdate";
import { AuthorHost } from "./PublishDialogs";
import { watchAuthor } from "./publish";
import { packageName, packageOwner, SOURCE_SHORT, vh, type Plan } from "./api";
import { formatBytes } from "../../format";

function useSidebar(): SidebarParts {
  const v = useValheim();
  const view = useShell((s) => s.view);
  const [options, setOptions] = useState(false);
  const errors = useMemo(() => v.scan?.issues.filter((i) => i.severity === "error").length ?? 0, [v.scan]);
  const updates = useMemo(() => v.scan?.issues.filter((i) => i.kind === "updateAvailable").length ?? 0, [v.scan]);
  const p = v.profile;
  const enabled = v.scan?.mods.filter((m) => m.enabled).length ?? 0;
  return {
    profiles: v.profiles,
    profile: p,
    profileMeta: v.scan ? `${enabled} of ${v.scan.mods.length} on` : "",
    switchProfile: (id) => v.switchProfile(id),
    badges: {
      mods: errors ? <span className="nav-badge">{errors}</span> : updates ? <span className="nav-badge info">{updates}</span> : null,
    },
    launch: { label: "Launch Valheim", title: "Start Valheim with this profile's mods", disabled: !v.env?.exe || !p, run: () => v.launch() },
    launchMore: [
      { label: "Launch options…", onClick: () => setOptions(true) },
      { label: "Launch vanilla (no mods)", disabled: !v.env?.exe, onClick: () => v.launch(true) },
    ],
    footNote: view === "server" ? "The server uses this profile too" : v.scan?.loader.present ? `BepInEx ${v.scan.loader.version ?? ""}` : "BepInEx not installed",
    dialogs: options && p && <LaunchDialog profileId={p.id} onClose={() => setOptions(false)} />,
  };
}

function Hosts() {
  const name = useValheim((s) => s.profile?.name);
  usePackWatch();
  useEffect(() => watchAuthor(), []);

  // A build or another tool may have changed the profile while the app was in the background.
  useEffect(() => {
    const un = getCurrentWindow().onFocusChanged(({ payload: focused }) => {
      if (focused) useValheim.getState().syncLinked(true);
    });
    return () => {
      un.then((f) => f());
    };
  }, []);

  const [dragging, setDragging] = useState(false);
  useEffect(() => {
    const un = getCurrentWebview().onDragDropEvent((e) => {
      const t = e.payload.type;
      setDragging(t === "enter" || t === "over");
      if (t === "drop" && e.payload.paths.length) useValheim.getState().installFiles(e.payload.paths);
    });
    return () => {
      un.then((f) => f());
    };
  }, []);

  return (
    <>
      <PlanDialogHost />
      <PackReviewHost />
      <AuthorHost />
      {dragging && <div className="drop-overlay">Drop mod archives or folders to install them into {name}</div>}
    </>
  );
}

function PlanDialogHost() {
  const pending = useValheim((s) => s.pendingPlan);
  if (!pending) return null;
  return <PlanDialog title={pending.title} plan={pending.plan} onDone={pending.resolve} />;
}

function PlanDialog({ title, plan, onDone }: { title: string; plan: Plan; onDone: (ok: boolean) => void }) {
  const size = plan.items.reduce((n, i) => n + i.size, 0);
  const why = { requested: "", dependency: "needed by another", update: "update" } as const;
  return (
    <Modal
      title={title}
      onClose={() => onDone(false)}
      footer={
        <>
          <button className="btn ghost" onClick={() => onDone(false)}>
            Cancel
          </button>
          <button className="btn primary" disabled={!plan.items.length} onClick={() => onDone(true)}>
            Install {plan.items.length} package{plan.items.length === 1 ? "" : "s"}
          </button>
        </>
      }
    >
      <div className="dim">These go into the profile{size ? ` (${formatBytes(size)} to download, less what is cached)` : ""}:</div>
      <div className="plan-list">
        {plan.items.map((i) => (
          <div key={i.fullName} className="plan-item">
            <span className="grow ellipsis">
              <b>{packageName(i.fullName)}</b> <span className="faint">by {packageOwner(i.fullName)}</span>
            </span>
            <span className="faint">{why[i.reason]}</span>
            <span className="mono">{i.replaces ? `${i.replaces} → ${i.version}` : i.version}</span>
            <span className="chip">{SOURCE_SHORT[i.source] ?? i.source}</span>
          </div>
        ))}
      </div>
      {plan.missing.length > 0 && (
        <div className="sev-warning">No source has {plan.missing.join(", ")}. The rest can still be installed, but may not work without it.</div>
      )}
    </Modal>
  );
}

function keys(e: KeyboardEvent) {
  const mod = e.ctrlKey || e.metaKey;
  if (e.key === "F5") {
    e.preventDefault();
    useValheim.getState().rescan();
  } else if (mod && e.key.toLowerCase() === "f") {
    e.preventDefault();
    document.getElementById("vh-search")?.focus();
  }
}

export const valheim: GameUi = {
  id: "valheim",
  pages: [
    { id: "mods", label: "Mods", icon: <Layers size={16} />, Component: ModsPage },
    { id: "browse", label: "Browse", icon: <Compass size={16} />, Component: BrowsePage },
    { id: "modpacks", label: "Modpacks", icon: <Boxes size={16} />, Component: ModpacksPage },
    { id: "config", label: "Config", icon: <FileCog size={16} />, Component: ConfigPage },
    { id: "server", label: "Server", icon: <Server size={16} />, Component: ServerPage },
    { id: "profiles", label: "Profiles", icon: <Users size={16} />, Component: ProfilesPage },
    { id: "settings", label: "Settings", icon: <Settings2 size={16} />, Component: SettingsPage },
  ],
  useLoaded: () => ({ ready: useValheim((s) => s.ready), error: useValheim((s) => s.loadError) }),
  load: () => useValheim.getState().init(),
  loadingText: "Reading your Valheim profiles…",
  useSidebar,
  Hosts,
  keys,
  closeWarning: async () => {
    try {
      const s = await vh.serverStatus();
      return s.running ? "The Valheim server keeps running after the app closes. Stop it on the Server page first to have it save and quit." : null;
    } catch {
      return null;
    }
  },
  takeLinks: () => useValheim.getState().handleLinks(),
  reload: async () => {
    if (useValheim.getState().ready) await useValheim.getState().init();
  },
};

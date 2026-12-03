import { useEffect, useMemo, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { listen } from "@tauri-apps/api/event";
import { Boxes, Check, ChevronsUpDown, Compass, FileCog, Layers, MoreHorizontal, Play, Server, Settings2, Users } from "lucide-react";
import { useStore } from "../store";
import { Dropdown, Modal, type MenuItem } from "../components/ui";
import { NavList, type NavItem } from "../components/Sidebar";
import { Loading } from "../App";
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
import { formatBytes } from "../store";

export function ValheimSidebar() {
  const v = useValheim();
  const view = useStore((s) => s.view);
  const setView = useStore((s) => s.setView);
  const [options, setOptions] = useState(false);
  const errors = useMemo(() => v.scan?.issues.filter((i) => i.severity === "error").length ?? 0, [v.scan]);
  const updates = useMemo(() => v.scan?.issues.filter((i) => i.kind === "updateAvailable").length ?? 0, [v.scan]);

  const nav: NavItem[] = [
    {
      view: "mods",
      label: "Mods",
      icon: <Layers size={16} />,
      badge: errors ? <span className="nav-badge">{errors}</span> : updates ? <span className="nav-badge info">{updates}</span> : null,
    },
    { view: "browse", label: "Browse", icon: <Compass size={16} /> },
    { view: "modpacks", label: "Modpacks", icon: <Boxes size={16} /> },
    { view: "config", label: "Config", icon: <FileCog size={16} /> },
    { view: "server", label: "Server", icon: <Server size={16} /> },
    { view: "profiles", label: "Profiles", icon: <Users size={16} /> },
    { view: "settings", label: "Settings", icon: <Settings2 size={16} /> },
  ];

  const items: MenuItem[] = [
    { heading: "Switch profile" },
    ...v.profiles.map((p) => ({
      label: `${p.name} · ${p.modCount}`,
      icon: p.id === v.profile?.id ? <Check size={14} /> : <span style={{ width: 14 }} />,
      onClick: () => p.id !== v.profile?.id && v.switchProfile(p.id),
    })),
    { separator: true },
    { label: "Manage profiles…", icon: <Users size={14} />, onClick: () => setView("profiles") },
  ];

  const p = v.profile;
  const enabled = v.scan?.mods.filter((m) => m.enabled).length ?? 0;
  return (
    <>
      <div className="profile-switch">
        <Dropdown
          block
          button={(toggle) => (
            <button className="profile-button" onClick={toggle} disabled={!v.ready}>
              <span className="profile-avatar">{p?.name.slice(0, 1).toUpperCase() ?? "?"}</span>
              <span className="grow">
                <div className="profile-name ellipsis">{p?.name ?? "No profile"}</div>
                <div className="profile-meta">{v.scan ? `${enabled} of ${v.scan.mods.length} on` : ""}</div>
              </span>
              <ChevronsUpDown size={14} className="faint" />
            </button>
          )}
          items={items}
        />
      </div>
      <NavList items={nav} />
      <div className="sidebar-foot">
        <div className="launch-row">
          <button className="launch" disabled={!v.env?.exe || !p} onClick={() => v.launch()} title="Start Valheim with this profile's mods">
            <Play size={16} fill="currentColor" /> Launch Valheim
          </button>
          <Dropdown
            up
            align="right"
            button={(toggle) => (
              <button className="launch-more" disabled={!p} onClick={toggle} title="More ways to start">
                <MoreHorizontal size={15} />
              </button>
            )}
            items={[
              { label: "Launch options…", onClick: () => setOptions(true) },
              { label: "Launch vanilla (no mods)", disabled: !v.env?.exe, onClick: () => v.launch(true) },
            ]}
          />
        </div>
        <div className="foot-note">{view === "server" ? "The server uses this profile too" : v.scan?.loader.present ? `BepInEx ${v.scan.loader.version ?? ""}` : "BepInEx not installed"}</div>
      </div>
      {options && p && <LaunchDialog profileId={p.id} onClose={() => setOptions(false)} />}
    </>
  );
}

export function ValheimMain() {
  const v = useValheim();
  const view = useStore((s) => s.view);

  useEffect(() => {
    if (!v.ready && !v.loadError) v.init();
    // Only on first show.
  }, []);
  usePackWatch();
  useEffect(() => watchAuthor(), []);

  // A build or another tool may have changed the profile while the app was in the background.
  useEffect(() => {
    const un = getCurrentWindow().onFocusChanged(({ payload: focused }) => {
      if (focused && useStore.getState().game === "valheim" && useValheim.getState().ready) useValheim.getState().syncLinked(true);
    });
    return () => {
      un.then((f) => f());
    };
  }, []);

  useEffect(() => {
    if (!v.ready) return;
    v.handleLinks();
    const un = listen("app-link", () => useValheim.getState().handleLinks());
    return () => {
      un.then((f) => f());
    };
    // Once the profile is loaded.
  }, [v.ready]);

  const [dragging, setDragging] = useState(false);
  useEffect(() => {
    const un = getCurrentWebview().onDragDropEvent((e) => {
      if (useStore.getState().game !== "valheim") return;
      const t = e.payload.type;
      setDragging(t === "enter" || t === "over");
      if (t === "drop" && e.payload.paths.length) useValheim.getState().installFiles(e.payload.paths);
    });
    return () => {
      un.then((f) => f());
    };
  }, []);

  if (v.loadError) {
    return (
      <div className="splash inline">
        <div>
          <div style={{ color: "var(--error)", maxWidth: 520 }}>{v.loadError}</div>
          <button className="btn" style={{ marginTop: 14 }} onClick={() => v.init()}>
            Try again
          </button>
        </div>
      </div>
    );
  }
  if (!v.ready) return <Loading text="Reading your Valheim profiles…" inline />;
  return (
    <>
      {view === "mods" && <ModsPage />}
      {view === "browse" && <BrowsePage />}
      {view === "modpacks" && <ModpacksPage />}
      {view === "config" && <ConfigPage />}
      {view === "server" && <ServerPage />}
      {view === "profiles" && <ProfilesPage />}
      {view === "settings" && <SettingsPage />}
      {!["mods", "browse", "modpacks", "config", "server", "profiles", "settings"].includes(view) && <ModsPage />}
      <PlanDialogHost />
      <PackReviewHost />
      <AuthorHost />
      {dragging && <div className="drop-overlay">Drop mod archives or folders to install them into {v.profile?.name}</div>}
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

export function valheimKeys(e: KeyboardEvent) {
  const mod = e.ctrlKey || e.metaKey;
  if (e.key === "F5") {
    e.preventDefault();
    useValheim.getState().rescan();
  } else if (mod && e.key.toLowerCase() === "f") {
    e.preventDefault();
    document.getElementById("vh-search")?.focus();
  }
}

/** Why closing the app now would need a warning, if it would. */
export async function valheimCloseWarning(): Promise<string | null> {
  try {
    const s = await vh.serverStatus();
    return s.running ? "The Valheim server keeps running after the app closes. Stop it on the Server page first to have it save and quit." : null;
  } catch {
    return null;
  }
}

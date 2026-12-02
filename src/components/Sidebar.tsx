import { useMemo, useState } from "react";
import { Check, ChevronsUpDown, Globe, Layers, Play, Save, Settings2, SlidersHorizontal, Users } from "lucide-react";
import logo from "../assets/logo.png";
import { isDirty, useStore, type View } from "../store";
import type { GameId } from "../api";
import { Dropdown, type MenuItem } from "./ui";
import { askToLeave } from "./ProfilesView";
import { LaunchArgsDialog } from "./LaunchArgsDialog";
import { ValheimSidebar } from "../valheim/ValheimApp";

export interface NavItem {
  view: View;
  label: string;
  icon: React.ReactNode;
  badge?: React.ReactNode;
}

export function Sidebar() {
  const game = useStore((s) => s.game);
  return (
    <aside className="sidebar">
      <GamePicker />
      {game === "rimworld" ? <RimWorldSidebar /> : <ValheimSidebar />}
    </aside>
  );
}

function GamePicker() {
  const s = useStore();
  const current = s.games.find((g) => g.id === s.game);
  const switchTo = async (id: GameId) => {
    if (id === s.game) return;
    if (s.game === "rimworld" && s.ready && !(await askToLeave())) return;
    await s.switchGame(id);
  };
  const items: MenuItem[] = [
    { heading: "Game" },
    ...s.games.map((g) => ({
      label: g.installed ? g.name : `${g.name} (not found)`,
      icon: g.id === s.game ? <Check size={14} /> : <span style={{ width: 14 }} />,
      onClick: () => switchTo(g.id),
    })),
  ];
  const version = s.game === "rimworld" && s.env?.version ? ` ${s.env.version}` : "";
  return (
    <Dropdown
      block
      button={(toggle) => (
        <button className="brand brand-button" onClick={toggle} title={`${current?.name ?? ""}${version}`}>
          <img src={logo} alt="" draggable={false} />
          <div className="grow">
            <div className="brand-title">{current?.name ?? "Pick a game"}</div>
            <div className="brand-sub">Click to change game</div>
          </div>
          <ChevronsUpDown size={14} className="faint" />
        </button>
      )}
      items={items}
    />
  );
}

export function NavList({ items }: { items: NavItem[] }) {
  const view = useStore((s) => s.view);
  const setView = useStore((s) => s.setView);
  return (
    <nav className="nav">
      {items.map((n) => (
        <button key={n.view} className={`nav-item${view === n.view ? " active" : ""}`} onClick={() => setView(n.view)}>
          {n.icon}
          {n.label}
          {n.badge}
        </button>
      ))}
    </nav>
  );
}

function RimWorldSidebar() {
  const s = useStore();
  const [options, setOptions] = useState(false);
  const errors = useMemo(() => s.issues.filter((i) => i.severity === "error").length, [s.issues]);
  const warnings = useMemo(() => s.issues.filter((i) => i.severity === "warning").length, [s.issues]);

  const nav: NavItem[] = [
    {
      view: "mods",
      label: "Mods",
      icon: <Layers size={16} />,
      badge: errors ? <span className="nav-badge">{errors}</span> : warnings ? <span className="nav-badge warn">{warnings}</span> : null,
    },
    { view: "saves", label: "Saves", icon: <Save size={16} /> },
    { view: "workshop", label: "Workshop", icon: <Globe size={16} /> },
    { view: "profiles", label: "Profiles", icon: <Users size={16} /> },
    { view: "settings", label: "Settings", icon: <Settings2 size={16} /> },
  ];

  const switchTo = async (id: string) => {
    if (id === s.profile?.id) return;
    if (await askToLeave()) await s.switchProfile(id);
  };

  const items: MenuItem[] = [
    { heading: "Switch profile" },
    ...s.profiles.map((p) => ({
      label: `${p.name} · ${p.modCount}`,
      icon: p.id === s.profile?.id ? <Check size={14} /> : <span style={{ width: 14 }} />,
      onClick: () => switchTo(p.id),
    })),
    { separator: true },
    { label: "Manage profiles…", icon: <Users size={14} />, onClick: () => s.setView("profiles") },
  ];

  const profile = s.profile;
  return (
    <>
      <div className="profile-switch">
        <Dropdown
          block
          button={(toggle) => (
            <button className="profile-button" onClick={toggle}>
              <span className="profile-avatar">{profile?.name.slice(0, 1).toUpperCase() ?? "?"}</span>
              <span className="grow">
                <div className="profile-name ellipsis">{profile?.name ?? "No profile"}</div>
                <div className="profile-meta">
                  {s.active.length} active{isDirty(s) ? " · unsaved" : ""}
                </div>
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
          <button className="launch" disabled={!s.env?.exe || !profile} onClick={() => s.launch()} title="Save, write the mod list and start RimWorld">
            <Play size={16} fill="currentColor" /> Launch RimWorld
          </button>
          <button className="launch-more" disabled={!profile} onClick={() => setOptions(true)} title="Launch options">
            <SlidersHorizontal size={15} />
          </button>
        </div>
        <div className="foot-note">
          {profile?.isolated ? "Own saves & mod settings" : "Uses the game's saves & settings"}
        </div>
      </div>
      {options && profile && <LaunchArgsDialog profileId={profile.id} onClose={() => setOptions(false)} />}
    </>
  );
}

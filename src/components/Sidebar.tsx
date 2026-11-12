import { useMemo } from "react";
import { Check, ChevronsUpDown, Globe, Layers, Play, Save, Settings2, Users } from "lucide-react";
import logo from "../assets/logo.png";
import { isDirty, useStore, type View } from "../store";
import { Dropdown, type MenuItem } from "./ui";
import { askToLeave } from "./ProfilesView";

export function Sidebar() {
  const s = useStore();
  const errors = useMemo(() => s.issues.filter((i) => i.severity === "error").length, [s.issues]);
  const warnings = useMemo(() => s.issues.filter((i) => i.severity === "warning").length, [s.issues]);

  const nav: { view: View; label: string; icon: React.ReactNode; badge?: React.ReactNode }[] = [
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
    <aside className="sidebar">
      <div className="brand">
        <img src={logo} alt="" draggable={false} />
        <div>
          <div className="brand-title">Mod Manager</div>
          <div className="brand-sub">RimWorld {s.env?.version ?? ""}</div>
        </div>
      </div>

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

      <nav className="nav">
        {nav.map((n) => (
          <button key={n.view} className={`nav-item${s.view === n.view ? " active" : ""}`} onClick={() => s.setView(n.view)}>
            {n.icon}
            {n.label}
            {n.badge}
          </button>
        ))}
      </nav>

      <div className="sidebar-foot">
        <button className="launch" disabled={!s.env?.exe || !profile} onClick={() => s.launch()} title="Save, write the mod list and start RimWorld">
          <Play size={16} fill="currentColor" /> Launch RimWorld
        </button>
        <div className="foot-note">
          {profile?.isolated ? "Own saves & mod settings" : "Uses the game's saves & settings"}
        </div>
      </div>
    </aside>
  );
}

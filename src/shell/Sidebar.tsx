import type { ReactNode } from "react";
import { Check, ChevronsUpDown, MoreHorizontal, Play, Users } from "lucide-react";
import logo from "../assets/logo.png";
import type { GameId } from "../api";
import { useShell } from "./store";
import { Dropdown, type MenuItem } from "../components/ui";
import { gameUi, switchGame, usePages, type GameUi, type Page, type SidebarParts } from "../games/registry";
import { switchProfile } from "../pages/Profiles";

export function Sidebar() {
  const game = useShell((s) => s.game);
  return (
    <aside className="sidebar">
      <GameSidebar key={game} ui={gameUi(game)} />
    </aside>
  );
}

function GameSidebar({ ui }: { ui: GameUi }) {
  const parts = ui.useSidebar();
  const { ready } = ui.useLoaded();
  const { current } = ui.profiles.useProfiles();
  const pages = usePages(ui);
  return (
    <>
      <GamePicker version={parts.version} />
      <ProfileSwitch ui={ui} meta={parts.profileMeta} disabled={!ready} />
      <NavList pages={pages} badges={parts.badges} />
      <LaunchRow parts={parts} hasProfile={!!current} />
      {parts.dialogs}
    </>
  );
}

function GamePicker({ version }: { version?: string }) {
  const s = useShell();
  const current = s.games.find((g) => g.id === s.game);
  const switchTo = async (id: GameId) => {
    if (id === s.game) return;
    const leave = gameUi(s.game).canLeave;
    if (leave && !(await leave())) return;
    await switchGame(id);
  };
  const items: MenuItem[] = [
    { heading: "Game" },
    ...s.games.map((g) => ({
      label: g.installed ? g.name : `${g.name} (not found)`,
      icon: g.id === s.game ? <Check size={14} /> : <span style={{ width: 14 }} />,
      onClick: () => switchTo(g.id),
    })),
  ];
  return (
    <Dropdown
      block
      button={(toggle) => (
        <button className="brand brand-button" onClick={toggle} title={`${current?.name ?? ""}${version ? ` ${version}` : ""}`}>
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

function ProfileSwitch({ ui, meta, disabled }: { ui: GameUi; meta: string; disabled: boolean }) {
  const setView = useShell((s) => s.setView);
  const { profiles, current } = ui.profiles.useProfiles();
  const p = profiles.find((x) => x.id === current);
  const items: MenuItem[] = [
    { heading: "Switch profile" },
    ...profiles.map((x) => ({
      label: `${x.name} · ${x.modCount}`,
      icon: x.id === current ? <Check size={14} /> : <span style={{ width: 14 }} />,
      onClick: () => x.id !== current && switchProfile(ui, x.id),
    })),
    { separator: true },
    { label: "Manage profiles…", icon: <Users size={14} />, onClick: () => setView("profiles") },
  ];
  return (
    <div className="profile-switch">
      <Dropdown
        block
        button={(toggle) => (
          <button className="profile-button" onClick={toggle} disabled={disabled}>
            <span className="profile-avatar">{p?.name.slice(0, 1).toUpperCase() ?? "?"}</span>
            <span className="grow">
              <div className="profile-name ellipsis">{p?.name ?? "No profile"}</div>
              <div className="profile-meta">{meta}</div>
            </span>
            <ChevronsUpDown size={14} className="faint" />
          </button>
        )}
        items={items}
      />
    </div>
  );
}

function NavList({ pages, badges }: { pages: Page[]; badges: Record<string, ReactNode> }) {
  const view = useShell((s) => s.view);
  const setView = useShell((s) => s.setView);
  return (
    <nav className="nav">
      {pages.map((p) => (
        <button key={p.id} className={`nav-item${view === p.id ? " active" : ""}`} onClick={() => setView(p.id)}>
          {p.icon}
          {p.label}
          {badges[p.id]}
        </button>
      ))}
    </nav>
  );
}

function LaunchRow({ parts, hasProfile }: { parts: SidebarParts; hasProfile: boolean }) {
  const { launch, launchMore: more } = parts;
  return (
    <div className="sidebar-foot">
      <div className="launch-row">
        <button className="launch" disabled={launch.disabled} onClick={launch.run} title={launch.title}>
          <Play size={16} fill="currentColor" /> {launch.label}
        </button>
        {more.length === 1 ? (
          <button className="launch-more" disabled={!hasProfile} onClick={more[0].onClick} title={more[0].label}>
            {more[0].icon}
          </button>
        ) : (
          <Dropdown
            up
            align="right"
            button={(toggle) => (
              <button className="launch-more" disabled={!hasProfile} onClick={toggle} title="More ways to start">
                <MoreHorizontal size={15} />
              </button>
            )}
            items={more}
          />
        )}
      </div>
      <div className="foot-note">{parts.footNote}</div>
    </div>
  );
}

import { Check, ChevronsUpDown, MoreHorizontal, Play, Users } from "lucide-react";
import { useShell } from "./store";
import { Activity, MessageLogButton } from "./Activity";
import { SummaryBadge, type Summary } from "./summary";
import { Dropdown, type MenuItem } from "../components/ui";
import { gameUi, pageOf, usePages, type GameUi, type Page, type SidebarParts } from "../games/registry";
import { switchProfile } from "../pages/Profiles";
import { launchWith } from "../modpacks/follow";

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
  const name = useShell((s) => s.games.find((g) => g.id === s.game)?.name);
  return (
    <>
      <div className="brand">
        <div className="grow">
          <div className="brand-title">{name}</div>
          {parts.version && <div className="brand-sub ellipsis">{parts.version}</div>}
        </div>
      </div>
      <ProfileSwitch ui={ui} meta={parts.profileMeta} disabled={!ready} />
      <NavList ui={ui} pages={pages} />
      <LaunchRow ui={ui} parts={parts} hasProfile={!!current} />
      {parts.dialogs}
    </>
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

function PageBadge({ use }: { use: () => Summary | null }) {
  return <SummaryBadge summary={use()} />;
}

function NavList({ ui, pages }: { ui: GameUi; pages: Page[] }) {
  const shown = pageOf(pages, useShell((s) => s.view))?.id;
  const setView = useShell((s) => s.setView);
  const running = useShell((s) => !!s.servers[ui.id]);
  return (
    <nav className="nav">
      {pages.map((p) => (
        <button key={p.id} className={`nav-item${shown === p.id ? " active" : ""}`} onClick={() => setView(p.id)}>
          {p.icon}
          {p.label}
          {(p.useBadge || p.id === "mods") && <PageBadge use={p.useBadge ?? ui.useSummary} />}
          {p.id === "server" && running && <span className="nav-dot" title="The server is running" />}
        </button>
      ))}
    </nav>
  );
}

function LaunchRow({ ui, parts, hasProfile }: { ui: GameUi; parts: SidebarParts; hasProfile: boolean }) {
  const { launch, launchMore: more } = parts;
  return (
    <div className="sidebar-foot">
      <Activity />
      <div className="launch-row">
        <button className="launch" disabled={launch.disabled} onClick={() => launchWith(ui, launch.run)} title={launch.title}>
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
      <div className="foot-row">
        <span className="foot-note grow">{parts.footNote}</span>
        <MessageLogButton />
      </div>
    </div>
  );
}

import { useMemo, useState } from "react";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { ArrowUpCircle, ChevronDown, ChevronUp, Download, ExternalLink, FileArchive, FolderInput, FolderOpen, Globe, History, Link2, Plus, Power, RefreshCw, Search, ShieldCheck, Trash2 } from "lucide-react";
import { api } from "../api";
import { formatDate, useStore } from "../store";
import { confirmAction, Dropdown, openContextMenu, SeverityIcon, SplitPanes, type MenuItem } from "../components/ui";
import { LocalDialog } from "./LocalDialog";
import { useVersions, VersionDialog } from "./VersionDialog";
import { useValheim, type ModFilter } from "./store";
import { compareVersions, packageName, packKey, splitDependency, SOURCE_SHORT, vh, type Issue, type ModRow } from "./api";
import { Markdown, ModIcon, Switch } from "./parts";
import { PackBar } from "./PackUpdate";
import { AuthorBar } from "./PublishDialogs";
import { usePacks } from "./packs";
import { useAppearance } from "../appearance";

const FILTERS: [ModFilter, string][] = [
  ["all", "All mods"],
  ["enabled", "On"],
  ["disabled", "Off"],
  ["updates", "Updates available"],
  ["problems", "With problems"],
  ["local", "Local (not from a source)"],
];

export function ModsPage() {
  const v = useValheim();
  const scale = useAppearance((a) => a.installedScale);
  const s = useStore();
  const scan = v.scan;
  const [issuesOpen, setIssuesOpen] = useState(true);
  const [localOpen, setLocalOpen] = useState(false);
  const members = usePacks((p) => p.status?.members);
  const inPack = useMemo(() => new Set(members ?? []), [members]);

  const issuesByKey = useMemo(() => {
    const m = new Map<string, Issue[]>();
    for (const i of scan?.issues ?? []) if (i.key) m.set(i.key, [...(m.get(i.key) ?? []), i]);
    return m;
  }, [scan]);

  const rows = useMemo(() => {
    const q = v.search.trim().toLowerCase();
    return (scan?.mods ?? []).filter((m) => {
      if (q && !`${m.name} ${m.fullName} ${m.owner} ${m.description}`.toLowerCase().includes(q)) return false;
      switch (v.filter) {
        case "enabled":
          return m.enabled;
        case "disabled":
          return !m.enabled;
        case "updates":
          return !!m.latest;
        case "problems":
          return (issuesByKey.get(m.key) ?? []).some((i) => i.severity !== "info");
        case "local":
          return !m.managed || m.source === "local";
        default:
          return true;
      }
    });
  }, [scan, v.search, v.filter, issuesByKey]);

  if (!scan || !v.profile) return null;
  const selected = scan.mods.find((m) => m.key === v.selected) ?? null;
  const updates = scan.mods.filter((m) => m.latest && !m.linkedPath).length + (scan.issues.some((i) => i.kind === "updateAvailable" && i.key === "denikson-BepInExPack_Valheim") ? 1 : 0);
  const problems = scan.issues.filter((i) => i.severity !== "info");

  const menu = (m: ModRow): MenuItem[] => [
    { label: m.enabled ? "Turn off" : "Turn on", icon: <Power size={14} />, onClick: () => v.setEnabled([m.key], !m.enabled) },
    ...(m.latest ? [{ label: `Update to ${m.latest}`, icon: <ArrowUpCircle size={14} />, onClick: () => v.updateMods([m.key]) }] : []),
    { label: "Open folder", icon: <FolderOpen size={14} />, disabled: !m.folders[0], onClick: () => api.openFolder(m.folders[0]) },
    ...(m.website ? [{ label: "Open website", icon: <ExternalLink size={14} />, onClick: () => api.openUrl(m.website) }] : []),
    ...(!m.managed && m.fullName.includes("-") && !m.key.endsWith(".dll") && !m.key.endsWith(".old")
      ? [{ label: "Take over updates from a source", icon: <ShieldCheck size={14} />, onClick: () => adopt(m) }]
      : []),
    { separator: true },
    { label: m.managed ? "Uninstall…" : "Remove…", icon: <Trash2 size={14} />, danger: true, onClick: () => removeMods([m]) },
  ];

  const adopt = async (m: ModRow) => {
    const scan = await s.run("Taking it over…", () => vh.adopt(v.profile!.id, m.key));
    if (scan) {
      v.setScan(scan);
      s.toast("success", `${m.name} now updates from its source.`);
    }
  };

  const pickFiles = async (directory: boolean) => {
    const picked = await openDialog(
      directory
        ? { directory: true, multiple: false, title: "A mod folder" }
        : { multiple: true, title: "Mod archives", filters: [{ name: "Mod archives", extensions: ["zip", "7z", "rar"] }] },
    );
    const paths = typeof picked === "string" ? [picked] : (picked ?? []);
    if (paths.length) await v.installFiles(paths);
  };

  const removeMods = async (mods: ModRow[]) => {
    const local = mods.filter((m) => !m.managed);
    const ok = await confirmAction(
      mods.length === 1 ? `Remove ${mods[0].name}?` : `Remove ${mods.length} mods?`,
      local.length
        ? "Its files move to the profile's .trash folder. Config files stay."
        : "Its files are deleted from this profile. Config files stay, so reinstalling keeps your settings.",
      "Remove",
      true,
    );
    if (ok) await v.remove(mods.map((m) => m.key));
  };

  return (
    <>
      <div className="toolbar">
        <div className="search">
          <Search size={14} />
          <input id="vh-search" className="input" placeholder="Search installed mods…" value={v.search} onChange={(e) => v.setSearch(e.target.value)} />
        </div>
        <select className="select" value={v.filter} onChange={(e) => v.setFilter(e.target.value as ModFilter)}>
          {FILTERS.map(([f, l]) => (
            <option key={f} value={f}>
              {l}
            </option>
          ))}
        </select>
        <span className="grow" />
        <button className="btn ghost icon" title="Rescan the profile (F5)" onClick={() => v.rescan()}>
          <RefreshCw size={15} />
        </button>
        <button className="btn ghost icon" title="Open the profile folder" onClick={() => vh.openProfileFolder(v.profile!.id)}>
          <FolderOpen size={15} />
        </button>
        <Dropdown
          align="right"
          button={(toggle) => (
            <button className="btn" onClick={toggle}>
              <Plus size={14} /> Local mod
            </button>
          )}
          items={[
            { label: "Install from an archive…", icon: <FileArchive size={14} />, onClick: () => pickFiles(false) },
            { label: "Install from a folder…", icon: <FolderInput size={14} />, onClick: () => pickFiles(true) },
            { separator: true },
            { label: "Linked build folders…", icon: <Link2 size={14} />, onClick: () => setLocalOpen(true) },
            { label: "Copy in rebuilt linked mods", icon: <RefreshCw size={14} />, onClick: () => v.syncLinked() },
          ]}
        />
        <button className="btn" onClick={() => s.setView("browse")}>
          <Download size={14} /> Get mods
        </button>
        {v.profile.mods.some((m) => m.nexus) && (
          <button className="btn" onClick={() => v.checkNexusUpdates()} title="Asks Nexus Mods about each of this profile's Nexus mods">
            <RefreshCw size={14} /> Nexus updates
          </button>
        )}
        <button className="btn primary" disabled={!updates} onClick={() => v.updateMods()}>
          <ArrowUpCircle size={14} /> {updates ? `Update all (${updates})` : "Up to date"}
        </button>
      </div>
      <PackBar />
      <AuthorBar />
      {!scan.loader.present && (
        <div className="banner error">
          <SeverityIcon severity="error" />
          <span className="grow">BepInEx is not installed in this profile, so no mod will load.</span>
          <button className="btn small primary" onClick={() => v.installLoader()}>
            Install BepInEx
          </button>
        </div>
      )}
      {v.env?.problems.map((p) => (
        <div key={p} className="banner">
          <span className="grow">{p}</span>
          <button className="btn small" onClick={() => s.setView("settings")}>
            Settings
          </button>
        </div>
      ))}
      <SplitPanes
        id="vh-mods"
        className="vh-body"
        initial={440}
        side={selected && (
          <div className="pane details">
            <ModDetails mod={selected} issues={issuesByKey.get(selected.key) ?? []} onRemove={() => removeMods([selected])} />
          </div>
        )}
      >
        <div className="pane">
          <div className="pane-head">
            Installed <span className="count">{scan.mods.length}</span>
            <span className="grow" />
            {scan.loader.present && <span className="faint" style={{ fontWeight: 400, fontSize: 12 }}>BepInEx {scan.loader.version ?? "(installed)"} · Doorstop {scan.loader.doorstop}</span>}
          </div>
          <div className="list vh-list">
            {rows.length === 0 && (
              <div className="list-empty">
                {scan.mods.length === 0 ? (
                  <>
                    No mods yet.{" "}
                    <a href="#" onClick={(e) => (e.preventDefault(), s.setView("browse"))}>
                      Browse mods
                    </a>{" "}
                    to add some.
                  </>
                ) : (
                  "No mods match."
                )}
              </div>
            )}
            {rows.map((m) => {
              const iss = issuesByKey.get(m.key) ?? [];
              const worst = iss.find((i) => i.severity === "error") ?? iss.find((i) => i.severity === "warning");
              return (
                <div
                  key={m.key}
                  className={`vh-row${m.key === v.selected ? " selected" : ""}${m.enabled ? "" : " off"}`}
                  style={{ zoom: scale }}
                  onClick={() => v.select(m.key === v.selected ? null : m.key)}
                  onContextMenu={(e) => (v.select(m.key), openContextMenu(e, menu(m)))}
                >
                  <ModIcon src={m.icon} name={m.name} />
                  <div className="vh-row-text">
                    <div className="vh-row-title">
                      <span className="ellipsis">{m.name}</span>
                      {m.version && <span className="faint mono">{m.version}</span>}
                      {m.latest && <span className="chip accent">→ {m.latest}</span>}
                    </div>
                    <div className="vh-row-sub ellipsis">
                      {m.owner && <span>{m.owner}</span>}
                      <span className="chip tiny">{m.managed ? SOURCE_SHORT[m.source] ?? m.source : "Local"}</span>
                      {m.managed && inPack.has(packKey(m)) && <span className="chip tiny accent" title="Part of the modpack this profile follows">Pack</span>}
                      {m.linkedPath && (
                        <span className="chip tiny">
                          <Link2 size={10} /> Linked
                        </span>
                      )}
                      {m.description && <span className="faint ellipsis">{m.description}</span>}
                    </div>
                  </div>
                  {worst && <SeverityIcon severity={worst.severity} />}
                  <Switch on={m.enabled} onChange={(on) => v.setEnabled([m.key], on)} title={m.enabled ? "Turn off" : "Turn on"} />
                </div>
              );
            })}
          </div>
          {problems.length > 0 && (
            <div className="issues">
              <div className="issues-head" onClick={() => setIssuesOpen((o) => !o)}>
                {issuesOpen ? <ChevronDown size={14} /> : <ChevronUp size={14} />}
                <b>
                  {problems.length} problem{problems.length === 1 ? "" : "s"}
                </b>
              </div>
              {issuesOpen && (
                <div className="issues-list">
                  {problems.map((i, n) => (
                    <IssueLine key={n} issue={i} />
                  ))}
                </div>
              )}
            </div>
          )}
        </div>
      </SplitPanes>
      {localOpen && <LocalDialog onClose={() => setLocalOpen(false)} />}
    </>
  );
}

function IssueLine({ issue }: { issue: Issue }) {
  const v = useValheim();
  const fix = issueFix(issue);
  return (
    <div className="issue" onClick={() => issue.key && v.select(issue.key)}>
      <SeverityIcon severity={issue.severity} />
      <div className="issue-text">{issue.message}</div>
      {fix && (
        <button
          className="btn small"
          onClick={(e) => {
            e.stopPropagation();
            fix.run();
          }}
        >
          {fix.label}
        </button>
      )}
    </div>
  );
}

function issueFix(i: Issue): { label: string; run: () => void } | null {
  const v = useValheim.getState();
  switch (i.kind) {
    case "loaderMissing":
      return { label: "Install BepInEx", run: () => v.installLoader() };
    case "missingDependency": {
      const [name] = splitDependency(i.dependency);
      const source = v.scan?.mods.find((m) => m.key === i.key)?.source;
      const from = source && v.sources.some((s) => s.id === source && s.packages) ? source : v.sources.find((s) => s.packages)?.id;
      return from ? { label: "Install", run: () => useValheim.getState().install([{ source: from, fullName: name }], `Install ${name}`) } : null;
    }
    case "dependencyDisabled":
      return { label: "Turn on", run: () => useValheim.getState().setEnabled([i.dependency], true) };
    case "dependencyTooOld": {
      const [name] = splitDependency(i.dependency);
      return { label: "Update", run: () => useValheim.getState().updateMods([name]) };
    }
    default:
      return null;
  }
}

function ModDetails({ mod, issues, onRemove }: { mod: ModRow; issues: Issue[]; onRemove: () => void }) {
  const v = useValheim();
  const [tab, setTab] = useState<"readme" | "changelog">("readme");
  const versions = useVersions(mod);
  const [picking, setPicking] = useState(false);
  const all = v.scan?.mods ?? [];
  const dependants = all.filter((m) => m.dependencies.some((d) => splitDependency(d)[0].toLowerCase() === mod.fullName.toLowerCase()));
  const find = (dep: string) => {
    const [name] = splitDependency(dep);
    return all.find((m) => m.fullName.toLowerCase() === name.toLowerCase());
  };

  return (
    <div className="details-body">
      <div className="row" style={{ alignItems: "flex-start", gap: 12 }}>
        <ModIcon src={mod.icon} name={mod.name} size={64} />
        <div className="grow" style={{ minWidth: 0 }}>
          <h2>{mod.name}</h2>
          <div className="dim">{mod.owner ? `by ${mod.owner}` : mod.fullName}</div>
          <div className="chips" style={{ marginTop: 6 }}>
            {mod.version && <span className="chip">{mod.version}</span>}
            <span className="chip">{mod.managed && mod.source !== "local" ? (v.sources.find((s) => s.id === mod.source)?.name ?? mod.source) : "Local"}</span>
            {mod.enabled ? <span className="chip good">On</span> : <span className="chip bad">Off</span>}
            {mod.deprecated && <span className="chip bad">Deprecated</span>}
            {mod.latest && <span className="chip accent">{mod.latest} available</span>}
          </div>
        </div>
      </div>
      <div className="actions">
        <button className="btn" onClick={() => v.setEnabled([mod.key], !mod.enabled)}>
          <Power size={14} /> {mod.enabled ? "Turn off" : "Turn on"}
        </button>
        {versions && versions.length > 1 && (
          <button className="btn" onClick={() => setPicking(true)}>
            <History size={14} /> Change version
          </button>
        )}
        {mod.latest && (
          <button className="btn primary" onClick={() => v.updateMods([mod.key])}>
            <ArrowUpCircle size={14} /> Update
          </button>
        )}
        <span className="action-icons">
          {mod.folders[0] && (
            <button className="btn ghost icon" title="Open folder" onClick={() => api.openFolder(mod.folders[0])}>
              <FolderOpen size={15} />
            </button>
          )}
          {mod.website && (
            <button className="btn ghost icon" title="Website" onClick={() => api.openUrl(mod.website)}>
              <Globe size={15} />
            </button>
          )}
          <button className="btn ghost icon danger" title={mod.managed ? "Uninstall" : "Remove"} onClick={onRemove}>
            <Trash2 size={15} />
          </button>
        </span>
      </div>
      {picking && versions && <VersionDialog mod={mod} versions={versions} onClose={() => setPicking(false)} />}
      {issues.map((i, n) => (
        <IssueLine key={n} issue={i} />
      ))}
      {mod.description && <div className="description">{mod.description}</div>}
      {mod.dependencies.length > 0 && (
        <div>
          <div className="section-title">Needs</div>
          {mod.dependencies.map((d) => {
            const [name, ver] = splitDependency(d);
            const have = find(d);
            const loader = name.toLowerCase().startsWith("denikson-bepinexpack");
            const ok = loader ? v.scan?.loader.present : have?.enabled && (!have.version || compareVersions(have.version, ver) >= 0);
            return (
              <div key={d} className="dep">
                <SeverityIcon severity={ok ? "ok" : have ? "warning" : "error"} />
                <span className="grow ellipsis">{packageName(name)}</span>
                <span className="faint mono">{ver}+</span>
              </div>
            );
          })}
        </div>
      )}
      {dependants.length > 0 && (
        <div>
          <div className="section-title">Needed by</div>
          {dependants.map((m) => (
            <div key={m.key} className="dep link" onClick={() => v.select(m.key)}>
              <ModIcon src={m.icon} name={m.name} size={18} />
              <span className="grow ellipsis">{m.name}</span>
            </div>
          ))}
        </div>
      )}
      <div className="kv">
        <span>Package</span>
        <span className="mono">{mod.fullName}</span>
        {mod.installedAt > 0 && (
          <>
            <span>Installed</span>
            <span>{formatDate(mod.installedAt)}</span>
          </>
        )}
        {mod.dlls.length > 0 && (
          <>
            <span>Files</span>
            <span className="mono">{mod.dlls.join(", ")}</span>
          </>
        )}
        {mod.linkedPath && (
          <>
            <span>Linked to</span>
            <span className="mono">{mod.linkedPath}</span>
          </>
        )}
      </div>
      <div>
        <div className="tabs">
          <button className={`tab${tab === "readme" ? " active" : ""}`} onClick={() => setTab("readme")}>
            README
          </button>
          <button className={`tab${tab === "changelog" ? " active" : ""}`} onClick={() => setTab("changelog")}>
            Changelog
          </button>
        </div>
        <Markdown load={() => vh.localReadme(v.profile!.id, mod.key, tab)} deps={[mod.key, tab, mod.version]} />
      </div>
    </div>
  );
}

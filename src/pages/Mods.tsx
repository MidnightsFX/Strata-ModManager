import { useMemo, useState } from "react";
import { ArrowUpCircle, ChevronDown, ChevronUp, Download, ExternalLink, FolderOpen, Globe, Link2, Power, RefreshCw, Search, Trash2 } from "lucide-react";
import { api, type Issue, type ModRow } from "../api";
import { formatDate, packageName } from "../format";
import { useShell } from "../shell/store";
import { confirmAction, openContextMenu, SeverityIcon, SplitPanes, type MenuItem } from "../components/ui";
import { gameUi, type ModsUi } from "../games/registry";
import { compareVersions, isManaged, sourceOf, type ModFilter } from "../mods/store";
import { Markdown, ModIcon, Switch } from "../components/parts";
import { PackBar } from "../modpacks/PackUpdate";
import { AuthorBar } from "../modpacks/PublishDialogs";
import { packKey, usePacks } from "../modpacks/follow";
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
  const ui = gameUi(useShell((s) => s.game));
  const mods = ui.mods!;
  const v = mods.store();
  const scale = useAppearance((a) => a.installedScale);
  const s = useShell();
  const scan = v.scan;
  const [issuesOpen, setIssuesOpen] = useState(true);
  const members = usePacks((p) => p.status?.members);
  const inPack = useMemo(() => new Set(members ?? []), [members]);
  const canBrowse = ui.pages.some((p) => p.id === "browse");

  const issuesByKey = useMemo(() => {
    const m = new Map<string, Issue[]>();
    for (const i of scan?.issues ?? []) if (i.key) m.set(i.key, [...(m.get(i.key) ?? []), i]);
    return m;
  }, [scan]);

  const rows = useMemo(() => {
    const q = v.search.trim().toLowerCase();
    return (scan?.mods ?? []).filter((m) => {
      if (q && !`${m.name} ${m.package} ${m.authors.join(" ")} ${m.description}`.toLowerCase().includes(q)) return false;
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
          return !m.fetch;
        default:
          return true;
      }
    });
  }, [scan, v.search, v.filter, issuesByKey]);

  if (!scan || !v.profile) return null;
  const profile = v.profile;
  const selected = scan.mods.find((m) => m.key === v.selected) ?? null;
  const loaderUpdate = scan.issues.some((i) => i.kind === "updateAvailable" && !!i.key && !!mods.isLoader?.(i.key));
  const updates = scan.mods.filter((m) => m.latest && !m.linkedPath).length + (loaderUpdate ? 1 : 0);
  const problems = scan.issues.filter((i) => i.severity !== "info");

  const menu = (m: ModRow): MenuItem[] => [
    { label: m.enabled ? "Turn off" : "Turn on", icon: <Power size={14} />, onClick: () => v.setEnabled([m.key], !m.enabled) },
    ...(m.latest ? [{ label: `Update to ${m.latest}`, icon: <ArrowUpCircle size={14} />, onClick: () => v.updateMods([m.key]) }] : []),
    { label: "Open folder", icon: <FolderOpen size={14} />, disabled: !m.folders[0], onClick: () => api.openFolder(m.folders[0]) },
    ...(m.website ? [{ label: "Open website", icon: <ExternalLink size={14} />, onClick: () => api.openUrl(m.website!) }] : []),
    ...(mods.menu?.(m) ?? []),
    { separator: true },
    { label: isManaged(m) ? "Uninstall…" : "Remove…", icon: <Trash2 size={14} />, danger: true, onClick: () => removeMods([m]) },
  ];

  const removeMods = async (list: ModRow[]) => {
    const local = list.filter((m) => !isManaged(m));
    const ok = await confirmAction(
      list.length === 1 ? `Remove ${list[0].name}?` : `Remove ${list.length} mods?`,
      local.length
        ? "Its files move to the profile's .trash folder. Config files stay."
        : "Its files are deleted from this profile. Config files stay, so reinstalling keeps your settings.",
      "Remove",
      true,
    );
    if (ok) await v.remove(list.map((m) => m.key));
  };

  return (
    <>
      <div className="toolbar">
        <div className="search">
          <Search size={14} />
          <input id="page-search" className="input" placeholder="Search installed mods…" value={v.search} onChange={(e) => v.setSearch(e.target.value)} />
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
        <button className="btn ghost icon" title="Open the profile folder" onClick={() => api.openProfileFolder(ui.id, profile)}>
          <FolderOpen size={15} />
        </button>
        {mods.Toolbar && <mods.Toolbar />}
        {canBrowse && (
          <button className="btn" onClick={() => s.setView("browse")}>
            <Download size={14} /> Get mods
          </button>
        )}
        <button className="btn primary" disabled={!updates} onClick={() => v.updateMods()}>
          <ArrowUpCircle size={14} /> {updates ? `Update all (${updates})` : "Up to date"}
        </button>
      </div>
      {ui.modpacks && (
        <>
          <PackBar />
          <AuthorBar />
        </>
      )}
      {scan.loader && !scan.loader.present && (
        <div className="banner error">
          <SeverityIcon severity="error" />
          <span className="grow">{scan.loader.name} is not installed in this profile, so no mod will load.</span>
          {mods.installLoader && (
            <button className="btn small primary" onClick={() => mods.installLoader!()}>
              Install {scan.loader.name}
            </button>
          )}
        </div>
      )}
      {mods.Banners && <mods.Banners />}
      <SplitPanes
        id="mods-list"
        className="split-body"
        initial={440}
        side={selected && (
          <div className="pane details">
            <ModDetails mods={mods} mod={selected} issues={issuesByKey.get(selected.key) ?? []} onRemove={() => removeMods([selected])} />
          </div>
        )}
      >
        <div className="pane">
          <div className="pane-head">
            Installed <span className="count">{scan.mods.length}</span>
            <span className="grow" />
            {scan.loader?.present && (
              <span className="faint" style={{ fontWeight: 400, fontSize: 12 }}>
                {scan.loader.name} {scan.loader.version ?? "(installed)"}
                {scan.loader.detail && ` · ${scan.loader.detail}`}
              </span>
            )}
          </div>
          <div className="list entry-list">
            {rows.length === 0 && (
              <div className="list-empty">
                {scan.mods.length === 0 && canBrowse ? (
                  <>
                    No mods yet.{" "}
                    <a href="#" onClick={(e) => (e.preventDefault(), s.setView("browse"))}>
                      Browse mods
                    </a>{" "}
                    to add some.
                  </>
                ) : scan.mods.length === 0 ? (
                  "No mods yet."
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
                  className={`entry${m.key === v.selected ? " selected" : ""}${m.enabled ? "" : " off"}`}
                  style={{ zoom: scale }}
                  onClick={() => v.select(m.key === v.selected ? null : m.key)}
                  onContextMenu={(e) => (v.select(m.key), openContextMenu(e, menu(m)))}
                >
                  <ModIcon src={m.icon} name={m.name} />
                  <div className="entry-text">
                    <div className="entry-title">
                      <span className="ellipsis">{m.name}</span>
                      {m.version && <span className="faint mono">{m.version}</span>}
                      {m.latest && <span className="chip accent">→ {m.latest}</span>}
                    </div>
                    <div className="entry-sub ellipsis">
                      {m.authors.length > 0 && <span>{m.authors.join(", ")}</span>}
                      <span className="chip tiny">{mods.sourceShort(sourceOf(m))}</span>
                      {isManaged(m) && inPack.has(packKey(m)) && <span className="chip tiny accent" title="Part of the modpack this profile follows">Pack</span>}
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
                    <IssueLine key={n} mods={mods} issue={i} />
                  ))}
                </div>
              )}
            </div>
          )}
        </div>
      </SplitPanes>
    </>
  );
}

function IssueLine({ mods, issue }: { mods: ModsUi; issue: Issue }) {
  const select = mods.store((s) => s.select);
  const fix = issueFix(mods, issue);
  return (
    <div className="issue" onClick={() => issue.key && select(issue.key)}>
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

function issueFix(mods: ModsUi, i: Issue): { label: string; run: () => void } | null {
  const own = mods.fix?.(i);
  if (own) return own;
  const v = mods.store.getState();
  switch (i.kind) {
    case "loaderMissing":
      return mods.installLoader ? { label: `Install ${v.scan?.loader?.name ?? "the loader"}`, run: () => mods.installLoader!() } : null;
    case "dependencyDisabled":
      return { label: "Turn on", run: () => v.setEnabled([i.other!], true) };
    case "dependencyTooOld":
      return { label: "Update", run: () => v.updateMods([i.other!]) };
    default:
      return null;
  }
}

function ModDetails({ mods, mod, issues, onRemove }: { mods: ModsUi; mod: ModRow; issues: Issue[]; onRemove: () => void }) {
  const v = mods.store();
  const [tab, setTab] = useState<"readme" | "changelog">("readme");
  const all = v.scan?.mods ?? [];
  const dependants = all.filter((m) => m.dependencies.some((d) => d.key.toLowerCase() === mod.package.toLowerCase()));
  const find = (key: string) => all.find((m) => m.package.toLowerCase() === key.toLowerCase());
  const readme = mods.readme;

  return (
    <div className="details-body">
      <div className="row" style={{ alignItems: "flex-start", gap: 12 }}>
        <ModIcon src={mod.icon} name={mod.name} size={64} />
        <div className="grow" style={{ minWidth: 0 }}>
          <h2>{mod.name}</h2>
          <div className="dim">{mod.authors.length ? `by ${mod.authors.join(", ")}` : mod.package}</div>
          <div className="chips" style={{ marginTop: 6 }}>
            {mod.version && <span className="chip">{mod.version}</span>}
            <span className="chip">{mod.fetch ? mods.sourceName(mod.fetch.source) : "Local"}</span>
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
        {mods.Actions && <mods.Actions mod={mod} />}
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
            <button className="btn ghost icon" title="Website" onClick={() => api.openUrl(mod.website!)}>
              <Globe size={15} />
            </button>
          )}
          <button className="btn ghost icon danger" title={isManaged(mod) ? "Uninstall" : "Remove"} onClick={onRemove}>
            <Trash2 size={15} />
          </button>
        </span>
      </div>
      {issues.map((i, n) => (
        <IssueLine key={n} mods={mods} issue={i} />
      ))}
      {mod.description && <div className="description">{mod.description}</div>}
      {mod.dependencies.length > 0 && (
        <div>
          <div className="section-title">Needs</div>
          {mod.dependencies.map((d) => {
            const have = find(d.key);
            const ok = mods.isLoader?.(d.key) ? v.scan?.loader?.present : have?.enabled && (!have.version || !d.version || compareVersions(have.version, d.version) >= 0);
            return (
              <div key={d.key} className="dep">
                <SeverityIcon severity={ok ? "ok" : have ? "warning" : "error"} />
                <span className="grow ellipsis">{packageName(d.key)}</span>
                {d.version && <span className="faint mono">{d.version}+</span>}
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
        <span className="mono">{mod.package}</span>
        {mod.installedAt && (
          <>
            <span>Installed</span>
            <span>{formatDate(mod.installedAt)}</span>
          </>
        )}
        {mod.files.length > 0 && (
          <>
            <span>Files</span>
            <span className="mono">{mod.files.join(", ")}</span>
          </>
        )}
        {mod.linkedPath && (
          <>
            <span>Linked to</span>
            <span className="mono">{mod.linkedPath}</span>
          </>
        )}
      </div>
      {readme && v.profile && (
        <div>
          <div className="tabs">
            <button className={`tab${tab === "readme" ? " active" : ""}`} onClick={() => setTab("readme")}>
              README
            </button>
            <button className={`tab${tab === "changelog" ? " active" : ""}`} onClick={() => setTab("changelog")}>
              Changelog
            </button>
          </div>
          <Markdown load={() => readme(v.profile!, mod.key, tab)} deps={[mod.key, tab, mod.version]} />
        </div>
      )}
    </div>
  );
}

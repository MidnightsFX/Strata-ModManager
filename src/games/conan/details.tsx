import { useMemo } from "react";
import { CheckCircle2, Circle, Download, ExternalLink, FolderOpen, HardDriveDownload, ListOrdered, Minus, Plus } from "lucide-react";
import { api, workshopUrl, type Issue } from "../../api";
import type { ModRow } from "../../bindings/ModRow";
import { workshopId, WorkshopButtons, WorkshopChip } from "../../mods/workshop";
import { LikeButton } from "../../mods/HostButtons";
import { IssueList } from "../../mods/OrderedList";
import { formatBytes, formatDate } from "../../format";
import { useShell } from "../../shell/store";
import { entryItem } from "./api";
import { useConan } from "./store";

const shell = () => useShell.getState();

export const sourceLabel = (m: ModRow) =>
  m.installedBy === "steam" ? "Steam Workshop" : m.installedBy === "strata" ? "SteamCMD download" : "In the game's Mods folder";

export function IssueActions({ issue }: { issue: Issue }) {
  const s = useConan();
  const busy = useShell((x) => x.busy);
  const key = issue.key ?? "";
  const pos = s.active.indexOf(key);
  const at = pos < 0 ? undefined : pos;
  const ws = workshopId(issue);
  if (issue.kind === "dependencyDisabled" && issue.other) {
    return (
      <button className="btn small" title="Put it before the mod that needs it" onClick={() => s.activate([issue.other!], at)}>
        Activate it
      </button>
    );
  }
  if ((issue.kind === "notInstalled" || issue.kind === "wrongVersion") && issue.other) {
    return (
      <button className="btn small" onClick={() => s.replace(key, issue.other!)}>
        Use {s.byId.get(issue.other)?.name ?? issue.other}
      </button>
    );
  }
  if ((issue.kind === "missingDependency" || issue.kind === "notInstalled") && ws) {
    const name = s.byId.get(key)?.dependencies.find((d) => d.key === issue.other)?.name ?? s.entryInfo.get(key)?.name;
    return (
      <button
        className="btn small"
        title="Subscribe through Steam and wait for the download"
        disabled={!!busy}
        onClick={() => s.subscribe([ws], { names: name ? { [ws]: name } : undefined, activate: issue.kind === "missingDependency", at })}
      >
        Subscribe
      </button>
    );
  }
  if (issue.kind === "loadOrder") {
    return (
      <button className="btn small" disabled={!!busy} onClick={() => s.sort()}>
        Auto-sort
      </button>
    );
  }
  if (issue.kind === "duplicateFiles") {
    return (
      <button className="btn small" onClick={() => s.deactivate([key])}>
        Remove this one
      </button>
    );
  }
  return null;
}

export function ModDetails() {
  const s = useConan();
  const busy = useShell((x) => x.busy);
  const activeSet = useMemo(() => new Set(s.active), [s.active]);
  const id = s.focused;
  if (!id) {
    return (
      <div className="details-empty">
        <div>
          <ListOrdered size={28} style={{ opacity: 0.5 }} />
          <div style={{ marginTop: 8 }}>Select a mod to see its details.</div>
          <div className="faint" style={{ marginTop: 14, fontSize: 12, lineHeight: 1.8 }}>
            Mods load from top to bottom: a mod lower in the list wins over the ones above it.
          </div>
        </div>
      </div>
    );
  }
  const m = s.byId.get(id);
  const issues = s.issuesByMod.get(id) ?? [];
  const isActive = activeSet.has(id);
  const pick = (other: string) => s.setSelection(activeSet.has(other) ? "active" : "inactive", [other]);

  if (!m) {
    const entry = s.entryInfo.get(id);
    const ws = entryItem({ id });
    const names = ws && entry?.name ? { [ws]: entry.name } : undefined;
    return (
      <div className="details-body">
        <h2>{entry?.name ?? (ws ? `Workshop item ${ws}` : id)}</h2>
        <div className="chips">
          <span className="chip bad">Not installed</span>
        </div>
        <IssueList issues={issues} Actions={IssueActions} />
        <div className="actions">
          {ws && (
            <button className="btn primary" disabled={!!busy} onClick={() => s.subscribe([ws], { names })}>
              <Download size={14} /> Subscribe
            </button>
          )}
          {ws && s.steamcmd?.installed && (
            <button className="btn" disabled={!!busy} onClick={() => s.download([ws])} title="Download with SteamCMD, without subscribing">
              <HardDriveDownload size={14} /> SteamCMD
            </button>
          )}
          {ws && (
            <button className="btn" onClick={() => api.openUrl(workshopUrl(ws))} title="Workshop page">
              <ExternalLink size={14} />
            </button>
          )}
          <button className="btn" onClick={() => s.deactivate([id])}>
            <Minus size={14} /> Remove from list
          </button>
        </div>
      </div>
    );
  }

  const ws = workshopId(m);
  return (
    <div className="details-body">
      <div>
        <h2>{m.name}</h2>
        <div className="dim" style={{ marginTop: 3 }}>
          {m.authors.join(", ") || "Unknown author"}
        </div>
      </div>
      <div className="chips">
        <span className="chip">{sourceLabel(m)}</span>
        {isActive ? <span className="chip accent">Loads #{s.active.indexOf(id) + 1}</span> : <span className="chip">Off</span>}
        {m.supportedVersions.length > 0 && <span className={`chip${m.supportsCurrent ? " good" : " bad"}`}>For {m.supportedVersions.join(", ")}</span>}
        {m.version && <span className="chip">v{m.version}</span>}
        <WorkshopChip store={useConan} mod={m} />
      </div>
      <div className="actions">
        {isActive ? (
          <button className="btn" onClick={() => s.deactivate([id])}>
            <Minus size={14} /> Turn off
          </button>
        ) : (
          <button className="btn primary" onClick={() => s.activate([id])}>
            <Plus size={14} /> Turn on
          </button>
        )}
        {m.folders[0] && (
          <button className="btn" onClick={() => api.openFolder(m.folders[0]).catch((e) => shell().toast("error", String(e)))} title="Open folder">
            <FolderOpen size={14} />
          </button>
        )}
        {ws && (
          <button className="btn" onClick={() => api.openUrl(workshopUrl(ws))} title="Workshop page">
            <ExternalLink size={14} /> Workshop
          </button>
        )}
        {ws && <LikeButton game="conan" fetch={{ source: "workshop", id: ws }} host="the Steam Workshop" label />}
        <WorkshopButtons store={useConan} mod={m} />
      </div>
      <IssueList issues={issues} Actions={IssueActions} />
      {m.dependencies.length > 0 && (
        <div>
          <div className="section-title">Requires</div>
          {m.dependencies.map((d) => {
            const installed = s.byId.get(d.key);
            const dws = workshopId(d);
            return (
              <div className="dep" key={d.key}>
                {activeSet.has(d.key) ? (
                  <CheckCircle2 size={14} color="var(--success)" />
                ) : (
                  <Circle size={14} color={installed ? "var(--warning)" : "var(--error)"} />
                )}
                {installed ? <a onClick={() => pick(d.key)}>{installed.name}</a> : <span>{d.name ?? `Workshop item ${d.key}`}</span>}
                {!installed && dws && !busy && (
                  <a className="faint" onClick={() => s.subscribe([dws], { names: { [dws]: d.name ?? d.key }, activate: isActive, at: isActive ? s.active.indexOf(id) : undefined })}>
                    subscribe
                  </a>
                )}
              </div>
            );
          })}
        </div>
      )}
      <div className="kv">
        <span>Folder name</span>
        <span className="mono">{m.package}</span>
        {ws && (
          <>
            <span>Workshop id</span>
            <span className="mono">{ws}</span>
          </>
        )}
        {m.updated ? (
          <>
            <span>Updated</span>
            <span>{formatDate(m.updated)}</span>
          </>
        ) : null}
        {m.size ? (
          <>
            <span>Size</span>
            <span>{formatBytes(m.size)}</span>
          </>
        ) : null}
        {m.files[0] && (
          <>
            <span>File</span>
            <span className="mono" style={{ fontSize: 11.5 }}>
              {m.files[0]}
            </span>
          </>
        )}
        {m.website && (
          <>
            <span>Website</span>
            <a onClick={() => api.openUrl(m.website!).catch(() => {})} className="ellipsis">
              {m.website}
            </a>
          </>
        )}
      </div>
      {m.description && (
        <div>
          <div className="section-title">Description</div>
          <div className="description">{m.description}</div>
        </div>
      )}
    </div>
  );
}

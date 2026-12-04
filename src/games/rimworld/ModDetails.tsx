import { useEffect, useMemo, useState } from "react";
import { convertFileSrc } from "@tauri-apps/api/core";
import {
  CheckCircle2,
  Circle,
  Copy,
  Download,
  ExternalLink,
  FolderOpen,
  ImageOff,
  ListOrdered,
  Minus,
  Plus,
  Trash2,
} from "lucide-react";
import { api, workshopUrl } from "../../api";
import { type Issue, type ModInfo } from "./api";
import { formatBytes, formatDate } from "../../format";
import { plainText, useRimWorld, versionDismissed } from "./store";
import { SourceIcon, sourceLabel } from "./ModList";
import { RulesDialog } from "./RulesDialog";
import { confirmAction, SeverityIcon } from "../../components/ui";
import { useShell } from "../../shell/store";

const shell = () => useShell.getState();

/** Asks, then unsubscribes from the Workshop mods among `modIds`. */
export async function confirmUnsubscribe(modIds: string[]) {
  const s = useRimWorld.getState();
  const mods = modIds.map((id) => s.byId.get(id)).filter((m) => m?.source === "workshop" && m.workshopId);
  if (!mods.length) return;
  const what = mods.length === 1 ? mods[0]!.name : `${mods.length} mods`;
  const active = mods.filter((m) => s.active.includes(m!.id)).length;
  const ok = await confirmAction(
    `Unsubscribe from ${what}?`,
    `Steam removes the files from your computer.${active ? " It is also taken off this profile's list." : ""} You can subscribe again at any time.`,
    "Unsubscribe",
    true,
  );
  if (ok) await s.unsubscribe(mods.map((m) => m!.id));
}

export function IssueActions({ issue }: { issue: Issue }) {
  const s = useRimWorld();
  const busy = useShell((x) => x.busy);
  const pos = s.active.indexOf(issue.modId);
  if (issue.kind === "missingDependency" && issue.installed && issue.otherId) {
    return (
      <button className="btn small" onClick={() => s.activate([issue.otherId!], pos < 0 ? undefined : pos)}>
        Activate it
      </button>
    );
  }
  if (issue.kind === "notInstalled" && issue.otherId) {
    return (
      <button className="btn small" onClick={() => s.replace(issue.modId, issue.otherId!)}>
        Use {s.byId.get(issue.otherId)?.name ?? issue.otherId}
      </button>
    );
  }
  if ((issue.kind === "missingDependency" || issue.kind === "notInstalled") && issue.workshopId) {
    const depName = s.byId.get(issue.modId)?.dependencies.find((d) => d.id === issue.otherId)?.name;
    const names = depName ? { [issue.workshopId]: depName } : undefined;
    return (
      <button
        className="btn small"
        title="Subscribe through Steam and wait for the download"
        disabled={!!busy}
        onClick={() =>
          s.subscribe([issue.workshopId!], { names, activate: issue.kind === "missingDependency", at: pos < 0 ? undefined : pos })
        }
      >
        Subscribe
      </button>
    );
  }
  if (issue.kind === "loadOrder") {
    return (
      <button className="btn small" onClick={() => s.autoSort()}>
        Auto-sort
      </button>
    );
  }
  if (issue.kind === "wrongVersion") {
    return (
      <button
        className="btn small"
        title={`It works for you: stop warning about this mod until the game moves past ${s.env?.version ?? "this version"}`}
        onClick={() => s.dismissVersionWarning([issue.modId], true)}
      >
        Dismiss
      </button>
    );
  }
  return null;
}

/** Explains a mod's game version status when it isn't marked for the installed version. */
function VersionNote({ mod, isActive }: { mod: ModInfo; isActive: boolean }) {
  const s = useRimWorld();
  if (mod.supportsCurrent || mod.source === "core" || mod.source === "dlc") return null;
  const version = s.env?.version;
  if (versionDismissed(s, mod)) {
    return (
      <div className="dim" style={{ fontSize: 12.5 }}>
        You dismissed the warning that it isn't marked for RimWorld {version}.{" "}
        <a onClick={() => s.dismissVersionWarning([mod.id], false)}>Warn again</a>
      </div>
    );
  }
  // An active mod's warning is in the problem list below, with its own Dismiss button.
  if (isActive) return null;
  return (
    <div className="dim" style={{ fontSize: 12.5 }}>
      Not marked for RimWorld {version}. It may still work.{" "}
      <a onClick={() => s.dismissVersionWarning([mod.id], true)}>Dismiss the warning</a>
    </div>
  );
}

function Ref({ id, onPick }: { id: string; onPick: (id: string) => void }) {
  const byId = useRimWorld((s) => s.byId);
  const m = byId.get(id) ?? byId.get(`${id}_steam`);
  return (
    <a onClick={() => onPick(m?.id ?? id)} title={id}>
      {m?.name ?? id}
    </a>
  );
}

export function ModDetails() {
  const s = useRimWorld();
  const busy = useShell((x) => x.busy);
  const id = s.focused;
  const [rulesFor, setRulesFor] = useState<ModInfo | null>(null);
  const activeSet = useMemo(() => new Set(s.active), [s.active]);
  if (!id) {
    return (
      <div className="details-empty">
        <div>
          <ListOrdered size={28} style={{ opacity: 0.5 }} />
          <div style={{ marginTop: 8 }}>Select a mod to see its details.</div>
          <div className="faint" style={{ marginTop: 14, fontSize: 12, lineHeight: 1.8 }}>
            Double-click or drag to activate · <span className="kbd">Ctrl</span>/<span className="kbd">Shift</span> to select several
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
    const ws = entry?.workshopId ?? (id.startsWith("steam:") ? id.slice(6) : null);
    return (
      <div className="details-body">
        <h2>{entry?.name ?? id}</h2>
        <div className="chips">
          <span className="chip bad">Not installed</span>
        </div>
        <IssueList issues={issues} />
        <div className="kv">
          <span>Package id</span>
          <span className="mono">{id.startsWith("steam:") ? "unknown until installed" : id}</span>
          {ws && (
            <>
              <span>Workshop</span>
              <a onClick={() => api.openUrl(workshopUrl(ws))}>{ws}</a>
            </>
          )}
        </div>
        <div className="actions">
          {ws && (
            <button className="btn primary" disabled={!!busy} onClick={() => s.subscribe([ws], { names: entry?.name ? { [ws]: entry.name } : undefined })}>
              <Download size={14} /> Subscribe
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

  return (
    <>
      <Preview mod={m} />
      <div className="details-body">
        <div>
          <h2>{m.name}</h2>
          <div className="dim" style={{ marginTop: 3 }}>
            {m.authors.join(", ") || "Unknown author"}
          </div>
        </div>
        <div className="chips">
          <span className="chip">
            <SourceIcon source={m.source} size={12} /> {sourceLabel[m.source]}
          </span>
          {isActive ? (
            <span className="chip accent">Active · #{s.active.indexOf(id) + 1}</span>
          ) : (
            <span className="chip">Inactive</span>
          )}
          {m.supportsCurrent ? (
            <span className="chip good">Supports {s.env?.version}</span>
          ) : (
            <span className={`chip${versionDismissed(s, m) ? "" : " bad"}`}>Made for {m.supportedVersions.join(", ") || "?"}</span>
          )}
          {m.modVersion && <span className="chip">v{m.modVersion}</span>}
        </div>
        <VersionNote mod={m} isActive={isActive} />
        <div className="actions">
          {isActive ? (
            <button className="btn" onClick={() => s.deactivate([id])}>
              <Minus size={14} /> Deactivate
            </button>
          ) : (
            <button className="btn primary" onClick={() => s.activate([id])}>
              <Plus size={14} /> Activate
            </button>
          )}
          <button className="btn" onClick={() => api.openFolder(m.path).catch((e) => shell().toast("error", String(e)))} title="Open folder">
            <FolderOpen size={14} />
          </button>
          {m.workshopId && (
            <button className="btn" onClick={() => api.openUrl(workshopUrl(m.workshopId!))} title="Workshop page">
              <ExternalLink size={14} /> Workshop
            </button>
          )}
          <button className="btn" onClick={() => setRulesFor(m)} title="Your own load order rules for this mod">
            <ListOrdered size={14} /> Rules
          </button>
          {m.source === "workshop" && m.workshopId && (
            <button className="btn ghost danger" disabled={!!busy} onClick={() => confirmUnsubscribe([m.id])} title="Unsubscribe through Steam">
              <Trash2 size={14} /> Unsubscribe
            </button>
          )}
        </div>
        <IssueList issues={issues} />
        {m.dependencies.length > 0 && (
          <div>
            <div className="section-title">Requires</div>
            {m.dependencies.map((d) => {
              const candidates = [d.id, ...(d.alternatives ?? [])];
              const activeOne = candidates.find((c) => activeSet.has(c) || activeSet.has(`${c}_steam`));
              const installed = candidates.find((c) => s.byId.has(c) || s.byId.has(`${c}_steam`));
              return (
                <div className="dep" key={d.id}>
                  {activeOne ? (
                    <CheckCircle2 size={14} color="var(--success)" />
                  ) : installed ? (
                    <Circle size={14} color="var(--warning)" />
                  ) : (
                    <Circle size={14} color="var(--error)" />
                  )}
                  {installed ? <Ref id={installed} onPick={pick} /> : <span>{d.name ?? d.id}</span>}
                  {!installed && d.workshopId && !busy && (
                    <a
                      className="faint"
                      onClick={() =>
                        s.subscribe([d.workshopId!], {
                          names: { [d.workshopId!]: d.name ?? d.id },
                          activate: isActive,
                          at: isActive ? s.active.indexOf(id) : undefined,
                        })
                      }
                    >
                      subscribe
                    </a>
                  )}
                </div>
              );
            })}
          </div>
        )}
        <OrderRules mod={m} onPick={pick} />
        <div className="kv">
          <span>Package id</span>
          <span className="mono">{m.packageId}</span>
          {m.workshopId && (
            <>
              <span>Workshop id</span>
              <span className="mono">{m.workshopId}</span>
            </>
          )}
          {m.timeUpdated ? (
            <>
              <span>Updated</span>
              <span>{formatDate(m.timeUpdated)}</span>
            </>
          ) : null}
          {m.size ? (
            <>
              <span>Size</span>
              <span>{formatBytes(m.size)}</span>
            </>
          ) : null}
          <span>Folder</span>
          <span className="mono" style={{ fontSize: 11.5 }}>
            {m.path}
          </span>
          {m.url && (
            <>
              <span>Website</span>
              <a onClick={() => api.openUrl(m.url!).catch(() => {})} className="ellipsis">
                {m.url}
              </a>
            </>
          )}
        </div>
        {m.description && (
          <div>
            <div className="section-title">Description</div>
            <div className="description">{plainText(m.description)}</div>
          </div>
        )}
        <div>
          <button className="btn ghost small" onClick={() => navigator.clipboard.writeText(m.packageId)}>
            <Copy size={13} /> Copy package id
          </button>
        </div>
      </div>
      {rulesFor && <RulesDialog mod={rulesFor} onClose={() => setRulesFor(null)} />}
    </>
  );
}

function Preview({ mod }: { mod: ModInfo }) {
  const [failed, setFailed] = useState(false);
  useEffect(() => setFailed(false), [mod.id]);
  return (
    <div className="preview">
      {mod.preview && !failed ? (
        <img src={convertFileSrc(mod.preview)} alt="" draggable={false} onError={() => setFailed(true)} />
      ) : (
        <ImageOff size={28} />
      )}
    </div>
  );
}

function IssueList({ issues }: { issues: Issue[] }) {
  if (!issues.length) return null;
  return (
    <div className="col" style={{ gap: 6 }}>
      {issues.map((i, n) => (
        <div key={n} className="row" style={{ alignItems: "flex-start" }}>
          <span style={{ marginTop: 2 }}>
            <SeverityIcon severity={i.severity} />
          </span>
          <div className="grow">
            <div>{i.message}</div>
            <div style={{ marginTop: 4 }}>
              <IssueActions issue={i} />
            </div>
          </div>
        </div>
      ))}
    </div>
  );
}

function OrderRules({ mod, onPick }: { mod: ModInfo; onPick: (id: string) => void }) {
  const byId = useRimWorld((s) => s.byId);
  const installed = (ids: string[]) => ids.filter((id) => byId.has(id) || byId.has(`${id}_steam`));
  const after = installed(mod.loadAfter);
  const before = installed(mod.loadBefore);
  const incompatible = installed(mod.incompatibleWith);
  if (!after.length && !before.length && !incompatible.length) return null;
  const list = (ids: string[]) =>
    ids.map((id, i) => (
      <span key={id}>
        {i > 0 && ", "}
        <Ref id={id} onPick={onPick} />
      </span>
    ));
  return (
    <div>
      <div className="section-title">Load order (from the author)</div>
      <div className="kv">
        {after.length > 0 && (
          <>
            <span>Loads after</span>
            <span>{list(after)}</span>
          </>
        )}
        {before.length > 0 && (
          <>
            <span>Loads before</span>
            <span>{list(before)}</span>
          </>
        )}
        {incompatible.length > 0 && (
          <>
            <span>Conflicts with</span>
            <span>{list(incompatible)}</span>
          </>
        )}
      </div>
    </div>
  );
}

import { useEffect, useMemo, useState } from "react";
import { FileCode2, FolderOpen, RefreshCw, RotateCcw, Search } from "lucide-react";
import { api, errorText } from "../api";
import { timeAgo, useStore } from "../store";
import { useValheim } from "./store";
import { vh, type CfgEntry, type ConfigContent, type ConfigFile } from "./api";
import { Switch } from "./parts";

const NUMBER = /^(S?Byte|U?Int(16|32|64)|Single|Double|Decimal)$/;

/** BepInEx config files of the active profile, as forms (or plain text). */
export function ConfigPage() {
  const v = useValheim();
  const shell = useStore();
  const [files, setFiles] = useState<ConfigFile[] | null>(null);
  const [path, setPath] = useState<string | null>(null);
  const [content, setContent] = useState<ConfigContent | null>(null);
  const [edits, setEdits] = useState<Record<string, string>>({});
  const [raw, setRaw] = useState<string | null>(null);
  const [filter, setFilter] = useState("");
  const id = v.profile?.id;

  const loadFiles = () => {
    if (!id) return;
    vh.configFiles(id)
      .then(setFiles)
      .catch((e) => shell.toast("error", errorText(e)));
  };
  useEffect(loadFiles, [id]);
  useEffect(() => {
    setContent(null);
    setEdits({});
    setRaw(null);
    if (!id || !path) return;
    vh.configRead(id, path)
      .then(setContent)
      .catch((e) => shell.toast("error", errorText(e)));
    // A new file or profile.
  }, [id, path]);

  const q = filter.trim().toLowerCase();
  const shownFiles = useMemo(() => (files ?? []).filter((f) => !q || `${f.path} ${f.owner ?? ""}`.toLowerCase().includes(q)), [files, q]);
  const dirty = Object.keys(edits).length > 0 || (raw !== null && raw !== content?.text);

  const save = async () => {
    if (!id || !path || !content) return;
    const changes: [string, string, string][] = Object.entries(edits).map(([k, value]) => {
      const [section, key] = JSON.parse(k) as [string, string];
      return [section, key, value];
    });
    const r = await shell.run("Saving…", () => vh.configWrite(id, path, changes, raw));
    if (!r) return;
    setContent(r);
    setEdits({});
    setRaw(null);
    shell.toast("success", `Saved ${path}. The game reads it the next time it starts.`);
  };

  const keyOf = (section: string, key: string) => JSON.stringify([section, key]);
  const value = (section: string, e: CfgEntry) => edits[keyOf(section, e.key)] ?? e.value;
  const set = (section: string, e: CfgEntry, val: string) => {
    const k = keyOf(section, e.key);
    const next = { ...edits };
    if (val === e.value) delete next[k];
    else next[k] = val;
    setEdits(next);
  };

  return (
    <>
      <div className="toolbar">
        <div className="search">
          <Search size={14} />
          <input id="vh-search" className="input" placeholder="Search files and settings…" value={filter} onChange={(e) => setFilter(e.target.value)} />
        </div>
        <span className="grow" />
        <button className="btn ghost icon" title="Look again" onClick={loadFiles}>
          <RefreshCw size={15} />
        </button>
        {path && content && content.sections.length > 0 && (
          <button className={`btn${raw !== null ? " primary-outline" : ""}`} onClick={() => setRaw(raw === null ? content.text : null)}>
            <FileCode2 size={14} /> {raw === null ? "Edit as text" : "Edit as form"}
          </button>
        )}
        <button className="btn ghost" disabled={!dirty} onClick={() => (setEdits({}), setRaw(null))}>
          Discard
        </button>
        <button className="btn primary" disabled={!dirty} onClick={save}>
          Save
        </button>
      </div>
      <div className="vh-body config">
        <div className="pane">
          <div className="pane-head">
            Config files <span className="count">{files?.length ?? ""}</span>
          </div>
          <div className="list vh-list">
            {files?.length === 0 && <div className="list-empty">No config files yet. Mods write theirs the first time the game starts with them.</div>}
            {shownFiles.map((f) => (
              <div key={f.path} className={`vh-row${f.path === path ? " selected" : ""}`} onClick={() => !dirty && setPath(f.path)} title={dirty ? "Save or discard first" : undefined}>
                <div className="vh-row-text">
                  <div className="vh-row-title">
                    <span className="ellipsis">{f.owner ?? f.path.replace(/\.cfg$/i, "")}</span>
                  </div>
                  <div className="vh-row-sub ellipsis faint mono">
                    {f.path} · {timeAgo(f.modified)}
                  </div>
                </div>
              </div>
            ))}
          </div>
        </div>
        <div className="pane details cfg-editor">
          {!path && <div className="details-empty">Pick a config file.</div>}
          {path && !content && <div className="details-empty">Loading…</div>}
          {path && content && (
            <div className="details-body">
              <div className="row">
                <h2 className="grow ellipsis">{path}</h2>
                <button className="btn ghost icon" title="Open the folder" onClick={() => v.dataDir && api.openFolder(`${v.dataDir}\\profiles\\${id}\\BepInEx\\config`)}>
                  <FolderOpen size={15} />
                </button>
              </div>
              {raw !== null || content.sections.length === 0 ? (
                <textarea className="input mono cfg-text" spellCheck={false} value={raw ?? content.text} onChange={(e) => setRaw(e.target.value)} />
              ) : (
                content.sections.map((s) => {
                  const entries = s.entries.filter((e) => !q || `${s.name} ${e.key} ${e.description}`.toLowerCase().includes(q) || path.toLowerCase().includes(q));
                  if (!entries.length) return null;
                  return (
                    <div key={s.name} className="cfg-section">
                      <div className="section-title">{s.name || "Settings"}</div>
                      {entries.map((e) => (
                        <CfgField key={e.key} entry={e} value={value(s.name, e)} changed={keyOf(s.name, e.key) in edits} onChange={(val) => set(s.name, e, val)} />
                      ))}
                    </div>
                  );
                })
              )}
            </div>
          )}
        </div>
      </div>
    </>
  );
}

function CfgField({ entry: e, value, changed, onChange }: { entry: CfgEntry; value: string; changed: boolean; onChange: (v: string) => void }) {
  const isBool = e.kind === "Boolean" || (["true", "false"].includes(e.value.toLowerCase()) && !e.kind);
  const isNum = NUMBER.test(e.kind);
  const flags = e.flags && e.options.length > 0;
  const chosen = value.split(",").map((x) => x.trim());
  let control;
  if (isBool) {
    control = <Switch on={value.toLowerCase() === "true"} onChange={(on) => onChange(on ? "true" : "false")} />;
  } else if (flags) {
    control = (
      <div className="cfg-flags">
        {e.options.map((o) => (
          <label key={o} className="check">
            <input type="checkbox" checked={chosen.includes(o)} onChange={(ev) => onChange((ev.target.checked ? [...chosen.filter(Boolean), o] : chosen.filter((x) => x !== o)).join(", "))} />
            <span>{o}</span>
          </label>
        ))}
      </div>
    );
  } else if (e.options.length) {
    control = (
      <select className="select" value={value} onChange={(ev) => onChange(ev.target.value)}>
        {!e.options.includes(value) && <option value={value}>{value}</option>}
        {e.options.map((o) => (
          <option key={o} value={o}>
            {o}
          </option>
        ))}
      </select>
    );
  } else if (isNum && e.min != null && e.max != null) {
    const step = /Int|Byte/.test(e.kind) ? 1 : (e.max - e.min) / 100;
    control = (
      <div className="row grow">
        <input className="grow" type="range" min={e.min} max={e.max} step={step} value={Number(value) || 0} onChange={(ev) => onChange(ev.target.value)} />
        <input className="input num" value={value} onChange={(ev) => onChange(ev.target.value)} />
      </div>
    );
  } else {
    control = <input className={`input grow${isNum ? " num" : ""}`} value={value} onChange={(ev) => onChange(ev.target.value)} />;
  }
  const isDefault = e.default == null || e.default === value;
  return (
    <div className={`cfg-field${changed ? " changed" : ""}`}>
      <div className="cfg-key">
        <span>{e.key}</span>
        {e.kind && <span className="faint">{e.kind}</span>}
      </div>
      <div className="cfg-control">
        {control}
        {!isDefault && (
          <button className="btn ghost icon small" title={`Back to the default (${e.default || "empty"})`} onClick={() => onChange(e.default ?? "")}>
            <RotateCcw size={12} />
          </button>
        )}
      </div>
      {e.description && <div className="cfg-desc">{e.description}</div>}
    </div>
  );
}

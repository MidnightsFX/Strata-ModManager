import { useEffect, useMemo, useState } from "react";
import { ChevronRight, Eye, EyeOff, FileCode2, FolderOpen, RefreshCw, RotateCcw, Search } from "lucide-react";
import { api, errorText } from "../api";
import { timeAgo, useStore } from "../store";
import { useValheim } from "./store";
import { packTitle, vh, type CfgEntry, type ConfigContent, type ConfigFile, type SettingRef } from "./api";
import { Switch } from "./parts";
import { sameSetting, useAuthor } from "./publish";

const NUMBER = /^(S?Byte|U?Int(16|32|64)|Single|Double|Decimal)$/;

interface FileNode {
  kind: "file";
  label: string;
  file: ConfigFile;
}
interface DirNode {
  kind: "dir";
  key: string;
  label: string;
  /** The mod's BepInEx config, shown when the folder is picked. */
  main?: ConfigFile;
  children: TreeNode[];
  count: number;
  modified: number;
}
type TreeNode = FileNode | DirNode;

const byLabel = (a: TreeNode, b: TreeNode) => a.label.localeCompare(b.label, undefined, { sensitivity: "base" });

/** Config files grouped by the mod they belong to: one folder per mod with more than one file. */
function configTree(files: ConfigFile[]): TreeNode[] {
  const top: TreeNode[] = [];
  const groups = new Map<string, { label: string; files: ConfigFile[] }>();
  const norm = (s: string) => s.toLowerCase().replace(/[ _-]/g, "");
  const folderOf = (f: ConfigFile) => (f.path.includes("/") ? f.path.slice(0, f.path.indexOf("/")) : null);
  // Configs left by mods that are not installed: `Author.ModName.cfg` belongs with `ModName/`.
  const looseFolders = new Map(files.filter((f) => !f.owner && folderOf(f)).map((f) => [norm(folderOf(f)!), folderOf(f)!]));
  for (const f of files) {
    const folder = folderOf(f) ?? (f.owner || !/\.cfg$/i.test(f.path) ? null : looseFolders.get(norm(f.path.replace(/\.cfg$/i, "").split(".").pop()!)) ?? null);
    const key = f.owner ? `mod:${f.owner}` : folder ? `dir:${folder}` : null;
    if (!key) {
      top.push({ kind: "file", label: f.path.replace(/\.cfg$/i, ""), file: f });
      continue;
    }
    const g = groups.get(key) ?? { label: f.owner ?? folder!, files: [] };
    g.files.push(f);
    groups.set(key, g);
  }
  for (const [key, g] of groups) {
    if (g.files.length === 1 && !g.files[0].path.includes("/")) {
      top.push({ kind: "file", label: g.label, file: g.files[0] });
      continue;
    }
    const main = g.files.filter((f) => !f.path.includes("/") && /\.cfg$/i.test(f.path)).sort((a, b) => a.path.length - b.path.length)[0];
    const rest = g.files.filter((f) => f !== main);
    // A mod's own folder (Clans/…) is the mod's folder here, not a level below it.
    const folders = new Set(rest.filter((f) => f.path.includes("/")).map((f) => f.path.slice(0, f.path.indexOf("/") + 1)));
    const strip = folders.size === 1 ? [...folders][0] : "";
    const root: DirNode = { kind: "dir", key, label: g.label, main, children: [], count: 0, modified: 0 };
    for (const f of rest) {
      const parts = (f.path.startsWith(strip) ? f.path.slice(strip.length) : f.path).split("/");
      let dir = root;
      for (const part of parts.slice(0, -1)) {
        let next = dir.children.find((c): c is DirNode => c.kind === "dir" && c.label === part);
        if (!next) {
          next = { kind: "dir", key: `${dir.key}/${part}`, label: part, children: [], count: 0, modified: 0 };
          dir.children.push(next);
        }
        dir = next;
      }
      dir.children.push({ kind: "file", label: parts[parts.length - 1], file: f });
    }
    tally(root);
    top.push(root);
  }
  return top.sort(byLabel);
}

function tally(d: DirNode) {
  d.count = d.main ? 1 : 0;
  d.modified = d.main?.modified ?? 0;
  for (const c of d.children) {
    if (c.kind === "dir") tally(c);
    d.count += c.kind === "dir" ? c.count : 1;
    d.modified = Math.max(d.modified, c.kind === "dir" ? c.modified : c.file.modified);
  }
  d.children.sort((a, b) => (a.kind === b.kind ? byLabel(a, b) : a.kind === "dir" ? -1 : 1));
}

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
  const author = useAuthor((s) => (s.profileId === id ? s.status : null));
  const packPath = path ? `BepInEx/config/${path}` : "";
  const fileShared = !!author && path?.toLowerCase().endsWith(".cfg") && !author.excludeFiles.includes(packPath);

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
  const tree = useMemo(() => configTree((files ?? []).filter((f) => !q || `${f.path} ${f.owner ?? ""}`.toLowerCase().includes(q))), [files, q]);
  const [open, setOpen] = useState<Set<string>>(new Set());
  const dirty = Object.keys(edits).length > 0 || (raw !== null && raw !== content?.text);

  const isOpen = (d: DirNode) => !!q || open.has(d.key);
  const toggle = (d: DirNode, to = !open.has(d.key)) => {
    const next = new Set(open);
    if (to) next.add(d.key);
    else next.delete(d.key);
    setOpen(next);
  };
  const pickDir = (d: DirNode) => {
    if (d.main && d.main.path !== path && !dirty) {
      setPath(d.main.path);
      toggle(d, true);
    } else toggle(d);
  };

  const rows = (nodes: TreeNode[], depth: number): React.ReactNode[] =>
    nodes.flatMap((n) => {
      const indent = { paddingLeft: 10 + depth * 16 };
      if (n.kind === "file") {
        const f = n.file;
        const pick = () => !dirty && setPath(f.path);
        const cls = `vh-row${depth ? " tree" : ""}${f.path === path ? " selected" : ""}`;
        const hint = dirty ? "Save or discard first" : f.path;
        if (depth)
          return (
            <div key={f.path} className={cls} style={indent} onClick={pick} title={hint}>
              <span className="tree-twist" />
              <span className="ellipsis grow">{n.label}</span>
              <span className="faint">{timeAgo(f.modified)}</span>
            </div>
          );
        return (
          <div key={f.path} className={`${cls} tree-mod`} onClick={pick} title={dirty ? hint : undefined}>
            <span className="tree-twist" />
            <div className="vh-row-text">
              <div className="vh-row-title">
                <span className="ellipsis">{n.label}</span>
              </div>
              <div className="vh-row-sub ellipsis faint mono">
                {f.path} · {timeAgo(f.modified)}
              </div>
            </div>
          </div>
        );
      }
      const expanded = isOpen(n);
      const twist = (
        <span
          className={`tree-twist${expanded ? " open" : ""}`}
          onClick={(e) => {
            e.stopPropagation();
            toggle(n);
          }}
        >
          <ChevronRight size={14} />
        </span>
      );
      const cls = `vh-row${depth ? " tree" : ""}${n.main && n.main.path === path ? " selected" : ""}`;
      const row = depth ? (
        <div key={n.key} className={cls} style={indent} onClick={() => pickDir(n)}>
          {twist}
          <span className="ellipsis grow">{n.label}</span>
          <span className="faint">{n.count}</span>
        </div>
      ) : (
        <div key={n.key} className={`${cls} tree-mod`} onClick={() => pickDir(n)} title={dirty && n.main && n.main.path !== path ? "Save or discard first" : undefined}>
          {twist}
          <div className="vh-row-text">
            <div className="vh-row-title">
              <span className="ellipsis">{n.label}</span>
              <span className="faint">{n.count === 1 ? "1 file" : `${n.count} files`}</span>
            </div>
            <div className="vh-row-sub ellipsis faint mono">{n.main ? `${n.main.path} · ${timeAgo(n.main.modified)}` : `Updated ${timeAgo(n.modified)}`}</div>
          </div>
        </div>
      );
      return [row, ...(expanded ? rows(n.children, depth + 1) : [])];
    });

  const save = async () => {
    if (!id || !path || !content) return;
    const changes: [string, string, string][] = Object.entries(edits).map(([k, value]) => {
      const [section, key] = JSON.parse(k) as [string, string];
      return [section, key, value];
    });
    const r = await shell.run("Saving…", () => vh.configWrite(id, path, changes, raw));
    if (!r) return;
    useAuthor.getState().schedule();
    setContent(r);
    setEdits({});
    setRaw(null);
    shell.toast("success", `Saved ${path}. The game reads it the next time it starts.`);
  };

  const keepOut = async (x: SettingRef) => {
    const s = useAuthor.getState().status;
    if (!id || !s) return;
    const out = s.excludeSettings.some((y) => sameSetting(x, y));
    const next = out ? s.excludeSettings.filter((y) => !sameSetting(x, y)) : [...s.excludeSettings, x];
    const ok = await shell.run("Saving…", () => vh.packSetExclusions(id, s.excludeMods, s.excludeFiles, next).then(() => true));
    if (!ok) return;
    useAuthor.getState().schedule();
    await useAuthor.getState().check();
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
            {rows(tree, 0)}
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
                      {entries.map((e) => {
                        const ref = { path: packPath, section: s.name, key: e.key };
                        const share = fileShared && author ? { out: author.excludeSettings.some((y) => sameSetting(ref, y)), pack: packTitle(author.origin), toggle: () => keepOut(ref) } : undefined;
                        return <CfgField key={e.key} entry={e} value={value(s.name, e)} changed={keyOf(s.name, e.key) in edits} onChange={(val) => set(s.name, e, val)} share={share} />;
                      })}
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

/** On the profile a modpack is published from: whether the setting is kept out of it. */
interface ShareSetting {
  out: boolean;
  pack: string;
  toggle: () => void;
}

function CfgField({ entry: e, value, changed, onChange, share }: { entry: CfgEntry; value: string; changed: boolean; onChange: (v: string) => void; share?: ShareSetting }) {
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
        {share?.out && <span className="chip tiny">Not in {share.pack}</span>}
      </div>
      <div className="cfg-control">
        {control}
        {!isDefault && (
          <button className="btn ghost icon small" title={`Back to the default (${e.default || "empty"})`} onClick={() => onChange(e.default ?? "")}>
            <RotateCcw size={12} />
          </button>
        )}
        {share && (
          <button className="btn ghost icon small" title={share.out ? `Share this setting in ${share.pack} again` : `Keep this setting out of ${share.pack}`} onClick={share.toggle}>
            {share.out ? <Eye size={12} /> : <EyeOff size={12} />}
          </button>
        )}
      </div>
      {e.description && <div className="cfg-desc">{e.description}</div>}
    </div>
  );
}

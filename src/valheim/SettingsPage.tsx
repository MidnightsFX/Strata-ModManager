import { useEffect, useState } from "react";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { AlertTriangle, FolderOpen, FolderPlus, Loader2, Plus, RefreshCw, SlidersHorizontal, X } from "lucide-react";
import { api, errorText } from "../api";
import { formatBytes, timeAgo, useStore } from "../store";
import { confirmAction } from "../components/ui";
import { useValheim } from "./store";
import { vh, type VSettings } from "./api";
import { LaunchDialog } from "./LaunchDialog";
import { NexusSettings } from "./NexusSettings";

type PathKey = "gameDir" | "serverDir";

export function SettingsPage() {
  const v = useValheim();
  const shell = useStore();
  const [draft, setDraft] = useState<VSettings | null>(v.settings);
  const [defaults, setDefaults] = useState(false);
  const [adding, setAdding] = useState<{ name: string; base: string; community: string; testing: boolean; result: string | null; ok: boolean } | null>(null);
  useEffect(() => setDraft(v.settings), [v.settings]);
  if (!draft || !v.settings) return null;
  const changed = JSON.stringify(draft) !== JSON.stringify(v.settings);
  const env = v.env;

  const browse = async (key: PathKey) => {
    const picked = await openDialog({ directory: true, multiple: false, title: "Choose a folder" });
    if (typeof picked === "string") setDraft({ ...draft, [key]: picked });
  };

  const pathField = (key: PathKey, label: string, detected: string | null | undefined, help: string) => (
    <div className="field">
      <div className="field-label">{label}</div>
      <div className="col" style={{ gap: 4 }}>
        <div className="row">
          <input
            className="input grow mono"
            value={draft[key] ?? ""}
            placeholder={detected ? `Detected: ${detected}` : "Not found"}
            onChange={(e) => setDraft({ ...draft, [key]: e.target.value || null })}
          />
          <button className="btn" onClick={() => browse(key)}>
            Browse…
          </button>
          {(draft[key] || detected) && (
            <button className="btn ghost icon" title="Open" onClick={() => api.openFolder((draft[key] || detected)!)}>
              <FolderOpen size={15} />
            </button>
          )}
        </div>
        <div className="field-help">{help}</div>
      </div>
    </div>
  );

  const toggleSource = (id: string, on: boolean) =>
    setDraft({ ...draft, disabledSources: on ? draft.disabledSources.filter((x) => x !== id) : [...draft.disabledSources, id] });

  const testAndAdd = async () => {
    if (!adding) return;
    setAdding({ ...adding, testing: true, result: null });
    try {
      const t = await vh.testSource(adding.base, adding.community || "valheim");
      const taken = new Set([...v.sources.map((x) => x.id), ...draft.sources.map((x) => x.id)]);
      const slug = adding.name.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "") || "source";
      let id = slug;
      for (let n = 2; taken.has(id); n++) id = `${slug}-${n}`;
      setDraft({ ...draft, sources: [...draft.sources, { id, name: adding.name.trim() || adding.base, listingUrl: t.listingUrl, apiBase: t.apiBase }] });
      setAdding(null);
      shell.toast("success", `Found ${t.packages.toLocaleString()} packages. Save settings to start using it.`);
    } catch (e) {
      setAdding({ ...adding, testing: false, result: errorText(e), ok: false });
    }
  };

  const addFolder = async () => {
    const picked = await openDialog({ directory: true, multiple: false, title: "A folder with your mod projects or builds" });
    if (typeof picked === "string" && !draft.localFolders.includes(picked)) setDraft({ ...draft, localFolders: [...draft.localFolders, picked] });
  };

  const clean = async () => {
    const r = await shell.run("Cleaning the package cache…", () => vh.cleanCache());
    if (r) shell.toast("success", r[0] ? `Removed ${r[0]} unused packages (${formatBytes(r[1])}).` : "No unused packages in the cache.");
  };

  const restore = async () => {
    const ok = await confirmAction(
      "Restore the vanilla game folder?",
      "Removes the BepInEx loader files this app copied into Valheim's folder (and puts back any it replaced), so starting Valheim from Steam runs it without mods. Launching a profile from here copies them back.",
      "Restore",
    );
    if (!ok) return;
    const r = await shell.run("Restoring…", () => vh.restoreVanilla());
    if (r) shell.toast("success", r.length ? `Removed ${r.length} files from the game folder.` : "The game folder had nothing from this app.");
  };

  return (
    <>
      <div className="toolbar">
        <h1>Settings</h1>
        <span className="dim">Valheim</span>
        <span className="grow" />
        <button className="btn ghost" disabled={!changed} onClick={() => setDraft(v.settings)}>
          Discard
        </button>
        <button className="btn primary" disabled={!changed} onClick={() => v.saveSettings(draft)}>
          Save settings
        </button>
      </div>
      <div className="page page-narrow">
        <div className="settings-section">
          <h2>Valheim</h2>
          {pathField("gameDir", "Game folder", env?.gameDir, "Where valheim.exe is.")}
          {pathField("serverDir", "Dedicated server folder", env?.serverDir, "Valheim Dedicated Server (in Steam's Tools). Needed only to run a server from here.")}
          {env?.problems.map((p) => (
            <div key={p} className="sev-warning row">
              <AlertTriangle size={14} /> {p}
            </div>
          ))}
        </div>

        <div className="settings-section">
          <h2>Launching</h2>
          <div className="field">
            <div className="field-label">Launch options</div>
            <div className="col" style={{ gap: 4 }}>
              <div className="row">
                <button className="btn" onClick={() => setDefaults(true)}>
                  <SlidersHorizontal size={14} /> Edit…
                </button>
              </div>
              <div className="field-help">Window, resolution, console and more, for every profile. A profile can change any of them.</div>
            </div>
          </div>
          <div className="field">
            <div className="field-label">Game folder</div>
            <div className="col" style={{ gap: 4 }}>
              <div className="row">
                <button className="btn" onClick={restore}>
                  Restore the vanilla game folder…
                </button>
              </div>
              <div className="field-help">
                To load a profile, its BepInEx loader (winhttp.dll and doorstop files) is copied into the game folder at launch. They do nothing unless a profile is launched.
              </div>
            </div>
          </div>
        </div>

        <div className="settings-section">
          <h2>Mod sources</h2>
          <div className="source-list">
            {[...v.sources, ...draft.sources.filter((d) => !v.sources.some((x) => x.id === d.id)).map((d) => ({ ...d, custom: true, enabled: true, packages: 0, fetched: 0, loading: false, error: null }))]
              .filter((s) => !s.custom || draft.sources.some((d) => d.id === s.id))
              .map((s) => {
              const on = !draft.disabledSources.includes(s.id);
              return (
                <div key={s.id} className="source-item">
                  <label className="check grow">
                    <input type="checkbox" checked={on} onChange={(e) => toggleSource(s.id, e.target.checked)} />
                    <div>
                      <div>
                        <b>{s.name}</b> <span className="faint mono" style={{ fontSize: 11.5 }}>{s.listingUrl}</span>
                      </div>
                      <div className="faint" style={{ fontSize: 12 }}>
                        {s.loading ? "Loading…" : s.packages ? `${s.packages.toLocaleString()} package${s.packages === 1 ? "" : "s"}, checked ${timeAgo(s.fetched)}` : s.enabled ? "Not loaded" : "Off"}
                        {s.error && <span className="sev-warning"> · {s.error}</span>}
                      </div>
                    </div>
                  </label>
                  {s.loading && <Loader2 size={14} className="spin faint" />}
                  {s.custom && (
                    <button className="btn ghost icon small" title="Remove this source" onClick={() => setDraft({ ...draft, sources: draft.sources.filter((x) => x.id !== s.id), disabledSources: draft.disabledSources.filter((x) => x !== s.id) })}>
                      <X size={13} />
                    </button>
                  )}
                </div>
              );
            })}
          </div>
          {adding && (
            <div className="add-source">
              <div className="form-grid">
                <label>Name</label>
                <input className="input" placeholder="e.g. Our server" value={adding.name} onChange={(e) => setAdding({ ...adding, name: e.target.value })} />
                <label>Address</label>
                <input className="input mono" placeholder="https://mods.example.com" value={adding.base} onChange={(e) => setAdding({ ...adding, base: e.target.value })} />
                <label>Community</label>
                <input className="input mono" placeholder="valheim" value={adding.community} onChange={(e) => setAdding({ ...adding, community: e.target.value })} />
              </div>
              <div className="field-help">Any server with Thunderstore's package API, such as a self-hosted mod server. Plain http works only for one on this machine.</div>
              {adding.result && <div className={adding.ok ? "sev-ok" : "sev-warning"}>{adding.result}</div>}
              <div className="row">
                <button className="btn primary" disabled={!adding.base.trim() || adding.testing} onClick={testAndAdd}>
                  {adding.testing ? <Loader2 size={14} className="spin" /> : null} Check and add
                </button>
                <button className="btn ghost" onClick={() => setAdding(null)}>
                  Cancel
                </button>
              </div>
            </div>
          )}
          <div className="row" style={{ marginTop: 8 }}>
            <button className="btn" onClick={() => v.refreshSources(true)}>
              <RefreshCw size={14} /> Fetch the latest lists
            </button>
            {!adding && (
              <button className="btn" onClick={() => setAdding({ name: "", base: "", community: "valheim", testing: false, result: null, ok: false })}>
                <Plus size={14} /> Add a source…
              </button>
            )}
          </div>
          <label className="check" style={{ marginTop: 12 }}>
            <input type="checkbox" checked={draft.showDeprecated} onChange={(e) => setDraft({ ...draft, showDeprecated: e.target.checked })} />
            <span>Show deprecated mods when browsing</span>
          </label>
          <label className="check">
            <input type="checkbox" checked={draft.showNsfw} onChange={(e) => setDraft({ ...draft, showNsfw: e.target.checked })} />
            <span>Show mods marked NSFW when browsing</span>
          </label>
        </div>

        <NexusSettings />

        <div className="settings-section">
          <h2>Local mods</h2>
          <div className="field-help" style={{ marginBottom: 8 }}>
            Folders searched for mods you build: package folders with a manifest.json, release zips, or build folders. Link them into a profile from Mods → Local mod → Linked build folders.
          </div>
          <div className="source-list">
            {draft.localFolders.length === 0 && <div className="source-item faint">No folders yet.</div>}
            {draft.localFolders.map((f) => (
              <div key={f} className="source-item">
                <span className="grow mono ellipsis" style={{ fontSize: 12 }}>
                  {f}
                </span>
                <button className="btn ghost icon small" title="Open" onClick={() => api.openFolder(f)}>
                  <FolderOpen size={13} />
                </button>
                <button className="btn ghost icon small" title="Forget this folder" onClick={() => setDraft({ ...draft, localFolders: draft.localFolders.filter((x) => x !== f) })}>
                  <X size={13} />
                </button>
              </div>
            ))}
          </div>
          <div className="row" style={{ marginTop: 8 }}>
            <button className="btn" onClick={addFolder}>
              <FolderPlus size={14} /> Add a folder…
            </button>
          </div>
        </div>

        <div className="settings-section">
          <h2>Storage</h2>
          <div className="field">
            <div className="field-label">Downloads</div>
            <div className="col" style={{ gap: 4 }}>
              <div className="row">
                <button className="btn" onClick={clean}>
                  Clean the package cache
                </button>
                <button className="btn ghost icon" title="Open the data folder" onClick={() => api.openFolder(v.dataDir)}>
                  <FolderOpen size={15} />
                </button>
              </div>
              <div className="field-help">Downloaded packages are kept so other profiles and reinstalls need no download. Cleaning removes the ones no profile uses.</div>
            </div>
          </div>
        </div>
      </div>
      {defaults && v.profile && <LaunchDialog defaults profileId={v.profile.id} onClose={() => setDefaults(false)} />}
    </>
  );
}

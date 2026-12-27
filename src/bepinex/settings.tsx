import { useState, type ReactNode } from "react";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { AlertTriangle, FolderOpen, FolderPlus, Loader2, Plus, RefreshCw, SlidersHorizontal, X } from "lucide-react";
import { api, errorText } from "../api";
import { formatBytes, timeAgo } from "../format";
import { useShell } from "../shell/store";
import { confirmAction } from "../components/ui";
import { PathField, SettingsSection, SourceRow, toggleSource } from "../pages/Settings";
import type { SettingsUi } from "../games/registry";
import type { Bep } from "./store";
import { sourceId, type BepSettings } from "./api";
import { LaunchDialog } from "./LaunchDialog";

const shell = () => useShell.getState();

/** The Settings page's part for a BepInEx game; `serverHelp` says where its dedicated server, if it has one, comes from. */
export function bepSettingsUi(b: Bep, serverHelp?: string): SettingsUi<BepSettings> {
  const { useGame, community } = b;
  const vh = b.api;

  function Sources({ draft, set, shared }: { draft: BepSettings; set: (s: BepSettings) => void; shared: ReactNode }) {
    const v = useGame();
    const [adding, setAdding] = useState<{ name: string; base: string; community: string; testing: boolean; result: string | null; ok: boolean } | null>(null);

    const testAndAdd = async () => {
      if (!adding) return;
      setAdding({ ...adding, testing: true, result: null });
      try {
        const t = await vh.testSource(adding.base, adding.community || community);
        const id = sourceId(adding.name, [...v.sources.map((x) => x.id), ...draft.sources.map((x) => x.id)]);
        set({ ...draft, sources: [...draft.sources, { id, name: adding.name.trim() || adding.base, listingUrl: t.listingUrl, apiBase: t.apiBase }] });
        setAdding(null);
        shell().toast("success", `Found ${t.packages.toLocaleString()} package${t.packages === 1 ? "" : "s"}. Save settings to start using it.`);
      } catch (e) {
        setAdding({ ...adding, testing: false, result: errorText(e), ok: false });
      }
    };

    const sources = [...v.sources, ...draft.sources.filter((d) => !v.sources.some((x) => x.id === d.id)).map((d) => ({ ...d, custom: true, enabled: true, packages: 0, fetched: 0, loading: false, error: null }))].filter(
      (s) => !s.custom || draft.sources.some((d) => d.id === s.id),
    );

    return (
      <>
        <div className="source-list" style={{ marginTop: 12 }}>
          {sources.map((s) => (
            <SourceRow
              key={s.id}
              name={s.name}
              address={s.listingUrl}
              on={!draft.disabledSources.includes(s.id)}
              setOn={(on) => set(toggleSource(draft, s.id, on))}
              note={
                <>
                  {s.loading ? "Loading…" : s.packages ? `${s.packages.toLocaleString()} package${s.packages === 1 ? "" : "s"}, checked ${timeAgo(s.fetched)}` : s.enabled ? "Not loaded" : "Off"}
                  {s.error && <span className="sev-warning"> · {s.error}</span>}
                </>
              }
            >
              {s.loading && <Loader2 size={14} className="spin faint" />}
              {s.custom && (
                <button
                  className="btn ghost icon small"
                  title="Remove this source"
                  onClick={() => set({ ...draft, sources: draft.sources.filter((x) => x.id !== s.id), disabledSources: draft.disabledSources.filter((x) => x !== s.id) })}
                >
                  <X size={13} />
                </button>
              )}
            </SourceRow>
          ))}
          {shared}
        </div>
        {adding && (
          <div className="add-source">
            <div className="form-grid">
              <label>Name</label>
              <input className="input" placeholder="e.g. Our server" value={adding.name} onChange={(e) => setAdding({ ...adding, name: e.target.value })} />
              <label>Address</label>
              <input className="input mono" placeholder="https://mods.example.com" value={adding.base} onChange={(e) => setAdding({ ...adding, base: e.target.value })} />
              <label>Community</label>
              <input className="input mono" placeholder={community} value={adding.community} onChange={(e) => setAdding({ ...adding, community: e.target.value })} />
            </div>
            <div className="field-help">Any server with Thunderstore's package API, such as a Strata Mod Host server. Plain http works only for one on this machine.</div>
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
            <button className="btn" onClick={() => setAdding({ name: "", base: "", community, testing: false, result: null, ok: false })}>
              <Plus size={14} /> Add a source…
            </button>
          )}
        </div>
        <div style={{ margin: "12px 0" }}>
          <label className="check">
            <input type="checkbox" checked={draft.showDeprecated} onChange={(e) => set({ ...draft, showDeprecated: e.target.checked })} />
            <span>Show deprecated mods when browsing</span>
          </label>
          <label className="check">
            <input type="checkbox" checked={draft.showNsfw} onChange={(e) => set({ ...draft, showNsfw: e.target.checked })} />
            <span>Show mods marked NSFW when browsing</span>
          </label>
        </div>
      </>
    );
  }

  function Sections({ draft, set }: { draft: BepSettings; set: (s: BepSettings) => void }) {
    const v = useGame();
    const [defaults, setDefaults] = useState(false);
    const env = v.env;

    const addFolder = async () => {
      const picked = await openDialog({ directory: true, multiple: false, title: "A folder with your mod projects or builds" });
      if (typeof picked === "string" && !draft.localFolders.includes(picked)) set({ ...draft, localFolders: [...draft.localFolders, picked] });
    };

    const clean = async () => {
      const r = await shell().run("Cleaning the package cache…", () => vh.cleanCache());
      if (r) shell().toast("success", r[0] ? `Removed ${r[0]} unused packages (${formatBytes(r[1])}).` : "No unused packages in the cache.");
    };

    const restore = async () => {
      const ok = await confirmAction(
        "Restore the vanilla game folder?",
        `Removes the ${b.loader.name} loader files this app copied into the ${serverHelp ? "game's and the server's folders" : "game's folder"} (and puts back any it replaced), so starting ${b.name} from Steam runs it without mods. Launching a profile from here copies them back.`,
        "Restore",
      );
      if (!ok) return;
      const r = await shell().run("Restoring…", () => vh.restoreVanilla());
      if (r) shell().toast("success", r.length ? `Removed ${r.length} files from the game folder.` : "The game folder had nothing from this app.");
    };

    return (
      <>
        <SettingsSection title={b.name}>
          <PathField label="Game folder" value={draft.gameDir} detected={env?.gameDir} help={`Where ${b.exe} is.`} onChange={(gameDir) => set({ ...draft, gameDir })} />
          {serverHelp && (
            <PathField label="Dedicated server folder" value={draft.serverDir} detected={env?.serverDir} help={serverHelp} onChange={(serverDir) => set({ ...draft, serverDir })} />
          )}
          {env?.problems.map((p) => (
            <div key={p} className="sev-warning row" style={{ marginBottom: 8 }}>
              <AlertTriangle size={14} /> {p}
            </div>
          ))}
        </SettingsSection>

        <SettingsSection title="Launching">
          <div className="field">
            <div className="field-label">Launch options</div>
            <div className="col" style={{ gap: 4 }}>
              <div className="row">
                <button className="btn" onClick={() => setDefaults(true)}>
                  <SlidersHorizontal size={14} /> Edit…
                </button>
              </div>
              <div className="field-help">{b.loader.unity ? "Window, resolution, graphics and more" : "How the game starts"}, for every profile. A profile can change any of them.</div>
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
                To load a profile, its {b.loader.name} loader ({b.loader.files}) is copied into the game folder at launch. It does nothing unless a profile is launched.
              </div>
            </div>
          </div>
        </SettingsSection>

        <SettingsSection title="Local mods">
          <div className="field-help" style={{ margin: "12px 0 8px" }}>
            Folders searched for mods you build: package folders with a manifest.json{b.loader.unity ? ", release zips, or build folders" : " or release zips"}. Link them into a profile from Mods → Local mod → Linked build folders.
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
                <button className="btn ghost icon small" title="Forget this folder" onClick={() => set({ ...draft, localFolders: draft.localFolders.filter((x) => x !== f) })}>
                  <X size={13} />
                </button>
              </div>
            ))}
          </div>
          <div className="row" style={{ margin: "8px 0 12px" }}>
            <button className="btn" onClick={addFolder}>
              <FolderPlus size={14} /> Add a folder…
            </button>
          </div>
        </SettingsSection>

        <SettingsSection title="Storage">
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
        </SettingsSection>
        {defaults && v.profile && <LaunchDialog b={b} defaults profileId={v.profile.id} onClose={() => setDefaults(false)} />}
      </>
    );
  }

  return {
    useSaved: () => useGame((s) => s.settings),
    save: (draft) => useGame.getState().saveSettings(draft),
    Sections,
    Sources,
    steamcmd: serverHelp ? { purpose: "installs and updates the dedicated server." } : undefined,
  };
}

import { useEffect, useState } from "react";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { FolderPlus, Link2, Loader2, RefreshCw, X } from "lucide-react";
import { errorText } from "../api";
import { timeAgo, useStore } from "../store";
import { Modal } from "../components/ui";
import { useValheim } from "./store";
import { vh, type LocalFolder, type LocalPackage } from "./api";
import { ModIcon } from "./parts";

/** Folders of locally built mods, and linking their packages into the profile. */
export function LocalDialog({ onClose }: { onClose: () => void }) {
  const v = useValheim();
  const shell = useStore();
  const [folders, setFolders] = useState<LocalFolder[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [picks, setPicks] = useState<Record<string, string[]>>({});

  const load = () => {
    setFolders(null);
    vh.localPackages()
      .then(setFolders)
      .catch((e) => setError(errorText(e)));
  };
  useEffect(load, [v.settings?.localFolders.join("|")]);

  const addFolder = async () => {
    const picked = await openDialog({ directory: true, multiple: false, title: "A folder with your mod projects or builds" });
    if (typeof picked !== "string" || !v.settings) return;
    if (v.settings.localFolders.includes(picked)) return;
    await v.saveSettings({ ...v.settings, localFolders: [...v.settings.localFolders, picked] });
  };
  const removeFolder = async (f: string) => {
    if (v.settings) await v.saveSettings({ ...v.settings, localFolders: v.settings.localFolders.filter((x) => x !== f) });
  };

  const linkedTo = (pkg: LocalPackage) => v.profile?.mods.find((m) => m.linkedPath === pkg.path);
  const link = async (pkg: LocalPackage) => {
    if (!v.profile) return;
    const dlls = pkg.kind === "dlls" ? (picks[pkg.path] ?? []) : [];
    const r = await shell.run(`Linking ${pkg.name}…`, () => vh.linkLocal(v.profile!.id, { path: pkg.path, kind: pkg.kind, name: pkg.name, version: pkg.version, dlls }));
    if (r) {
      v.applyResult(r);
      shell.toast("success", `${pkg.name} is linked into ${v.profile.name}.`);
    }
  };

  return (
    <Modal
      wide
      title="Local mods"
      onClose={onClose}
      footer={
        <>
          <button className="btn" onClick={addFolder}>
            <FolderPlus size={14} /> Add a folder…
          </button>
          <span className="grow" />
          <button className="btn primary" onClick={onClose}>
            Done
          </button>
        </>
      }
    >
      <div className="dim">
        Mods found in these folders: a package folder with a manifest.json (like a project's Package folder), a release zip, or a build folder's DLLs. A linked mod is copied into
        the profile and copied again whenever its files change, before every launch and when you come back to the app.
      </div>
      {error && <div className="sev-warning">{error}</div>}
      {v.settings?.localFolders.length === 0 && <div className="faint">No folders yet.</div>}
      {folders === null && v.settings?.localFolders.length ? (
        <div className="faint row">
          <Loader2 size={14} className="spin" /> Looking for mods…
        </div>
      ) : null}
      <div className="local-folders">
        {folders?.map((f) => (
          <div key={f.folder} className="local-folder">
            <div className="row">
              <b className="grow ellipsis mono" style={{ fontSize: 12 }}>
                {f.folder}
              </b>
              <button className="btn ghost icon small" title="Look again" onClick={load}>
                <RefreshCw size={13} />
              </button>
              <button className="btn ghost icon small" title="Forget this folder" onClick={() => removeFolder(f.folder)}>
                <X size={13} />
              </button>
            </div>
            {f.error && <div className="sev-warning">{f.error}</div>}
            {!f.error && f.packages.length === 0 && <div className="faint">No mods found here.</div>}
            {f.packages.map((p) => {
              const linked = linkedTo(p);
              return (
                <div key={p.path} className="local-pkg">
                  <ModIcon src={p.icon} name={p.name} size={28} />
                  <div className="grow" style={{ minWidth: 0 }}>
                    <div className="row" style={{ gap: 6 }}>
                      <b>{p.name}</b>
                      {p.version && <span className="faint mono">{p.version}</span>}
                      <span className="chip tiny">{p.kind === "folder" ? "Package folder" : p.kind === "zip" ? "Zip" : "Build output"}</span>
                      <span className="faint" style={{ fontSize: 11.5 }}>
                        changed {timeAgo(p.modified)}
                      </span>
                    </div>
                    <div className="faint ellipsis mono" style={{ fontSize: 11 }}>
                      {p.path}
                    </div>
                    {p.kind === "dlls" && !linked && (
                      <div className="dll-picks">
                        {p.dlls.map((d) => (
                          <label key={d} className="check">
                            <input
                              type="checkbox"
                              checked={(picks[p.path] ?? []).includes(d)}
                              onChange={(e) => setPicks({ ...picks, [p.path]: e.target.checked ? [...(picks[p.path] ?? []), d] : (picks[p.path] ?? []).filter((x) => x !== d) })}
                            />
                            <span className="mono">{d}</span>
                          </label>
                        ))}
                      </div>
                    )}
                  </div>
                  {linked ? (
                    <span className="chip good">
                      <Link2 size={11} /> Linked
                    </span>
                  ) : (
                    <button className="btn small" disabled={p.kind === "dlls" && !(picks[p.path] ?? []).length} onClick={() => link(p)}>
                      <Link2 size={13} /> Link
                    </button>
                  )}
                </div>
              );
            })}
          </div>
        ))}
      </div>
    </Modal>
  );
}

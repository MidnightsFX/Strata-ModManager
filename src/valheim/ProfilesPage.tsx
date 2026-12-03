import { useState } from "react";
import { save as saveDialog } from "@tauri-apps/plugin-dialog";
import { Boxes, Check, Download, Files, FolderOpen, MoreHorizontal, Pencil, Play, Plus, SlidersHorizontal, Trash2, Upload } from "lucide-react";
import { timeAgo, useStore } from "../store";
import { confirmAction, Dropdown, Modal, prompt } from "../components/ui";
import { useValheim } from "./store";
import { vh, type VProfileSummary } from "./api";
import { LaunchDialog } from "./LaunchDialog";
import { ImportDialog } from "./ImportDialog";
import { useAuthor } from "./publish";

export function ProfilesPage() {
  const v = useValheim();
  const shell = useStore();
  const [creating, setCreating] = useState(false);
  const [launchFor, setLaunchFor] = useState<string | null>(null);
  const [importing, setImporting] = useState(false);

  const exportR2z = async (p: VProfileSummary) => {
    const path = await saveDialog({ title: `Export ${p.name}`, defaultPath: `${p.name}.r2z`, filters: [{ name: "r2modman profile", extensions: ["r2z"] }] });
    if (!path) return;
    const n = await shell.run("Exporting…", () => vh.exportR2z(p.id, path));
    if (n !== undefined) shell.toast("success", `Exported ${n} packages and the config files to ${path}. Local and Nexus mods are not in it.`);
  };

  const rename = async (p: VProfileSummary) => {
    const name = await prompt("Rename profile", "Name", p.name);
    if (!name || name === p.name) return;
    const r = await shell.run("Renaming…", () => vh.renameProfile(p.id, name));
    if (!r) return;
    v.setProfiles(r.profiles);
    if (v.profile?.id === p.id) v.setProfile(r.profile);
  };

  const duplicate = async (p: VProfileSummary) => {
    const name = await prompt("Duplicate profile", "Name of the copy", `${p.name} copy`);
    if (!name) return;
    const r = await shell.run("Copying profile…", () => vh.createProfile(name, p.id));
    if (r) v.setProfiles(r.profiles);
  };

  const remove = async (p: VProfileSummary) => {
    const ok = await confirmAction(`Delete ${p.name}?`, "Its folder, with its mods and their settings, moves to the deleted-profiles folder.", "Delete", true);
    if (!ok) return;
    const list = await shell.run("Deleting…", () => vh.deleteProfile(p.id));
    if (!list) return;
    v.setProfiles(list);
    if (v.profile?.id === p.id && list[0]) await v.switchProfile(list[0].id);
  };

  const launch = async (p: VProfileSummary) => {
    if (p.id !== v.profile?.id) await v.switchProfile(p.id);
    await useValheim.getState().launch();
  };

  return (
    <>
      <div className="toolbar">
        <h1>Profiles</h1>
        <span className="dim">Each profile is its own BepInEx install, with its own mods and mod settings.</span>
        <span className="grow" />
        <button className="btn" onClick={() => setImporting(true)}>
          <Download size={14} /> Import
        </button>
        <button className="btn primary" onClick={() => setCreating(true)}>
          <Plus size={14} /> New profile
        </button>
      </div>
      <div className="page">
        <div className="grid-cards">
          {v.profiles.map((p) => {
            const current = p.id === v.profile?.id;
            return (
              <div key={p.id} className={`card${current ? " current" : ""}`}>
                <div className="card-head">
                  <span className="profile-avatar">{p.name.slice(0, 1).toUpperCase()}</span>
                  <div className="grow">
                    <h3 className="ellipsis">{p.name}</h3>
                    <div className="faint" style={{ fontSize: 12 }}>
                      {p.modCount} packages · launched {timeAgo(p.lastLaunched)}
                    </div>
                  </div>
                  <Dropdown
                    align="right"
                    button={(toggle) => (
                      <button className="btn ghost icon" onClick={toggle} title="More">
                        <MoreHorizontal size={16} />
                      </button>
                    )}
                    items={[
                      { label: "Rename…", icon: <Pencil size={14} />, onClick: () => rename(p) },
                      { label: "Duplicate…", icon: <Files size={14} />, onClick: () => duplicate(p) },
                      { label: "Launch options…", icon: <SlidersHorizontal size={14} />, onClick: () => setLaunchFor(p.id) },
                      { label: "Export as .r2z…", icon: <Upload size={14} />, onClick: () => exportR2z(p) },
                      { label: "Publish as a modpack…", icon: <Boxes size={14} />, disabled: !!p.modpack, onClick: () => useAuthor.getState().setPublishing(p.id) },
                      { label: "Open profile folder", icon: <FolderOpen size={14} />, onClick: () => vh.openProfileFolder(p.id) },
                      { separator: true },
                      { label: "Delete…", icon: <Trash2 size={14} />, danger: true, disabled: v.profiles.length <= 1, onClick: () => remove(p) },
                    ]}
                  />
                </div>
                <div className="chips">
                  {current && (
                    <span className="chip accent">
                      <Check size={11} /> In use
                    </span>
                  )}
                </div>
                <div className="row">
                  {!current && (
                    <button className="btn" onClick={() => v.switchProfile(p.id)}>
                      Use this profile
                    </button>
                  )}
                  <button className="btn" disabled={!v.env?.exe} onClick={() => launch(p)}>
                    <Play size={13} /> Launch
                  </button>
                </div>
              </div>
            );
          })}
        </div>
      </div>
      {creating && <NewProfileDialog onClose={() => setCreating(false)} />}
      {launchFor && <LaunchDialog profileId={launchFor} onClose={() => setLaunchFor(null)} />}
      {importing && <ImportDialog onClose={() => setImporting(false)} />}
    </>
  );
}

function NewProfileDialog({ onClose }: { onClose: () => void }) {
  const v = useValheim();
  const shell = useStore();
  const [name, setName] = useState("");
  const [from, setFrom] = useState("");

  const create = async () => {
    const r = await shell.run(from ? "Copying profile…" : "Creating profile and installing BepInEx…", () => vh.createProfile(name, from || null));
    if (!r) return;
    v.setProfiles(r.profiles);
    onClose();
    await v.switchProfile(r.profile.id);
  };

  return (
    <Modal
      title="New profile"
      onClose={onClose}
      footer={
        <>
          <button className="btn ghost" onClick={onClose}>
            Cancel
          </button>
          <button className="btn primary" disabled={!name.trim()} onClick={create}>
            Create
          </button>
        </>
      }
    >
      <div>
        <div className="label">Name</div>
        <input className="input" style={{ width: "100%" }} autoFocus value={name} onChange={(e) => setName(e.target.value)} placeholder="e.g. Ashlands run" />
      </div>
      <div>
        <div className="label">Start with</div>
        <select className="select" style={{ width: "100%" }} value={from} onChange={(e) => setFrom(e.target.value)}>
          <option value="">Just BepInEx (downloaded now)</option>
          {v.profiles.map((p) => (
            <option key={p.id} value={p.id}>
              A copy of {p.name}, with its mods and settings
            </option>
          ))}
        </select>
      </div>
    </Modal>
  );
}

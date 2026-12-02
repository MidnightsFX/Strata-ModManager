import { useState } from "react";
import { open as openFile, save as saveFile } from "@tauri-apps/plugin-dialog";
import { Check, Copy, Download, FolderOpen, MoreHorizontal, Pencil, Play, Plus, Share2, SlidersHorizontal, Trash2, Upload, Files } from "lucide-react";
import { api, errorText, type ProfileSummary } from "../api";
import { isDirty, timeAgo, useStore } from "../store";
import { choose, confirmAction, Dropdown, Modal, prompt } from "./ui";
import { LaunchArgsDialog } from "./LaunchArgsDialog";

/** Before leaving the current profile: offers to save unsaved changes. False means stay. */
export async function askToLeave(): Promise<boolean> {
  const s = useStore.getState();
  if (!isDirty(s)) return true;
  const answer = await choose(
    "Unsaved changes",
    `${s.profile?.name ?? "This profile"} has changes that are not saved.`,
    [
      { label: "Discard", value: "discard", kind: "danger" },
      { label: "Save", value: "save", kind: "primary" },
    ],
  );
  if (answer === "save") return await s.save();
  return answer === "discard";
}

export function ProfilesView() {
  const s = useStore();
  const [creating, setCreating] = useState(false);
  const [importing, setImporting] = useState(false);
  const [code, setCode] = useState<{ name: string; code: string } | null>(null);
  const [launchFor, setLaunchFor] = useState<string | null>(null);

  const use = async (p: ProfileSummary) => {
    if (await askToLeave()) await s.switchProfile(p.id);
  };

  const rename = async (p: ProfileSummary) => {
    const name = await prompt("Rename profile", "Name", p.name);
    if (!name || name === p.name) return;
    const r = await s.run("Renaming…", () => api.renameProfile(p.id, name));
    if (!r) return;
    s.setProfiles(r.profiles);
    if (s.profile?.id === p.id) useStore.setState({ profile: { ...s.profile, name: r.profile.name } });
  };

  const duplicate = async (p: ProfileSummary) => {
    const name = await prompt("Duplicate profile", "Name of the copy", `${p.name} copy`);
    if (!name) return;
    const r = await s.run("Copying…", () => api.createProfile({ name, from: p.id, isolated: p.isolated, copySettings: p.isolated }));
    if (r) {
      s.setProfiles(r.profiles);
      s.toast("success", `Created ${r.profile.name}.`);
    }
  };

  const remove = async (p: ProfileSummary) => {
    const ok = await confirmAction(
      `Delete ${p.name}?`,
      p.isolated
        ? "Its mod list, mod settings and its saves are moved to the app's deleted-profiles folder."
        : "Its mod list is moved to the app's deleted-profiles folder. The game's own saves are not touched.",
      "Delete",
      true,
    );
    if (!ok) return;
    const list = await s.run("Deleting…", () => api.deleteProfile(p.id));
    if (!list) return;
    s.setProfiles(list);
    if (s.profile?.id === p.id && list[0]) await s.switchProfile(list[0].id);
  };

  const exportCode = async (p: ProfileSummary) => {
    const c = await s.run("Creating code…", () => api.exportProfileCode(p.id));
    if (c) setCode({ name: p.name, code: c });
  };

  const exportFile = async (p: ProfileSummary) => {
    const path = await saveFile({
      title: `Export ${p.name}`,
      defaultPath: `${p.name}.json`,
      filters: [
        { name: "Profile", extensions: ["json"] },
        { name: "RimWorld mod list (ModsConfig XML)", extensions: ["xml"] },
      ],
    });
    if (!path) return;
    const ok = await s.run("Exporting…", () => api.exportProfileFile(p.id, path));
    if (ok !== undefined) s.toast("success", `Exported to ${path}`);
  };

  const launch = async (p: ProfileSummary) => {
    if (p.id !== s.profile?.id) {
      if (!(await askToLeave())) return;
      await s.switchProfile(p.id);
    }
    await s.launch();
  };

  return (
    <>
      <div className="toolbar">
        <h1>Profiles</h1>
        <span className="dim">Each profile is its own mod list. Isolated profiles also keep their own saves and mod settings.</span>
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
          {s.profiles.map((p) => {
            const current = p.id === s.profile?.id;
            return (
              <div key={p.id} className={`card${current ? " current" : ""}`}>
                <div className="card-head">
                  <span className="profile-avatar">{p.name.slice(0, 1).toUpperCase()}</span>
                  <div className="grow">
                    <h3 className="ellipsis">{p.name}</h3>
                    <div className="faint" style={{ fontSize: 12 }}>
                      {p.modCount} mods · launched {timeAgo(p.lastLaunched)}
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
                      { label: "Copy share code", icon: <Share2 size={14} />, onClick: () => exportCode(p) },
                      { label: "Export to file…", icon: <Upload size={14} />, onClick: () => exportFile(p) },
                      { label: "Launch options…", icon: <SlidersHorizontal size={14} />, onClick: () => setLaunchFor(p.id) },
                      { label: "Open profile folder", icon: <FolderOpen size={14} />, onClick: () => api.openProfileFolder(p.id) },
                      { separator: true },
                      { label: "Delete…", icon: <Trash2 size={14} />, danger: true, disabled: s.profiles.length <= 1, onClick: () => remove(p) },
                    ]}
                  />
                </div>
                <div className="chips">
                  {current && (
                    <span className="chip accent">
                      <Check size={11} /> In use
                    </span>
                  )}
                  <span className="chip">{p.isolated ? "Own saves & mod settings" : "Game's saves & mod settings"}</span>
                </div>
                <div className="row">
                  {!current && (
                    <button className="btn" onClick={() => use(p)}>
                      Use this profile
                    </button>
                  )}
                  <button className="btn" onClick={() => launch(p)}>
                    <Play size={13} /> Launch
                  </button>
                </div>
              </div>
            );
          })}
        </div>
      </div>
      {creating && <NewProfileDialog onClose={() => setCreating(false)} />}
      {importing && <ImportDialog onClose={() => setImporting(false)} />}
      {launchFor && <LaunchArgsDialog profileId={launchFor} onClose={() => setLaunchFor(null)} />}
      {code && (
        <Modal
          title={`Share code for ${code.name}`}
          onClose={() => setCode(null)}
          footer={
            <>
              <button className="btn ghost" onClick={() => setCode(null)}>
                Close
              </button>
              <button
                className="btn primary"
                onClick={() => {
                  navigator.clipboard.writeText(code.code);
                  s.toast("success", "Code copied.");
                }}
              >
                <Copy size={14} /> Copy
              </button>
            </>
          }
        >
          <div className="dim">Anyone with this app can import the code to get the same mod list and order.</div>
          <textarea className="input mono selectable" readOnly rows={5} value={code.code} onFocus={(e) => e.target.select()} />
        </Modal>
      )}
    </>
  );
}

function NewProfileDialog({ onClose }: { onClose: () => void }) {
  const s = useStore();
  const [name, setName] = useState("");
  const [from, setFrom] = useState("base");
  const [isolated, setIsolated] = useState(true);
  const [copySettings, setCopySettings] = useState(true);

  const create = async () => {
    const r = await s.run("Creating profile…", () => api.createProfile({ name, from, isolated, copySettings }));
    if (!r) return;
    s.setProfiles(r.profiles);
    onClose();
    if (await askToLeave()) await s.switchProfile(r.profile.id);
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
        <input className="input" style={{ width: "100%" }} autoFocus value={name} onChange={(e) => setName(e.target.value)} placeholder="e.g. Medieval run" />
      </div>
      <div>
        <div className="label">Start with</div>
        <select className="select" style={{ width: "100%" }} value={from} onChange={(e) => setFrom(e.target.value)}>
          <option value="base">Just the game and its expansions</option>
          <option value="game">The mod list RimWorld has now</option>
          {s.profiles.map((p) => (
            <option key={p.id} value={p.id}>
              A copy of {p.name}
            </option>
          ))}
        </select>
      </div>
      <div className="radio-cards">
        <label className={`radio-card${isolated ? " on" : ""}`}>
          <input type="radio" checked={isolated} onChange={() => setIsolated(true)} />
          <div>
            <div>Own saves and mod settings</div>
            <div className="faint" style={{ fontSize: 12 }}>
              Like r2modman: the game runs with this profile's own data folder, so saves and mod settings never mix with other lists.
            </div>
          </div>
        </label>
        <label className={`radio-card${!isolated ? " on" : ""}`}>
          <input type="radio" checked={!isolated} onChange={() => setIsolated(false)} />
          <div>
            <div>Use the game's saves and mod settings</div>
            <div className="faint" style={{ fontSize: 12 }}>
              Only the mod list changes. Also used when you start RimWorld from Steam.
            </div>
          </div>
        </label>
      </div>
      {isolated && (
        <label className="check">
          <input type="checkbox" checked={copySettings} onChange={(e) => setCopySettings(e.target.checked)} />
          <span>Start with a copy of the current mod settings</span>
        </label>
      )}
    </Modal>
  );
}

function ImportDialog({ onClose }: { onClose: () => void }) {
  const s = useStore();
  const [kind, setKind] = useState<"code" | "file" | "collection">("code");
  const [value, setValue] = useState("");
  const [name, setName] = useState("");
  const [isolated, setIsolated] = useState(true);

  const pick = async () => {
    const path = await openFile({
      title: "Import a mod list",
      multiple: false,
      filters: [{ name: "Mod lists and saves", extensions: ["json", "xml", "rws"] }],
    });
    if (typeof path === "string") setValue(path);
  };

  const run = async () => {
    try {
      const r = await s.run("Importing…", () => api.importProfile({ kind, value, name: name || undefined, isolated }));
      if (!r) return;
      s.setProfiles(r.profiles);
      const missing = r.profile.mods.filter((e) => !s.byId.has(e.id)).length;
      s.toast("success", `Imported ${r.profile.name}: ${r.profile.mods.length} mods${missing ? `, ${missing} not installed yet` : ""}.`);
      onClose();
      if (await askToLeave()) await s.switchProfile(r.profile.id);
    } catch (e) {
      s.toast("error", errorText(e));
    }
  };

  return (
    <Modal
      title="Import a profile"
      onClose={onClose}
      footer={
        <>
          <button className="btn ghost" onClick={onClose}>
            Cancel
          </button>
          <button className="btn primary" disabled={!value.trim()} onClick={run}>
            Import
          </button>
        </>
      }
    >
      <div className="tabs" style={{ alignSelf: "flex-start" }}>
        {(
          [
            ["code", "Share code"],
            ["file", "File or save"],
            ["collection", "Workshop collection"],
          ] as const
        ).map(([k, label]) => (
          <button
            key={k}
            className={`tab${kind === k ? " active" : ""}`}
            onClick={() => {
              setKind(k);
              setValue("");
            }}
          >
            {label}
          </button>
        ))}
      </div>
      {kind === "code" && (
        <textarea className="input mono" rows={4} placeholder="RWMM1-…" value={value} onChange={(e) => setValue(e.target.value)} autoFocus />
      )}
      {kind === "file" && (
        <div className="col">
          <div className="row">
            <input className="input grow" readOnly value={value} placeholder="No file chosen" />
            <button className="btn" onClick={pick}>
              Choose…
            </button>
          </div>
          <div className="faint" style={{ fontSize: 12 }}>
            An exported profile (.json), a ModsConfig.xml or RimSort/RimPy list (.xml), or a save game (.rws) to load its mods.
          </div>
        </div>
      )}
      {kind === "collection" && (
        <input
          className="input"
          autoFocus
          placeholder="https://steamcommunity.com/sharedfiles/filedetails/?id=…"
          value={value}
          onChange={(e) => setValue(e.target.value)}
        />
      )}
      <div>
        <div className="label">Name (optional)</div>
        <input className="input" style={{ width: "100%" }} value={name} onChange={(e) => setName(e.target.value)} />
      </div>
      <label className="check">
        <input type="checkbox" checked={isolated} onChange={(e) => setIsolated(e.target.checked)} />
        <span>Give it its own saves and mod settings</span>
      </label>
    </Modal>
  );
}

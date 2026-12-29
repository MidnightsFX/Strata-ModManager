import { useState, type ReactNode } from "react";
import { Toolbar } from "../components/Toolbar";
import { Boxes, Check, Download, Files, FolderOpen, MoreHorizontal, Pencil, Play, Plus, Share2, SlidersHorizontal, Trash2 } from "lucide-react";
import { api, type ProfileSummary } from "../api";
import type { JsonValue } from "../bindings/serde_json/JsonValue";
import { timeAgo } from "../format";
import { useShell } from "../shell/store";
import { confirmAction, Dropdown, Modal, prompt } from "../components/ui";
import { gameUi, type GameUi } from "../games/registry";
import { launchWith, packOf } from "../modpacks/follow";
import { useAuthor } from "../modpacks/publish";
import { importFrom, share } from "../sharing/store";

const shell = () => useShell.getState();

export type Options = { [key: string]: JsonValue };

/** Asks about unsaved changes to the page and the profile, then switches. */
export async function switchProfile(ui: GameUi, id: string): Promise<boolean> {
  if (!(await shell().leavePage())) return false;
  if (ui.canLeave && !(await ui.canLeave())) return false;
  await ui.profiles.switchTo(id);
  return true;
}

export function ProfilesPage() {
  const ui = gameUi(useShell((s) => s.game));
  const p = ui.profiles;
  const { profiles, current, canLaunch } = p.useProfiles();
  const [dialog, setDialog] = useState<ReactNode>(null);
  /** Opens a dialog; `render` gets the function that closes it. */
  const open = (render: (close: () => void) => ReactNode) => setDialog(render(() => setDialog(null)));

  const rename = async (x: ProfileSummary) => {
    const name = await prompt("Rename profile", "Name", x.name);
    if (!name || name === x.name) return;
    const list = await shell().run("Renaming…", () => api.renameProfile(ui.id, x.id, name));
    if (list) p.setProfiles(list);
  };

  const duplicate = async (x: ProfileSummary) => {
    const name = await prompt("Duplicate profile", "Name of the copy", `${x.name} copy`);
    if (!name) return;
    const r = await shell().run("Copying profile…", () => api.createProfile(ui.id, { name, copyOf: x.id, options: {} }));
    if (!r) return;
    p.setProfiles(r.profiles);
    shell().toast("success", `Created ${name}.`);
  };

  const remove = async (x: ProfileSummary) => {
    if (!(await confirmAction(`Delete ${x.name}?`, p.deleteText(x), "Delete", true))) return;
    const list = await shell().run("Deleting…", () => api.deleteProfile(ui.id, x.id));
    if (!list) return;
    p.setProfiles(list);
    if (x.id === current && list[0]) await p.switchTo(list[0].id);
  };

  const launch = async (x: ProfileSummary) => {
    if (x.id !== current && !(await switchProfile(ui, x.id))) return;
    await launchWith(ui, p.launch);
  };

  return (
    <>
      <Toolbar>
        <h1>Profiles</h1>
        <span className="dim">{p.blurb}</span>
        <span className="grow" />
        {ui.modpacks && (
          <button className="btn" onClick={() => importFrom({ text: "" })}>
            <Download size={14} /> Import
          </button>
        )}
        <button className="btn primary" onClick={() => open((close) => <NewProfileDialog ui={ui} onClose={close} />)}>
          <Plus size={14} /> New profile
        </button>
      </Toolbar>
      <div className="page">
        <div className="grid-cards">
          {profiles.map((x) => {
            const inUse = x.id === current;
            return (
              <div key={x.id} className={`card${inUse ? " current" : ""}`}>
                <div className="card-head">
                  <span className="profile-avatar">{x.name.slice(0, 1).toUpperCase()}</span>
                  <div className="grow">
                    <h3 className="ellipsis">{x.name}</h3>
                    <div className="faint" style={{ fontSize: 12 }}>
                      {x.modCount} {p.unit} · launched {timeAgo(x.lastLaunched)}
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
                      { label: "Rename…", icon: <Pencil size={14} />, onClick: () => rename(x) },
                      { label: "Duplicate…", icon: <Files size={14} />, onClick: () => duplicate(x) },
                      ...(ui.modpacks ? [{ label: "Share…", icon: <Share2 size={14} />, onClick: () => share(x.id) }] : []),
                      ...(p.LaunchOptions
                        ? [{ label: "Launch options…", icon: <SlidersHorizontal size={14} />, onClick: () => open((close) => p.LaunchOptions && <p.LaunchOptions profileId={x.id} onClose={close} />) }]
                        : []),
                      ...(p.menu?.(x) ?? []),
                      ...(ui.modpacks ? [{ label: "Publish as a modpack…", icon: <Boxes size={14} />, disabled: !!packOf(x), onClick: () => useAuthor.getState().setPublishing(x.id) }] : []),
                      { label: "Open profile folder", icon: <FolderOpen size={14} />, onClick: () => api.openProfileFolder(ui.id, x.id) },
                      { separator: true },
                      { label: "Delete…", icon: <Trash2 size={14} />, danger: true, disabled: profiles.length <= 1, onClick: () => remove(x) },
                    ]}
                  />
                </div>
                <div className="chips">
                  {inUse && (
                    <span className="chip accent">
                      <Check size={11} /> In use
                    </span>
                  )}
                  {x.modpack?.kind === "code" && <span className="chip">{x.modpack.name === x.name ? "From a code" : `From the code for ${x.modpack.name}`}</span>}
                  {p.chips?.(x)}
                </div>
                <div className="row">
                  {!inUse && (
                    <button className="btn" onClick={() => switchProfile(ui, x.id)}>
                      Use this profile
                    </button>
                  )}
                  <button className="btn" disabled={!canLaunch} onClick={() => launch(x)}>
                    <Play size={13} /> Launch
                  </button>
                </div>
              </div>
            );
          })}
        </div>
      </div>
      {dialog}
    </>
  );
}

function NewProfileDialog({ ui, onClose }: { ui: GameUi; onClose: () => void }) {
  const p = ui.profiles;
  const { profiles } = p.useProfiles();
  const [name, setName] = useState("");
  const [start, setStart] = useState(p.starts[0].value);
  const [options, setOptions] = useState<Options>(p.newOptions?.defaults ?? {});
  const copyOf = start.startsWith("copy:") ? start.slice(5) : undefined;

  const create = async () => {
    const req = { name, copyOf, options: copyOf ? options : { ...options, start } };
    const r = await shell().run(copyOf ? "Copying profile…" : p.creating, () => api.createProfile(ui.id, req));
    if (!r) return;
    p.setProfiles(r.profiles);
    onClose();
    await switchProfile(ui, r.id);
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
        <input className="input" style={{ width: "100%" }} autoFocus value={name} onChange={(e) => setName(e.target.value)} placeholder={p.namePlaceholder} />
      </div>
      <div>
        <div className="label">Start with</div>
        <select className="select" style={{ width: "100%" }} value={start} onChange={(e) => setStart(e.target.value)}>
          {p.starts.map((s) => (
            <option key={s.value} value={s.value}>
              {s.label}
            </option>
          ))}
          {profiles.map((x) => (
            <option key={x.id} value={`copy:${x.id}`}>
              {`A copy of ${x.name}${p.copyNote ?? ""}`}
            </option>
          ))}
        </select>
      </div>
      {p.newOptions && <p.newOptions.Component options={options} setOptions={setOptions} start={start} />}
    </Modal>
  );
}

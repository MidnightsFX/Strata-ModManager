import { useState } from "react";
import { open as openFile, save as saveFile } from "@tauri-apps/plugin-dialog";
import { Copy, Share2, Upload } from "lucide-react";
import { errorText, type ProfileSummary } from "../../api";
import { rw } from "./api";
import { useRimWorld } from "./store";
import { isDirty } from "../../mods/ordered";
import { choose, Modal } from "../../components/ui";
import { LaunchArgsDialog } from "./LaunchArgsDialog";
import { useShell } from "../../shell/store";
import type { ProfilesUi } from "../registry";
import type { OpenDialog, Options } from "../../pages/Profiles";

const shell = () => useShell.getState();

/** Before leaving the current profile: offers to save unsaved changes. False means stay. */
export async function askToLeave(): Promise<boolean> {
  const s = useRimWorld.getState();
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

const isolated = (p: ProfileSummary) => p.extra.isolated === true;

export const profilesUi: ProfilesUi = {
  useProfiles: () => ({
    profiles: useRimWorld((s) => s.profiles),
    current: useRimWorld((s) => s.profile?.id ?? null),
    canLaunch: true,
  }),
  active: () => {
    const s = useRimWorld.getState();
    return s.profiles.find((p) => p.id === s.profile?.id) ?? null;
  },
  setProfiles: (list) => useRimWorld.getState().setProfiles(list),
  switchTo: (id) => useRimWorld.getState().switchProfile(id),
  launch: () => useRimWorld.getState().launch(),
  blurb: "Each profile is its own mod list. Isolated profiles also keep their own saves and mod settings.",
  unit: "mods",
  namePlaceholder: "e.g. Medieval run",
  starts: [
    { value: "base", label: "Just the game and its expansions" },
    { value: "game", label: "The mod list RimWorld has now" },
  ],
  creating: "Creating profile…",
  newOptions: { defaults: { isolated: true, copySettings: true }, Component: NewOptions },
  chips: (p) => <span className="chip">{isolated(p) ? "Own saves & mod settings" : "Game's saves & mod settings"}</span>,
  menu: (p, open) => [
    { label: "Copy share code", icon: <Share2 size={14} />, onClick: () => shareCode(p, open) },
    { label: "Export to file…", icon: <Upload size={14} />, onClick: () => exportFile(p) },
  ],
  deleteText: (p) =>
    isolated(p)
      ? "Its mod list, mod settings and its saves are moved to the app's deleted-profiles folder."
      : "Its mod list is moved to the app's deleted-profiles folder. The game's own saves are not touched.",
  Import: ImportDialog,
  LaunchOptions: LaunchArgsDialog,
};

async function shareCode(p: ProfileSummary, open: OpenDialog) {
  const code = await shell().run("Creating code…", () => rw.exportProfileCode(p.id));
  if (code) open((close) => <ShareCodeDialog name={p.name} code={code} onClose={close} />);
}

async function exportFile(p: ProfileSummary) {
  const path = await saveFile({
    title: `Export ${p.name}`,
    defaultPath: `${p.name}.json`,
    filters: [
      { name: "Profile", extensions: ["json"] },
      { name: "RimWorld mod list (ModsConfig XML)", extensions: ["xml"] },
    ],
  });
  if (!path) return;
  const ok = await shell().run("Exporting…", () => rw.exportProfileFile(p.id, path));
  if (ok !== undefined) shell().toast("success", `Exported to ${path}`);
}

function ShareCodeDialog({ name, code, onClose }: { name: string; code: string; onClose: () => void }) {
  return (
    <Modal
      title={`Share code for ${name}`}
      onClose={onClose}
      footer={
        <>
          <button className="btn ghost" onClick={onClose}>
            Close
          </button>
          <button
            className="btn primary"
            onClick={() => {
              navigator.clipboard.writeText(code);
              shell().toast("success", "Code copied.");
            }}
          >
            <Copy size={14} /> Copy
          </button>
        </>
      }
    >
      <div className="dim">Anyone with this app can import the code to get the same mod list and order.</div>
      <textarea className="input mono selectable" readOnly rows={5} value={code} onFocus={(e) => e.target.select()} />
    </Modal>
  );
}

function NewOptions({ options, setOptions }: { options: Options; setOptions: (o: Options) => void }) {
  const own = options.isolated === true;
  return (
    <>
      <div className="radio-cards">
        <label className={`radio-card${own ? " on" : ""}`}>
          <input type="radio" checked={own} onChange={() => setOptions({ ...options, isolated: true })} />
          <div>
            <div>Own saves and mod settings</div>
            <div className="faint" style={{ fontSize: 12 }}>
              Like r2modman: the game runs with this profile's own data folder, so saves and mod settings never mix with other lists.
            </div>
          </div>
        </label>
        <label className={`radio-card${!own ? " on" : ""}`}>
          <input type="radio" checked={!own} onChange={() => setOptions({ ...options, isolated: false })} />
          <div>
            <div>Use the game's saves and mod settings</div>
            <div className="faint" style={{ fontSize: 12 }}>
              Only the mod list changes. Also used when you start RimWorld from Steam.
            </div>
          </div>
        </label>
      </div>
      {own && (
        <label className="check">
          <input type="checkbox" checked={options.copySettings === true} onChange={(e) => setOptions({ ...options, copySettings: e.target.checked })} />
          <span>Start with a copy of the current mod settings</span>
        </label>
      )}
    </>
  );
}

function ImportDialog({ onClose }: { onClose: () => void }) {
  const s = useRimWorld();
  const [kind, setKind] = useState<"code" | "file" | "collection">("code");
  const [value, setValue] = useState("");
  const [name, setName] = useState("");
  const [own, setOwn] = useState(true);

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
      const r = await shell().run("Importing…", () => rw.importProfile({ kind, value, name: name || undefined, isolated: own }));
      if (!r) return;
      s.setProfiles(r.profiles);
      const missing = r.profile.mods.filter((e) => !s.byId.has(e.id)).length;
      shell().toast("success", `Imported ${r.profile.name}: ${r.profile.mods.length} mods${missing ? `, ${missing} not installed yet` : ""}.`);
      onClose();
      if (await askToLeave()) await s.switchProfile(r.profile.id);
    } catch (e) {
      shell().toast("error", errorText(e));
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
        <input type="checkbox" checked={own} onChange={(e) => setOwn(e.target.checked)} />
        <span>Give it its own saves and mod settings</span>
      </label>
    </Modal>
  );
}

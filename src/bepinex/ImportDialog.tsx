import { useEffect, useState, type ReactNode } from "react";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { FileArchive, Loader2 } from "lucide-react";
import { errorText } from "../api";
import { useShell } from "../shell/store";
import { Modal } from "../components/ui";
import type { ProfilesUi } from "../games/registry";
import { plural } from "../modpacks/follow";
import type { Bep } from "./store";
import { R2CodeDialog } from "./R2CodeDialog";
import type { Imported, OtherProfile, ProfileView } from "./api";

const shell = () => useShell.getState();

async function show(b: Bep, view: ProfileView, extra?: Imported) {
  const v = b.useGame.getState();
  v.setProfiles(view.profiles);
  await v.switchProfile(view.profile.id);
  if (extra?.problems.length) shell().toast("error", `Not everything came along: ${extra.problems.join("; ")}`);
  else if (extra) shell().toast("success", `Imported ${view.profile.name} with ${plural(extra.configs, "config file")}.`);
}

/** Imports Gale and r2modman profiles, `.r2z` exports and the codes of both, and makes such codes. */
export function bepImports(b: Bep): Pick<ProfilesUi, "imports" | "otherCodes"> {
  return {
    imports: [
      { label: "Gale / r2modman", Component: (p) => <FolderImport b={b} {...p} /> },
      { label: ".r2z file", Component: (p) => <FileImport b={b} {...p} /> },
    ],
    otherCodes: {
      what: "an r2modman or Gale code",
      about: "An r2modman or Gale code. The mods it lists are downloaded at their versions, with what they need, and its config files are copied in.",
      // Hexium's codes have no dashes.
      is: (code) => /^[0-9a-f]{8}(-?[0-9a-f]{4}){3}-?[0-9a-f]{12}$/i.test(code),
      run: async (code, name) => {
        const r = await shell().run("Fetching the profile…", () => b.api.importCode(code, name));
        if (r) await show(b, r.view, r);
        return !!r;
      },
      Make: (p) => <R2CodeDialog b={b} {...p} />,
    },
  };
}

interface ImportProps {
  b: Bep;
  tabs: ReactNode;
  onClose: () => void;
}

function ImportModal(props: { tabs: ReactNode; onClose: () => void; run: (() => void) | null; name: string; setName: (name: string) => void; placeholder: string; children: ReactNode }) {
  return (
    <Modal
      wide
      title="Import a profile"
      onClose={props.onClose}
      footer={
        <>
          <button className="btn ghost" onClick={props.onClose}>
            Cancel
          </button>
          <button className="btn primary" disabled={!props.run} onClick={() => props.run?.()}>
            Import
          </button>
        </>
      }
    >
      {props.tabs}
      {props.children}
      <div>
        <div className="label">Name of the new profile</div>
        <input className="input" style={{ width: "100%" }} value={props.name} onChange={(e) => props.setName(e.target.value)} placeholder={props.placeholder} />
      </div>
    </Modal>
  );
}

function FolderImport({ b, tabs, onClose }: ImportProps) {
  const sources = b.useGame((s) => s.sources);
  const builtins = sources.filter((s) => !s.custom).map((s) => s.name);
  const [others, setOthers] = useState<OtherProfile[] | null>(null);
  const [picked, setPicked] = useState<OtherProfile | null>(null);
  const [name, setName] = useState("");

  useEffect(() => {
    b.api
      .otherProfiles()
      .then(setOthers)
      .catch((e) => {
        setOthers([]);
        shell().toast("error", errorText(e));
      });
    // Once.
  }, []);

  const run = async (from: OtherProfile) => {
    const r = await shell().run(`Copying ${from.name}…`, () => b.api.importFolder(from.path, name.trim() || from.name));
    if (!r) return;
    onClose();
    await show(b, r);
  };

  return (
    <ImportModal tabs={tabs} onClose={onClose} run={picked && (() => run(picked))} name={name} setName={setName} placeholder={picked?.name ?? ""}>
      <div className="dim">The profile's folder is copied, with its mods and their settings; the original stays as it is. Mods from {builtins.join(" or ")} can be updated from here; the rest show as local mods. Gale keeps its launch options in its own database, so those do not come along.</div>
      {others === null ? (
        <div className="faint row">
          <Loader2 size={14} className="spin" /> Looking for profiles…
        </div>
      ) : others.length === 0 ? (
        <div className="faint">No Gale or r2modman {b.name} profiles on this computer.</div>
      ) : (
        <div className="plan-list" style={{ maxHeight: 300 }}>
          {others.map((o) => (
            <label key={o.path} className={`plan-item pick${picked?.path === o.path ? " on" : ""}`}>
              <input type="radio" checked={picked?.path === o.path} onChange={() => setPicked(o)} />
              <b className="grow ellipsis">{o.name}</b>
              <span className="faint">{o.plugins} plugin folders</span>
              <span className="chip">{o.manager}</span>
            </label>
          ))}
        </div>
      )}
    </ImportModal>
  );
}

function FileImport({ b, tabs, onClose }: ImportProps) {
  const [file, setFile] = useState("");
  const [name, setName] = useState("");

  const pick = async () => {
    const f = await openDialog({ multiple: false, title: "An r2modman profile export", filters: [{ name: "r2modman profile", extensions: ["r2z"] }] });
    if (typeof f === "string") setFile(f);
  };
  const run = async () => {
    const r = await shell().run("Importing…", () => b.api.importR2z(file, name.trim()));
    if (!r) return;
    onClose();
    await show(b, r.view, r);
  };

  return (
    <ImportModal tabs={tabs} onClose={onClose} run={file ? run : null} name={name} setName={setName} placeholder="From the file">
      <div className="dim">An export from r2modman, Gale or this app. The mods it lists are downloaded at their versions, with what they need, and its config files are copied in.</div>
      <div className="row">
        <input className="input grow mono" readOnly value={file} placeholder="No file chosen" />
        <button className="btn" onClick={pick}>
          <FileArchive size={14} /> Choose…
        </button>
      </div>
    </ImportModal>
  );
}

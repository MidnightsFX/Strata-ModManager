import { useEffect, useState } from "react";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { FileArchive, Loader2 } from "lucide-react";
import { errorText } from "../api";
import { useStore } from "../store";
import { Modal } from "../components/ui";
import { useValheim } from "./store";
import { vh, type Imported, type OtherProfile, type ProfileView } from "./api";

type Tab = "managers" | "file" | "code";

/** New profiles from Gale and r2modman profiles, `.r2z` exports and profile codes. */
export function ImportDialog({ onClose }: { onClose: () => void }) {
  const v = useValheim();
  const shell = useStore();
  const [tab, setTab] = useState<Tab>("managers");
  const [others, setOthers] = useState<OtherProfile[] | null>(null);
  const [picked, setPicked] = useState<OtherProfile | null>(null);
  const [file, setFile] = useState("");
  const [code, setCode] = useState("");
  const [name, setName] = useState("");

  useEffect(() => {
    vh.otherProfiles()
      .then(setOthers)
      .catch((e) => {
        setOthers([]);
        shell.toast("error", errorText(e));
      });
    // Once.
  }, []);

  const done = async (r: ProfileView, extra?: Imported) => {
    v.setProfiles(r.profiles);
    onClose();
    await v.switchProfile(r.profile.id);
    if (extra?.problems.length) shell.toast("error", `Not everything came along: ${extra.problems.join("; ")}`);
    else if (extra) shell.toast("success", `Imported ${r.profile.name} with ${extra.configs} config files.`);
  };

  const run = async () => {
    const n = name.trim();
    if (tab === "managers" && picked) {
      const r = await shell.run(`Copying ${picked.name}…`, () => vh.importFolder(picked.path, n || picked.name));
      if (r) await done(r);
    } else if (tab === "file" && file) {
      const r = await shell.run("Importing…", () => vh.importR2z(file, n));
      if (r) await done(r.view, r);
    } else if (tab === "code" && code.trim()) {
      const r = await shell.run("Fetching the profile…", () => vh.importCode(code.trim(), n));
      if (r) await done(r.view, r);
    }
  };

  const pickFile = async () => {
    const f = await openDialog({ multiple: false, title: "An r2modman profile export", filters: [{ name: "r2modman profile", extensions: ["r2z"] }] });
    if (typeof f === "string") setFile(f);
  };

  const ready = (tab === "managers" && !!picked) || (tab === "file" && !!file) || (tab === "code" && !!code.trim());
  return (
    <Modal
      wide
      title="Import a profile"
      onClose={onClose}
      footer={
        <>
          <button className="btn ghost" onClick={onClose}>
            Cancel
          </button>
          <button className="btn primary" disabled={!ready} onClick={run}>
            Import
          </button>
        </>
      }
    >
      <div className="tabs" style={{ alignSelf: "flex-start" }}>
        <button className={`tab${tab === "managers" ? " active" : ""}`} onClick={() => setTab("managers")}>
          Gale / r2modman
        </button>
        <button className={`tab${tab === "file" ? " active" : ""}`} onClick={() => setTab("file")}>
          .r2z file
        </button>
        <button className={`tab${tab === "code" ? " active" : ""}`} onClick={() => setTab("code")}>
          Profile code
        </button>
      </div>
      {tab === "managers" && (
        <>
          <div className="dim">The profile's folder is copied, with its mods and their settings; the original stays as it is. Mods from Thunderstore or Hexium can be updated from here; the rest show as local mods. Gale keeps its launch options in its own database, so those do not come along.</div>
          {others === null ? (
            <div className="faint row">
              <Loader2 size={14} className="spin" /> Looking for profiles…
            </div>
          ) : others.length === 0 ? (
            <div className="faint">No Gale or r2modman Valheim profiles on this computer.</div>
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
        </>
      )}
      {tab === "file" && (
        <>
          <div className="dim">An export from r2modman, Gale or this app. The mods it lists are downloaded at their versions, with what they need, and its config files are copied in.</div>
          <div className="row">
            <input className="input grow mono" readOnly value={file} placeholder="No file chosen" />
            <button className="btn" onClick={pickFile}>
              <FileArchive size={14} /> Choose…
            </button>
          </div>
        </>
      )}
      {tab === "code" && (
        <>
          <div className="dim">A code from r2modman or Gale's "Export as code". It is looked up on Thunderstore, then Hexium.</div>
          <input className="input mono" autoFocus value={code} onChange={(e) => setCode(e.target.value)} placeholder="e.g. 018f3c2a-…" />
        </>
      )}
      <div>
        <div className="label">Name of the new profile</div>
        <input className="input" style={{ width: "100%" }} value={name} onChange={(e) => setName(e.target.value)} placeholder={tab === "managers" ? (picked?.name ?? "") : "From the file or code"} />
      </div>
    </Modal>
  );
}

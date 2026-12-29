import { useEffect, useState, type ReactNode } from "react";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { FileUp, Loader2, X } from "lucide-react";
import { api, errorText, type CodeFound, type CodeFrom, type CodePreview, type GameId } from "../api";
import { useShell } from "../shell/store";
import { Modal } from "../components/ui";
import { gameUi, switchGame } from "../games/registry";
import { plural } from "../modpacks/follow";
import { fileTitle } from "../modpacks/PublishDialogs";
import { importCode, importFrom } from "./store";

const NOTHING: CodeFrom = { text: "" };

/** Makes a profile from a code or `.strata` file, or in the game's own ways, each a tab. */
export function ImportDialog({ from }: { from: CodeFrom }) {
  const imports = gameUi(useShell((s) => s.game)).profiles.imports ?? [];
  const [tab, setTab] = useState(-1);
  const close = () => importFrom(null);
  const tabs = imports.length > 0 && (
    <div className="tabs" style={{ alignSelf: "flex-start" }}>
      {["Code", ...imports.map((x) => x.label)].map((label, i) => (
        <button key={label} className={`tab${tab === i - 1 ? " active" : ""}`} onClick={() => setTab(i - 1)}>
          {label}
        </button>
      ))}
    </div>
  );
  const Own = imports[tab]?.Component;
  return Own ? <Own key={tab} tabs={tabs} onClose={close} /> : <CodeImport from={from} tabs={tabs} onClose={close} />;
}

function CodeImport({ from, tabs, onClose }: { from: CodeFrom; tabs: ReactNode; onClose: () => void }) {
  const ui = gameUi(useShell((s) => s.game));
  const busy = useShell((s) => !!s.busy);
  const [found, setFound] = useState<CodeFound | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [name, setName] = useState("");
  const text = "text" in from ? from.text : null;
  const other = text !== null && ui.profiles.otherCodes?.is(text.trim()) ? ui.profiles.otherCodes : null;
  const empty = text !== null && !text.trim();

  useEffect(() => {
    setFound(null);
    setError(null);
    setName("");
    if (empty || other) return;
    let live = true;
    const timer = window.setTimeout(() => {
      api.codeRead(ui.id, from).then(
        (f) => {
          if (!live) return;
          setFound(f);
          if (f.kind === "here") setName(f.name);
        },
        (e) => live && setError(errorText(e)),
      );
    }, 200);
    return () => {
      live = false;
      window.clearTimeout(timer);
    };
  }, [ui.id, from]);

  const pick = async () => {
    const file = await openDialog({ multiple: false, title: "A shared profile", filters: [{ name: "Strata profile", extensions: ["strata", "txt"] }] });
    if (typeof file === "string") importFrom({ file });
  };
  const here = found?.kind === "here" ? found : null;
  const run = async () => {
    if (here) await importCode(from, here, name.trim());
    else if (other && (await other.run(text!.trim(), name.trim()))) onClose();
  };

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
          <button className="btn primary" disabled={busy || !(here ? name.trim() : other)} onClick={run}>
            Import
          </button>
        </>
      }
    >
      {tabs}
      {text === null ? (
        <div className="row">
          <input className="input grow mono" readOnly value={"file" in from ? from.file : ""} />
          <button className="btn ghost icon" title="Paste a code instead" onClick={() => importFrom(NOTHING)}>
            <X size={14} />
          </button>
        </div>
      ) : (
        <>
          <textarea className="input mono" rows={3} autoFocus placeholder={`STRATA1-…${ui.profiles.otherCodes ? `, or ${ui.profiles.otherCodes.what}` : ""}`} value={text} onChange={(e) => importFrom({ text: e.target.value })} />
          <button className="btn" style={{ alignSelf: "flex-start" }} onClick={pick}>
            <FileUp size={14} /> Open a .strata file…
          </button>
        </>
      )}
      {other && <div className="dim">{other.about}</div>}
      {error && <div className="sev-warning">{error}</div>}
      {!empty && !other && !found && !error && (
        <div className="faint row">
          <Loader2 size={14} className="spin" /> Reading the profile…
        </div>
      )}
      {found?.kind === "elsewhere" && (
        <div className="row">
          <span className="grow">This profile is for {found.gameName}.</span>
          <button className="btn primary" onClick={() => switchGame(found.game as GameId)}>
            Switch to {found.gameName}
          </button>
        </div>
      )}
      {here && <Preview found={here} />}
      {(here || other) && (
        <div>
          <div className="label">Name of the new profile</div>
          <input className="input" style={{ width: "100%" }} value={name} onChange={(e) => setName(e.target.value)} placeholder={other ? "From the code" : undefined} />
        </div>
      )}
    </Modal>
  );
}

function Preview({ found }: { found: CodePreview }) {
  const { mods, files, environment, missingSources: missing } = found;
  return (
    <>
      <div className="dim">{[plural(mods.length, "mod"), files.length ? plural(files.length, "settings file") : "no settings files", environment && `made for ${environment}`].filter(Boolean).join(" · ")}</div>
      {missing.length > 0 && (
        <div className="sev-warning">
          Some mods come from {missing.map((s) => `${s.name} (${s.api_base})`).join(", ")}, which {missing.length === 1 ? "is not one of your mod sources" : "are not among your mod sources"}. Strata asks before adding {missing.length === 1 ? "it" : "them"}.
        </div>
      )}
      <div className="plan-list" style={{ maxHeight: 280 }}>
        <div className="plan-group">Mods</div>
        {mods.map((m, i) => (
          <div key={i} className="plan-item">
            <span className="grow ellipsis">
              {m.name} <span className="faint mono">{m.version}</span>
            </span>
            {!m.enabled && <span className="chip tiny">Off</span>}
            <span className="faint">{m.source}</span>
          </div>
        ))}
        {files.length > 0 && <div className="plan-group">Settings files</div>}
        {files.map((f) => (
          <div key={f.path} className="plan-item">
            <span className="ellipsis">{fileTitle(f.path)}</span>
          </div>
        ))}
      </div>
    </>
  );
}

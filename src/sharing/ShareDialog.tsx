import { useEffect, useMemo, useState } from "react";
import { save as saveDialog } from "@tauri-apps/plugin-dialog";
import { Copy, FileDown, Loader2, Upload } from "lucide-react";
import { api, errorText, type CodeFile, type ProfileSummary, type SettingRef, type ShareOptions, type ShareRequest } from "../api";
import { formatBytes } from "../format";
import { useShell } from "../shell/store";
import { Modal } from "../components/ui";
import { gameUi } from "../games/registry";
import { isDirty } from "../mods/ordered";
import { plural, someOf } from "../modpacks/follow";
import { fileTitle, flip, ModNotes, ModPicks, SettingPicks } from "../modpacks/PublishDialogs";

const DISCORD = 2000;
/** Past this a code is more than a chat or a clipboard is good for, so only the file is offered. */
const MAX_CODE = 100_000;

type Mode = "changed" | "none" | "choose";

export function ShareDialog({ profile, onClose }: { profile: ProfileSummary; onClose: () => void }) {
  const ui = gameUi(useShell((s) => s.game));
  const { current } = ui.profiles.useProfiles();
  const [options, setOptions] = useState<ShareOptions | null>(null);
  const [mode, setMode] = useState<Mode>("changed");
  const [mods, setMods] = useState<string[]>([]);
  const [files, setFiles] = useState<string[]>([]);
  const [keptOut, setKeptOut] = useState<SettingRef[]>([]);
  const [code, setCode] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [making, setMaking] = useState(false);

  useEffect(() => {
    let live = true;
    api.codeOptions(ui.id, profile.id).then(
      (o) => {
        if (!live) return;
        const on = o.files.filter((f) => f.on).map((f) => f.path);
        setFiles(on);
        setKeptOut(o.secrets);
        setMode(on.length ? "changed" : "none");
        setOptions({ ...o, files: [...o.files].sort((a, b) => Number(b.on) - Number(a.on)) });
      },
      (e) => live && setError(errorText(e)),
    );
    return () => {
      live = false;
    };
  }, [ui.id, profile.id]);

  const changed = useMemo(() => options?.files.filter((f) => f.on) ?? [], [options]);
  const request = useMemo<ShareRequest | null>(() => {
    if (!options) return null;
    if (mode === "choose") return { id: profile.id, excludeMods: mods, files, excludeSettings: keptOut };
    return { id: profile.id, excludeMods: [], files: mode === "changed" ? changed.map((f) => f.path) : [], excludeSettings: options.secrets };
  }, [options, mode, mods, files, keptOut, changed, profile.id]);

  useEffect(() => {
    setCode(null);
    if (!request) return;
    setError(null);
    let live = true;
    const timer = window.setTimeout(() => {
      api.codeMake(ui.id, request).then(
        (c) => live && setCode(c),
        (e) => live && setError(errorText(e)),
      );
    }, 200);
    return () => {
      live = false;
      window.clearTimeout(timer);
    };
  }, [ui.id, request]);

  const copy = async () => {
    await navigator.clipboard.writeText(code!);
    useShell.getState().toast("success", "Code copied.");
  };
  const save = async () => {
    const path = await saveDialog({ title: `Share ${profile.name}`, defaultPath: `${profile.name.replace(/[\\/:*?"<>|]/g, "_")}.strata`, filters: [{ name: "Strata profile", extensions: ["strata"] }] });
    if (!path) return;
    const ok = await useShell.getState().run("Saving…", () => api.codeSave(ui.id, request!, path).then(() => true));
    if (ok) useShell.getState().toast("success", `Saved ${profile.name} to ${path}.`);
  };

  const long = !!code && code.length > MAX_CODE;
  const local = options?.mods.filter((m) => m.unshareable) ?? [];
  const chosen = new Set(request?.files);
  const secrets = options?.secrets.filter((s) => chosen.has(s.path)) ?? [];
  const whole = options?.files.filter((f) => chosen.has(f.path) && f.settings === null) ?? [];
  const always = Object.values(ui.modpacks?.fileNames ?? {});
  const unsaved = profile.id === current && !!ui.ordered && isDirty(ui.ordered.store.getState());

  const Make = ui.profiles.otherCodes?.Make;
  const wholeNote = whole.length > 0 && <div className="sev-warning">{plural(whole.length, "file")} without known defaults {whole.length === 1 ? "goes" : "go"} in whole. Look through {whole.length === 1 ? "it" : "them"} for passwords and tokens before you share.</div>;

  if (making && Make) return <Make name={profile.name} request={request!} note={wholeNote} onBack={() => setMaking(false)} onClose={onClose} />;

  const modeCard = (value: Mode, title: string, about: string) => (
    <label className={`radio-card${mode === value ? " on" : ""}`}>
      <input type="radio" checked={mode === value} onChange={() => setMode(value)} />
      <div>
        <div>{title}</div>
        <div className="faint" style={{ fontSize: 12 }}>
          {about}
        </div>
      </div>
    </label>
  );

  return (
    <Modal
      wide
      title={`Share ${profile.name}`}
      onClose={onClose}
      footer={
        <>
          <span className="grow">{options && !error && <CodeLength code={code} />}</span>
          <button className="btn ghost" onClick={onClose}>
            Close
          </button>
          <button className={`btn${long ? " primary" : ""}`} disabled={!code} onClick={save}>
            <FileDown size={14} /> Save as file…
          </button>
          {!long && (
            <button className="btn primary" disabled={!code} onClick={copy}>
              <Copy size={14} /> Copy code
            </button>
          )}
        </>
      }
    >
      <div className="dim">
        Anyone with Strata can make the same profile from this code, on the Profiles page under Import. The code holds the profile itself, so nothing is uploaded.
        {always.length > 0 && ` It also has ${always.join(" and ")}.`}
      </div>
      {unsaved && <div className="sev-warning">This profile has unsaved changes, which are not in the code.</div>}
      {!options && !error && (
        <div className="faint row">
          <Loader2 size={14} className="spin" /> Reading the profile…
        </div>
      )}
      {options && (
        <>
          <div className="radio-cards">
            {changed.length > 0 && modeCard("changed", "Mods and changed settings", `${plural(changed.reduce((n, f) => n + (f.settings ?? 0), 0), "setting")} not at the default, from ${plural(changed.length, "file")}`)}
            {modeCard("none", "Mods only", "Without settings files")}
            {modeCard("choose", "Choose…", options.files.length ? "Pick the mods and settings files yourself" : "Pick the mods yourself")}
          </div>
          {mode === "choose" && (
            <>
              <div className="plan-list" style={{ maxHeight: 180 }}>
                <ModPicks mods={options.mods} out={mods} onOut={setMods} localTitle="Can't be in a code" />
              </div>
              {options.files.length > 0 && (
                <div className="plan-list" style={{ maxHeight: 180 }}>
                  <div className="plan-group">Settings files</div>
                  {options.files.map((f) => (
                    <FilePick key={f.path} file={f} on={files.includes(f.path)} onToggle={() => setFiles(flip(files, f.path))} />
                  ))}
                </div>
              )}
              {secrets.length > 0 && (
                <div className="plan-list" style={{ maxHeight: 130 }}>
                  <div className="plan-group">Settings that look private</div>
                  <SettingPicks settings={secrets} out={keptOut} onOut={setKeptOut} />
                </div>
              )}
            </>
          )}
          {mode !== "choose" && local.length > 0 && (
            <div className="plan-list" style={{ maxHeight: 130 }}>
              <ModNotes title="Can't be in a code" mods={local} />
            </div>
          )}
          {mode === "changed" && secrets.length > 0 && <div className="faint">Left out because they look private: {someOf(secrets.map((s) => s.key))}.</div>}
          {wholeNote}
          {code && !long && <textarea className="input mono selectable" readOnly rows={3} value={code} onFocus={(e) => e.target.select()} />}
          {Make && (
            <div className="row">
              <span className="faint grow">For someone who uses r2modman or Gale:</span>
              <button className="btn" disabled={!code} onClick={() => setMaking(true)}>
                <Upload size={14} /> Make an r2modman/Gale code…
              </button>
            </div>
          )}
        </>
      )}
      {error && <div className="sev-warning">{error}</div>}
    </Modal>
  );
}

function CodeLength({ code }: { code: string | null }) {
  if (!code)
    return (
      <div className="faint row">
        <Loader2 size={14} className="spin" /> Making the code…
      </div>
    );
  const n = `${code.length.toLocaleString()} characters`;
  if (code.length <= DISCORD) return <div className="faint">{n}, which fits in a Discord message.</div>;
  if (code.length <= MAX_CODE) return <div className="sev-warning">{n}. A Discord message holds {DISCORD.toLocaleString()}, so send it as a file there.</div>;
  return <div className="sev-warning">{n} is too long to paste. Send it as a file.</div>;
}

function FilePick({ file: f, on, onToggle }: { file: CodeFile; on: boolean; onToggle: () => void }) {
  return (
    <label className="plan-item check">
      <input type="checkbox" disabled={!!f.unshareable} checked={on} onChange={onToggle} />
      <span className="grow ellipsis" title={f.path}>
        {fileTitle(f.path)}
      </span>
      {f.leftover && (
        <span className="chip tiny" title="The mod that made it is not in this profile">
          No mod
        </span>
      )}
      <span className="faint">{f.unshareable ?? (f.settings === null ? `whole file, ${formatBytes(f.size) || "0 B"}` : plural(f.settings, "changed setting"))}</span>
    </label>
  );
}

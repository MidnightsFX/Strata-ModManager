import { useEffect, useState, type ReactNode } from "react";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { FolderOpen } from "lucide-react";
import { api } from "../api";
import { useShell } from "../shell/store";
import { gameUi } from "../games/registry";
import { AppearanceSettings } from "../components/AppearanceSettings";
import { NexusSettings } from "../components/NexusSettings";
import { CurseForgeSettings } from "../components/CurseForgeSettings";
import { SteamCmdSettings } from "../components/SteamCmdSettings";

export function SettingsSection({ title, note, children }: { title: string; note?: string; children: ReactNode }) {
  return (
    <section className="settings-section">
      <h2>
        {title}
        {note && <span className="faint" style={{ fontWeight: 400 }}> · {note}</span>}
      </h2>
      <div className="card" style={{ padding: "4px 16px" }}>
        {children}
      </div>
    </section>
  );
}

/** A folder setting; left empty, the folder found is used. */
export function PathField(props: { label: string; value: string | null | undefined; detected: string | null | undefined; help: string; onChange: (v: string | null) => void }) {
  const browse = async () => {
    const picked = await openDialog({ directory: true, multiple: false, title: "Choose a folder" });
    if (typeof picked === "string") props.onChange(picked);
  };
  const shown = props.value || props.detected;
  return (
    <div className="field">
      <div className="field-label">{props.label}</div>
      <div className="col" style={{ gap: 4 }}>
        <div className="row">
          <input
            className="input grow mono"
            value={props.value ?? ""}
            placeholder={props.detected ? `Detected: ${props.detected}` : "Not found"}
            onChange={(e) => props.onChange(e.target.value || null)}
          />
          <button className="btn" onClick={browse}>
            Browse…
          </button>
          {shown && (
            <button className="btn ghost icon" title="Open" onClick={() => api.openFolder(shown).catch(() => {})}>
              <FolderOpen size={15} />
            </button>
          )}
        </div>
        <div className="field-help">{props.help}</div>
      </div>
    </div>
  );
}

/** The game's settings, edited as a draft and saved together, then the app's own. */
export function SettingsPage() {
  const game = useShell((s) => s.game);
  const info = useShell((s) => s.games.find((g) => g.id === s.game));
  const settings = gameUi(game).settings;
  const saved = settings.useSaved();
  const [draft, setDraft] = useState(saved);
  useEffect(() => setDraft(saved), [saved]);
  if (!draft || !saved) return null;
  const changed = JSON.stringify(draft) !== JSON.stringify(saved);

  return (
    <>
      <div className="toolbar">
        <h1>Settings</h1>
        <span className="dim">{info?.name}</span>
        <span className="grow" />
        <button className="btn ghost" disabled={!changed} onClick={() => setDraft(saved)}>
          Discard
        </button>
        <button className="btn primary" disabled={!changed} onClick={() => settings.save(draft, saved)}>
          Save settings
        </button>
      </div>
      <div className="page">
        <div className="page-narrow">
          <AppearanceSettings />
          <settings.Sections draft={draft} set={setDraft} />
          {info?.nexus && <NexusSettings />}
          <CurseForgeSettings />
          {settings.steamcmd && <SteamCmdSettings purpose={settings.steamcmd.purpose} onChange={settings.steamcmd.onChange} />}
        </div>
      </div>
    </>
  );
}

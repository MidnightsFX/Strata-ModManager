import { useEffect, useState, type ReactNode } from "react";
import { Toolbar } from "../components/Toolbar";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { FolderOpen } from "lucide-react";
import { api, type SharedSource } from "../api";
import { useShell } from "../shell/store";
import { useUnsaved } from "../shell/unsaved";
import { gameUi } from "../games/registry";
import { AppearanceSettings } from "../components/AppearanceSettings";
import { GamesSettings } from "../components/GamesSettings";
import { NexusSettings } from "../components/NexusSettings";
import { CurseForgeSettings, SteamKeySettings } from "../components/ApiKeySettings";
import { ModrinthSettings } from "../components/ModrinthSettings";
import { SteamCmdSettings } from "../components/SteamCmdSettings";
import { ModhostSettings } from "../components/ModhostSettings";
import { UpdateSettings } from "../components/UpdateSettings";
import { CommandLineSettings } from "../components/CommandLineSettings";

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

/** A folder, or with `file` a program or other file, that Strata finds itself unless the user sets one. */
export function PathField(props: {
  label: string;
  value: string | null | undefined;
  detected: string | null | undefined;
  help: string;
  onChange: (v: string | null) => void;
  file?: { name: string; extensions: string[] };
}) {
  const browse = async () => {
    const f = props.file;
    const picked = await openDialog(f ? { multiple: false, title: `Choose the ${f.name}`, filters: [{ name: f.name, extensions: f.extensions }] } : { directory: true, multiple: false, title: "Choose a folder" });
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
          {shown && !props.file && (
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

const SHARED: Record<SharedSource, { name: string; site: string; help: string }> = {
  workshop: { name: "Steam Workshop", site: "steamcommunity.com", help: "Browse and subscribe on the Workshop page; Steam downloads what you subscribe to." },
  nexus: { name: "Nexus Mods", site: "nexusmods.com", help: "Browse, install and update mods from Nexus Mods." },
  curseforge: { name: "CurseForge", site: "curseforge.com", help: "Browse and install mods from CurseForge." },
  modrinth: { name: "Modrinth", site: "modrinth.com", help: "Browse and install mods, resource packs and shaders from Modrinth." },
};

/** A mod source in the Mod sources section, with its switch. */
export function SourceRow(props: { name: string; address: string; note: ReactNode; on: boolean; setOn: (on: boolean) => void; children?: ReactNode }) {
  return (
    <div className="source-item">
      <label className="check grow">
        <input type="checkbox" checked={props.on} onChange={(e) => props.setOn(e.target.checked)} />
        <div>
          <div>
            <b>{props.name}</b>{" "}
            <span className="faint mono" style={{ fontSize: 11.5 }}>
              {props.address}
            </span>
          </div>
          <div className="faint" style={{ fontSize: 12 }}>
            {props.note}
          </div>
        </div>
      </label>
      {props.children}
    </div>
  );
}

export function toggleSource<S extends { disabledSources: string[] }>(draft: S, id: string, on: boolean): S {
  return { ...draft, disabledSources: on ? draft.disabledSources.filter((x) => x !== id) : [...draft.disabledSources, id] };
}

/** The game's settings, edited as a draft and saved together, then the app's own. */
export function SettingsPage() {
  const game = useShell((s) => s.game);
  const games = useShell((s) => s.games);
  const info = games.find((g) => g.id === game);
  const settings = gameUi(game).settings;
  const saved = settings.useSaved();
  const [draft, setDraft] = useState(saved);
  useEffect(() => setDraft(saved), [saved]);
  const changed = !!draft && !!saved && JSON.stringify(draft) !== JSON.stringify(saved);
  useUnsaved(changed ? `the ${info?.name ?? "game"} settings` : null, () => settings.save(draft, saved), () => setDraft(saved));
  if (!draft || !saved) return null;
  const used = info?.sources ?? [];
  const on = (id: SharedSource) => used.includes(id) && !draft.disabledSources.includes(id);
  const sharedWith = (id: SharedSource) => {
    const others = games.filter((g) => g.id !== game && g.sources.includes(id)).map((g) => g.name);
    return others.length ? `shared with ${others.join(", ")}` : undefined;
  };
  const shared = used.map((id) => (
    <SourceRow key={id} name={SHARED[id].name} address={SHARED[id].site} note={SHARED[id].help} on={on(id)} setOn={(v) => setDraft(toggleSource(draft, id, v))} />
  ));

  return (
    <>
      <Toolbar>
        <h1>Settings</h1>
        <span className="dim">{info?.name}</span>
      </Toolbar>
      <div className="page">
        <div className="page-narrow">
          <AppearanceSettings />
          <GamesSettings />
          <settings.Sections draft={draft} set={setDraft} />
          <SettingsSection title="Mod sources">
            {settings.Sources ? (
              <settings.Sources draft={draft} set={setDraft} shared={shared} />
            ) : (
              <div className="source-list" style={{ margin: "12px 0" }}>
                {shared}
              </div>
            )}
          </SettingsSection>
          {on("workshop") && <SteamKeySettings note={sharedWith("workshop")} />}
          {on("nexus") && <NexusSettings note={sharedWith("nexus")} />}
          {on("curseforge") && <CurseForgeSettings note={sharedWith("curseforge")} />}
          {on("modrinth") && <ModrinthSettings note={sharedWith("modrinth")} />}
          {settings.steamcmd && <SteamCmdSettings purpose={settings.steamcmd.purpose} onChange={settings.steamcmd.onChange} />}
          <ModhostSettings />
          <CommandLineSettings />
          <UpdateSettings />
        </div>
      </div>
    </>
  );
}

import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { Gamepad2 } from "lucide-react";
import type { ServerUi } from "../registry";
import type { Bep } from "../../bepinex/store";

interface ValheimServerOptions {
  name: string;
  port: number;
  world: string;
  password: string;
  public: boolean;
  crossplay: boolean;
  saveDir: string;
  preset: string;
  modifiers: Record<string, string>;
  saveInterval: number;
  backups: number;
  extraArgs: string;
}

const PRESETS = ["", "Normal", "Casual", "Easy", "Hard", "Hardcore", "Immersive", "Hammer"];
/** The world modifiers and the settings the game's own world menu offers for each. */
const MODIFIERS: [string, string, string[]][] = [
  ["Combat", "Combat", ["VeryEasy", "Easy", "Hard", "VeryHard"]],
  ["DeathPenalty", "Death penalty", ["Casual", "VeryEasy", "Easy", "Hard", "Hardcore"]],
  ["Resources", "Resources", ["MuchLess", "Less", "More", "MuchMore", "Most"]],
  ["Raids", "Raids", ["None", "MuchLess", "Less", "More", "MuchMore"]],
  ["Portals", "Portals", ["Casual", "Hard", "VeryHard"]],
];

const Options: ServerUi["Options"] = ({ options, set }) => {
  const o = options as unknown as ValheimServerOptions;
  const put = (patch: Partial<ValheimServerOptions>) => set(patch);
  const browse = async () => {
    const picked = await openDialog({ directory: true, multiple: false, title: "Where the server keeps its worlds" });
    if (typeof picked === "string") put({ saveDir: picked });
  };
  return (
    <div className="form-grid">
      <label>Server name</label>
      <input className="input" value={o.name} onChange={(e) => put({ name: e.target.value })} />
      <label>World</label>
      <input className="input" value={o.world} onChange={(e) => put({ world: e.target.value })} />
      <label>Port</label>
      <input className="input num" value={o.port} onChange={(e) => put({ port: Math.min(65535, parseInt(e.target.value, 10) || 0) })} />
      <label>Password</label>
      <input className="input" type="password" value={o.password} placeholder="5 characters or more" onChange={(e) => put({ password: e.target.value })} />
      <label>Visibility</label>
      <div className="col" style={{ gap: 4 }}>
        <label className="check">
          <input type="checkbox" checked={o.public} onChange={(e) => put({ public: e.target.checked })} />
          <span>Listed in the game's server list</span>
        </label>
        <label className="check">
          <input type="checkbox" checked={o.crossplay} onChange={(e) => put({ crossplay: e.target.checked })} />
          <span>Crossplay (Xbox and Game Pass players can join)</span>
        </label>
      </div>
      <label>Worlds folder</label>
      <div className="row">
        <input className="input grow mono" value={o.saveDir} placeholder="The profile's own server folder" onChange={(e) => put({ saveDir: e.target.value })} />
        <button className="btn" onClick={browse}>
          Browse…
        </button>
      </div>
      <label>World preset</label>
      <select className="select" value={o.preset} onChange={(e) => put({ preset: e.target.value })}>
        {PRESETS.map((x) => (
          <option key={x} value={x}>
            {x || "None (the world's own settings)"}
          </option>
        ))}
      </select>
      {MODIFIERS.map(([key, label, values]) => (
        <div key={key} style={{ display: "contents" }}>
          <label>{label}</label>
          <select
            className="select"
            value={o.modifiers[key] ?? ""}
            onChange={(e) => {
              const m = { ...o.modifiers };
              if (e.target.value) m[key] = e.target.value;
              else delete m[key];
              put({ modifiers: m });
            }}
          >
            <option value="">Default</option>
            {values.map((x) => (
              <option key={x} value={x}>
                {x.replace(/([a-z])([A-Z])/g, "$1 $2")}
              </option>
            ))}
          </select>
        </div>
      ))}
      <label>Save every</label>
      <div className="row">
        <input className="input num" value={o.saveInterval || ""} placeholder="1800" onChange={(e) => put({ saveInterval: parseInt(e.target.value, 10) || 0 })} />
        <span className="faint">seconds; keep</span>
        <input className="input num" value={o.backups || ""} placeholder="4" onChange={(e) => put({ backups: parseInt(e.target.value, 10) || 0 })} />
        <span className="faint">backups</span>
      </div>
      <label>More options</label>
      <input className="input mono" value={o.extraArgs} placeholder="e.g. -instanceid 2" onChange={(e) => put({ extraArgs: e.target.value })} />
    </div>
  );
};

export function valheimServerUi(b: Bep): ServerUi {
  // No modpack update check before joining: the game has to match the mods the server already runs.
  function Running({ busy, profile }: { busy: boolean; profile: string }) {
    const v = b.useGame();
    return (
      <button className="btn" disabled={busy || !v.env?.exe} onClick={() => v.launch(false, profile)} title="Start the game with the server's profile and join the server">
        <Gamepad2 size={14} /> Join from the game
      </button>
    );
  }

  return { name: "Valheim Dedicated Server", Options, Running };
}

import { open as openDialog } from "@tauri-apps/plugin-dialog";
import type { ServerUi } from "../registry";

interface VRisingServerOptions {
  name: string;
  saveName: string;
  password: string;
  gamePort: number;
  queryPort: number;
  maxUsers: number;
  public: boolean;
  lan: boolean;
  preset: string;
  difficulty: string;
  saveDir: string;
  extraArgs: string;
}

/** The game settings presets the server ships in StreamingAssets/GameSettingPresets. */
const PRESETS = [
  "StandardPvE",
  "StandardPvP",
  "StandardPvP_DailySiege",
  "StandardPvP_NoSiege",
  "StandardPvP_WeekendSiege",
  "SoloPvP",
  "DuoPvP",
  "DuoPvP_DailySiege",
  "DuoPvP_NoSiege",
  "DuoPvP_WeekendSiege",
  "TrioPvP",
  "TrioPvP_DailySiege",
  "TrioPvP_NoSiege",
  "TrioPvP_WeekendSiege",
  "HardcorePvP",
  "HardcoreDuoPvP",
  "HardcoreTrioPvP",
  ...[30, 40, 50, 60, 70, 80, 90].flatMap((n) => [`Level${n}PvE`, `Level${n}PvP`]),
];
const DIFFICULTIES: [string, string][] = [
  ["Difficulty_Easy", "Easy"],
  ["Difficulty_Normal", "Normal"],
  ["Difficulty_Brutal", "Brutal"],
];

/** "StandardPvP_DailySiege" reads "Standard PvP, Daily Siege". */
const presetLabel = (x: string) =>
  x
    .replace("_", ", ")
    .replace(/([a-z])([A-Z\d])/g, "$1 $2")
    .replace(/(\d)([A-Z])/g, "$1 $2")
    .replace(/Pv ([PE])/g, "Pv$1");

const port = (x: string) => Math.min(65535, parseInt(x, 10) || 0);

const Options: ServerUi["Options"] = ({ options, set }) => {
  const o = options as unknown as VRisingServerOptions;
  const put = (patch: Partial<VRisingServerOptions>) => set(patch);
  const browse = async () => {
    const picked = await openDialog({ directory: true, multiple: false, title: "Where the server keeps its saves and settings" });
    if (typeof picked === "string") put({ saveDir: picked });
  };
  return (
    <div className="form-grid">
      <label>Server name</label>
      <input className="input" value={o.name} onChange={(e) => put({ name: e.target.value })} />
      <label>Save name</label>
      <input className="input" value={o.saveName} onChange={(e) => put({ saveName: e.target.value })} />
      <label>Ports</label>
      <div className="row">
        <span className="faint">Game</span>
        <input className="input num" value={o.gamePort} onChange={(e) => put({ gamePort: port(e.target.value) })} />
        <span className="faint">Query</span>
        <input className="input num" value={o.queryPort} onChange={(e) => put({ queryPort: port(e.target.value) })} />
      </div>
      <label>Password</label>
      <input className="input" type="password" value={o.password} placeholder="None" onChange={(e) => put({ password: e.target.value })} />
      <label>Players</label>
      <input className="input num" value={o.maxUsers || ""} placeholder="40" onChange={(e) => put({ maxUsers: parseInt(e.target.value, 10) || 0 })} />
      <label>Visibility</label>
      <div className="col" style={{ gap: 4 }}>
        <label className="check">
          <input type="checkbox" checked={o.public} onChange={(e) => put({ public: e.target.checked })} />
          <span>Listed in the game's server list</span>
        </label>
        <label className="check">
          <input type="checkbox" checked={o.lan} onChange={(e) => put({ lan: e.target.checked })} />
          <span>LAN mode (players on this network only)</span>
        </label>
      </div>
      <label>Game settings</label>
      <select className="select" value={o.preset} onChange={(e) => put({ preset: e.target.value })}>
        <option value="">The server's settings</option>
        {PRESETS.map((x) => (
          <option key={x} value={x}>
            {presetLabel(x)}
          </option>
        ))}
      </select>
      <label>Difficulty</label>
      <select className="select" value={o.difficulty} onChange={(e) => put({ difficulty: e.target.value })}>
        <option value="">The server's settings</option>
        {DIFFICULTIES.map(([k, l]) => (
          <option key={k} value={k}>
            {l}
          </option>
        ))}
      </select>
      <label>Saves folder</label>
      <div className="row">
        <input className="input grow mono" value={o.saveDir} placeholder="The profile's own server folder" onChange={(e) => put({ saveDir: e.target.value })} />
        <button className="btn" onClick={browse}>
          Browse…
        </button>
      </div>
      <div />
      <div className="field-help">Its Settings folder can hold ServerHostSettings.json and ServerGameSettings.json, which change the server's other settings.</div>
      <label>More options</label>
      <input className="input mono" value={o.extraArgs} placeholder={'e.g. -description "Our server"'} onChange={(e) => put({ extraArgs: e.target.value })} />
    </div>
  );
};

export const vrisingServerUi: ServerUi = { name: "V Rising server", Options };

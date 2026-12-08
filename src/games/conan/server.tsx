import type { ServerUi } from "../registry";
import type { ConanServerOptions } from "./api";

const Options: ServerUi["Options"] = ({ options, set }) => {
  const o = options as unknown as ConanServerOptions;
  const put = (patch: Partial<ConanServerOptions>) => set(patch);
  const port = (v: string) => Math.min(65535, parseInt(v, 10) || 0);
  return (
    <div className="form-grid">
      <label>Server name</label>
      <input className="input" value={o.name} onChange={(e) => put({ name: e.target.value })} />
      <label>Password</label>
      <input className="input" type="password" value={o.password} placeholder="None: anyone can join" onChange={(e) => put({ password: e.target.value })} />
      <label>Admin password</label>
      <input className="input" type="password" value={o.adminPassword} onChange={(e) => put({ adminPassword: e.target.value })} />
      <label>Ports</label>
      <div className="row">
        <span className="faint">game</span>
        <input className="input num" value={o.port} onChange={(e) => put({ port: port(e.target.value) })} />
        <span className="faint">query</span>
        <input className="input num" value={o.queryPort} onChange={(e) => put({ queryPort: port(e.target.value) })} />
      </div>
      <label>Max players</label>
      <input className="input num" value={o.maxPlayers} onChange={(e) => put({ maxPlayers: parseInt(e.target.value, 10) || 0 })} />
      <label>More options</label>
      <input className="input mono" value={o.extraArgs} placeholder="e.g. -MULTIHOME=192.168.1.10" onChange={(e) => put({ extraArgs: e.target.value })} />
    </div>
  );
};

export const serverUi: ServerUi = { name: "Conan Exiles Dedicated Server", Options };

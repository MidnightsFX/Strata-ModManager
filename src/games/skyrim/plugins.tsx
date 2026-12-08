import { useMemo } from "react";
import { Crown, Feather, FileBox, FolderOpen, Layers, Lock } from "lucide-react";
import { api, type ModRow } from "../../api";
import { formatBytes } from "../../format";
import { SeverityIcon, type MenuItem } from "../../components/ui";
import type { ListName } from "../../mods/ordered";
import { useShell } from "../../shell/store";
import type { OrderedModsUi } from "../registry";
import type { Edition } from "./api";
import { PLUGINS, type Skyrim } from "./store";

export function pluginsUi(k: Skyrim, e: Edition): OrderedModsUi {
  const { useSkyrim, useMods, usePlugins } = k;

  /** Shows the mod a plugin comes from on the Mods page. */
  const showMod = (key: string) => {
    useMods.getState().select(key);
    void useShell.getState().setView("mods");
  };

  function useLook() {
    const info = usePlugins((s) => s.info);
    return useMemo(
      () => ({
        icon: (m: ModRow | undefined) => (m && info.get(m.key)?.master ? <Crown size={14} /> : <FileBox size={14} />),
        flag: (m: ModRow, _list: ListName) => {
          const i = info.get(m.key);
          return (
            <>
              {i?.implicit && (
                <span className="faint" title="The game always loads it, first">
                  <Lock size={12} />
                </span>
              )}
              {i?.light && (
                <span className="faint" title="A light plugin: it takes no full load order slot">
                  <Feather size={12} />
                </span>
              )}
            </>
          );
        },
      }),
      [info],
    );
  }

  function Banners() {
    const s = usePlugins();
    const env = useSkyrim((x) => x.env);
    const setView = useShell((x) => x.setView);
    return (
      <>
        {env?.problems.map((p) => (
          <div key={p} className="banner error">
            <span className="grow">{p}</span>
            <button className="btn small" onClick={() => setView("settings")}>
              Settings
            </button>
          </div>
        ))}
        {s.gameActive && s.gameActive.map((n) => n.toLowerCase()).join("|") !== s.active.map((n) => n.toLowerCase()).join("|") && (
          <div className="banner">
            <span className="grow">The game's plugins.txt has a different load order than this profile. The game or another tool changed it.</span>
            <button className="btn small" onClick={() => s.gameActive && s.setActive(s.gameActive)}>
              Take the game's order
            </button>
            <button className="btn small" onClick={() => useSkyrim.getState().deploy().then(() => usePlugins.getState().refresh())}>
              Write this profile's order
            </button>
          </div>
        )}
      </>
    );
  }

  function Details() {
    const s = usePlugins();
    const id = s.focused ?? [...s.selected][0];
    const m = id ? s.byId.get(id) : undefined;
    if (!m) return <div className="details-empty">Select a plugin to see what it needs.</div>;
    const i = s.info.get(m.key);
    const issues = s.issuesByMod.get(m.key) ?? [];
    const active = new Set(s.active.map((a) => a.toLowerCase()));
    const known = new Set(s.mods.map((x) => x.key.toLowerCase()));
    const neededBy = [...s.info.values()].filter((p) => p.masters.some((x) => x.toLowerCase() === m.key.toLowerCase()));
    const ck = i?.formVersion === 44 ? "Special Edition" : i?.formVersion === 43 ? "the original game" : null;
    return (
      <div className="details-body">
        <div>
          <h2 style={{ overflowWrap: "anywhere" }}>{m.name}</h2>
          {m.authors.length > 0 && <div className="dim">by {m.authors.join(", ")}</div>}
          <div className="chips" style={{ marginTop: 6 }}>
            {i?.master && <span className="chip">Master</span>}
            {i?.light && <span className="chip">Light</span>}
            {i?.implicit && <span className="chip">Always loaded</span>}
            {active.has(m.key.toLowerCase()) ? <span className="chip good">Active</span> : <span className="chip">Inactive</span>}
          </div>
        </div>
        <div className="actions">
          {i?.owner && (
            <button className="btn" onClick={() => showMod(i.owner!)}>
              <Layers size={14} /> Show {i.ownerName ?? "its mod"}
            </button>
          )}
          {m.folders[0] && (
            <span className="action-icons">
              <button className="btn ghost icon" title="Open its folder" onClick={() => api.openFolder(m.folders[0])}>
                <FolderOpen size={15} />
              </button>
            </span>
          )}
        </div>
        {issues.map((x, n) => (
          <div key={n} className="issue">
            <SeverityIcon severity={x.severity} />
            <div className="issue-text">{x.message}</div>
          </div>
        ))}
        {m.description && <div className="description">{m.description}</div>}
        {i && i.masters.length > 0 && (
          <div>
            <div className="section-title">Masters</div>
            {i.masters.map((x) => {
              const on = active.has(x.toLowerCase());
              const have = known.has(x.toLowerCase());
              return (
                <div key={x} className="dep" title={on ? "Active" : have ? "Installed but not active" : "Not installed"}>
                  <SeverityIcon severity={on ? "ok" : have ? "warning" : "error"} />
                  <span className="grow ellipsis">{x}</span>
                </div>
              );
            })}
          </div>
        )}
        {neededBy.length > 0 && (
          <div>
            <div className="section-title">Needed by</div>
            {neededBy.map((p) => (
              <div key={p.name} className="dep link" onClick={() => s.setSelection(active.has(p.name.toLowerCase()) ? "active" : "inactive", [p.name])}>
                <FileBox size={14} />
                <span className="grow ellipsis">{p.name}</span>
              </div>
            ))}
          </div>
        )}
        <div className="kv">
          <span>From</span>
          <span>{i?.ownerName ?? "The game's Data folder"}</span>
          {ck && (
            <>
              <span>Made with</span>
              <span>The Creation Kit of {ck}</span>
            </>
          )}
          {m.size != null && (
            <>
              <span>Size</span>
              <span>{formatBytes(m.size)}</span>
            </>
          )}
        </div>
      </div>
    );
  }

  const menu = (ids: string[]): MenuItem[] => {
    const i = ids.length === 1 ? usePlugins.getState().info.get(ids[0]) : undefined;
    return i?.owner ? [{ label: `Show ${i.ownerName ?? "its mod"}`, icon: <Layers size={14} />, onClick: () => showMod(i.owner!) }] : [];
  };

  const info = (m: ModRow | undefined) => (m ? usePlugins.getState().info.get(m.key) : undefined);

  return {
    store: usePlugins,
    noun: PLUGINS,
    filters: [
      { value: "masters", label: "Masters", test: (m) => !!info(m)?.master },
      ...(e.lightPlugins ? [{ value: "light", label: "Light plugins", test: (m: ModRow | undefined) => !!info(m)?.light }] : []),
      { value: "mods", label: "From mods", test: (m) => !!info(m)?.owner },
      { value: "data", label: "In the Data folder", test: (m) => !!m && !info(m)?.owner },
    ],
    searchText: (m) => `${info(m)?.ownerName ?? ""} ${info(m)?.masters.join(" ") ?? ""}`,
    save: () => usePlugins.getState().save(),
    rescan: () => usePlugins.getState().refresh(),
    sort: {
      title: "Sort with LOOT when it is set up, else by masters only",
      methods: [
        { value: "loot", label: "With LOOT" },
        { value: "masters", label: "Masters first, each plugin after its masters" },
      ],
    },
    useLook,
    Banners,
    Details,
    menu,
  };
}

import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { ArrowDown, ArrowDownToLine, ArrowUp, ArrowUpToLine, ChevronDown, FileArchive, HardDriveUpload, PackageX, RefreshCw, RotateCw } from "lucide-react";
import type { Issue, ModRow } from "../api";
import { Dropdown, type MenuItem } from "../components/ui";
import type { ModsUi } from "../games/registry";
import { isManaged } from "../mods/store";
import { useShell } from "../shell/store";
import type { DeployLocation, DeploySettings } from "./api";
import type { Deploy } from "./store";

/** The keys of the profile's mods with `keys` moved to `at`, counted in the list without them. */
function moved(all: string[], keys: string[], at: number): string[] {
  const rest = all.filter((k) => !keys.includes(k));
  const i = Math.max(0, Math.min(at, rest.length));
  return [...rest.slice(0, i), ...keys, ...rest.slice(i)];
}

export interface DeployModsOptions {
  /** Selects a mod in the Nexus Mods tab of Browse. */
  showNexus: (modId: number) => void;
  /** A loader most mods need, which a banner offers while the profile does not have it. */
  loader?: { name: string; nexusMod: number };
}

/** The Mods page's parts for a game whose mods Strata puts into the game folder. */
export function deployModsUi<S extends DeploySettings, E extends DeployLocation>({ useGame, useMods }: Deploy<S, E>, o: DeployModsOptions): ModsUi {
  const keys = () => useMods.getState().scan?.mods.map((m) => m.key) ?? [];
  const place = (m: ModRow, at: (index: number, count: number) => number) => {
    const all = keys();
    void useGame.getState().orderMods(moved(all, [m.key], at(all.indexOf(m.key), all.length)));
  };
  const showNexus = (modId: number) => {
    o.showNexus(modId);
    void useShell.getState().setView("browse");
  };

  function Toolbar() {
    const s = useGame();
    const busy = useShell((x) => x.busy);
    const install = async () => {
      const picked = await openDialog({ multiple: true, title: "Mod archives", filters: [{ name: "Mod archives", extensions: ["zip", "7z", "rar"] }] });
      const paths = typeof picked === "string" ? [picked] : (picked ?? []);
      if (paths.length) await s.installFiles(paths);
    };
    return (
      <>
        <button className="btn" disabled={!!busy} onClick={() => s.checkUpdates()} title="Asks Nexus Mods for newer files of this profile's mods">
          <RefreshCw size={14} /> Check for updates
        </button>
        <button className="btn" onClick={install} title="Install a mod archive you downloaded">
          <FileArchive size={14} /> Install from file
        </button>
        <Dropdown
          align="right"
          button={(toggle) => (
            <button className="btn" onClick={toggle} title="The mods in the game folder">
              Game folder <ChevronDown size={13} />
            </button>
          )}
          items={[
            { label: "Put the mods in again", icon: <HardDriveUpload size={14} />, disabled: !s.env?.gameDir, onClick: () => s.deploy() },
            { label: "Take the mods out…", icon: <PackageX size={14} />, disabled: !s.env?.gameDir, onClick: () => s.purge() },
          ]}
        />
      </>
    );
  }

  function Banners() {
    const env = useGame((s) => s.env);
    // The scan looks at the game folder each time, where `env` is as it was when the game loaded.
    const scan = useMods((m) => m.scan);
    const setView = useShell((x) => x.setView);
    if (!env) return null;
    return (
      <>
        {env.problems.map((p) => (
          <div key={p} className="banner error">
            <span className="grow">{p}</span>
            <button className="btn small" onClick={() => setView("settings")}>
              Settings
            </button>
          </div>
        ))}
        {o.loader && env.gameDir && scan && !scan.loader && (
          <div className="banner">
            <span className="grow">Many mods need {o.loader.name}, which is not in the game folder.</span>
            <button className="btn small" onClick={() => showNexus(o.loader!.nexusMod)}>
              Get {o.loader.name}
            </button>
          </div>
        )}
      </>
    );
  }

  function Actions({ mod }: { mod: ModRow }) {
    const scan = useMods((s) => s.scan);
    const i = scan?.mods.findIndex((m) => m.key === mod.key) ?? -1;
    const n = scan?.mods.length ?? 0;
    return (
      <>
        <button className="btn icon" title="Move up: the mods below win over it" disabled={i <= 0} onClick={() => place(mod, (at) => at - 1)}>
          <ArrowUp size={14} />
        </button>
        <button className="btn icon" title="Move down: it wins over the mods above" disabled={i < 0 || i >= n - 1} onClick={() => place(mod, (at) => at + 1)}>
          <ArrowDown size={14} />
        </button>
        {isManaged(mod) && (
          <button className="btn" title="Installs it again from its archive, asking its installer's questions again" onClick={() => useGame.getState().reinstall(mod.key)}>
            <RotateCw size={14} /> Reinstall
          </button>
        )}
      </>
    );
  }

  const menu = (m: ModRow): MenuItem[] => [
    { separator: true },
    { label: "Move up", icon: <ArrowUp size={14} />, onClick: () => place(m, (at) => at - 1) },
    { label: "Move down", icon: <ArrowDown size={14} />, onClick: () => place(m, (at) => at + 1) },
    { label: "Move to top", icon: <ArrowUpToLine size={14} />, onClick: () => place(m, () => 0) },
    { label: "Move to bottom", icon: <ArrowDownToLine size={14} />, onClick: () => place(m, (_, count) => count) },
    ...(isManaged(m) ? [{ label: "Reinstall", icon: <RotateCw size={14} />, onClick: () => useGame.getState().reinstall(m.key) }] : []),
  ];

  const fix = (i: Issue) => {
    if (i.kind === "missingDependency" && i.fetch?.source === "nexus") {
      const id = Number(i.fetch.id);
      return { label: `Get ${i.other ?? "it"}`, run: () => showNexus(id) };
    }
    if (i.kind !== "duplicateFiles" || !i.key || !i.other) return null;
    const other = i.other;
    const name = useMods.getState().scan?.mods.find((m) => m.key === other)?.name ?? other;
    return {
      label: `Let ${name} win`,
      run: () => {
        const all = keys();
        void useGame.getState().orderMods(moved(all, [other], all.filter((x) => x !== other).indexOf(i.key!) + 1));
      },
    };
  };

  return {
    store: useMods,
    sourceName: (id) => (id === "nexus" ? "Nexus Mods" : id),
    sourceShort: (id) => (id === "nexus" ? "NX" : id === "local" ? "File" : id),
    Toolbar,
    Banners,
    Actions,
    menu,
    fix,
  };
}

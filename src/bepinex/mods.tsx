import { useState } from "react";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { FileArchive, FolderInput, History, Link2, Plus, RefreshCw, ShieldCheck } from "lucide-react";
import type { ModRow } from "../api";
import { useShell } from "../shell/store";
import { Dropdown } from "../components/ui";
import { useSourcesOn, type ModsUi } from "../games/registry";
import { isManaged } from "../mods/store";
import { LocalDialog } from "./LocalDialog";
import { useVersions, VersionDialog } from "./VersionDialog";
import type { Bep } from "./store";
import { SOURCE_SHORT } from "./api";

/** The Mods page's parts for a BepInEx game. */
export function bepModsUi(b: Bep): ModsUi {
  const { useGame, useMods } = b;

  function Toolbar() {
    const v = useGame();
    const nexusOn = useSourcesOn().includes("nexus");
    const hasNexus = useMods((s) => !!s.scan?.mods.some((m) => m.fetch?.source === "nexus")) && nexusOn;
    const [localOpen, setLocalOpen] = useState(false);

    const pickFiles = async (directory: boolean) => {
      const picked = await openDialog(
        directory
          ? { directory: true, multiple: false, title: "A mod folder" }
          : { multiple: true, title: "Mod archives", filters: [{ name: "Mod archives", extensions: ["zip", "7z", "rar"] }] },
      );
      const paths = typeof picked === "string" ? [picked] : (picked ?? []);
      if (paths.length) await v.installFiles(paths);
    };

    return (
      <>
        <Dropdown
          align="right"
          button={(toggle) => (
            <button className="btn" onClick={toggle}>
              <Plus size={14} /> Local mod
            </button>
          )}
          items={[
            { label: "Install from an archive…", icon: <FileArchive size={14} />, onClick: () => pickFiles(false) },
            { label: "Install from a folder…", icon: <FolderInput size={14} />, onClick: () => pickFiles(true) },
            { separator: true },
            { label: "Linked build folders…", icon: <Link2 size={14} />, onClick: () => setLocalOpen(true) },
            { label: "Copy in rebuilt linked mods", icon: <RefreshCw size={14} />, onClick: () => v.syncLinked() },
          ]}
        />
        {hasNexus && (
          <button className="btn" onClick={() => v.checkNexusUpdates()} title="Asks Nexus Mods about each of this profile's Nexus mods">
            <RefreshCw size={14} /> Nexus updates
          </button>
        )}
        {localOpen && <LocalDialog b={b} onClose={() => setLocalOpen(false)} />}
      </>
    );
  }

  function Banners() {
    const problems = useGame((s) => s.env?.problems);
    const setView = useShell((s) => s.setView);
    return (
      <>
        {problems?.map((p) => (
          <div key={p} className="banner">
            <span className="grow">{p}</span>
            <button className="btn small" onClick={() => setView("settings")}>
              Settings
            </button>
          </div>
        ))}
      </>
    );
  }

  function VersionButton({ mod }: { mod: ModRow }) {
    const versions = useVersions(b, mod);
    const [picking, setPicking] = useState(false);
    if (!versions || versions.length < 2) return null;
    return (
      <>
        <button className="btn" onClick={() => setPicking(true)}>
          <History size={14} /> Change version
        </button>
        {picking && <VersionDialog b={b} mod={mod} versions={versions} onClose={() => setPicking(false)} />}
      </>
    );
  }

  async function adopt(m: ModRow) {
    const p = useGame.getState().profile;
    if (!p) return;
    const shell = useShell.getState();
    const scan = await shell.run("Taking it over…", () => b.api.adopt(p.id, m.key));
    if (scan) {
      useMods.getState().setScan(scan);
      shell.toast("success", `${m.name} now updates from its source.`);
    }
  }

  return {
    store: useMods,
    sourceName: (id) => (id === "nexus" ? "Nexus Mods" : (useGame.getState().sources.find((s) => s.id === id)?.name ?? id)),
    sourceShort: (id) => SOURCE_SHORT[id] ?? id,
    installLoader: () => useGame.getState().installLoader(),
    isLoader: b.isLoader,
    Toolbar,
    Banners,
    // A hand-installed Thunderstore package (Owner-Name folder) can be matched to its source.
    menu: (m) =>
      !isManaged(m) && m.package.includes("-") && !m.key.endsWith(".dll") && !m.key.endsWith(".old")
        ? [{ label: "Take over updates from a source", icon: <ShieldCheck size={14} />, onClick: () => adopt(m) }]
        : [],
    fix: (i) => {
      if (i.kind !== "missingDependency") return null;
      const sources = useGame.getState().sources;
      const name = i.other!;
      const from = i.fetch && sources.some((s) => s.id === i.fetch!.source && s.packages) ? i.fetch.source : sources.find((s) => s.packages)?.id;
      return from ? { label: "Install", run: () => useMods.getState().install([{ source: from, fullName: name }], `Install ${name}`) } : null;
    },
    Actions: VersionButton,
    readme: (profile, key, doc) => b.api.localReadme(profile, key, doc),
  };
}

import { useEffect, useState } from "react";
import { formatBytes, formatCount, formatDate } from "../../format";
import { Modal } from "../../components/ui";
import { useValheim, useValheimMods } from "./store";
import { api } from "../../api";
import { isManaged } from "../../mods/store";
import { nexusOf, type ModRow } from "./api";

/** A version a mod can switch to: a package version, or a Nexus file. */
export interface VersionChoice {
  id: string;
  version: string;
  /** Nexus files have names of their own. */
  file?: string;
  date: number;
  size: number;
  downloads?: number;
  installed: boolean;
}

/** Optional and miscellaneous Nexus files are add-ons, and installing one replaces the mod's main file. */
const NEXUS_VERSIONS = ["MAIN", "UPDATE", "OLD_VERSION"];

/** The versions a mod's source offers, newest first; null while loading, or for a mod that has no source. */
export function useVersions(mod: ModRow): VersionChoice[] | null {
  const source = mod.fetch?.source;
  const id = mod.fetch?.id;
  const current = mod.fetch?.version;
  const fetched = useValheim((s) => s.sources.find((x) => x.id === source)?.fetched);
  const [versions, setVersions] = useState<VersionChoice[] | null>(null);
  const managed = isManaged(mod);
  useEffect(() => {
    setVersions(null);
    if (!managed || mod.linkedPath || !source || !id) return;
    let live = true;
    api
      .sourceDetails("valheim", { source, id })
      .then((d) => {
        const all = d?.versions ?? [];
        const kind = all.find((x) => x.id === current)?.kind;
        const choices = all
          .filter((x) => !x.kind || NEXUS_VERSIONS.includes(x.kind) || x.kind === kind)
          .sort((a, b) => b.date - a.date)
          .map((x) => ({ id: x.id, version: x.version, file: x.name ?? undefined, date: x.date, size: x.size ?? 0, downloads: x.downloads ?? undefined, installed: x.id === current }));
        if (live) setVersions(choices);
      })
      .catch(() => {});
    return () => {
      live = false;
    };
  }, [managed, mod.linkedPath, source, id, current, fetched]);
  return versions;
}

export function VersionDialog({ mod, versions, onClose }: { mod: ModRow; versions: VersionChoice[]; onClose: () => void }) {
  const installNexus = useValheim((s) => s.installNexus);
  const installPackage = useValheimMods((s) => s.install);
  const [picked, setPicked] = useState(() => (versions.find((x) => x.installed) ?? versions[0]).id);
  const choice = versions.find((x) => x.id === picked) ?? versions[0];
  const install = (c: VersionChoice) => {
    onClose();
    const nexus = nexusOf(mod);
    if (nexus) installNexus(nexus.modId, Number(c.id));
    else if (mod.fetch) installPackage([{ source: mod.fetch.source, fullName: mod.package, version: c.version }], `Install ${mod.name} ${c.version}`);
  };

  return (
    <Modal
      title={`Change the version of ${mod.name}`}
      onClose={onClose}
      footer={
        <>
          <button className="btn ghost" onClick={onClose}>
            Cancel
          </button>
          <button className="btn primary" disabled={choice.installed} onClick={() => install(choice)}>
            Install {choice.version || choice.file}
          </button>
        </>
      }
    >
      <div className="plan-list">
        {versions.map((x) => (
          <div key={x.id} className={`plan-item pick${x.id === picked ? " on" : ""}`} onClick={() => setPicked(x.id)} onDoubleClick={() => !x.installed && install(x)}>
            <span className="mono">{x.version || "—"}</span>
            {x.file && <span className="ellipsis dim">{x.file}</span>}
            {x.installed && <span className="chip tiny good">Installed</span>}
            <span className="grow" />
            <span className="faint" style={{ whiteSpace: "nowrap" }}>
              {[formatDate(x.date), formatBytes(x.size), x.downloads ? `${formatCount(x.downloads)} downloads` : ""].filter(Boolean).join(" · ")}
            </span>
          </div>
        ))}
      </div>
      {!choice.installed && choice.id !== versions[0].id && <div className="faint">Updates will offer the newest version again.</div>}
    </Modal>
  );
}

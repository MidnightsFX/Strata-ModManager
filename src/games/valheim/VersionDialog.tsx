import { useEffect, useState } from "react";
import { formatBytes, formatDate } from "../../format";
import { Modal } from "../../components/ui";
import { useValheim } from "./store";
import { formatCount, vh, type ModRow } from "./api";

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
  const fetched = useValheim((s) => s.sources.find((x) => x.id === mod.source)?.fetched);
  const [versions, setVersions] = useState<VersionChoice[] | null>(null);
  const nexus = mod.nexus;
  useEffect(() => {
    setVersions(null);
    if (!mod.managed || mod.linkedPath || mod.source === "local") return;
    let live = true;
    const load = nexus
      ? vh.nexusDetails(nexus.modId).then((d) => {
          const category = d.files.find((f) => f.fileId === nexus.fileId)?.category;
          return d.files
            .filter((f) => NEXUS_VERSIONS.includes(f.category) || f.category === category)
            .sort((a, b) => b.date - a.date)
            .map((f) => ({ id: String(f.fileId), version: f.version, file: f.name, date: f.date, size: Number(f.sizeInBytes ?? 0), installed: f.fileId === nexus.fileId }));
        })
      : vh.package(mod.source, mod.fullName).then(
          (d) => d?.versions.map((x) => ({ id: x.version, version: x.version, date: x.date, size: x.size, downloads: x.downloads, installed: x.version === mod.version })) ?? [],
        );
    load.then((v) => live && setVersions(v)).catch(() => {});
    return () => {
      live = false;
    };
  }, [mod.key, mod.managed, mod.linkedPath, mod.source, mod.fullName, mod.version, nexus?.modId, nexus?.fileId, fetched]);
  return versions;
}

export function VersionDialog({ mod, versions, onClose }: { mod: ModRow; versions: VersionChoice[]; onClose: () => void }) {
  const v = useValheim();
  const [picked, setPicked] = useState(() => (versions.find((x) => x.installed) ?? versions[0]).id);
  const choice = versions.find((x) => x.id === picked) ?? versions[0];
  const install = (c: VersionChoice) => {
    onClose();
    if (mod.nexus) v.installNexus(mod.nexus.modId, Number(c.id));
    else v.install([{ source: mod.source, fullName: mod.fullName, version: c.version }], `Install ${mod.name} ${c.version}`);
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

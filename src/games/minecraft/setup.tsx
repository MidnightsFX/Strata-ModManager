import { useEffect, useState } from "react";
import { errorText } from "../../api";
import { Modal } from "../../components/ui";
import { LOADERS, loaderName, mc, writesLoader, type MinecraftLoaderVersion, type MinecraftSetup, type MinecraftVersion } from "./api";
import { useMinecraft } from "./store";

let versions: Promise<MinecraftVersion[]> | null = null;
const allVersions = () => (versions ??= mc.versions().catch((e) => ((versions = null), Promise.reject(e))));

/** Picks a Minecraft version, a mod loader and the loader's version. */
export function SetupFields({ setup, set }: { setup: MinecraftSetup; set: (s: MinecraftSetup) => void }) {
  const [list, setList] = useState<MinecraftVersion[]>([]);
  const [snapshots, setSnapshots] = useState(false);
  const [loaderVersions, setLoaderVersions] = useState<MinecraftLoaderVersion[]>([]);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    allVersions()
      .then((l) => {
        setList(l);
        if (!setup.version) set({ ...setup, version: l.find((v) => v.kind === "release")?.id ?? "" });
      })
      .catch((e) => setError(errorText(e)));
  }, []);
  useEffect(() => {
    setLoaderVersions([]);
    if (!setup.version || setup.loader === "vanilla" || !writesLoader(setup.loader)) return;
    mc.loaderVersions(setup.loader, setup.version)
      .then(setLoaderVersions)
      .catch(() => {});
  }, [setup.loader, setup.version]);

  const shown = list.filter((v) => v.kind === "release" || (snapshots && v.kind === "snapshot") || v.id === setup.version);
  const newest = loaderVersions.find((v) => v.stable) ?? loaderVersions[0];
  return (
    <>
      <div>
        <div className="label">Minecraft version</div>
        <div className="row">
          <select className="select grow" value={setup.version} onChange={(e) => set({ ...setup, version: e.target.value, loaderVersion: null })}>
            {!list.length && <option value={setup.version}>{setup.version || "Loading…"}</option>}
            {shown.map((v) => (
              <option key={v.id} value={v.id}>
                {v.id}
                {v.kind !== "release" ? ` (${v.kind.replace("_", " ")})` : ""}
              </option>
            ))}
          </select>
          <label className="check">
            <input type="checkbox" checked={snapshots} onChange={(e) => setSnapshots(e.target.checked)} /> Snapshots
          </label>
        </div>
        {error && <div className="sev-warning">{error}</div>}
      </div>
      <div>
        <div className="label">Mod loader</div>
        <div className="row">
          <select className="select grow" value={setup.loader} onChange={(e) => set({ ...setup, loader: e.target.value as MinecraftSetup["loader"], loaderVersion: null })}>
            {LOADERS.map((l) => (
              <option key={l.value} value={l.value}>
                {l.label}
              </option>
            ))}
          </select>
          {setup.loader !== "vanilla" && writesLoader(setup.loader) && (
            <select className="select" value={setup.loaderVersion ?? ""} onChange={(e) => set({ ...setup, loaderVersion: e.target.value || null })}>
              <option value="">Newest{newest ? ` (${newest.version})` : ""}</option>
              {loaderVersions.map((v) => (
                <option key={v.version} value={v.version}>
                  {v.version}
                  {v.stable ? "" : " (beta)"}
                </option>
              ))}
            </select>
          )}
        </div>
        {!writesLoader(setup.loader) && (
          <div className="field-help">
            Strata cannot install {loaderName(setup.loader)} yet. Install it for this Minecraft version with its own installer; Launch then uses it, and Strata installs and checks the mods.
          </div>
        )}
        {setup.loader === "vanilla" && <div className="field-help">Resource packs and shaders work without one; mods do not.</div>}
      </div>
    </>
  );
}

/** Changes what a profile runs. */
export function SetupDialog() {
  const s = useMinecraft();
  const id = s.editing;
  const [setup, setSetup] = useState<MinecraftSetup | null>(null);
  useEffect(() => {
    setSetup(null);
    if (id) mc.getSetup(id).then(setSetup).catch(() => s.edit(null));
  }, [id]);
  if (!id || !setup) return null;
  const name = s.profiles.find((p) => p.id === id)?.name ?? id;
  const close = () => s.edit(null);
  return (
    <Modal
      title={`Version and loader of ${name}`}
      onClose={close}
      footer={
        <>
          <button className="btn ghost" onClick={close}>
            Cancel
          </button>
          <button className="btn primary" disabled={!setup.version} onClick={async () => (await s.setSetup(id, setup)) && close()}>
            Save
          </button>
        </>
      }
    >
      <SetupFields setup={setup} set={setSetup} />
      <div className="field-help">Mods made for another version or loader show as problems on the Mods page. Update them there.</div>
    </Modal>
  );
}

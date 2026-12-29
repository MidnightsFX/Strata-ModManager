import { create } from "zustand";
import { api, type CodeFrom, type CodePreview } from "../api";
import { useShell } from "../shell/store";
import { gameUi } from "../games/registry";
import { confirmSources, plural, showNew } from "../modpacks/follow";

interface SharingState {
  /** The profile the share dialog is open for. */
  sharing: string | null;
  /** What the open import dialog reads. It is kept here because it outlives a switch to the game the code is for. */
  importing: CodeFrom | null;
}

export const useSharing = create<SharingState>(() => ({ sharing: null, importing: null }));

export const share = (profile: string) => useSharing.setState({ sharing: profile });
export const importFrom = (from: CodeFrom | null) => useSharing.setState({ importing: from });

/** Makes a profile of what `found` showed, after asking to add the mod sources it needs. */
export async function importCode(from: CodeFrom, found: CodePreview, name: string) {
  const shell = useShell.getState();
  const ui = gameUi(shell.game);
  const missing = found.missingSources;
  if (missing.length && !((await confirmSources(name, missing)) && (await ui.modpacks!.addSources(missing)))) return;
  importFrom(null);
  const r = await shell.run(`Importing ${name}…`, () => api.codeImport(ui.id, from, name));
  if (!r) {
    // The profile may have been made before it failed; it offers the rest itself.
    const list = await api.profiles(ui.id).catch(() => null);
    if (list) ui.profiles.setProfiles(list);
    return;
  }
  await showNew(ui, r);
  if (!r.problems.length) shell.toast("success", `Imported ${name} with ${plural(found.mods.length, "mod")}.`);
}

import { save as saveDialog } from "@tauri-apps/plugin-dialog";
import { Boxes, Upload } from "lucide-react";
import type { ProfileSummary } from "../../api";
import { useShell } from "../../shell/store";
import type { ProfilesUi } from "../registry";
import { useValheim } from "./store";
import { vh } from "./api";
import { LaunchDialog } from "./LaunchDialog";
import { ImportDialog } from "./ImportDialog";
import { useAuthor } from "../../modpacks/publish";

const shell = () => useShell.getState();

async function exportR2z(p: ProfileSummary) {
  const path = await saveDialog({ title: `Export ${p.name}`, defaultPath: `${p.name}.r2z`, filters: [{ name: "r2modman profile", extensions: ["r2z"] }] });
  if (!path) return;
  const n = await shell().run("Exporting…", () => vh.exportR2z(p.id, path));
  if (n !== undefined) shell().toast("success", `Exported ${n} packages and the config files to ${path}. Local and Nexus mods are not in it.`);
}

export const profilesUi: ProfilesUi = {
  useProfiles: () => ({
    profiles: useValheim((s) => s.profiles),
    current: useValheim((s) => s.profile?.id ?? null),
    canLaunch: useValheim((s) => !!s.env?.exe),
  }),
  active: () => {
    const s = useValheim.getState();
    return s.profiles.find((p) => p.id === s.profile?.id) ?? null;
  },
  setProfiles: (list) => useValheim.getState().setProfiles(list),
  switchTo: (id) => useValheim.getState().switchProfile(id),
  launch: () => useValheim.getState().launch(),
  blurb: "Each profile is its own BepInEx install, with its own mods and mod settings.",
  unit: "packages",
  namePlaceholder: "e.g. Ashlands run",
  starts: [{ value: "new", label: "Just BepInEx (downloaded now)" }],
  copyNote: ", with its mods and settings",
  creating: "Creating profile and installing BepInEx…",
  menu: (p) => [
    { label: "Export as .r2z…", icon: <Upload size={14} />, onClick: () => exportR2z(p) },
    { label: "Publish as a modpack…", icon: <Boxes size={14} />, disabled: !!p.modpack, onClick: () => useAuthor.getState().setPublishing(p.id) },
  ],
  deleteText: () => "Its folder, with its mods and their settings, moves to the deleted-profiles folder.",
  Import: ImportDialog,
  LaunchOptions: LaunchDialog,
};

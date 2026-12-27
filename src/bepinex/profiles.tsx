import { save as saveDialog } from "@tauri-apps/plugin-dialog";
import { Upload } from "lucide-react";
import type { ProfileSummary } from "../api";
import { useShell } from "../shell/store";
import type { ProfilesUi } from "../games/registry";
import type { Bep } from "./store";
import { LaunchDialog } from "./LaunchDialog";
import { ImportDialog } from "./ImportDialog";

const shell = () => useShell.getState();

/** The Profiles page's part for a BepInEx game; `namePlaceholder` suggests a profile name. */
export function bepProfilesUi(b: Bep, namePlaceholder: string): ProfilesUi {
  const { useGame } = b;

  async function exportR2z(p: ProfileSummary) {
    const path = await saveDialog({ title: `Export ${p.name}`, defaultPath: `${p.name}.r2z`, filters: [{ name: "r2modman profile", extensions: ["r2z"] }] });
    if (!path) return;
    const n = await shell().run("Exporting…", () => b.api.exportR2z(p.id, path));
    if (n !== undefined) shell().toast("success", `Exported ${n} packages and the config files to ${path}. Local and Nexus mods are not in it.`);
  }

  return {
    useProfiles: () => ({
      profiles: useGame((s) => s.profiles),
      current: useGame((s) => s.profile?.id ?? null),
      canLaunch: useGame((s) => !!s.env?.exe),
    }),
    active: () => {
      const s = useGame.getState();
      return s.profiles.find((p) => p.id === s.profile?.id) ?? null;
    },
    setProfiles: (list) => useGame.getState().setProfiles(list),
    switchTo: (id) => useGame.getState().switchProfile(id),
    launch: () => useGame.getState().launch(),
    blurb: `Each profile is its own ${b.loader.name} install, with its own mods and mod settings.`,
    unit: "packages",
    namePlaceholder,
    starts: [{ value: "new", label: `Just ${b.loader.name} (downloaded now)` }],
    copyNote: ", with its mods and settings",
    creating: `Creating profile and installing ${b.loader.name}…`,
    menu: (p) => [{ label: "Export as .r2z…", icon: <Upload size={14} />, onClick: () => exportR2z(p) }],
    deleteText: () => "Its folder, with its mods and their settings, moves to the deleted-profiles folder.",
    Import: ({ onClose }) => <ImportDialog b={b} onClose={onClose} />,
    LaunchOptions: ({ profileId, onClose }) => <LaunchDialog b={b} profileId={profileId} onClose={onClose} />,
  };
}

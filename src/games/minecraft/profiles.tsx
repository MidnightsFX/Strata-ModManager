import { Blocks } from "lucide-react";
import type { ProfilesUi } from "../registry";
import type { Options } from "../../pages/Profiles";
import { setupOf, setupText, type MinecraftSetup } from "./api";
import { SetupFields } from "./setup";
import { useMinecraft } from "./store";

function NewSetup({ options, setOptions }: { options: Options; setOptions: (o: Options) => void }) {
  return <SetupFields setup={options.setup as unknown as MinecraftSetup} set={(setup) => setOptions({ ...options, setup: setup as unknown as Options[string] })} />;
}

export const profilesUi: ProfilesUi = {
  useProfiles: () => ({
    profiles: useMinecraft((s) => s.profiles),
    current: useMinecraft((s) => s.profile?.id ?? null),
    canLaunch: useMinecraft((s) => !!s.env?.launcher && !!s.env.minecraftDir),
  }),
  active: () => {
    const s = useMinecraft.getState();
    return s.profiles.find((p) => p.id === s.profile?.id) ?? null;
  },
  setProfiles: (list) => useMinecraft.getState().setProfiles(list),
  switchTo: (id) => useMinecraft.getState().switchProfile(id),
  launch: () => useMinecraft.getState().launch(),
  blurb: "Each profile is its own game folder, with its own Minecraft version, mod loader, mods, packs, worlds and options. Launch adds it to the Minecraft Launcher.",
  unit: "installed",
  namePlaceholder: "e.g. Create 1.21",
  starts: [{ value: "new", label: "Nothing installed yet" }],
  copyNote: ", with its mods, worlds and options",
  creating: "Creating profile…",
  newOptions: { defaults: { setup: { version: "", loader: "fabric", loaderVersion: null } }, Component: NewSetup },
  chips: (p) => <span className="chip">{setupText(setupOf(p))}</span>,
  menu: (p) => [{ label: "Version and loader…", icon: <Blocks size={14} />, onClick: () => useMinecraft.getState().edit(p.id) }],
  deleteText: () => "Its folder, with its mods, worlds and options, moves to the deleted-profiles folder, and its installation leaves the Minecraft Launcher.",
};

import type { ProfilesUi } from "../registry";
import type { Skyrim } from "./store";

export function profilesUi({ useSkyrim }: Skyrim): ProfilesUi {
  return {
    useProfiles: () => ({
      profiles: useSkyrim((s) => s.profiles),
      current: useSkyrim((s) => s.profile?.id ?? null),
      canLaunch: useSkyrim((s) => !!s.env?.exe),
    }),
    active: () => {
      const s = useSkyrim.getState();
      return s.profiles.find((p) => p.id === s.profile?.id) ?? null;
    },
    setProfiles: (list) => useSkyrim.getState().setProfiles(list),
    switchTo: (id) => useSkyrim.getState().switchProfile(id),
    launch: () => useSkyrim.getState().launch(),
    blurb: "Each profile is a set of the installed mods in its own order, with its own plugin load order. The profile in use is the one in the game folder.",
    unit: "mods",
    namePlaceholder: "e.g. Survival playthrough",
    starts: [{ value: "new", label: "No mods, the game's own plugins" }],
    copyNote: ", with its mods and load order",
    creating: "Creating profile…",
    deleteText: () => "It moves to the deleted-profiles folder. Installed mods no other profile uses are deleted.",
  };
}

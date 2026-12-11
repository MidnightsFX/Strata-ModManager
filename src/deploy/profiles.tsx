import type { ProfilesUi } from "../games/registry";
import type { DeployLocation, DeploySettings } from "./api";
import type { Deploy } from "./store";

/** The Profiles page's part, with the game's own words for what a profile holds. */
export function deployProfilesUi<S extends DeploySettings, E extends DeployLocation>(
  { useGame }: Deploy<S, E>,
  text: Pick<ProfilesUi, "blurb" | "namePlaceholder" | "starts" | "copyNote">,
): ProfilesUi {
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
    unit: "mods",
    creating: "Creating profile…",
    deleteText: () => "It moves to the deleted-profiles folder. Installed mods no other profile uses are deleted.",
    ...text,
  };
}

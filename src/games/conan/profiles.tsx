import type { ProfilesUi } from "../registry";
import type { Options } from "../../pages/Profiles";
import { useConan } from "./store";

function Collection({ options, setOptions, start }: { options: Options; setOptions: (o: Options) => void; start: string }) {
  if (start !== "collection") return null;
  return (
    <div>
      <div className="label">Collection</div>
      <input
        className="input"
        style={{ width: "100%" }}
        placeholder="https://steamcommunity.com/sharedfiles/filedetails/?id=…"
        value={String(options.collection ?? "")}
        onChange={(e) => setOptions({ ...options, collection: e.target.value })}
      />
      <div className="field-help">Its items become the profile's mod list, in the collection's order. Subscribe to the ones you do not have yet.</div>
    </div>
  );
}

export const profilesUi: ProfilesUi = {
  useProfiles: () => ({
    profiles: useConan((s) => s.profiles),
    current: useConan((s) => s.profile?.id ?? null),
    canLaunch: useConan((s) => !!s.env?.exe),
  }),
  active: () => {
    const s = useConan.getState();
    return s.profiles.find((p) => p.id === s.profile?.id) ?? null;
  },
  setProfiles: (list) => useConan.getState().setProfiles(list),
  switchTo: (id) => useConan.getState().switchProfile(id),
  launch: () => useConan.getState().launch(),
  blurb: "Each profile is its own mod list and load order, with its own server settings.",
  unit: "mods",
  namePlaceholder: "e.g. Isle of Siptah",
  starts: [
    { value: "game", label: "The mod list the game has now" },
    { value: "empty", label: "No mods" },
    { value: "collection", label: "A Steam Workshop collection" },
  ],
  newOptions: { defaults: { collection: "" }, Component: Collection },
  copyNote: ", with its server settings",
  creating: "Creating profile…",
  deleteText: () => "Its mod list and server settings move to the deleted-profiles folder. Your mods stay installed.",
};

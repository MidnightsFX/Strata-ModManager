import logo from "../../assets/games/valheim.png";
import type { GameUi, ModpacksUi } from "../registry";
import { sourceId } from "../../bepinex/api";
import { bepinexUi } from "../../bepinex";
import { createBep } from "../../bepinex/store";
import { valheimServerUi } from "./server";

const b = createBep({ game: "valheim", name: "Valheim", community: "valheim", exe: "valheim.exe", modpacks: true, joins: true });

const modpacks: ModpacksUi = {
  community: "valheim",
  useContent: () => b.useMods((s) => s.scan),
  elsewhere: "Thunderstore modpacks can be followed from Browse, in the Modpacks category.",
  changed: (id) => b.useGame.getState().reloadProfiles(id),
  addSources: async (sources) => {
    const v = b.useGame.getState();
    const s = v.settings;
    if (!s) return false;
    const taken = [...v.sources.map((x) => x.id), ...s.sources.map((x) => x.id)];
    const added = sources.map((x) => {
      const id = sourceId(x.name, taken);
      taken.push(id);
      return { id, name: x.name, listingUrl: x.listing_url, apiBase: x.api_base };
    });
    return v.saveSettings({ ...s, sources: [...s.sources, ...added] });
  },
};

export const valheim: GameUi = bepinexUi(b, {
  logo,
  about: "BepInEx mods from Thunderstore and Nexus Mods, a separate set for each profile, and its dedicated server.",
  namePlaceholder: "e.g. Ashlands run",
  serverHelp: "Valheim Dedicated Server (in Steam's Tools). Leave empty to let the Server page install a copy of its own.",
  server: valheimServerUi(b),
  modpacks,
});

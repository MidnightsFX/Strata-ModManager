import logo from "../../assets/games/valheim.png";
import type { GameUi } from "../registry";
import { BEPINEX } from "../../bepinex/api";
import { bepinexUi } from "../../bepinex";
import { createBep } from "../../bepinex/store";
import { valheimServerUi } from "./server";

const b = createBep({ game: "valheim", name: "Valheim", community: "valheim", exe: "valheim.exe", loader: BEPINEX, joins: true });

export const valheim: GameUi = bepinexUi(b, {
  logo,
  about: "BepInEx mods from Thunderstore and Nexus Mods, a separate set for each profile, and its dedicated server.",
  namePlaceholder: "e.g. Ashlands run",
  serverHelp: "Valheim Dedicated Server (in Steam's Tools). Leave empty to let the Server page install a copy of its own.",
  server: valheimServerUi(b),
  modpackPackages: true,
});

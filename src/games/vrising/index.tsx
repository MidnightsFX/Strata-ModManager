import logo from "../../assets/games/vrising.png";
import type { GameUi } from "../registry";
import { bepinexUi } from "../../bepinex";
import { createBep } from "../../bepinex/store";
import { BEPINEX } from "../../bepinex/api";
import { vrisingServerUi } from "./server";

const b = createBep({ game: "vrising", name: "V Rising", community: "v-rising", exe: "VRising.exe", loader: BEPINEX });

export const vrising: GameUi = bepinexUi(b, {
  logo,
  about: "BepInEx mods from Thunderstore and Nexus Mods, a separate set for each profile, and a server that runs them.",
  namePlaceholder: "e.g. PvE with friends",
  serverHelp: "V Rising Dedicated Server (in Steam's Tools). Leave empty to use the one in the game's VRising_Server folder.",
  server: vrisingServerUi,
});

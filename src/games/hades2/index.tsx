import logo from "../../assets/games/hades2.png";
import type { GameUi } from "../registry";
import { bepinexUi } from "../../bepinex";
import { createBep } from "../../bepinex/store";
import type { BepLoader } from "../../bepinex/api";

const HELL2MODDING: BepLoader = {
  name: "Hell2Modding",
  packages: ["hell2modding-hell2modding"],
  configDir: "ReturnOfModding/config/",
  files: "d3d12.dll",
  folders: "plugins, plugins_data, config",
};

const b = createBep({ game: "hades2", name: "Hades II", community: "hades-ii", exe: "Hades2.exe", loader: HELL2MODDING });

export const hades2: GameUi = bepinexUi(b, {
  logo,
  about: "Hell2Modding mods from Thunderstore, a separate set for each profile.",
  namePlaceholder: "e.g. New boons",
  modpackPackages: true,
});

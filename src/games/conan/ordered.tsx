import { useMemo } from "react";
import { ChevronsDown, ChevronsUp, CloudDownload, Copy, ExternalLink, Folder, HardDriveDownload, PinOff, RefreshCw, TriangleAlert } from "lucide-react";
import { api, workshopUrl } from "../../api";
import type { ModRow } from "../../bindings/ModRow";
import type { MenuItem } from "../../components/ui";
import type { ListName } from "../../mods/ordered";
import { MissingItems, workshopId, workshopMenu } from "../../mods/workshop";
import { useShell } from "../../shell/store";
import type { OrderedModsUi } from "../registry";
import { IssueActions, ModDetails } from "./details";
import { useConan } from "./store";

const shell = () => useShell.getState();

function SourceIcon({ mod }: { mod: ModRow | undefined }) {
  if (mod?.installedBy === "steam") return <CloudDownload size={14} />;
  if (mod?.installedBy === "strata") return <HardDriveDownload size={14} />;
  return <Folder size={14} />;
}

function useLook() {
  const settings = useConan((s) => s.settings);
  return useMemo(() => {
    const first = new Set(settings?.loadFirst);
    const last = new Set(settings?.loadLast);
    return {
      icon: (m: ModRow | undefined) => <SourceIcon mod={m} />,
      flag: (m: ModRow, list: ListName) => (
        <>
          {first.has(m.key) && (
            <span title="Set to load first" className="faint">
              <ChevronsUp size={13} />
            </span>
          )}
          {last.has(m.key) && (
            <span title="Set to load last" className="faint">
              <ChevronsDown size={13} />
            </span>
          )}
          {list === "inactive" && !m.supportsCurrent && (
            <span title={`Made for Conan Exiles ${m.supportedVersions.join(", ")}`} className="faint">
              <TriangleAlert size={13} />
            </span>
          )}
        </>
      ),
    };
  }, [settings]);
}

function Banners() {
  const s = useConan();
  const gameDiffers = useMemo(() => {
    if (!s.profile || !s.gameList) return false;
    const a = s.gameList;
    const b = s.saved.filter((id) => s.byId.has(id) && !s.byId.get(id)!.problem);
    return a.length !== b.length || a.some((x, i) => x !== b[i]);
  }, [s.profile, s.gameList, s.saved, s.byId]);
  return (
    <>
      {gameDiffers && (
        <div className="banner">
          <span className="grow">The game's mod list differs from this profile. It was changed in the game or by another tool.</span>
          <button className="btn small" onClick={() => s.gameList && s.setActive(s.gameList)}>
            Take the game's list
          </button>
          <button
            className="btn small"
            onClick={async () => {
              if (!s.profile) return;
              await shell().run("Writing mod list…", () => api.switchProfile("conan", s.profile!.id));
              await s.refreshGameList();
            }}
          >
            Write this profile to the game
          </button>
        </div>
      )}
      {s.requiredError && (
        <div className="banner">
          <span className="grow">Could not check which mods require others: {s.requiredError}</span>
          <button className="btn small" disabled={!!shell().busy} onClick={() => s.required()}>
            <RefreshCw size={13} /> Try again
          </button>
        </div>
      )}
      {s.env && s.env.problems.length > 0 && (
        <div className="banner error">
          <span className="grow">{s.env.problems[0]}</span>
          <button className="btn small" onClick={() => shell().setView("settings")}>
            Open settings
          </button>
        </div>
      )}
    </>
  );
}

function menu(ids: string[]): MenuItem[] {
  const st = useConan.getState();
  const items: MenuItem[] = [];
  const m = ids.length === 1 ? st.byId.get(ids[0]) : undefined;
  if (m) {
    const ws = workshopId(m);
    if (ws) items.push({ label: "Open Workshop page", icon: <ExternalLink size={14} />, onClick: () => api.openUrl(workshopUrl(ws)) });
    items.push({ label: "Copy folder name", icon: <Copy size={14} />, onClick: () => navigator.clipboard.writeText(m.package) });
  }
  const s = st.settings;
  if (s && ids.length) {
    const all = (keys: string[]) => ids.every((x) => keys.includes(x));
    items.push({ separator: true });
    if (!all(s.loadFirst)) items.push({ label: "Always load first", icon: <ChevronsUp size={14} />, onClick: () => st.pin(ids, "first") });
    if (!all(s.loadLast)) items.push({ label: "Always load last", icon: <ChevronsDown size={14} />, onClick: () => st.pin(ids, "last") });
    if (ids.some((x) => s.loadFirst.includes(x) || s.loadLast.includes(x)))
      items.push({ label: "No load order rule", icon: <PinOff size={14} />, onClick: () => st.pin(ids, null) });
  }
  return [...items, ...workshopMenu(st, ids)];
}

function IssuesBar() {
  return <MissingItems store={useConan} title="Subscribe through Steam and wait for the downloads" />;
}

export const orderedUi: OrderedModsUi = {
  store: useConan,
  filters: [
    { value: "workshop", label: "Steam Workshop", test: (m) => m?.installedBy === "steam" },
    { value: "local", label: "Mods folder & SteamCMD", test: (m) => m?.installedBy === "user" || m?.installedBy === "strata" },
    { value: "edition", label: "Made for the other edition", test: (m) => !!m && !m.supportsCurrent },
  ],
  searchText: (m) => `${workshopId(m) ?? ""} ${m.package}`,
  save: () => useConan.getState().save(),
  rescan: (quiet) => useConan.getState().rescan(quiet),
  sort: { title: "Move the mods set to load first or last to the ends of the list", methods: [] },
  useLook,
  Banners,
  Details: ModDetails,
  menu,
  IssuesBar,
  IssueActions,
};

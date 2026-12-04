import { useMemo } from "react";
import { create } from "zustand";
import { Bell, BellOff, Clock, Copy, ExternalLink, ListOrdered, Trash2 } from "lucide-react";
import { workshopUrl, api } from "../../api";
import type { MenuItem } from "../../components/ui";
import type { ListName } from "../../mods/ordered";
import type { OrderedModsUi } from "../registry";
import { useShell } from "../../shell/store";
import { isOfficial, rw, sourceOf, workshopId, type ModRow } from "./api";
import { useRimWorld, versionWarned } from "./store";
import { confirmUnsubscribe, IssueActions, ModDetails, SourceIcon } from "./ModDetails";
import { RulesDialog } from "./RulesDialog";

const shell = () => useShell.getState();

/** The mod whose load order rules are being edited. */
const useRulesFor = create<{ mod: ModRow | null }>(() => ({ mod: null }));

export function RulesHost() {
  const mod = useRulesFor((s) => s.mod);
  return mod && <RulesDialog mod={mod} onClose={() => useRulesFor.setState({ mod: null })} />;
}

function useLook() {
  const settings = useRimWorld((s) => s.settings);
  const env = useRimWorld((s) => s.env);
  return useMemo(
    () => ({
      icon: (m: ModRow | undefined) => <SourceIcon source={m && sourceOf(m)} />,
      flag: (m: ModRow, list: ListName) =>
        list === "inactive" &&
        versionWarned({ settings, env }, m) && (
          <span title={`Made for ${m.supportedVersions.join(", ") || "unknown versions"}`} className="faint">
            <Clock size={13} />
          </span>
        ),
    }),
    [settings, env],
  );
}

function Banners() {
  const s = useRimWorld();
  const gameDiffers = useMemo(() => {
    if (!s.profile || s.profile.isolated || !s.gameList) return false;
    const usable = (ids: string[]) => ids.filter((id) => s.byId.has(id) && !s.byId.get(id)!.problem);
    const a = usable(s.gameList);
    const b = usable(s.saved);
    return a.length !== b.length || a.some((x, i) => x !== b[i]);
  }, [s.profile, s.gameList, s.saved, s.byId]);
  return (
    <>
      {gameDiffers && (
        <div className="banner">
          <span className="grow">RimWorld's mod list differs from this profile. It was changed in the game or by another tool.</span>
          <button className="btn small" onClick={() => s.gameList && s.setActive(s.gameList)}>
            Take the game's list
          </button>
          <button
            className="btn small"
            onClick={async () => {
              if (!s.profile) return;
              await shell().run("Writing mod list…", () => rw.applyProfile(s.profile!.id));
              await s.refreshGameList();
            }}
          >
            Write this profile to the game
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
  const st = useRimWorld.getState();
  const items: MenuItem[] = [];
  const m = ids.length === 1 ? st.byId.get(ids[0]) : undefined;
  if (m) {
    items.push({ label: "Your load order rules…", icon: <ListOrdered size={14} />, onClick: () => useRulesFor.setState({ mod: m }) });
    if (workshopId(m)) items.push({ label: "Open Workshop page", icon: <ExternalLink size={14} />, onClick: () => api.openUrl(workshopUrl(workshopId(m)!)) });
    items.push({ label: "Copy package id", icon: <Copy size={14} />, onClick: () => navigator.clipboard.writeText(m.package) });
  }
  const notMarked = ids.map((x) => st.byId.get(x)).filter((x): x is ModRow => !!x && !x.supportsCurrent && !isOfficial(x));
  if (notMarked.length) {
    const warned = notMarked.filter((x) => versionWarned(st, x));
    items.push(
      { separator: true },
      warned.length
        ? {
            label: warned.length === 1 ? "Dismiss the version warning" : `Dismiss ${warned.length} version warnings`,
            icon: <BellOff size={14} />,
            onClick: () => st.dismissVersionWarning(warned.map((x) => x.key), true),
          }
        : {
            label: notMarked.length === 1 ? "Warn about the game version again" : `Warn about ${notMarked.length} mods' game version again`,
            icon: <Bell size={14} />,
            onClick: () => st.dismissVersionWarning(notMarked.map((x) => x.key), false),
          },
    );
  }
  const workshop = ids.filter((x) => st.byId.get(x)?.installedBy === "steam");
  if (workshop.length) {
    items.push(
      { separator: true },
      {
        label: workshop.length === 1 ? "Unsubscribe…" : `Unsubscribe from ${workshop.length} mods…`,
        icon: <Trash2 size={14} />,
        danger: true,
        disabled: !!shell().busy,
        onClick: () => confirmUnsubscribe(workshop),
      },
    );
  }
  return items;
}

/** Fetches the Workshop items the list misses: subscribing, or with SteamCMD without. */
function IssuesBar() {
  const s = useRimWorld();
  const busy = useShell((x) => x.busy);
  const missing = [
    ...new Set(
      s.issues
        .filter((i) => i.kind === "notInstalled" || i.kind === "missingDependency")
        .map(workshopId)
        .filter((ws): ws is string => !!ws),
    ),
  ];
  if (!missing.length) return null;

  const download = async () => {
    const r = await shell().run(`Downloading ${missing.length} mods with SteamCMD…`, () => rw.steamcmdDownload(missing));
    if (!r) return;
    const failed = r.filter((o) => !o.ok);
    shell().toast(failed.length ? "error" : "success", `Downloaded ${r.length - failed.length} of ${r.length}.${failed.length ? ` Failed: ${failed.map((f) => f.id).join(", ")}` : ""}`);
    await s.rescan();
  };

  return (
    <>
      <button
        className="btn small primary"
        title="Subscribe through Steam, wait for the downloads, then activate and sort"
        disabled={!!busy}
        onClick={async () => {
          const r = await s.subscribe(missing, { activate: true });
          if (r?.some((o) => o.ok)) await s.sort();
        }}
      >
        Subscribe to {missing.length} missing
      </button>
      {s.steamcmd?.installed && (
        <button className="btn small" title="Download the missing mods with SteamCMD, without subscribing" disabled={!!busy} onClick={download}>
          SteamCMD
        </button>
      )}
    </>
  );
}

export const orderedUi: OrderedModsUi = {
  store: useRimWorld,
  filters: [
    { value: "workshop", label: "Steam Workshop", test: (m) => m?.installedBy === "steam" },
    { value: "local", label: "Local & SteamCMD", test: (m) => m?.installedBy === "user" || m?.installedBy === "strata" },
    { value: "official", label: "Game & expansions", test: (m) => !!m && isOfficial(m) },
    { value: "outdated", label: "Not marked for this version", test: (m) => !!m && !m.supportsCurrent },
  ],
  searchText: (m) => workshopId(m) ?? "",
  save: () => useRimWorld.getState().save(),
  rescan: (quiet) => useRimWorld.getState().rescan(quiet),
  sort: {
    title: "Sort by dependencies and load order rules",
    methods: [
      { value: "alphabetical", label: "Alphabetical within the rules" },
      { value: "keepOrder", label: "Keep my order, fix only what's needed" },
    ],
  },
  useLook,
  Banners,
  Details: ModDetails,
  menu,
  IssuesBar,
  IssueActions,
};

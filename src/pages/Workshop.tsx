import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { Toolbar } from "../components/Toolbar";
import { listen } from "@tauri-apps/api/event";
import { ArrowLeft, ArrowRight, ArrowUpCircle, Check, Download, ExternalLink, HardDriveDownload, Home, Loader2, Plus, RefreshCw, Search, Trash2 } from "lucide-react";
import { api, errorText, type WorkshopItem } from "../api";
import { formatDate } from "../format";
import { gameUi, type BrowseTab, type WorkshopUi } from "../games/registry";
import { confirmUnsubscribe, workshopId } from "../mods/workshop";
import { useShell } from "../shell/store";

const shell = () => useShell.getState();

const homeUrl = (app: number) => `https://steamcommunity.com/app/${app}/workshop/`;
const searchUrl = (app: number, q: string) =>
  `https://steamcommunity.com/workshop/browse/?appid=${app}&searchtext=${encodeURIComponent(q)}&browsesort=textsearch&section=readytouseitems`;

/** The Workshop part of the game shown, and its Steam app. */
function useWorkshop(): { ui: WorkshopUi; app: number } {
  const game = useShell((s) => s.game);
  const app = useShell((s) => s.games.find((g) => g.id === s.game)?.workshop);
  return { ui: gameUi(game).workshop!, app: app ?? 0 };
}

function itemIdFrom(url: string): string | null {
  const m = /sharedfiles\/filedetails\/?\?(?:.*&)?id=(\d+)/.exec(url) ?? /workshop\/filedetails\/?\?(?:.*&)?id=(\d+)/.exec(url);
  return m ? m[1] : null;
}

/** The Browse page's Steam Workshop tab: the Workshop site, with a bar for the mod shown. */
export const WORKSHOP_TAB: BrowseTab = {
  id: "workshop",
  label: "Steam Workshop",
  source: "workshop",
  Panel: () => (
    <>
      <Toolbar>
        <SiteControls />
      </Toolbar>
      <WorkshopSite />
    </>
  ),
};

// The site's location, shared by the toolbar's "open in browser" and the site itself. It starts
// at the game's Workshop home when the tab is first shown for a game.
let currentUrl = "";
let currentApp = 0;

function SiteControls() {
  const { app } = useWorkshop();
  const [q, setQ] = useState("");
  const go = (url: string) => api.workshopNavigate(url).catch(() => {});
  return (
    <>
      <button className="btn ghost icon" title="Back" onClick={() => api.workshopHistory("back").catch(() => {})}>
        <ArrowLeft size={16} />
      </button>
      <button className="btn ghost icon" title="Forward" onClick={() => api.workshopHistory("forward").catch(() => {})}>
        <ArrowRight size={16} />
      </button>
      <button className="btn ghost icon" title="Reload" onClick={() => api.workshopHistory("reload").catch(() => {})}>
        <RefreshCw size={15} />
      </button>
      <button className="btn ghost icon" title="Workshop home" onClick={() => go(homeUrl(app))}>
        <Home size={15} />
      </button>
      <div className="search">
        <Search size={14} />
        <input
          className="input"
          placeholder="Search the Workshop"
          value={q}
          onChange={(e) => setQ(e.target.value)}
          onKeyDown={(e) => e.key === "Enter" && q.trim() && go(searchUrl(app, q.trim()))}
        />
      </div>
      <span className="grow" />
      <button className="btn ghost" title="Open this page in your browser" onClick={() => api.openUrl(currentUrl)}>
        <ExternalLink size={14} /> Browser
      </button>
    </>
  );
}

function WorkshopSite() {
  const game = useShell((s) => s.game);
  const { app } = useWorkshop();
  if (currentApp !== app) {
    currentApp = app;
    currentUrl = homeUrl(app);
  }
  const host = useRef<HTMLDivElement>(null);
  const modals = useShell((s) => s.modals);
  const [url, setUrl] = useState(currentUrl);
  const [loading, setLoading] = useState(true);
  const [failed, setFailed] = useState<string | null>(null);

  useEffect(() => {
    const unlisten = listen<{ url: string; loading: boolean }>("workshop-nav", (e) => {
      currentUrl = e.payload.url;
      setUrl(e.payload.url);
      setLoading(e.payload.loading);
    });
    return () => {
      unlisten.then((f) => f());
    };
  }, []);

  // The site is a native webview laid over this element; keep it lined up, and hide it while
  // a dialog is open since nothing in the page can draw on top of it.
  useLayoutEffect(() => {
    const el = host.current;
    if (!el) return;
    if (modals > 0) {
      api.workshopHide().catch(() => {});
      return;
    }
    const place = () => {
      const r = el.getBoundingClientRect();
      api.workshopShow(game, r.left, r.top, r.width, r.height, currentUrl).then(
        () => setFailed(null),
        (e) => setFailed(errorText(e)),
      );
    };
    place();
    const ro = new ResizeObserver(place);
    ro.observe(el);
    window.addEventListener("resize", place);
    return () => {
      ro.disconnect();
      window.removeEventListener("resize", place);
      api.workshopHide().catch(() => {});
    };
  }, [modals, game]);

  const itemId = itemIdFrom(url);
  return (
    <>
      {itemId && <ItemBar id={itemId} />}
      <div className="web-host" ref={host}>
        {failed ? (
          <span>The Workshop could not be shown: {failed}</span>
        ) : loading ? (
          <span className="row">
            <Loader2 size={16} className="spin" /> Loading the Steam Workshop…
          </span>
        ) : null}
      </div>
    </>
  );
}

function ItemBar({ id }: { id: string }) {
  const { ui } = useWorkshop();
  const s = ui.store();
  const busy = useShell((x) => x.busy);
  const [item, setItem] = useState<WorkshopItem | null>(null);
  useEffect(() => {
    setItem(null);
    api.workshopDetails([id]).then((r) => setItem(r[0] ?? null), () => setItem(null));
  }, [id]);

  const installed = s.mods.find((m) => workshopId(m) === id && !m.problem);
  const active = installed ? s.active.includes(installed.key) : s.active.some((k) => ui.entryItem(s.entryInfo.get(k) ?? { id: k }) === id);
  const update = !!installed && s.workshopUpdates.includes(installed.key);
  const names = item?.title ? { [id]: item.title } : undefined;

  const addToProfile = () => {
    if (!installed) return;
    s.activate([installed.key]);
    shell().toast("success", `${installed.name} is now active.${ui.activated ? ` ${ui.activated}` : ""}`);
  };

  return (
    <div className="item-bar">
      {item?.previewUrl && <img src={item.previewUrl} alt="" />}
      <div className="grow">
        <div className="ellipsis" style={{ fontWeight: 600 }}>
          {item?.title ?? `Workshop item ${id}`}
        </div>
        <div className="faint" style={{ fontSize: 12 }}>
          {installed ? (
            <span style={{ color: "var(--success)" }}>
              Installed{installed.installedBy === "strata" ? " with SteamCMD" : ""} · {active ? "active in this profile" : "not active"}
            </span>
          ) : (
            "Not installed"
          )}
          {item?.subscriptions ? ` · ${item.subscriptions.toLocaleString()} subscribers` : ""}
          {item?.timeUpdated ? ` · updated ${formatDate(item.timeUpdated)}` : ""}
        </div>
      </div>
      {/* Menus would open behind the native webview below, so these stay plain buttons. */}
      <button
        className="btn ghost icon"
        onClick={() => api.openInSteam(id).catch((e) => shell().toast("error", errorText(e)))}
        title="Open this page in the Steam client"
      >
        <ExternalLink size={14} />
      </button>
      {!installed && s.steamcmd?.installed && (
        <button className="btn" onClick={() => s.download([id])} disabled={!!busy} title="Download with SteamCMD, without subscribing">
          <HardDriveDownload size={14} /> SteamCMD
        </button>
      )}
      {!installed && (
        <>
          <button className="btn" disabled={!!busy} onClick={() => s.subscribe([id], { names })} title="Subscribe through Steam and wait for the download">
            <Download size={14} /> Subscribe
          </button>
          <button
            className="btn primary"
            disabled={!!busy}
            onClick={() => s.subscribe([id], { names, activate: true })}
            title="Subscribe, wait for the download, then switch it on in this profile"
          >
            <Plus size={14} /> Subscribe & activate
          </button>
        </>
      )}
      {installed && update && (
        <button className="btn" disabled={!!busy} onClick={() => s.updateWorkshop([installed.key])} title="Download the newer version">
          <ArrowUpCircle size={14} /> Update
        </button>
      )}
      {installed?.installedBy === "steam" && (
        <button className="btn ghost danger" disabled={!!busy} onClick={() => confirmUnsubscribe(s, [installed.key])}>
          <Trash2 size={14} /> Unsubscribe
        </button>
      )}
      {installed && (
        <button className={`btn${active ? "" : " primary"}`} disabled={active} onClick={addToProfile}>
          {active ? <Check size={14} /> : <Plus size={14} />} {active ? "In profile" : "Activate"}
        </button>
      )}
    </div>
  );
}

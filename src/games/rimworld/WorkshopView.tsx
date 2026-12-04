import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import {
  ArrowLeft,
  ArrowRight,
  Check,
  Download,
  ExternalLink,
  HardDriveDownload,
  Home,
  Loader2,
  Plus,
  RefreshCw,
  Search,
  Trash2,
} from "lucide-react";
import { api, errorText, workshopUrl, type WorkshopItem } from "../../api";
import { rw, workshopId } from "./api";
import { formatBytes, formatDate } from "../../format";
import { useRimWorld } from "./store";
import { confirmUnsubscribe } from "./ModDetails";
import { useShell } from "../../shell/store";

const shell = () => useShell.getState();

const HOME = "https://steamcommunity.com/app/294100/workshop/";
const searchUrl = (q: string) =>
  `https://steamcommunity.com/workshop/browse/?appid=294100&searchtext=${encodeURIComponent(q)}&browsesort=textsearch&section=readytouseitems`;

function itemIdFrom(url: string): string | null {
  const m = /sharedfiles\/filedetails\/?\?(?:.*&)?id=(\d+)/.exec(url) ?? /workshop\/filedetails\/?\?(?:.*&)?id=(\d+)/.exec(url);
  return m ? m[1] : null;
}

export function WorkshopView() {
  const [tab, setTab] = useState<"browse" | "downloaded">("browse");
  return (
    <>
      <div className="toolbar">
        <h1>Workshop</h1>
        <div className="tabs">
          <button className={`tab${tab === "browse" ? " active" : ""}`} onClick={() => setTab("browse")}>
            Browse
          </button>
          <button className={`tab${tab === "downloaded" ? " active" : ""}`} onClick={() => setTab("downloaded")}>
            Downloaded
          </button>
        </div>
        {tab === "browse" && <BrowseControls />}
      </div>
      {tab === "browse" ? <Browse /> : <Downloaded />}
    </>
  );
}

// The page's location, shared by the toolbar's "open in browser" and the browser area.
let currentUrl = HOME;

function BrowseControls() {
  const [q, setQ] = useState("");
  const go = (url: string) => api.workshopNavigate(url).catch(() => {});
  return (
    <>
      <span className="sep" />
      <button className="btn ghost icon" title="Back" onClick={() => api.workshopHistory("back").catch(() => {})}>
        <ArrowLeft size={16} />
      </button>
      <button className="btn ghost icon" title="Forward" onClick={() => api.workshopHistory("forward").catch(() => {})}>
        <ArrowRight size={16} />
      </button>
      <button className="btn ghost icon" title="Reload" onClick={() => api.workshopHistory("reload").catch(() => {})}>
        <RefreshCw size={15} />
      </button>
      <button className="btn ghost icon" title="Workshop home" onClick={() => go(HOME)}>
        <Home size={15} />
      </button>
      <div className="search">
        <Search size={14} />
        <input
          className="input"
          placeholder="Search the Workshop"
          value={q}
          onChange={(e) => setQ(e.target.value)}
          onKeyDown={(e) => e.key === "Enter" && q.trim() && go(searchUrl(q.trim()))}
        />
      </div>
      <span className="grow" />
      <button className="btn ghost" title="Open this page in your browser" onClick={() => api.openUrl(currentUrl)}>
        <ExternalLink size={14} /> Browser
      </button>
    </>
  );
}

function Browse() {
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
      rw.workshopShow(r.left, r.top, r.width, r.height, currentUrl).then(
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
  }, [modals]);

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
  const s = useRimWorld();
  const busy = useShell((x) => x.busy);
  const [item, setItem] = useState<WorkshopItem | null>(null);
  const [downloading, setDownloading] = useState(false);
  useEffect(() => {
    setItem(null);
    api.workshopDetails([id]).then((r) => setItem(r[0] ?? null), () => setItem(null));
  }, [id]);

  const installed = s.mods.find((m) => workshopId(m) === id && !m.problem);
  const placeholder = `steam:${id}`;
  const active = installed ? s.active.includes(installed.key) : s.active.includes(placeholder);
  const names = item?.title ? { [id]: item.title } : undefined;

  const download = async () => {
    setDownloading(true);
    try {
      const r = await rw.steamcmdDownload([id]);
      const failed = r.filter((o) => !o.ok);
      if (failed.length) shell().toast("error", failed.map((f) => `${f.id}: ${f.message}`).join("\n"));
      else {
        shell().toast("success", `Downloaded ${item?.title ?? id}.`);
        await s.rescan();
      }
    } catch (e) {
      shell().toast("error", errorText(e));
    } finally {
      setDownloading(false);
    }
  };

  const addToProfile = () => {
    if (!installed) return;
    s.activate([installed.key]);
    shell().toast("success", `${installed.name} is now active. Auto-sort puts it in place.`);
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
        <button className="btn" onClick={download} disabled={downloading || !!busy} title="Download with SteamCMD, without subscribing">
          {downloading ? <Loader2 size={14} className="spin" /> : <HardDriveDownload size={14} />} SteamCMD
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
      {installed?.installedBy === "steam" && (
        <button className="btn ghost danger" disabled={!!busy} onClick={() => confirmUnsubscribe([installed.key])}>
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

type SortKey = "name" | "author" | "updated" | "size" | "status";

function Downloaded() {
  const s = useRimWorld();
  const busy = useShell((x) => x.busy);
  const [details, setDetails] = useState<Map<string, WorkshopItem>>(new Map());
  const [checking, setChecking] = useState(false);
  const [sort, setSort] = useState<{ key: SortKey; desc: boolean }>({ key: "name", desc: false });
  const [q, setQ] = useState("");
  const activeSet = useMemo(() => new Set(s.active), [s.active]);
  const mods = useMemo(() => s.mods.filter((m) => workshopId(m) && (m.installedBy === "steam" || m.installedBy === "strata")), [s.mods]);

  const check = async (refresh: boolean) => {
    setChecking(true);
    try {
      const items = await api.workshopDetails(mods.map((m) => workshopId(m)!), refresh);
      setDetails(new Map(items.map((i) => [i.id, i])));
    } catch (e) {
      shell().toast("error", errorText(e));
    } finally {
      setChecking(false);
    }
  };
  useEffect(() => {
    check(false);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [mods.length]);

  const status = (wsId: string, local?: number | null) => {
    const d = details.get(wsId);
    if (!d) return { rank: 0, text: "" };
    if (!d.found) return { rank: 3, text: "Removed from Workshop" };
    if (d.timeUpdated && local && d.timeUpdated > local + 60) return { rank: 2, text: "Update available" };
    return { rank: 1, text: "Up to date" };
  };

  const rows = useMemo(() => {
    const ql = q.trim().toLowerCase();
    const list = mods.filter((m) => !ql || `${m.name} ${m.authors.join(" ")} ${workshopId(m)}`.toLowerCase().includes(ql));
    const val = (m: (typeof list)[number]): string | number => {
      switch (sort.key) {
        case "author":
          return m.authors.join(", ").toLowerCase();
        case "updated":
          return m.updated ?? 0;
        case "size":
          return m.size ?? 0;
        case "status":
          return status(workshopId(m)!, m.updated).rank;
        default:
          return m.name.toLowerCase();
      }
    };
    list.sort((a, b) => {
      const x = val(a);
      const y = val(b);
      const c = x < y ? -1 : x > y ? 1 : 0;
      return sort.desc ? -c : c;
    });
    return list;
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [mods, q, sort, details]);

  const outdated = mods.filter((m) => status(workshopId(m)!, m.updated).rank === 2);
  const updates = outdated.length;
  // Only subscriptions can be updated through Steam; SteamCMD downloads are refreshed with SteamCMD.
  const updatable = outdated.filter((m) => m.installedBy === "steam").map((m) => workshopId(m)!);
  const th = (key: SortKey, label: string) => (
    <th onClick={() => setSort({ key, desc: sort.key === key ? !sort.desc : key === "updated" || key === "size" })}>
      {label} {sort.key === key ? (sort.desc ? "↓" : "↑") : ""}
    </th>
  );

  return (
    <div className="page" style={{ padding: 0 }}>
      <div className="row" style={{ padding: "12px 16px" }}>
        <div className="search">
          <Search size={14} />
          <input className="input" placeholder="Filter" value={q} onChange={(e) => setQ(e.target.value)} />
        </div>
        <span className="dim">
          {mods.length} downloaded{updates ? ` · ${updates} with updates waiting in Steam` : ""}
        </span>
        <span className="grow" />
        {updatable.length > 0 && (
          <button className="btn primary" disabled={!!busy} onClick={() => s.updateItems(updatable)} title="Ask Steam to download the new versions now">
            <Download size={14} /> Update {updatable.length === 1 ? "1 mod" : `all ${updatable.length}`}
          </button>
        )}
        <button className="btn" onClick={() => check(true)} disabled={checking}>
          {checking ? <Loader2 size={14} className="spin" /> : <RefreshCw size={14} />} Check for updates
        </button>
      </div>
      <table className="table">
        <thead>
          <tr>
            {th("name", "Name")}
            {th("author", "Author")}
            {th("updated", "Downloaded version")}
            {th("size", "Size")}
            {th("status", "Workshop")}
            <th>Profile</th>
            <th />
          </tr>
        </thead>
        <tbody>
          {rows.map((m) => {
            const st = status(workshopId(m)!, m.updated);
            return (
              <tr key={m.key}>
                <td className="name-cell" title={m.name}>
                  <a onClick={() => useShell.getState().setView("mods")} onMouseDown={() => s.setSelection(activeSet.has(m.key) ? "active" : "inactive", [m.key])}>
                    {m.name}
                  </a>
                </td>
                <td className="dim">{m.authors.join(", ")}</td>
                <td className="dim">{formatDate(m.updated)}</td>
                <td className="dim">{formatBytes(m.size)}</td>
                <td style={{ color: st.rank === 2 ? "var(--warning)" : st.rank === 3 ? "var(--error)" : "var(--text-faint)" }}>{st.text}</td>
                <td>{activeSet.has(m.key) ? <span className="chip accent">Active</span> : <span className="faint">—</span>}</td>
                <td>
                  <span className="row" style={{ gap: 2 }}>
                    {st.rank === 2 && m.installedBy === "steam" && (
                      <button className="btn small" disabled={!!busy} onClick={() => s.updateItems([workshopId(m)!])}>
                        Update
                      </button>
                    )}
                    <button className="btn ghost small" onClick={() => api.openUrl(workshopUrl(workshopId(m)!))} title="Workshop page">
                      <ExternalLink size={13} />
                    </button>
                    {m.installedBy === "steam" && (
                      <button className="btn ghost small" disabled={!!busy} onClick={() => confirmUnsubscribe([m.key])} title="Unsubscribe">
                        <Trash2 size={13} />
                      </button>
                    )}
                  </span>
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </div>
  );
}

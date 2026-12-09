import { useEffect, useRef, useState, type ComponentType } from "react";
import { Toolbar } from "../components/Toolbar";
import { create } from "zustand";
import { Check, Download, ExternalLink, Heart, Loader2, Search } from "lucide-react";
import { api, errorText, type GameId, type Scan, type SourceMod } from "../api";
import { formatBytes, formatCount, formatDate, timeAgo } from "../format";
import { useShell } from "../shell/store";
import { Html, InstalledChip, ModIcon } from "../components/parts";
import { SplitPanes } from "../components/ui";
import { useAppearance } from "../appearance";

export interface NexusMod {
  modId: number;
  name: string;
  summary: string;
  author: string;
  version: string;
  endorsements: number;
  downloads: number;
  pictureUrl?: string | null;
  thumbnailUrl?: string | null;
  updatedAt?: string | null;
  createdAt?: string | null;
  adultContent: boolean;
  modCategory?: { name: string } | null;
}

export interface NexusPage {
  total: number;
  mods: NexusMod[];
}

/** The installed mod that came from this Nexus mod, if one did. */
export function installedNexus(scan: Scan | null, modId: number) {
  return scan?.mods.find((m) => m.fetch?.source === "nexus" && m.fetch.id === String(modId));
}

export interface NexusBrowseOptions {
  game: GameId;
  search: (text: string, sort: string, offset: number, adult: boolean) => Promise<NexusPage>;
  /** Whether mods marked adult are shown. */
  adult: () => boolean;
  useScan: () => Scan | null;
  install: (modId: number, fileId: number) => void;
}

const SORTS: [string, string][] = [
  ["endorsements", "Most endorsed"],
  ["downloads", "Most downloaded"],
  ["updatedAt", "Recently updated"],
  ["createdAt", "Newest"],
  ["name", "Name"],
];

interface NexusBrowseState {
  text: string;
  sort: string;
  mods: NexusMod[];
  total: number;
  loading: boolean;
  error: string | null;
  selected: number | null;
}

/**
 * A Nexus Mods tab of the Browse page, with its own search. Searching needs no API key;
 * downloading does. `show` selects a mod in it, as when another page sends the user to one.
 */
export function nexusBrowse(o: NexusBrowseOptions): { Panel: ComponentType<{ tab: string }>; show: (modId: number) => void } {
  const useNexus = create<NexusBrowseState>(() => ({ text: "", sort: "endorsements", mods: [], total: 0, loading: false, error: null, selected: null }));
  let seq = 0;

  async function load(append: boolean) {
    const s = useNexus.getState();
    const mine = append ? seq : ++seq;
    useNexus.setState({ loading: true });
    try {
      const page = await o.search(s.text, s.sort, append ? s.mods.length : 0, o.adult());
      if (mine !== seq) return;
      useNexus.setState({ mods: append ? [...useNexus.getState().mods, ...page.mods] : page.mods, total: page.total, loading: false, error: null });
    } catch (e) {
      if (mine === seq) useNexus.setState({ loading: false, error: errorText(e) });
    }
  }

  function Panel() {
    const n = useNexus();
    const scan = o.useScan();
    const scale = useAppearance((a) => a.browseScale);
    const [text, setText] = useState(n.text);
    const listRef = useRef<HTMLDivElement>(null);

    useEffect(() => {
      const t = window.setTimeout(() => {
        if (text !== useNexus.getState().text || !useNexus.getState().mods.length) {
          useNexus.setState({ text });
          load(false);
        }
      }, 300);
      return () => window.clearTimeout(t);
    }, [text]);

    const onScroll = () => {
      const el = listRef.current;
      if (el && !n.loading && n.mods.length < n.total && el.scrollTop + el.clientHeight > el.scrollHeight - 300) load(true);
    };

    return (
      <>
        <Toolbar>
          <div className="search">
            <Search size={14} />
            <input id="page-search" className="input" placeholder="Search Nexus Mods…" value={text} onChange={(e) => setText(e.target.value)} />
          </div>
          <select
            className="select"
            value={n.sort}
            onChange={(e) => {
              useNexus.setState({ sort: e.target.value });
              load(false);
            }}
          >
            {SORTS.map(([k, l]) => (
              <option key={k} value={k}>
                {l}
              </option>
            ))}
          </select>
          <span className="grow" />
          <span className="faint" style={{ fontSize: 12 }}>
            Searching Nexus Mods live
          </span>
        </Toolbar>
        <SplitPanes
          id="browse-list"
          className="split-body"
          initial={480}
          side={
            n.selected !== null && (
              <div className="pane details">
                <Details key={n.selected} modId={n.selected} />
              </div>
            )
          }
        >
          <div className="pane">
            <div className="pane-head">
              {n.total.toLocaleString()} mods
              {n.loading && <Loader2 size={13} className="spin faint" />}
            </div>
            <div className="list" ref={listRef} onScroll={onScroll}>
              {n.error && <div className="list-empty sev-warning">{n.error}</div>}
              {!n.error && !n.loading && n.mods.length === 0 && <div className="list-empty">No mods match.</div>}
              {n.mods.map((m) => {
                const have = installedNexus(scan, m.modId);
                return (
                  <div
                    key={m.modId}
                    className={`browse-row static${n.selected === m.modId ? " selected" : ""}`}
                    style={{ zoom: scale }}
                    onClick={() => useNexus.setState({ selected: n.selected === m.modId ? null : m.modId })}
                  >
                    <ModIcon src={m.thumbnailUrl} name={m.name} size={44} />
                    <div className="entry-text">
                      <div className="entry-title">
                        <span className="ellipsis">{m.name}</span>
                        <span className="faint">by {m.author}</span>
                        {have && <InstalledChip version={have.version} update={have.latest} />}
                      </div>
                      <div className="entry-sub ellipsis faint">{m.summary}</div>
                      <div className="entry-meta">
                        <span title="Endorsements">
                          <Heart size={11} /> {formatCount(m.endorsements)}
                        </span>
                        <span title="Downloads">
                          <Download size={11} /> {formatCount(m.downloads)}
                        </span>
                        {m.updatedAt && <span>{timeAgo(Date.parse(m.updatedAt) / 1000)}</span>}
                        {m.modCategory && <span className="chip tiny">{m.modCategory.name}</span>}
                      </div>
                    </div>
                  </div>
                );
              })}
            </div>
          </div>
        </SplitPanes>
      </>
    );
  }

  function Details({ modId }: { modId: number }) {
    const scan = o.useScan();
    const shell = useShell();
    const [d, setD] = useState<SourceMod | null>(null);
    const [error, setError] = useState<string | null>(null);
    const [hasKey, setHasKey] = useState<boolean | null>(null);
    useEffect(() => {
      api
        .sourceDetails(o.game, { source: "nexus", id: String(modId) })
        .then((x) => (x ? setD(x) : setError("Nexus Mods has no such mod.")))
        .catch((e) => setError(errorText(e)));
      api
        .nexusStatus(false)
        .then((s) => setHasKey(s.hasKey))
        .catch(() => setHasKey(false));
    }, [modId]);

    if (error) return <div className="details-empty sev-warning">{error}</div>;
    if (!d) return <div className="details-empty">Loading…</div>;
    const have = installedNexus(scan, modId);

    const install = (fileId: number) => {
      if (!hasKey) {
        shell.toast("info", "Add your Nexus Mods API key in Settings first; Nexus Mods needs it for every download.");
        useShell.getState().setView("settings");
        return;
      }
      o.install(modId, fileId);
    };

    return (
      <div className="details-body">
        {d.icon && <img className="nexus-picture" src={d.icon} alt="" />}
        <div>
          <h2>{d.name}</h2>
          <div className="dim">by {d.authors.join(", ")}</div>
          <div className="chips" style={{ marginTop: 6 }}>
            {d.categories.map((c) => (
              <span key={c} className="chip">
                {c}
              </span>
            ))}
            {d.version && <span className="chip">{d.version}</span>}
            {have && <span className="chip good">Installed {have.version}</span>}
          </div>
        </div>
        <div className="actions">
          <button className="btn ghost" onClick={() => api.openUrl(d.page!)}>
            <ExternalLink size={14} /> Open on Nexus Mods
          </button>
        </div>
        <div className="description">{d.summary}</div>
        <div>
          <div className="section-title">Files</div>
          {d.versions.length === 0 && <div className="faint">No files.</div>}
          {d.versions.slice(0, 12).map((f) => (
            <div key={f.id} className="nexus-file">
              <div className="grow" style={{ minWidth: 0 }}>
                <div className="row" style={{ gap: 6 }}>
                  <b className="ellipsis">{f.name}</b>
                  <span className="faint mono">{f.version}</span>
                  {f.kind && <span className="chip tiny">{f.kind.replace(/_/g, " ").toLowerCase()}</span>}
                </div>
                <div className="faint" style={{ fontSize: 11.5 }}>
                  {[formatDate(f.date), formatBytes(f.size ?? 0)].filter(Boolean).join(" · ")}
                </div>
              </div>
              {have?.fetch?.version === f.id ? (
                <span className="chip good">
                  <Check size={11} /> Installed
                </span>
              ) : (
                <button className="btn small" onClick={() => install(Number(f.id))} title="Premium members download directly; others are sent to the site's Mod Manager Download button">
                  <Download size={13} /> Install
                </button>
              )}
            </div>
          ))}
        </div>
        <div>
          <div className="section-title">Description</div>
          <Html html={d.description ?? ""} />
        </div>
      </div>
    );
  }

  return {
    Panel,
    show: (modId) => useNexus.setState({ selected: modId }),
  };
}

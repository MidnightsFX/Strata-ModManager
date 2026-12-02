import { useEffect, useRef, useState, type ReactNode } from "react";
import { create } from "zustand";
import { Check, Download, ExternalLink, Heart, Loader2, Search } from "lucide-react";
import { api, errorText } from "../api";
import { formatBytes, formatDate, timeAgo, useStore } from "../store";
import { useValheim } from "./store";
import { formatCount, vh, type NexusDetails, type NexusMod } from "./api";
import { ModIcon } from "./parts";
import { SplitPanes } from "../components/ui";
import { useAppearance } from "../appearance";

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

const useNexus = create<NexusBrowseState>(() => ({ text: "", sort: "endorsements", mods: [], total: 0, loading: false, error: null, selected: null }));
let seq = 0;

async function load(append: boolean) {
  const s = useNexus.getState();
  const mine = append ? seq : ++seq;
  useNexus.setState({ loading: true });
  try {
    const adult = !!useValheim.getState().settings?.showNsfw;
    const page = await vh.nexusSearch(s.text, s.sort, append ? s.mods.length : 0, adult);
    if (mine !== seq) return;
    useNexus.setState({ mods: append ? [...useNexus.getState().mods, ...page.mods] : page.mods, total: page.total, loading: false, error: null });
  } catch (e) {
    if (mine === seq) useNexus.setState({ loading: false, error: errorText(e) });
  }
}

/** The Nexus Mods tab of the Browse page. Searching needs no API key; downloading does. */
export function NexusBrowse({ tabs }: { tabs: ReactNode }) {
  const n = useNexus();
  const v = useValheim();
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

  const installed = (modId: number) => v.profile?.mods.find((m) => m.nexus?.modId === modId);
  const onScroll = () => {
    const el = listRef.current;
    if (el && !n.loading && n.mods.length < n.total && el.scrollTop + el.clientHeight > el.scrollHeight - 300) load(true);
  };

  return (
    <>
      <div className="toolbar">
        <div className="search">
          <Search size={14} />
          <input id="vh-search" className="input" placeholder="Search Nexus Mods…" value={text} onChange={(e) => setText(e.target.value)} />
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
      </div>
      {tabs}
      <SplitPanes
        id="vh-browse"
        className="vh-body"
        initial={480}
        side={
          n.selected !== null && (
            <div className="pane details">
              <NexusModDetails key={n.selected} modId={n.selected} />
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
              const have = installed(m.modId);
              return (
                <div key={m.modId} className={`browse-row static${n.selected === m.modId ? " selected" : ""}`} style={{ zoom: scale }} onClick={() => useNexus.setState({ selected: n.selected === m.modId ? null : m.modId })}>
                  <ModIcon src={m.thumbnailUrl} name={m.name} size={44} />
                  <div className="vh-row-text">
                    <div className="vh-row-title">
                      <span className="ellipsis">{m.name}</span>
                      <span className="faint">by {m.author}</span>
                      {have && (
                        <span className="chip good">
                          <Check size={10} /> {have.version}
                        </span>
                      )}
                    </div>
                    <div className="vh-row-sub ellipsis faint">{m.summary}</div>
                    <div className="vh-row-meta">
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

function NexusModDetails({ modId }: { modId: number }) {
  const v = useValheim();
  const shell = useStore();
  const [d, setD] = useState<NexusDetails | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [hasKey, setHasKey] = useState<boolean | null>(null);
  useEffect(() => {
    vh.nexusDetails(modId)
      .then(setD)
      .catch((e) => setError(errorText(e)));
    vh.nexusStatus(false)
      .then((s) => setHasKey(s.hasKey))
      .catch(() => setHasKey(false));
  }, [modId]);

  if (error) return <div className="details-empty sev-warning">{error}</div>;
  if (!d) return <div className="details-empty">Loading…</div>;
  const have = v.profile?.mods.find((m) => m.nexus?.modId === modId);

  const install = (fileId: number) => {
    if (!hasKey) {
      shell.toast("info", "Add your Nexus Mods API key in Settings first; Nexus Mods needs it for every download.");
      useStore.getState().setView("settings");
      return;
    }
    v.installNexus(modId, fileId);
  };

  return (
    <div className="details-body">
      {d.pictureUrl && <img className="nexus-picture" src={d.pictureUrl} alt="" />}
      <div>
        <h2>{d.name}</h2>
        <div className="dim">by {d.author}</div>
        <div className="chips" style={{ marginTop: 6 }}>
          {d.modCategory && <span className="chip">{d.modCategory.name}</span>}
          <span className="chip">{d.version}</span>
          {have && <span className="chip good">Installed {have.version}</span>}
        </div>
      </div>
      <div className="actions">
        <button className="btn ghost" onClick={() => api.openUrl(d.page)}>
          <ExternalLink size={14} /> Open on Nexus Mods
        </button>
      </div>
      <div className="description">{d.summary}</div>
      <div>
        <div className="section-title">Files</div>
        {d.files.length === 0 && <div className="faint">No files.</div>}
        {d.files.slice(0, 12).map((f) => (
          <div key={f.fileId} className="nexus-file">
            <div className="grow" style={{ minWidth: 0 }}>
              <div className="row" style={{ gap: 6 }}>
                <b className="ellipsis">{f.name}</b>
                <span className="faint mono">{f.version}</span>
                <span className="chip tiny">{f.category.replace(/_/g, " ").toLowerCase()}</span>
              </div>
              <div className="faint" style={{ fontSize: 11.5 }}>
                {[formatDate(f.date), formatBytes(Number(f.sizeInBytes ?? 0)), have?.nexus?.fileId === f.fileId ? "installed" : ""].filter(Boolean).join(" · ")}
              </div>
            </div>
            <button className="btn small" onClick={() => install(f.fileId)} title="Premium members download directly; others are sent to the site's Mod Manager Download button">
              <Download size={13} /> Install
            </button>
          </div>
        ))}
      </div>
      <div>
        <div className="section-title">Description</div>
        <div
          className="markdown"
          onClick={(e) => {
            const a = (e.target as HTMLElement).closest("a");
            if (!a) return;
            e.preventDefault();
            const href = a.getAttribute("href");
            if (href && /^https?:/.test(href)) api.openUrl(href);
          }}
          dangerouslySetInnerHTML={{ __html: d.description }}
        />
      </div>
    </div>
  );
}

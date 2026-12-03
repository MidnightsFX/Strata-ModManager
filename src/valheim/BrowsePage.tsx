import { useEffect, useMemo, useRef, useState } from "react";
import { create } from "zustand";
import { useVirtualizer } from "@tanstack/react-virtual";
import { AlertTriangle, ArrowUpCircle, Boxes, Check, Download, ExternalLink, Filter as FilterIcon, Globe, Loader2, RefreshCw, Search, Star, Trash2 } from "lucide-react";
import { api, errorText } from "../api";
import { formatBytes, formatDate, timeAgo } from "../store";
import { confirmAction, prompt, SplitPanes } from "../components/ui";
import { useValheim } from "./store";
import { usePacks } from "./packs";
import { compareVersions, formatCount, packageName, splitDependency, SOURCE_SHORT, vh, type BrowseFilter, type Details, type Hit, type Query, type Sort } from "./api";
import { Markdown, ModIcon } from "./parts";
import { NexusBrowse } from "./NexusBrowse";
import { useAppearance } from "../appearance";

const PAGE = 60;
const ROW = 66;

interface BrowseState {
  query: Query;
  hits: Hit[];
  total: number;
  categories: string[];
  loading: boolean;
  error: string | null;
  selected: { source: string; fullName: string } | null;
  /** Bumped by every new search, so late answers to old ones are dropped. */
  seq: number;
}

const useBrowse = create<BrowseState>(() => ({
  query: { source: null, text: "", sort: "relevance", categories: [], nsfw: false, deprecated: false, filter: "all", offset: 0, limit: PAGE },
  hits: [],
  total: 0,
  categories: [],
  loading: false,
  error: null,
  selected: null,
  seq: 0,
}));

async function runSearch(append = false) {
  const v = useValheim.getState();
  const b = useBrowse.getState();
  if (!v.profile || b.query.source === "nexus") return;
  const seq = append ? b.seq : b.seq + 1;
  const query = { ...b.query, nsfw: b.query.nsfw || !!v.settings?.showNsfw, deprecated: b.query.deprecated || !!v.settings?.showDeprecated, offset: append ? b.hits.length : 0, limit: PAGE };
  useBrowse.setState({ loading: true, seq });
  try {
    const page = await vh.search(v.profile.id, query);
    if (useBrowse.getState().seq !== seq) return;
    useBrowse.setState({
      hits: append ? [...useBrowse.getState().hits, ...page.hits] : page.hits,
      total: page.total,
      categories: page.categories,
      loading: false,
      error: null,
    });
  } catch (e) {
    if (useBrowse.getState().seq === seq) useBrowse.setState({ loading: false, error: errorText(e) });
  }
}

function setQuery(patch: Partial<Query>) {
  useBrowse.setState({ query: { ...useBrowse.getState().query, ...patch } });
}

const SORTS: [Sort, string][] = [
  ["relevance", "Best match"],
  ["downloads", "Most downloaded"],
  ["rating", "Top rated"],
  ["updated", "Recently updated"],
  ["created", "Newest"],
  ["name", "Name"],
];

const FILTERS: [BrowseFilter, string][] = [
  ["all", "All"],
  ["notInstalled", "Not installed"],
  ["installed", "Installed"],
  ["updates", "Updates available"],
];

export function BrowsePage() {
  const v = useValheim();
  const b = useBrowse();
  const scale = useAppearance((a) => a.browseScale);
  const listRef = useRef<HTMLDivElement>(null);
  const [text, setText] = useState(b.query.text);
  const loadedCount = v.sources.reduce((n, s) => n + s.packages, 0);
  const anyLoading = v.sources.some((s) => s.loading);

  // Text waits for typing to pause; everything else searches at once.
  useEffect(() => {
    const t = window.setTimeout(() => text !== useBrowse.getState().query.text && setQuery({ text }), 180);
    return () => window.clearTimeout(t);
  }, [text]);
  const { source, sort, categories, nsfw, deprecated, filter } = b.query;
  useEffect(() => {
    runSearch();
    listRef.current?.scrollTo({ top: 0 });
  }, [b.query.text, source, sort, categories, nsfw, deprecated, filter, loadedCount, v.profile?.id, v.scan, v.settings?.showNsfw, v.settings?.showDeprecated]);

  const rows = useVirtualizer({ count: b.hits.length, getScrollElement: () => listRef.current, estimateSize: () => ROW * scale, overscan: 10 });
  const items = rows.getVirtualItems();
  const last = items[items.length - 1];
  useEffect(() => {
    if (last && last.index >= b.hits.length - 10 && b.hits.length < b.total && !b.loading) runSearch(true);
  }, [last?.index, b.hits.length, b.total, b.loading]);

  const tabs = [{ id: null as string | null, name: "All sources", packages: loadedCount, loading: anyLoading, error: null as string | null | undefined }].concat(
    v.sources.filter((s) => s.enabled).map((s) => ({ id: s.id, name: s.name, packages: s.packages, loading: s.loading, error: s.error })),
  );
  const newest = Math.max(0, ...v.sources.filter((s) => s.enabled).map((s) => s.fetched));
  const tabBar = (
    <div className="source-tabs">
      {tabs.map((t) => (
        <button key={t.id ?? "all"} className={`source-tab${source === t.id ? " active" : ""}`} onClick={() => setQuery({ source: t.id })} title={t.error ?? undefined}>
          {t.name}
          <span className="count">{t.loading && !t.packages ? <Loader2 size={11} className="spin" /> : formatCount(t.packages)}</span>
          {t.error && <AlertTriangle size={12} className="sev-warning" />}
        </button>
      ))}
      <button className={`source-tab${source === "nexus" ? " active" : ""}`} onClick={() => setQuery({ source: "nexus" })}>
        Nexus Mods
      </button>
    </div>
  );
  if (source === "nexus") return <NexusBrowse tabs={tabBar} />;

  return (
    <>
      <div className="toolbar">
        <div className="search">
          <Search size={14} />
          <input id="vh-search" className="input" placeholder="Search mods…" value={text} onChange={(e) => setText(e.target.value)} />
        </div>
        <select className="select" value={sort} onChange={(e) => setQuery({ sort: e.target.value as Sort })}>
          {SORTS.map(([k, l]) => (
            <option key={k} value={k}>
              {l}
            </option>
          ))}
        </select>
        <select className="select" value={filter} onChange={(e) => setQuery({ filter: e.target.value as BrowseFilter })}>
          {FILTERS.map(([k, l]) => (
            <option key={k} value={k}>
              {l}
            </option>
          ))}
        </select>
        <CategoryPicker all={b.categories} chosen={categories} onChange={(c) => setQuery({ categories: c })} />
        <span className="grow" />
        <span className="faint" style={{ fontSize: 12 }}>
          {anyLoading ? "Updating the mod lists…" : newest ? `Mod lists from ${timeAgo(newest)}` : ""}
        </span>
        <button className="btn ghost icon" title="Fetch the latest mod lists" disabled={anyLoading} onClick={() => v.refreshSources(true)}>
          {anyLoading ? <Loader2 size={15} className="spin" /> : <RefreshCw size={15} />}
        </button>
      </div>
      {tabBar}
      <SplitPanes
        id="vh-browse"
        className="vh-body"
        initial={480}
        side={b.selected && (
          <div className="pane details">
            <PackageDetails key={`${b.selected.source}/${b.selected.fullName}`} source={b.selected.source} fullName={b.selected.fullName} />
          </div>
        )}
      >
        <div className="pane">
          <div className="pane-head">
            {b.total.toLocaleString()} mods
            {b.loading && <Loader2 size={13} className="spin faint" />}
          </div>
          <div className="list" ref={listRef}>
            {b.error && <div className="list-empty sev-warning">{b.error}</div>}
            {!b.error && b.hits.length === 0 && !b.loading && (
              <div className="list-empty">{loadedCount === 0 ? (anyLoading ? "Loading the mod lists…" : "No mod list is loaded. Check your connection and refresh.") : "No mods match."}</div>
            )}
            <div style={{ height: rows.getTotalSize(), position: "relative" }}>
              {items.map((it) => {
                const h = b.hits[it.index];
                const sel = b.selected?.fullName === h.fullName;
                return (
                  <div
                    key={h.fullName}
                    className={`browse-row${sel ? " selected" : ""}${h.deprecated ? " off" : ""}`}
                    style={{ transform: `translateY(${it.start / scale}px)`, height: ROW, zoom: scale }}
                    onClick={() => useBrowse.setState({ selected: sel ? null : { source: h.source, fullName: h.fullName } })}
                  >
                    <ModIcon src={h.icon} name={h.name} size={44} />
                    <div className="vh-row-text">
                      <div className="vh-row-title">
                        <span className="ellipsis">{h.name.replace(/_/g, " ")}</span>
                        <span className="faint">by {h.owner}</span>
                        {h.installed && !h.update && (
                          <span className="chip good">
                            <Check size={10} /> {h.installed}
                          </span>
                        )}
                        {h.update && <span className="chip accent">→ {h.update}</span>}
                        {h.deprecated && <span className="chip bad">Deprecated</span>}
                      </div>
                      <div className="vh-row-sub ellipsis faint">{h.description}</div>
                      <div className="vh-row-meta">
                        <span title="Downloads">
                          <Download size={11} /> {formatCount(h.downloads)}
                        </span>
                        <span title="Rating">
                          <Star size={11} /> {formatCount(h.rating)}
                        </span>
                        <span>{timeAgo(h.updated)}</span>
                        {h.sources.map((s) => (
                          <span key={s} className="chip tiny">
                            {SOURCE_SHORT[s] ?? s}
                          </span>
                        ))}
                      </div>
                    </div>
                  </div>
                );
              })}
            </div>
          </div>
        </div>
      </SplitPanes>
    </>
  );
}

function CategoryPicker({ all, chosen, onChange }: { all: string[]; chosen: string[]; onChange: (c: string[]) => void }) {
  const [open, setOpen] = useState(false);
  return (
    <div style={{ position: "relative" }}>
      <button className={`btn${chosen.length ? " primary-outline" : ""}`} onClick={() => setOpen((o) => !o)}>
        <FilterIcon size={13} /> {chosen.length ? `${chosen.length} categor${chosen.length === 1 ? "y" : "ies"}` : "Categories"}
      </button>
      {open && (
        <>
          <div className="popover-backdrop" onMouseDown={() => setOpen(false)} />
          <div className="menu category-menu">
            {chosen.length > 0 && (
              <button className="menu-item" onClick={() => onChange([])}>
                Clear
              </button>
            )}
            {all.map((c) => (
              <label key={c} className="check menu-check">
                <input type="checkbox" checked={chosen.includes(c)} onChange={(e) => onChange(e.target.checked ? [...chosen, c] : chosen.filter((x) => x !== c))} />
                <span>{c}</span>
              </label>
            ))}
          </div>
        </>
      )}
    </div>
  );
}

function PackageDetails({ source, fullName }: { source: string; fullName: string }) {
  const v = useValheim();
  const [d, setD] = useState<Details | null | undefined>(undefined);
  const [error, setError] = useState<string | null>(null);
  const [version, setVersion] = useState<string | null>(null);
  const [tab, setTab] = useState<"readme" | "changelog">("readme");

  useEffect(() => {
    vh.package(source, fullName)
      .then((x) => {
        setD(x);
        setVersion(x?.versions[0]?.version ?? null);
      })
      .catch((e) => setError(errorText(e)));
  }, [source, fullName]);

  const installed = v.profile?.mods.find((m) => m.fullName.toLowerCase() === fullName.toLowerCase());
  const ver = d?.versions.find((x) => x.version === version) ?? d?.versions[0];
  const deps = useMemo(() => ver?.dependencies ?? [], [ver]);

  if (error) return <div className="details-empty sev-warning">{error}</div>;
  if (!d || !ver) return <div className="details-empty">{d === undefined ? "Loading…" : "This package is not in the loaded lists."}</div>;

  const name = d.name.replace(/_/g, " ");
  const install = () => v.install([{ source, fullName: d.fullName, version: ver.version === d.versions[0].version ? null : ver.version }], `Install ${name}`);
  const uninstall = async () => {
    if (await confirmAction(`Uninstall ${name}?`, "Its files are deleted from this profile. Config files stay.", "Uninstall", true)) await v.remove([installed!.fullName]);
  };
  const cmp = installed ? compareVersions(ver.version, installed.version) : 0;
  const fromOther = installed && installed.source !== source;
  const modpack = d.categories.some((c) => c.toLowerCase() === "modpacks");
  const subscribe = async () => {
    const profileName = await prompt(`Follow ${name}`, "A new profile gets the modpack's mods and settings, and its updates as they come out. Name it:", name);
    if (profileName?.trim()) await usePacks.getState().subscribe({ kind: "package", source, fullName: d.fullName }, profileName.trim());
  };

  return (
    <div className="details-body">
      <div className="row" style={{ alignItems: "flex-start", gap: 12 }}>
        <ModIcon src={d.icon} name={d.name} size={72} />
        <div className="grow" style={{ minWidth: 0 }}>
          <h2>{name}</h2>
          <div className="dim">by {d.owner}</div>
          <div className="chips" style={{ marginTop: 6 }}>
            {d.categories.map((c) => (
              <span key={c} className="chip">
                {c}
              </span>
            ))}
            {d.deprecated && <span className="chip bad">Deprecated</span>}
            {d.nsfw && <span className="chip bad">NSFW</span>}
          </div>
        </div>
      </div>
      <div className="actions">
        {modpack && (
          <button className="btn primary" onClick={subscribe} title="Creates a profile that follows this modpack: its mods at the versions it names, its settings, and its updates">
            <Boxes size={14} /> Follow as a modpack
          </button>
        )}
        {!installed && (
          <button className={`btn${modpack ? "" : " primary"}`} onClick={install} title={modpack ? "Installs the modpack's mods into this profile once, without following its updates" : undefined}>
            <Download size={14} /> Install {ver.version}
          </button>
        )}
        {installed && cmp > 0 && !fromOther && (
          <button className="btn primary" onClick={install}>
            <ArrowUpCircle size={14} /> Update to {ver.version}
          </button>
        )}
        {installed && (cmp < 0 || fromOther) && (
          <button className="btn" onClick={install} title={fromOther ? `Installed from ${installed.source}` : undefined}>
            <Download size={14} /> Install {ver.version}
            {fromOther ? ` from ${v.sources.find((s) => s.id === source)?.name ?? source}` : " instead"}
          </button>
        )}
        {installed && cmp === 0 && !fromOther && (
          <span className="chip good">
            <Check size={11} /> Installed
          </span>
        )}
        {installed && (
          <button className="btn ghost icon danger" title="Uninstall" onClick={uninstall}>
            <Trash2 size={15} />
          </button>
        )}
        {d.website && (
          <button className="btn ghost icon" title="Website" onClick={() => api.openUrl(d.website)}>
            <Globe size={15} />
          </button>
        )}
        {d.page && (
          <button className="btn ghost icon" title="Open on the site" onClick={() => api.openUrl(d.page)}>
            <ExternalLink size={15} />
          </button>
        )}
      </div>
      {installed && <div className="faint">Installed: {installed.version} from {v.sources.find((s) => s.id === installed.source)?.name ?? installed.source}</div>}
      <div className="description">{d.description}</div>
      <div className="kv">
        <span>Version</span>
        <span>
          <select className="select" value={ver.version} onChange={(e) => setVersion(e.target.value)}>
            {d.versions.map((x, i) => (
              <option key={x.version} value={x.version}>
                {x.version}
                {i === 0 ? " (newest)" : ""} · {formatDate(x.date)}
              </option>
            ))}
          </select>
        </span>
        <span>Downloads</span>
        <span>{d.downloads.toLocaleString()}</span>
        <span>Rating</span>
        <span>{d.rating.toLocaleString()}</span>
        <span>Size</span>
        <span>{formatBytes(ver.size) || "—"}</span>
        <span>Updated</span>
        <span>{formatDate(d.updated)}</span>
        <span>Sources</span>
        <span>{d.sources.map((s) => v.sources.find((x) => x.id === s)?.name ?? s).join(", ")}</span>
      </div>
      {deps.length > 0 && (
        <div>
          <div className="section-title">Needs</div>
          {deps.map((dep) => {
            const [n, min] = splitDependency(dep);
            const have = v.profile?.mods.find((m) => m.fullName.toLowerCase() === n.toLowerCase());
            const loader = n.toLowerCase().startsWith("denikson-bepinexpack");
            const ok = loader ? v.scan?.loader.present : have && compareVersions(have.version, min) >= 0;
            return (
              <div key={dep} className="dep link" onClick={() => !loader && useBrowse.setState({ selected: { source, fullName: n } })}>
                {ok ? <Check size={13} className="sev-ok" /> : <Download size={13} className="faint" />}
                <span className="grow ellipsis">{packageName(n)}</span>
                <span className="faint mono">{min}+</span>
              </div>
            );
          })}
          <div className="faint" style={{ fontSize: 12, marginTop: 4 }}>
            What is missing is installed with it.
          </div>
        </div>
      )}
      <div>
        <div className="tabs">
          <button className={`tab${tab === "readme" ? " active" : ""}`} onClick={() => setTab("readme")}>
            README
          </button>
          <button className={`tab${tab === "changelog" ? " active" : ""}`} onClick={() => setTab("changelog")}>
            Changelog
          </button>
        </div>
        <Markdown load={() => vh.readme(source, d.fullName, ver.version, tab)} deps={[source, d.fullName, ver.version, tab]} />
      </div>
    </div>
  );
}

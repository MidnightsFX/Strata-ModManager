import { useEffect, useRef, useState, type ReactNode } from "react";
import { create } from "zustand";
import { Ban, Download, ExternalLink, Globe, Loader2, Search, ThumbsUp } from "lucide-react";
import { api, errorText, type CurseForgeClass, type CurseForgeQuery, type Dependency, type GameId, type SourceMod } from "../api";
import { formatBytes, formatDate, timeAgo } from "../format";
import { useShell } from "../shell/store";
import { gameUi } from "../games/registry";
import { Html, ModIcon } from "../components/parts";
import { SplitPanes } from "../components/ui";
import { useAppearance } from "../appearance";

const SORTS: [string, string][] = [
  ["popularity", "Popular"],
  ["downloads", "Most downloaded"],
  ["updated", "Recently updated"],
  ["released", "Newest"],
  ["rating", "Top rated"],
  ["name", "Name"],
];

interface CurseForgeState {
  game: GameId | null;
  query: Partial<CurseForgeQuery>;
  mods: SourceMod[];
  total: number;
  loading: boolean;
  error: string | null;
  selected: string | null;
  classes: CurseForgeClass[];
}

const fresh = (game: GameId | null): CurseForgeState => ({ game, query: { text: "", sort: "popularity" }, mods: [], total: 0, loading: false, error: null, selected: null, classes: [] });
const useCurseForge = create<CurseForgeState>(() => fresh(null));
let seq = 0;

async function load(append: boolean) {
  const s = useCurseForge.getState();
  if (!s.game) return;
  const mine = append ? seq : ++seq;
  useCurseForge.setState({ loading: true });
  try {
    const page = await api.curseforgeSearch(s.game, { ...s.query, offset: append ? s.mods.length : 0 });
    if (mine !== seq) return;
    useCurseForge.setState({ mods: append ? [...useCurseForge.getState().mods, ...page.mods] : page.mods, total: page.total, loading: false, error: null });
  } catch (e) {
    if (mine === seq) useCurseForge.setState({ loading: false, error: errorText(e), mods: [], total: 0 });
  }
}

function setQuery(patch: Partial<CurseForgeQuery>) {
  useCurseForge.setState({ query: { ...useCurseForge.getState().query, ...patch } });
  load(false);
}

/** The CurseForge tab of the Browse page, for a game with mods there. */
export function CurseForgeBrowse({ tabs }: { tab: string; tabs: ReactNode }) {
  const game = useShell((s) => s.game);
  const c = useCurseForge();
  const scale = useAppearance((a) => a.browseScale);
  const [text, setText] = useState(c.game === game ? (c.query.text ?? "") : "");
  const listRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (useCurseForge.getState().game === game) return;
    useCurseForge.setState(fresh(game));
    load(false);
    api
      .curseforgeClasses(game)
      .then((classes) => useCurseForge.setState({ classes }))
      .catch(() => {});
  }, [game]);
  useEffect(() => {
    const t = window.setTimeout(() => text !== (useCurseForge.getState().query.text ?? "") && setQuery({ text }), 300);
    return () => window.clearTimeout(t);
  }, [text]);

  const onScroll = () => {
    const el = listRef.current;
    if (el && !c.loading && c.mods.length < c.total && el.scrollTop + el.clientHeight > el.scrollHeight - 300) load(true);
  };
  const noKey = !!c.error?.includes("API key");

  return (
    <>
      <div className="toolbar">
        <div className="search">
          <Search size={14} />
          <input id="page-search" className="input" placeholder="Search CurseForge…" value={text} onChange={(e) => setText(e.target.value)} />
        </div>
        <select className="select" value={c.query.sort ?? "popularity"} onChange={(e) => setQuery({ sort: e.target.value })}>
          {SORTS.map(([k, l]) => (
            <option key={k} value={k}>
              {l}
            </option>
          ))}
        </select>
        {c.classes.length > 1 && (
          <select className="select" value={c.query.classId ?? ""} onChange={(e) => setQuery({ classId: e.target.value ? Number(e.target.value) : null })}>
            <option value="">Everything</option>
            {c.classes.map((k) => (
              <option key={k.id} value={k.id}>
                {k.name}
              </option>
            ))}
          </select>
        )}
        <span className="grow" />
        <span className="faint" style={{ fontSize: 12 }}>
          Searching CurseForge live
        </span>
      </div>
      {tabs}
      <SplitPanes
        id="browse-list"
        className="split-body"
        initial={480}
        side={
          c.selected && (
            <div className="pane details">
              <CurseForgeDetails key={c.selected} game={game} id={c.selected} />
            </div>
          )
        }
      >
        <div className="pane">
          <div className="pane-head">
            {c.total.toLocaleString()} results
            {c.loading && <Loader2 size={13} className="spin faint" />}
          </div>
          <div className="list" ref={listRef} onScroll={onScroll}>
            {c.error && (
              <div className="list-empty sev-warning">
                {c.error}
                {noKey && (
                  <div style={{ marginTop: 10 }}>
                    <button className="btn" onClick={() => useShell.getState().setView("settings")}>
                      Open Settings
                    </button>
                  </div>
                )}
              </div>
            )}
            {!c.error && !c.loading && c.mods.length === 0 && <div className="list-empty">Nothing matches.</div>}
            {c.mods.map((m) => (
              <div
                key={m.fetch.id}
                className={`browse-row static${c.selected === m.fetch.id ? " selected" : ""}`}
                style={{ zoom: scale }}
                onClick={() => useCurseForge.setState({ selected: c.selected === m.fetch.id ? null : m.fetch.id })}
              >
                <ModIcon src={m.icon} name={m.name} size={44} />
                <div className="entry-text">
                  <div className="entry-title">
                    <span className="ellipsis">{m.name}</span>
                    <span className="faint">by {m.authors.join(", ")}</span>
                  </div>
                  <div className="entry-sub ellipsis faint">{m.summary}</div>
                  <div className="entry-meta">
                    <span title="Downloads">
                      <Download size={11} /> {(m.downloads ?? 0).toLocaleString()}
                    </span>
                    {m.updated && <span>{timeAgo(m.updated)}</span>}
                    {m.categories.slice(0, 3).map((k) => (
                      <span key={k} className="chip tiny">
                        {k}
                      </span>
                    ))}
                  </div>
                </div>
              </div>
            ))}
          </div>
        </div>
      </SplitPanes>
    </>
  );
}

function CurseForgeDetails({ game, id }: { game: GameId; id: string }) {
  const install = gameUi(game).browse?.installCurseForge;
  const [d, setD] = useState<SourceMod | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [file, setFile] = useState<string | null>(null);
  useEffect(() => {
    api
      .sourceDetails(game, { source: "curseforge", id })
      .then((x) => {
        if (!x) return setError("CurseForge has no such mod for this game.");
        setD(x);
        setFile(x.versions[0]?.id ?? null);
      })
      .catch((e) => setError(errorText(e)));
  }, [game, id]);

  if (error) return <div className="details-empty sev-warning">{error}</div>;
  if (!d) return <div className="details-empty">Loading…</div>;
  const v = d.versions.find((x) => x.id === file) ?? d.versions[0];
  const deps = (title: string, list: Dependency[], icon: ReactNode) =>
    list.length > 0 && (
      <div>
        <div className="section-title">{title}</div>
        {list.map((dep) => (
          <div key={dep.key} className="dep link" onClick={() => useCurseForge.setState({ selected: dep.key })}>
            {icon}
            <span className="grow ellipsis">{dep.name ?? dep.key}</span>
          </div>
        ))}
      </div>
    );

  return (
    <div className="details-body">
      <div className="row" style={{ alignItems: "flex-start", gap: 12 }}>
        <ModIcon src={d.icon} name={d.name} size={72} />
        <div className="grow" style={{ minWidth: 0 }}>
          <h2>{d.name}</h2>
          <div className="dim">by {d.authors.join(", ")}</div>
          <div className="chips" style={{ marginTop: 6 }}>
            {d.categories.map((k) => (
              <span key={k} className="chip">
                {k}
              </span>
            ))}
            {d.deprecated && <span className="chip bad">Unavailable</span>}
          </div>
        </div>
      </div>
      <div className="actions">
        {install && v && (
          <button className="btn primary" onClick={() => install({ source: "curseforge", id, version: v.id }, d.name)}>
            <Download size={14} /> Install
          </button>
        )}
        {d.website && (
          <button className="btn ghost icon" title="Website" onClick={() => api.openUrl(d.website!)}>
            <Globe size={15} />
          </button>
        )}
        {d.page && (
          <button className="btn ghost" onClick={() => api.openUrl(d.page!)}>
            <ExternalLink size={14} /> Open on CurseForge
          </button>
        )}
      </div>
      <div className="description">{d.summary}</div>
      <div className="kv">
        {v && (
          <>
            <span>File</span>
            <span>
              <select className="select" value={v.id} onChange={(e) => setFile(e.target.value)}>
                {d.versions.map((x, i) => (
                  <option key={x.id} value={x.id}>
                    {x.version}
                    {x.kind !== "RELEASE" ? ` (${x.kind?.toLowerCase()})` : ""}
                    {i === 0 ? " · newest" : ""} · {formatDate(x.date)}
                  </option>
                ))}
              </select>
            </span>
            <span>Size</span>
            <span>{formatBytes(v.size ?? 0) || "—"}</span>
          </>
        )}
        <span>Downloads</span>
        <span>{(d.downloads ?? 0).toLocaleString()}</span>
        <span>Liked by</span>
        <span>
          <ThumbsUp size={11} /> {(d.rating ?? 0).toLocaleString()}
        </span>
        <span>Updated</span>
        <span>{formatDate(d.updated ?? 0)}</span>
      </div>
      {v && deps("Needs", v.dependencies, <Download size={13} className="faint" />)}
      {v && deps("Works with", v.optional, <span style={{ width: 13 }} />)}
      {v && deps("Does not work with", v.incompatible, <Ban size={13} className="sev-warning" />)}
      <div>
        <div className="section-title">Description</div>
        <Html html={d.description ?? ""} />
      </div>
    </div>
  );
}

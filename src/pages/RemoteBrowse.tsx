import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { Toolbar } from "../components/Toolbar";
import { create, type StoreApi, type UseBoundStore } from "zustand";
import { ArrowUpCircle, Ban, Download, ExternalLink, Globe, Heart, Loader2, Search } from "lucide-react";
import { api, errorText, type CurseForgeQuery, type Dependency, type GameId, type ModRow, type ModrinthQuery, type SourceMod } from "../api";
import type { Fitting } from "../bindings/Fitting";
import { formatBytes, formatDate, timeAgo } from "../format";
import { useShell } from "../shell/store";
import { gameUi, type BrowseTab } from "../games/registry";
import { Html, InstalledChip, ModIcon, RowAction } from "../components/parts";
import { SplitPanes } from "../components/ui";
import { useAppearance } from "../appearance";

export type RemoteId = "curseforge" | "modrinth";

/** What a game's searches on CurseForge and Modrinth keep to, such as the profile's Minecraft version and loader. */
export interface Compat {
  /** Names it on the switch that turns it off, e.g. "Minecraft 1.21.4 with Fabric". */
  label: string;
  /** The kind of content each source starts on. */
  start: Partial<Record<RemoteId, string>>;
  curseforge: (classId: number | null) => Partial<CurseForgeQuery>;
  modrinth: (projectType: string | null) => Partial<ModrinthQuery>;
}

interface Kind {
  value: string;
  label: string;
}

interface Remote {
  name: string;
  sorts: [string, string][];
  /** What its rating counts. */
  rating: string;
  kinds: (game: GameId) => Promise<Kind[]>;
  search: (game: GameId, q: { text: string; sort: string; kind: string; offset: number }, compat: Compat | null) => Promise<{ total: number; mods: SourceMod[] }>;
}

const REMOTES: Record<RemoteId, Remote> = {
  curseforge: {
    name: "CurseForge",
    sorts: [
      ["popularity", "Popular"],
      ["downloads", "Most downloaded"],
      ["updated", "Recently updated"],
      ["released", "Newest"],
      ["rating", "Top rated"],
      ["name", "Name"],
    ],
    rating: "Liked by",
    kinds: async (game) => [{ value: "", label: "Everything" }, ...(await api.curseforgeClasses(game)).map((c) => ({ value: String(c.id), label: c.name }))],
    search: (game, q, compat) => {
      const classId = q.kind ? Number(q.kind) : null;
      return api.curseforgeSearch(game, { text: q.text, sort: q.sort, offset: q.offset, classId, ...compat?.curseforge(classId) });
    },
  },
  modrinth: {
    name: "Modrinth",
    sorts: [
      ["relevance", "Relevance"],
      ["downloads", "Most downloaded"],
      ["follows", "Most followed"],
      ["newest", "Newest"],
      ["updated", "Recently updated"],
    ],
    rating: "Followers",
    kinds: async () => [
      { value: "mod", label: "Mods" },
      { value: "resourcepack", label: "Resource packs" },
      { value: "shader", label: "Shaders" },
    ],
    search: (game, q, compat) => api.modrinthSearch(game, { text: q.text, sort: q.sort, offset: q.offset, projectType: q.kind || null, ...compat?.modrinth(q.kind || null) }),
  },
};

interface RemoteState {
  game: GameId | null;
  text: string;
  sort: string;
  kind: string;
  /** Keeps to the game's `Compat`. */
  compat: boolean;
  kinds: Kind[];
  mods: SourceMod[];
  total: number;
  loading: boolean;
  error: string | null;
  selected: string | null;
}

type RemoteStore = UseBoundStore<StoreApi<RemoteState & { seq: number }>>;

const fresh = (id: RemoteId, game: GameId | null, compat: Compat | null) => ({
  game,
  text: "",
  sort: REMOTES[id].sorts[0][0],
  kind: compat?.start[id] ?? "",
  compat: !!compat,
  kinds: [],
  mods: [],
  total: 0,
  loading: false,
  error: null,
  selected: null,
  seq: 0,
});

const STORES: Record<RemoteId, RemoteStore> = {
  curseforge: create(() => fresh("curseforge", null, null)),
  modrinth: create(() => fresh("modrinth", null, null)),
};

const noCompat = () => null;

/** The profile's installed mods from this source, by project id. */
function useInstalled(game: GameId, id: RemoteId): Map<string, ModRow> {
  // Browse mounts the panel afresh for each game, so the hook is always called, or never, here.
  const scan = gameUi(game).mods?.store((s) => s.scan) ?? null;
  return useMemo(() => new Map((scan?.mods ?? []).filter((m) => m.fetch?.source === id).map((m) => [m.fetch!.id, m])), [scan, id]);
}

const updateMod = (game: GameId, m: ModRow) => gameUi(game).mods?.store.getState().updateMods([m.key]);

async function load(id: RemoteId, compat: Compat | null, append: boolean) {
  const store = STORES[id];
  const s = store.getState();
  if (!s.game) return;
  const seq = append ? s.seq : s.seq + 1;
  store.setState({ loading: true, seq });
  try {
    const page = await REMOTES[id].search(s.game, { text: s.text, sort: s.sort, kind: s.kind, offset: append ? s.mods.length : 0 }, s.compat ? compat : null);
    if (store.getState().seq !== seq) return;
    store.setState({ mods: append ? [...store.getState().mods, ...page.mods] : page.mods, total: page.total, loading: false, error: null });
  } catch (e) {
    if (store.getState().seq === seq) store.setState({ loading: false, error: errorText(e), mods: [], total: 0 });
  }
}

/** A Browse tab that searches a source's site live: CurseForge or Modrinth. */
function RemoteBrowse({ id }: { id: RemoteId }) {
  const game = useShell((s) => s.game);
  // Browse mounts the panel afresh for each game, so the hook is always the same one here.
  const compat = (gameUi(game).browse?.useCompat ?? noCompat)();
  const install = gameUi(game).browse?.install;
  const installed = useInstalled(game, id);
  const store = STORES[id];
  const remote = REMOTES[id];
  const c = store();
  const scale = useAppearance((a) => a.browseScale);
  const [text, setText] = useState(c.game === game ? c.text : "");
  const listRef = useRef<HTMLDivElement>(null);
  const set = (patch: Partial<RemoteState>) => {
    store.setState(patch);
    load(id, compat, false);
  };

  useEffect(() => {
    if (store.getState().game === game) return;
    store.setState(fresh(id, game, compat));
    load(id, compat, false);
    const only = id === "curseforge" ? gameUi(game).browse?.curseforgeKinds : undefined;
    remote
      .kinds(game)
      .then((kinds) => store.setState({ kinds: only ? only.flatMap((v) => kinds.filter((k) => k.value === v)) : kinds }))
      .catch(() => {});
  }, [game]);
  useEffect(() => {
    if (store.getState().game === game && store.getState().compat) load(id, compat, false);
  }, [compat?.label]);
  useEffect(() => {
    const t = window.setTimeout(() => text !== store.getState().text && set({ text }), 300);
    return () => window.clearTimeout(t);
  }, [text]);

  const onScroll = () => {
    const el = listRef.current;
    if (el && !c.loading && c.mods.length < c.total && el.scrollTop + el.clientHeight > el.scrollHeight - 300) load(id, compat, true);
  };
  const noKey = !!c.error?.includes("API key");

  return (
    <>
      <Toolbar>
        <div className="search">
          <Search size={14} />
          <input id="page-search" className="input" placeholder={`Search ${remote.name}…`} value={text} onChange={(e) => setText(e.target.value)} />
        </div>
        <select className="select" value={c.sort} onChange={(e) => set({ sort: e.target.value })}>
          {remote.sorts.map(([k, l]) => (
            <option key={k} value={k}>
              {l}
            </option>
          ))}
        </select>
        {c.kinds.length > 1 && (
          <select className="select" value={c.kind} onChange={(e) => set({ kind: e.target.value })}>
            {c.kinds.map((k) => (
              <option key={k.value} value={k.value}>
                {k.label}
              </option>
            ))}
          </select>
        )}
        {compat && (
          <label className="check" title="Shows only what has a version for the profile">
            <input type="checkbox" checked={c.compat} onChange={(e) => set({ compat: e.target.checked })} /> For {compat.label}
          </label>
        )}
        <span className="grow" />
        <span className="faint" style={{ fontSize: 12 }}>
          Searching {remote.name} live
        </span>
      </Toolbar>
      <SplitPanes
        id="browse-list"
        className="split-body"
        initial={480}
        side={
          c.selected && (
            <div className="pane details">
              <RemoteDetails key={c.selected} id={id} game={game} project={c.selected} compat={c.compat ? compat : null} have={installed.get(c.selected)} />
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
            {c.mods.map((m) => {
              const have = installed.get(m.fetch.id);
              return (
                <div
                  key={m.fetch.id}
                  className={`browse-row static${c.selected === m.fetch.id ? " selected" : ""}`}
                  style={{ zoom: scale }}
                  onClick={() => store.setState({ selected: c.selected === m.fetch.id ? null : m.fetch.id })}
                >
                  <ModIcon src={m.icon} name={m.name} size={44} />
                  <div className="entry-text">
                    <div className="entry-title">
                      <span className="ellipsis">{m.name}</span>
                      <span className="faint">by {m.authors.join(", ")}</span>
                      {have && <InstalledChip version={have.version} update={have.latest} />}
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
                  {have?.latest ? (
                    <RowAction update onClick={() => updateMod(game, have)} />
                  ) : (
                    !have && install && !m.deprecated && <RowAction onClick={() => install({ source: id, id: m.fetch.id }, m.name)} />
                  )}
                </div>
              );
            })}
          </div>
        </div>
      </SplitPanes>
    </>
  );
}

function RemoteDetails({ id, game, project, compat, have }: { id: RemoteId; game: GameId; project: string; compat: Compat | null; have?: ModRow }) {
  const { install, versions: fitting } = gameUi(game).browse ?? {};
  const remote = REMOTES[id];
  const [d, setD] = useState<SourceMod | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [fit, setFit] = useState<Fitting | null>(null);
  const [fitError, setFitError] = useState<string | null>(null);
  // Empty: the newest that fits the profile, which the game picks when it installs.
  const [file, setFile] = useState("");
  useEffect(() => {
    api
      .sourceDetails(game, { source: id, id: project })
      .then((x) => (x ? setD(x) : setError(`${remote.name} has no such project for this game.`)))
      .catch((e) => setError(errorText(e)));
  }, [game, id, project]);
  const filtered = !!compat && !!fitting;
  useEffect(() => {
    setFile("");
    setFit(null);
    setFitError(null);
    if (filtered) fitting({ source: id, id: project }).then(setFit, (e) => setFitError(errorText(e)));
  }, [game, id, project, filtered && compat.label]);

  if (error) return <div className="details-empty sev-warning">{error}</div>;
  if (!d) return <div className="details-empty">Loading…</div>;
  const versions = filtered ? (fit?.versions ?? []) : d.versions;
  const v = versions.find((x) => x.id === (file || fit?.picked)) ?? versions[0];
  const none = filtered && !!fit && !versions.length;
  const deps = (title: string, list: Dependency[], icon: ReactNode) =>
    list.length > 0 && (
      <div>
        <div className="section-title">{title}</div>
        {list.map((dep) => (
          <div key={dep.key} className="dep link" onClick={() => STORES[id].setState({ selected: dep.key })}>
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
          {d.authors.length > 0 && <div className="dim">by {d.authors.join(", ")}</div>}
          <div className="chips" style={{ marginTop: 6 }}>
            {d.categories.map((k) => (
              <span key={k} className="chip">
                {k}
              </span>
            ))}
            {d.deprecated && <span className="chip bad">Unavailable</span>}
            {have && <span className="chip good">Installed {have.version}</span>}
          </div>
        </div>
      </div>
      <div className="actions">
        {have?.latest && (
          <button className="btn primary" onClick={() => updateMod(game, have)}>
            <ArrowUpCircle size={14} /> Update to {have.latest}
          </button>
        )}
        {install && d.versions.length > 0 && (!have || (file && file !== have.fetch?.version)) && (
          <button
            className={`btn${have ? "" : " primary"}`}
            disabled={none}
            title={none ? `No version for ${compat!.label}` : undefined}
            onClick={() => install({ source: id, id: d.fetch.id, version: file || undefined }, d.name)}
          >
            <Download size={14} /> {have ? "Install this version" : "Install"}
          </button>
        )}
        {d.website && (
          <button className="btn ghost icon" title="Website" onClick={() => api.openUrl(d.website!)}>
            <Globe size={15} />
          </button>
        )}
        {d.page && (
          <button className="btn ghost" onClick={() => api.openUrl(d.page!)}>
            <ExternalLink size={14} /> Open on {remote.name}
          </button>
        )}
      </div>
      <div className="description">{d.summary}</div>
      <div className="kv">
        {filtered && !v && (
          <>
            <span>Version</span>
            <span className={fitError ? "sev-warning" : "faint"}>{fitError ?? (fit ? `None for ${compat!.label}` : "Loading…")}</span>
          </>
        )}
        {v && (
          <>
            <span>Version</span>
            <span>
              <select className="select" value={file} onChange={(e) => setFile(e.target.value)}>
                {install && <option value="">{filtered ? `Newest for ${compat!.label}` : "Newest"}</option>}
                {versions.map((x, i) => (
                  <option key={x.id} value={x.id}>
                    {x.version}
                    {x.kind !== "RELEASE" ? ` (${x.kind?.toLowerCase()})` : ""}
                    {i === 0 ? " · newest" : ""} · {formatDate(x.date)}
                  </option>
                ))}
              </select>
            </span>
            {file && v.name && (
              <>
                <span>File</span>
                <span className="ellipsis" title={v.name}>
                  {v.name}
                </span>
              </>
            )}
            <span>Size</span>
            <span>{formatBytes(v.size ?? 0) || "—"}</span>
          </>
        )}
        <span>Downloads</span>
        <span>{(d.downloads ?? 0).toLocaleString()}</span>
        <span>{remote.rating}</span>
        <span>
          <Heart size={11} /> {(d.rating ?? 0).toLocaleString()}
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

export const CURSEFORGE_TAB: BrowseTab = { id: "curseforge", label: "CurseForge", source: "curseforge", Panel: () => <RemoteBrowse id="curseforge" /> };
export const MODRINTH_TAB: BrowseTab = { id: "modrinth", label: "Modrinth", source: "modrinth", Panel: () => <RemoteBrowse id="modrinth" /> };

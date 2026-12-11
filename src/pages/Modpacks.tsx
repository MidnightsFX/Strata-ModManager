import { useEffect, useState } from "react";
import { Toolbar } from "../components/Toolbar";
import { ChevronLeft, ChevronRight, ExternalLink, Link2, Search, Upload } from "lucide-react";
import { timeAgo } from "../format";
import { useShell } from "../shell/store";
import { Modal, prompt } from "../components/ui";
import { gameUi } from "../games/registry";
import { packLink, packTitle, plural, usePacks } from "../modpacks/follow";
import { useAuthor } from "../modpacks/publish";
import { ModNotes } from "../modpacks/PublishDialogs";
import { ModIcon } from "../components/parts";
import { api, errorText, type GameId, type Origin, type PackListing, type PackMakeup, type PackServer, type PackSummary, type ProfileSummary } from "../api";
import { switchProfile } from "./Profiles";

/** Why a modpack profile has more or fewer mods than its modpack names. */
function Makeup({ game, profile }: { game: GameId; profile: ProfileSummary }) {
  const [m, setM] = useState<PackMakeup | null>(null);
  const [open, setOpen] = useState(false);
  useEffect(() => {
    let live = true;
    api.packMakeup(game, profile.id).then(
      (x) => live && setM(x),
      () => live && setM(null),
    );
    return () => {
      live = false;
    };
  }, [game, profile]);
  if (!m) return null;
  const parts = [
    `${plural(m.shared, "mod")} in the modpack`,
    m.local.length ? `${m.local.length} can't be shared` : "",
    m.dependencies.length ? `${m.dependencies.length} as ${m.dependencies.length === 1 ? "a dependency" : "dependencies"}` : "",
    m.other.length ? `${m.other.length} not in it` : "",
    m.absent.length ? `${m.absent.length} missing here` : "",
  ].filter(Boolean);
  const more = parts.length > 1;
  return (
    <>
      <div className="row faint" style={{ fontSize: 12, gap: 6 }}>
        <span className="grow">{parts.join(" · ")}</span>
        {more && (
          <button className="btn small ghost" onClick={() => setOpen(true)}>
            Details
          </button>
        )}
      </div>
      {open && (
        <Modal
          wide
          title={`${profile.name} and ${packTitle(profile.modpack!)}`}
          onClose={() => setOpen(false)}
          footer={
            <button className="btn primary" onClick={() => setOpen(false)}>
              Close
            </button>
          }
        >
          <div className="dim">
            The modpack names {plural(m.shared, "mod")} of this profile. These are why the profile's count differs from the modpack's.
          </div>
          <div className="plan-list" style={{ maxHeight: 420 }}>
            {m.local.length > 0 && <ModNotes title="Can't be in a modpack" mods={m.local} />}
            {m.dependencies.length > 0 && <ModNotes title="Not named, but installed as dependencies" mods={m.dependencies} />}
            {m.other.length > 0 && <ModNotes title={profile.publishes ? "Left out, or not published yet" : "Added to this profile only"} mods={m.other} />}
            {m.absent.length > 0 && (
              <>
                <div className="plan-group">{profile.publishes ? "Removed here, still in the published version" : "In the modpack, not in this profile"}</div>
                {m.absent.map((name) => (
                  <div key={name} className="plan-item">
                    {name}
                  </div>
                ))}
              </>
            )}
          </div>
        </Modal>
      )}
    </>
  );
}

/** The icon of a modpack a profile follows or publishes, as its server has it now. */
function PackIcon({ origin }: { origin: Origin }) {
  const [url, setUrl] = useState<string | null>(null);
  const key = JSON.stringify(origin);
  useEffect(() => {
    let live = true;
    api.packSummary(origin).then(
      (s) => live && setUrl(s?.iconUrl ?? null),
      () => {},
    );
    return () => {
      live = false;
    };
  }, [key]);
  return <ModIcon src={url} name={packTitle(origin)} size={36} />;
}

export function ModpacksPage() {
  const ui = gameUi(useShell((s) => s.game));
  const { profiles, current } = ui.profiles.useProfiles();
  const setView = useShell((s) => s.setView);
  const following = profiles.filter((p) => p.modpack);
  const [servers, setServers] = useState<PackServer[] | null>(null);
  const [server, setServer] = useState("");
  const [text, setText] = useState("");
  const [page, setPage] = useState(1);
  const [listing, setListing] = useState<PackListing | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    api.packServers(ui.id)
      .then((all) => {
        if (!live) return;
        const hosts = all.filter((s) => s.total != null);
        setServers(hosts);
        setServer((cur) => (hosts.some((h) => h.server === cur) ? cur : (hosts[0]?.server ?? "")));
      })
      .catch((e) => live && setError(errorText(e)));
    return () => {
      live = false;
    };
    // Following a modpack can add mod sources, and with them servers.
  }, [ui.id, profiles]);

  useEffect(() => {
    if (!server) return;
    let live = true;
    const timer = window.setTimeout(() => {
      api.packBrowse(ui.id, server, text, page)
        .then((l) => {
          if (!live) return;
          setListing(l);
          setError(null);
        })
        .catch((e) => live && setError(errorText(e)));
    }, 250);
    return () => {
      live = false;
      window.clearTimeout(timer);
    };
    // Again when profiles change: publishing or following changes what the list shows.
  }, [ui.id, server, text, page, profiles]);

  const addByLink = async () => {
    const link = await prompt("Follow a modpack", "Its Subscribe in Strata link, or the address of its page", "");
    if (link?.trim()) await usePacks.getState().offerModpack(link.trim());
  };
  const open = async (id: string) => {
    if (id !== current && !(await switchProfile(ui, id))) return;
    setView(ui.pages[0].id);
  };
  const followers = (m: PackSummary) =>
    following.filter((p) => !p.publishes && p.modpack?.kind === "modhost" && p.modpack.server === server && p.modpack.owner.toLowerCase() === m.owner.toLowerCase() && p.modpack.name.toLowerCase() === m.name.toLowerCase());
  const pages = listing ? Math.max(1, Math.ceil(listing.total / Math.max(1, listing.perPage))) : 1;

  return (
    <>
      <Toolbar>
        <h1>Modpacks</h1>
        <span className="dim">A profile that follows a modpack gets its mods and settings, and its updates as they come out.</span>
        <span className="grow" />
        <button className="btn" onClick={addByLink}>
          <Link2 size={14} /> Follow by link…
        </button>
        <button className="btn" onClick={() => useAuthor.getState().setPublishing(current ?? "")}>
          <Upload size={14} /> Publish a profile…
        </button>
      </Toolbar>
      <div className="page">
        {following.length > 0 && (
          <div className="settings-section">
            <div className="section-title">Your modpack profiles</div>
            <div className="grid-cards">
              {following.map((p) => (
                <div key={p.id} className={`card${p.id === current ? " current" : ""}`}>
                  <div className="card-head">
                    <PackIcon origin={p.modpack!} />
                    <div className="grow" style={{ minWidth: 0 }}>
                      <h3 className="ellipsis">{p.name}</h3>
                      <div className="faint ellipsis" style={{ fontSize: 12 }}>
                        {p.publishes ? "Publishes" : "Follows"} {packTitle(p.modpack!)}
                      </div>
                    </div>
                    <button className="btn small" onClick={() => open(p.id)}>
                      Open
                    </button>
                  </div>
                  <Makeup game={ui.id} profile={p} />
                </div>
              ))}
            </div>
          </div>
        )}

        <div className="section-title">Find modpacks</div>
        {servers === null && !error && <div className="faint">Looking for Strata Mod Host servers…</div>}
        {servers?.length === 0 && (
          <div className="dim">
            Modpacks are shared on Strata Mod Host servers. Add one under Settings → Strata Mod Host, or follow a modpack with the Subscribe in Strata button on its page.
            {ui.modpacks?.elsewhere && ` ${ui.modpacks.elsewhere}`}
          </div>
        )}
        {error && <div className="sev-warning">{error}</div>}
        {!!servers?.length && (
          <>
            <div className="row" style={{ gap: 8, margin: "4px 0 12px" }}>
              {servers.length > 1 && (
                <select
                  className="select"
                  value={server}
                  onChange={(e) => {
                    setServer(e.target.value);
                    setPage(1);
                  }}
                >
                  {servers.map((s) => (
                    <option key={s.server} value={s.server}>
                      {s.name} ({s.total})
                    </option>
                  ))}
                </select>
              )}
              <div className="search">
                <Search size={14} />
                <input
                  className="input"
                  placeholder={servers.length > 1 ? "Search modpacks…" : `Search ${servers[0].name}'s modpacks…`}
                  value={text}
                  onChange={(e) => {
                    setText(e.target.value);
                    setPage(1);
                  }}
                />
              </div>
              <span className="grow" />
              {listing && (
                <span className="faint">
                  {plural(listing.total, "modpack")}
                </span>
              )}
            </div>
            {listing?.modpacks.length === 0 && <div className="faint">{text.trim() ? "No modpack matches." : "No modpacks here yet."}</div>}
            <div className="grid-cards">
              {listing?.modpacks.map((m) => {
                const mine = followers(m);
                return (
                  <div key={`${m.owner}/${m.name}`} className="card">
                    <div className="card-head">
                      <ModIcon src={m.iconUrl} name={m.name} size={40} />
                      <div className="grow" style={{ minWidth: 0 }}>
                        <h3 className="ellipsis">{m.name.replace(/_/g, " ")}</h3>
                        <div className="faint" style={{ fontSize: 12 }}>
                          by {m.owner} · version {m.latestRevision} · updated {timeAgo(Date.parse(m.dateUpdated) / 1000)}
                        </div>
                      </div>
                      <button className="btn ghost icon" title="Open its page" onClick={() => api.openUrl(m.pageUrl)}>
                        <ExternalLink size={14} />
                      </button>
                    </div>
                    {m.description && <div className="dim">{m.description}</div>}
                    {m.latest?.changelog && <div className="faint ellipsis">Latest: {m.latest.changelog}</div>}
                    <div className="row">
                      <button className="btn primary" disabled={!m.latestRevision} onClick={() => usePacks.getState().offerModpack(packLink(server, m.owner, m.name))}>
                        Follow
                      </button>
                      {mine.length > 0 && <span className="faint ellipsis">Followed by {mine.map((p) => p.name).join(", ")}</span>}
                    </div>
                  </div>
                );
              })}
            </div>
            {pages > 1 && (
              <div className="row" style={{ justifyContent: "center", marginTop: 14 }}>
                <button className="btn small ghost icon" disabled={page <= 1} onClick={() => setPage(page - 1)} title="Previous page">
                  <ChevronLeft size={14} />
                </button>
                <span className="faint">
                  Page {page} of {pages}
                </span>
                <button className="btn small ghost icon" disabled={page >= pages} onClick={() => setPage(page + 1)} title="Next page">
                  <ChevronRight size={14} />
                </button>
              </div>
            )}
          </>
        )}
      </div>
    </>
  );
}

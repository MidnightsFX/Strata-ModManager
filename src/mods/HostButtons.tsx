import { useEffect, useState } from "react";
import { ExternalLink, ThumbsUp } from "lucide-react";
import { api, type GameId, type ModLike, type ModRef } from "../api";
import { useShell } from "../shell/store";

/** What a site calls a like, before and after giving it. */
const VERBS: Record<string, [string, string]> = {
  nexus: ["Endorse", "Endorsed"],
  workshop: ["Vote up", "Voted up"],
  modrinth: ["Follow", "Following"],
};

/** Sites with no likes at all, where the button only opens the page. */
const NO_LIKES = ["curseforge"];

async function openPage(game: GameId, fetch: ModRef, host: string) {
  const url = await useShell.getState().run("Finding its page…", () => api.sourcePage(game, fetch));
  if (url) await api.openUrl(url);
  else if (url === null) useShell.getState().toast("error", `${host} has no page for it.`);
}

/** The mod's page on the site it came from, which the website its author gave may not be. */
export function PageButton({ game, fetch, host }: { game: GameId; fetch: ModRef; host: string }) {
  return (
    <button className="btn ghost icon" title={`Open its page on ${host}`} onClick={() => openPage(game, fetch, host)}>
      <ExternalLink size={15} />
    </button>
  );
}

/**
 * Likes the mod on the site it came from. A site Strata cannot like it on gets its page opened
 * instead. With `label`, a text button rather than an icon.
 */
export function LikeButton(props: { game: GameId; fetch: ModRef; version?: string | null; host: string; label?: boolean }) {
  const { game, fetch, host } = props;
  const [like, setLike] = useState<ModLike | null>(null);
  const shell = useShell.getState;

  useEffect(() => {
    let live = true;
    setLike(null);
    api
      .sourceLike(game, fetch)
      .then((l) => live && setLike(l))
      .catch((e) => live && setLike({ here: false, liked: null, undo: false, why: String(e) }));
    return () => {
      live = false;
    };
  }, [game, fetch.source, fetch.id]);

  const [verb, done] = VERBS[fetch.source] ?? ["Like", "Liked"];
  const liked = !!like?.here && like.liked === true;
  const onSite = NO_LIKES.includes(fetch.source) ? `Open its ${host} page` : `${verb} it on its ${host} page`;
  const title = !like?.here
    ? [like ? onSite : `${verb} on ${host}`, like?.why].filter(Boolean).join("\n")
    : liked
      ? `${done} on ${host}${like.undo ? ". Click to take it back." : ""}`
      : `${verb} on ${host}`;

  const click = async () => {
    if (!like) return;
    if (!like.here) {
      await openPage(game, fetch, host);
      if (like.why) shell().toast("info", like.why);
      return;
    }
    if (liked && !like.undo) {
      shell().toast("info", `Already ${done.toLowerCase()} on ${host}.`);
      return;
    }
    const next = await shell().run(`Asking ${host}…`, () => api.sourceSetLike(game, fetch, props.version ?? null, !liked));
    if (next) setLike(next);
  };

  const icon = <ThumbsUp size={props.label ? 14 : 15} fill={liked ? "currentColor" : "none"} />;
  return props.label ? (
    <button className={`btn${liked ? " liked" : ""}`} title={title} onClick={click}>
      {icon} {liked ? done : verb}
    </button>
  ) : (
    <button className={`btn ghost icon${liked ? " liked" : ""}`} title={title} onClick={click}>
      {icon}
    </button>
  );
}

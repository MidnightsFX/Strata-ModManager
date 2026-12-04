import { useEffect, useState } from "react";
import { create } from "zustand";
import { Check, ExternalLink, Loader2 } from "lucide-react";
import { api, errorText, type GameId, type Pending } from "../api";
import { Modal } from "../components/ui";
import { useShell } from "../shell/store";
import { gameUi } from "../games/registry";

interface PendingState {
  game: GameId | null;
  profile: string | null;
  items: Pending[];
}

const usePending = create<PendingState>(() => ({ game: null, profile: null, items: [] }));

/** Offers the downloads only the user can start, to install into the profile. */
export function showPending(game: GameId, profile: string, items: Pending[]) {
  if (items.length) usePending.setState({ game, profile, items });
}

export function PendingHost() {
  const { game, profile, items } = usePending();
  const [found, setFound] = useState<(string | null)[]>([]);
  const [installed, setInstalled] = useState<boolean[]>([]);
  const [busy, setBusy] = useState<number | null>(null);

  useEffect(() => {
    setFound([]);
    setInstalled([]);
    if (!items.some((i) => i.fileName)) return;
    let live = true;
    const look = () =>
      api
        .sourcePendingFind(items)
        .then((f) => live && setFound(f))
        .catch(() => {});
    look();
    const t = window.setInterval(look, 2000);
    return () => {
      live = false;
      window.clearInterval(t);
    };
  }, [items]);

  if (!game || !profile || !items.length) return null;
  const close = () => usePending.setState({ game: null, profile: null, items: [] });
  const install = async (i: number) => {
    setBusy(i);
    try {
      const r = await api.modsInstallFile(game, profile, items[i].ref, found[i]!);
      gameUi(game).mods?.store.getState().applyResult(r);
      setInstalled((d) => Object.assign([...d], { [i]: true }));
    } catch (e) {
      useShell.getState().toast("error", errorText(e));
    } finally {
      setBusy(null);
    }
  };
  const findsFiles = items.some((i) => i.fileName);
  const nexus = items.some((i) => i.ref.source === "nexus");

  return (
    <Modal
      title="Download these on their sites"
      wide
      onClose={close}
      footer={
        <>
          {items.length > 1 && (
            <button className="btn" onClick={() => items.forEach((p) => api.openUrl(p.pageUrl))}>
              <ExternalLink size={13} /> Open all pages
            </button>
          )}
          <button className="btn primary" onClick={close}>
            Done
          </button>
        </>
      }
    >
      <p className="dim" style={{ marginTop: 0 }}>
        Only their sites hand out these files. Download each one on its page.
        {nexus && " On Nexus Mods, Mod Manager Download sends the file straight back here."}
        {findsFiles && " Files you download are found in your Downloads folder, ready to install."}
      </p>
      <div className="col" style={{ gap: 6 }}>
        {items.map((p, i) => (
          <div key={`${p.ref.source}:${p.ref.id}:${p.ref.version}`} className="row">
            <div className="grow" style={{ minWidth: 0 }}>
              <div className="ellipsis">{p.name}</div>
              {p.fileName && <div className="faint mono ellipsis" style={{ fontSize: 11.5 }}>{p.fileName}</div>}
            </div>
            {installed[i] ? (
              <span className="chip good">
                <Check size={11} /> Installed
              </span>
            ) : found[i] ? (
              <button className="btn small primary" disabled={busy !== null} onClick={() => install(i)} title={found[i]!}>
                {busy === i && <Loader2 size={12} className="spin" />} Install
              </button>
            ) : (
              <>
                {p.fileName && <span className="faint" style={{ fontSize: 12 }}>Not downloaded yet</span>}
                <button className="btn small" onClick={() => api.openUrl(p.pageUrl)}>
                  <ExternalLink size={12} /> Open page
                </button>
              </>
            )}
          </div>
        ))}
      </div>
    </Modal>
  );
}

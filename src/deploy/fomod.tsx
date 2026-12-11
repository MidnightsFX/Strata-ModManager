import { useEffect, useState } from "react";
import { create } from "zustand";
import { listen } from "@tauri-apps/api/event";
import { convertFileSrc } from "@tauri-apps/api/core";
import { ChevronLeft, ChevronRight, Loader2, PackageCheck } from "lucide-react";
import { errorText, type GameId } from "../api";
import { Modal } from "../components/ui";
import { useShell } from "../shell/store";
import type { FomodGroupKind } from "../bindings/FomodGroupKind";
import type { FomodGroupView } from "../bindings/FomodGroupView";
import type { FomodOptionView } from "../bindings/FomodOptionView";
import type { DeployApi, FomodView, FomodWaiting, Selections } from "./api";

type Answers = Pick<DeployApi, "fomodWaiting" | "fomodView" | "fomodAnswer">;

const RULES: Record<FomodGroupKind, string> = {
  exactlyOne: "Choose one",
  atMostOne: "Choose one, or none",
  atLeastOne: "Choose at least one",
  all: "All of these are installed",
  any: "Choose any",
};

const single = (k: FomodGroupKind) => k === "exactlyOne" || k === "atMostOne";

/** The group's choices after the user clicked option `i`. */
function toggled(g: FomodGroupView, i: number): number[] {
  const on = g.options.flatMap((o, n) => (o.selected ? [n] : []));
  if (single(g.kind)) return on.includes(i) && g.kind === "atMostOne" ? [] : [i];
  return on.includes(i) ? on.filter((n) => n !== i) : [...on, i].sort((a, b) => a - b);
}

function satisfied(g: FomodGroupView): boolean {
  const n = g.options.filter((o) => o.selected).length;
  return g.kind === "exactlyOne" ? n === 1 : g.kind === "atLeastOne" ? n >= 1 : true;
}

/**
 * Answers the installers of mods being installed: an install waits in the backend until the
 * user picks their options here, or cancels.
 */
export function fomodHost(game: GameId, sk: Answers) {
  const useQueue = create<{ waiting: FomodWaiting[] }>(() => ({ waiting: [] }));
  const add = (w: FomodWaiting) => useQueue.setState((s) => (s.waiting.some((x) => x.session === w.session) ? s : { waiting: [...s.waiting, w] }));
  const done = (session: number) => useQueue.setState((s) => ({ waiting: s.waiting.filter((x) => x.session !== session) }));
  let listening = false;

  return function FomodHost() {
    const first = useQueue((s) => s.waiting[0]);

    useEffect(() => {
      if (listening) return;
      listening = true;
      listen<FomodWaiting>("fomod", (e) => e.payload.game === game && add(e.payload));
      // An install may already be waiting, from before this window loaded.
      sk.fomodWaiting()
        .then((list) => list.forEach(add))
        .catch(() => {});
    }, []);

    return first ? <FomodDialog key={first.session} waiting={first} sk={sk} onDone={() => done(first.session)} /> : null;
  };
}

function FomodDialog({ waiting, sk, onDone }: { waiting: FomodWaiting; sk: Answers; onDone: () => void }) {
  const [view, setView] = useState<FomodView | null>(null);
  const [step, setStep] = useState(0);
  const [focus, setFocus] = useState<FomodOptionView | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [sending, setSending] = useState(false);

  const show = async (sel: Selections) => {
    try {
      const v = await sk.fomodView(waiting.session, sel);
      setView(v);
      setError(null);
    } catch (e) {
      setError(errorText(e));
    }
  };

  useEffect(() => {
    void show(waiting.selections);
  }, []);

  const answer = async (sel: Selections | null) => {
    setSending(true);
    try {
      await sk.fomodAnswer(waiting.session, sel);
    } catch (e) {
      useShell.getState().toast("error", errorText(e));
    }
    onDone();
  };

  const cancel = () => void answer(null);
  const title = (
    <span className="row" style={{ gap: 8 }}>
      <PackageCheck size={16} /> Install {view?.name || waiting.name}
    </span>
  );

  if (!view) {
    return (
      <Modal title={title} onClose={cancel} footer={<button className="btn ghost" onClick={cancel}>Cancel</button>}>
        {error ? <div className="sev-error">{error}</div> : <div className="dim row"><Loader2 size={14} className="spin" /> Reading the installer…</div>}
      </Modal>
    );
  }

  const at = Math.min(step, Math.max(view.steps.length - 1, 0));
  const current = view.steps[at];
  const last = at >= view.steps.length - 1;
  const ok = !current || current.groups.every(satisfied);
  const pick = (gi: number, g: FomodGroupView, i: number) => {
    if (!current || g.options[i].locked) return;
    setFocus(g.options[i]);
    void show({ ...view.selections, [`${current.index}.${gi}`]: toggled(g, i) });
  };
  const preview = focus ?? current?.groups.flatMap((g) => g.options).find((o) => o.selected && (o.image || o.description)) ?? null;
  const image = preview?.image ?? view.image;

  return (
    <Modal
      title={title}
      onClose={cancel}
      footer={
        <>
          <span className="faint grow" style={{ fontSize: 12 }}>
            {view.steps.length > 1 && `Step ${at + 1} of ${view.steps.length}`}
          </span>
          <button className="btn ghost" disabled={sending} onClick={cancel}>
            Cancel
          </button>
          {at > 0 && (
            <button className="btn" disabled={sending} onClick={() => (setStep(at - 1), setFocus(null))}>
              <ChevronLeft size={14} /> Back
            </button>
          )}
          {last ? (
            <button className="btn primary" disabled={sending || !ok} onClick={() => void answer(view.selections)}>
              {sending && <Loader2 size={13} className="spin" />} Install
            </button>
          ) : (
            <button className="btn primary" disabled={!ok} onClick={() => (setStep(at + 1), setFocus(null))}>
              Next <ChevronRight size={14} />
            </button>
          )}
        </>
      }
    >
      <div className="fomod">
        <div className="fomod-choices">
          {view.unmet && <div className="sev-warning">{view.unmet}</div>}
          {error && <div className="sev-error">{error}</div>}
          {current ? (
            <>
              {current.name && <div className="fomod-step">{current.name}</div>}
              {current.groups.map((g, gi) => (
                <div key={gi} className="fomod-group">
                  <div className="section-title">
                    {g.name} <span className="fomod-rule">· {RULES[g.kind]}</span>
                  </div>
                  {g.options.map((o, i) => (
                    <label
                      key={i}
                      className={`check fomod-option${o.locked ? " locked" : ""}${o.kind === "notUsable" ? " unusable" : ""}`}
                      onMouseEnter={() => setFocus(o)}
                    >
                      <input type={single(g.kind) ? "radio" : "checkbox"} checked={o.selected} disabled={o.locked} onChange={() => pick(gi, g, i)} />
                      <span className="grow">{o.name}</span>
                      {o.kind === "recommended" && <span className="chip tiny accent">Recommended</span>}
                      {o.kind === "required" && <span className="chip tiny">Required</span>}
                      {o.kind === "notUsable" && <span className="chip tiny bad">Not usable</span>}
                    </label>
                  ))}
                </div>
              ))}
            </>
          ) : (
            <div className="dim">This installer asks nothing. Install puts in its files.</div>
          )}
        </div>
        <div className="fomod-preview">
          {image && <img key={image} src={convertFileSrc(image)} alt="" onError={(e) => (e.currentTarget.style.display = "none")} />}
          {preview ? (
            <>
              <b>{preview.name}</b>
              <div className="description">{preview.description || <span className="faint">No description.</span>}</div>
            </>
          ) : (
            <div className="faint">Point at an option to read about it.</div>
          )}
        </div>
      </div>
    </Modal>
  );
}

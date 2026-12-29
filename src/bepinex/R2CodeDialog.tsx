import { useEffect, useState } from "react";
import { Copy, Loader2, Upload } from "lucide-react";
import { errorText } from "../api";
import { useShell } from "../shell/store";
import { Modal } from "../components/ui";
import type { MakeCodeProps } from "../games/registry";
import { plural, someOf } from "../modpacks/follow";
import { ModNotes } from "../modpacks/PublishDialogs";
import type { Bep } from "./store";
import type { R2CodePlan } from "./api";

/** Says what an r2modman or Gale code would upload, then uploads it and shows the code. */
export function R2CodeDialog({ b, name, request, note, onBack, onClose }: MakeCodeProps & { b: Bep }) {
  const [plan, setPlan] = useState<R2CodePlan | null>(null);
  const [code, setCode] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    b.api.r2CodePlan(request).then(
      (p) => live && setPlan(p),
      (e) => live && setError(errorText(e)),
    );
    return () => {
      live = false;
    };
  }, [b, request]);

  const upload = async () => {
    const c = await useShell.getState().run(`Uploading to ${plan!.host}…`, () => b.api.makeR2Code(request));
    if (c) setCode(c);
  };
  const copy = async () => {
    await navigator.clipboard.writeText(code!);
    useShell.getState().toast("success", "Code copied.");
  };

  return (
    <Modal
      wide
      title={code ? `The r2modman/Gale code of ${name}` : `Upload ${name} for an r2modman/Gale code`}
      onClose={onClose}
      footer={
        <>
          <button className="btn ghost" onClick={onBack}>
            Back
          </button>
          {code ? (
            <button className="btn primary" onClick={copy}>
              <Copy size={14} /> Copy code
            </button>
          ) : (
            <button className="btn primary" disabled={!plan} onClick={upload}>
              <Upload size={14} /> Upload{plan && ` to ${plan.host}`}
            </button>
          )}
        </>
      }
    >
      {!plan && !error && (
        <div className="faint row">
          <Loader2 size={14} className="spin" /> Looking up the mods…
        </div>
      )}
      {plan && code && (
        <>
          <div className="dim">{plan.onlyHexium.length ? "Gale and Strata" : "r2modman, Gale and Strata"} can import this code. {plan.host} decides how long it keeps it.</div>
          <input className="input mono selectable" style={{ width: "100%" }} readOnly value={code} onFocus={(e) => e.target.select()} />
        </>
      )}
      {plan && !code && (
        <>
          <div className="dim">
            This uploads the profile's name, its list of {plural(plan.mods, "mod")} and {plan.files ? `the settings chosen from ${plural(plan.files, "file")}` : "no settings"} to {plan.host}. Anyone with the code can read them, and Strata cannot delete them afterwards.
          </div>
          {plan.onlyHexium.length > 0 && (
            <div className="sev-warning">
              r2modman cannot read this code, because only Hexium has {someOf(plan.onlyHexium)}. For a code it can read, go back, pick Choose… and leave {plan.onlyHexium.length === 1 ? "it" : "them"} out.
            </div>
          )}
          {note}
          {plan.leftOut.length > 0 && (
            <div className="plan-list" style={{ maxHeight: 200 }}>
              <ModNotes title="Can't be in this code" mods={plan.leftOut} />
            </div>
          )}
        </>
      )}
      {error && <div className="sev-warning">{error}</div>}
    </Modal>
  );
}

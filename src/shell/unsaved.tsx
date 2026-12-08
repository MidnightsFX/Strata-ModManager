import { useEffect, useRef } from "react";
import { choose } from "../components/ui";
import { useShell, type Unsaved } from "./store";

/** While `what` is set, the page has unsaved edits to it: the unsaved bar shows, Ctrl+S saves, and
 * leaving the page, profile or game, or closing the app, asks first. */
export function useUnsaved(what: string | null, save: () => Promise<boolean>, discard: () => void) {
  const latest = useRef({ save, discard });
  latest.current = { save, discard };
  useEffect(() => {
    if (!what) return;
    const u: Unsaved = {
      what,
      save: async () => {
        const ok = await latest.current.save();
        if (ok) release(u);
        return ok;
      },
      discard: () => {
        latest.current.discard();
        release(u);
      },
      ask: async () => {
        const answer = await choose("Unsaved changes", `Your changes to ${what} are not saved.`, [
          { label: "Discard", value: "discard", kind: "danger" },
          { label: "Save", value: "save", kind: "primary" },
        ]);
        if (answer === "save") return u.save();
        if (answer === "discard") u.discard();
        return answer === "discard";
      },
    };
    useShell.setState({ unsaved: u });
    return () => release(u);
  }, [what]);
}

// Released at once rather than when the page re-renders clean, so a second check in the same
// action does not ask again.
function release(u: Unsaved) {
  if (useShell.getState().unsaved === u) useShell.setState({ unsaved: null });
}

export function UnsavedBar() {
  const u = useShell((s) => s.unsaved);
  const busy = useShell((s) => !!s.busy);
  if (!u) return null;
  return (
    <div className="unsaved-bar">
      <span className="dirty-dot" />
      <span className="grow ellipsis">Unsaved changes to {u.what}</span>
      <button className="btn ghost" disabled={busy} onClick={u.discard}>
        Discard
      </button>
      <button className="btn primary" disabled={busy} onClick={() => u.save()} title="Save (Ctrl+S)">
        Save
      </button>
    </div>
  );
}

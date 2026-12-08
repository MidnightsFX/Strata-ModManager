import { useEffect, useMemo, useState, type Dispatch, type SetStateAction } from "react";
import { listen } from "@tauri-apps/api/event";
import { Check, Loader2 } from "lucide-react";
import { api, errorText, type GameId, type GameImport, type ImportCandidate } from "../api";
import { formatBytes } from "../format";
import { gameUi } from "../games/registry";

type Progress = { done: number; total: number; name: string };

/** What is ticked at first: every profile but those ValheimAutoTest made. */
export function firstChoice(candidates: ImportCandidate[]): Set<string> {
  return new Set(candidates.filter((c) => !c.test).map((c) => c.path));
}

/** "Gale and r2modman": the managers the profiles come from. */
export function managersOf(candidates: ImportCandidate[]): string {
  return [...new Set(candidates.map((c) => c.manager))].join(" and ");
}

/** Other managers' profiles grouped by game, each with a box; `chosen` holds the paths ticked. */
export function ImportPicker(props: { candidates: ImportCandidate[]; chosen: Set<string>; setChosen: Dispatch<SetStateAction<Set<string>>>; height?: number }) {
  const { candidates, chosen, setChosen } = props;
  const games = useMemo(() => {
    const by = new Map<GameId, ImportCandidate[]>();
    for (const c of candidates) by.set(c.game, [...(by.get(c.game) ?? []), c]);
    return [...by.entries()];
  }, [candidates]);
  const picked = candidates.filter((c) => chosen.has(c.path));
  const size = picked.reduce((n, c) => n + c.size, 0);
  const setAll = (list: ImportCandidate[], on: boolean) =>
    setChosen((chosen) => {
      const next = new Set(chosen);
      for (const c of list) {
        if (on) next.add(c.path);
        else next.delete(c.path);
      }
      return next;
    });

  return (
    <>
      {games.map(([game, list]) => (
        <div key={game}>
          <div className="row import-game">
            <img src={gameUi(game).logo} alt="" />
            <b>{list[0].gameName}</b>
            <span className="grow" />
            <a href="#" onClick={(e) => (e.preventDefault(), setAll(list, true))}>
              All
            </a>
            <a href="#" onClick={(e) => (e.preventDefault(), setAll(list, false))}>
              None
            </a>
          </div>
          <div className="plan-list" style={{ maxHeight: props.height ?? 280 }}>
            {list.map((c) => (
              <label key={c.path} className={`plan-item pick${chosen.has(c.path) ? " on" : ""}`}>
                <input type="checkbox" checked={chosen.has(c.path)} onChange={(e) => setAll([c], e.target.checked)} />
                <b className="grow ellipsis">{c.name}</b>
                {c.test && <span className="faint">test profile</span>}
                <span className="faint">{c.plugins} plugins</span>
                <span className="faint mono">{formatBytes(c.size) || "0 B"}</span>
                <span className="chip">{c.manager}</span>
              </label>
            ))}
          </div>
        </div>
      ))}
      <div className="faint">
        {picked.length ? (
          <>
            <Check size={12} /> {picked.length} chosen, {formatBytes(size) || "0 B"} to copy. Profiles left out can be imported later from Profiles → Import.
          </>
        ) : (
          "Choose the profiles to bring over."
        )}
      </div>
    </>
  );
}

/**
 * Copies the profiles `picked` in, with its progress, then reloads the games that got them.
 * Every profile in `offered` counts as offered, so the start-up question leaves it alone.
 */
export function useImport() {
  const [running, setRunning] = useState(false);
  const [progress, setProgress] = useState<Progress | null>(null);
  const [result, setResult] = useState<GameImport[] | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!running) return;
    const un = listen<Progress>("app-import", (e) => setProgress(e.payload));
    return () => {
      un.then((f) => f());
    };
  }, [running]);

  const run = async (picked: ImportCandidate[], offered: ImportCandidate[]) => {
    setRunning(true);
    setProgress({ done: 0, total: picked.length, name: picked[0]?.name ?? "" });
    let r: GameImport[] = [];
    try {
      r = await api.importProfiles(
        picked.map((c) => ({ game: c.game, path: c.path, name: c.name, manager: c.manager })),
        offered.map((c) => c.path),
      );
      setResult(r);
      for (const g of r) await gameUi(g.game).reload?.();
    } catch (e) {
      setError(errorText(e));
    }
    setRunning(false);
    return r;
  };

  return { running, progress, result, error, run };
}

export function ImportProgress({ progress }: { progress: Progress | null }) {
  const pct = progress && progress.total ? Math.round((progress.done / progress.total) * 100) : 0;
  return (
    <>
      <div className="row">
        <Loader2 size={15} className="spin" />
        <span>
          Copying {progress?.name} ({Math.min((progress?.done ?? 0) + 1, progress?.total ?? 1)} of {progress?.total})…
        </span>
      </div>
      <div className="progress-bar">
        <div style={{ width: `${pct}%` }} />
      </div>
      <div className="faint">Large profiles take a while.</div>
    </>
  );
}

/** What an import brought in and what it could not. */
export function ImportOutcome({ result, error }: { result: GameImport[] | null; error: string | null }) {
  const imported = result?.flatMap((g) => g.imported) ?? [];
  const failed = result?.flatMap((g) => g.failed) ?? [];
  const managed = imported.reduce((n, p) => n + p.managed, 0);
  return (
    <>
      {error && <div className="sev-warning">{error}</div>}
      {imported.length > 0 && (
        <div>
          Imported {imported.length} profile{imported.length === 1 ? "" : "s"}
          {managed ? `; Strata keeps ${managed} of their mods up to date` : ""}.
          {result?.some((g) => g.replacedStarter) ? " The empty Default profile made way for them." : ""}
        </div>
      )}
      {failed.length > 0 && <div className="sev-warning">Could not import: {failed.map(([n, why]) => `${n} (${why})`).join("; ")}</div>}
    </>
  );
}

/** The game that got the first imported profile. */
export function firstImported(result: GameImport[] | null): GameId | undefined {
  return result?.find((g) => g.imported.length)?.game;
}

import { useEffect, useMemo, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { Check, Loader2 } from "lucide-react";
import { api, errorText, type GameImport, type ImportCandidate } from "../api";
import { formatBytes } from "../format";
import { useShell } from "./store";
import { gameUi, switchGame } from "../games/registry";
import { Modal } from "../components/ui";

type Stage = "ask" | "importing" | "done";

/**
 * On start-up, offers to copy the profiles Gale and r2modman have on this computer, once per
 * profile. Profiles → Import does the same by hand later.
 */
export function ImportWelcome() {
  const booted = useShell((s) => s.booted);
  const shell = useShell();
  const [candidates, setCandidates] = useState<ImportCandidate[] | null>(null);
  const [chosen, setChosen] = useState<Set<string>>(new Set());
  const [stage, setStage] = useState<Stage>("ask");
  const [progress, setProgress] = useState<{ done: number; total: number; name: string } | null>(null);
  const [result, setResult] = useState<GameImport[] | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!booted) return;
    api
      .importCandidates(true)
      .then((c) => {
        if (!c.length) return;
        setCandidates(c);
        setChosen(new Set(c.filter((x) => !x.test).map((x) => x.path)));
      })
      .catch(() => {});
  }, [booted]);

  useEffect(() => {
    if (stage !== "importing") return;
    const un = listen<{ done: number; total: number; name: string }>("app-import", (e) => setProgress(e.payload));
    return () => {
      un.then((f) => f());
    };
  }, [stage]);

  const games = useMemo(() => {
    const by = new Map<string, ImportCandidate[]>();
    for (const c of candidates ?? []) by.set(c.gameName, [...(by.get(c.gameName) ?? []), c]);
    return [...by.entries()];
  }, [candidates]);

  if (!candidates) return null;
  const picked = candidates.filter((c) => chosen.has(c.path));
  const size = picked.reduce((n, c) => n + c.size, 0);
  const managers = [...new Set(candidates.map((c) => c.manager))].join(" and ");
  const toggle = (path: string, on: boolean) => {
    const next = new Set(chosen);
    if (on) next.add(path);
    else next.delete(path);
    setChosen(next);
  };

  const close = () => setCandidates(null);
  const never = async () => {
    await api.importNever().catch(() => {});
    close();
  };
  const start = async () => {
    setStage("importing");
    setProgress({ done: 0, total: picked.length, name: picked[0]?.name ?? "" });
    try {
      const r = await api.importProfiles(
        picked.map((c) => ({ game: c.game, path: c.path, name: c.name, manager: c.manager })),
        candidates.map((c) => c.path),
      );
      setResult(r);
      for (const g of r) await gameUi(g.game).reload?.();
    } catch (e) {
      setError(errorText(e));
    }
    setStage("done");
  };
  const showProfiles = async () => {
    close();
    const game = result?.find((g) => g.imported.length)?.game;
    if (game && game !== shell.game) await switchGame(game);
    shell.setView("profiles");
  };

  if (stage === "importing") {
    const pct = progress && progress.total ? Math.round((progress.done / progress.total) * 100) : 0;
    return (
      <Modal title="Importing your profiles" onClose={() => {}}>
        <div className="row">
          <Loader2 size={15} className="spin" />
          <span>
            Copying {progress?.name} ({Math.min((progress?.done ?? 0) + 1, progress?.total ?? 1)} of {progress?.total})…
          </span>
        </div>
        <div className="progress-bar">
          <div style={{ width: `${pct}%` }} />
        </div>
        <div className="faint">Large profiles take a while; the app can stay open in the meantime.</div>
      </Modal>
    );
  }

  if (stage === "done") {
    const imported = result?.flatMap((g) => g.imported) ?? [];
    const failed = result?.flatMap((g) => g.failed) ?? [];
    const managed = imported.reduce((n, p) => n + p.managed, 0);
    return (
      <Modal
        title={imported.length ? "Your profiles are here" : "Nothing was imported"}
        onClose={close}
        footer={
          <>
            <button className="btn ghost" onClick={close}>
              Close
            </button>
            {imported.length > 0 && (
              <button className="btn primary" onClick={showProfiles}>
                Show the profiles
              </button>
            )}
          </>
        }
      >
        {error && <div className="sev-warning">{error}</div>}
        {imported.length > 0 && (
          <div>
            Imported {imported.length} profile{imported.length === 1 ? "" : "s"}
            {managed ? `, with ${managed} mods that update from Thunderstore or Hexium` : ""}.
            {result?.some((g) => g.replacedStarter) ? " The empty Default profile made way for them." : ""}
          </div>
        )}
        {failed.length > 0 && (
          <div className="sev-warning">
            Could not import: {failed.map(([n, why]) => `${n} (${why})`).join("; ")}
          </div>
        )}
        <div className="dim">Pick one in the sidebar and press Launch. Profiles → Import brings in more whenever you like.</div>
      </Modal>
    );
  }

  return (
    <Modal
      wide
      title="Bring your mod profiles over?"
      onClose={close}
      footer={
        <>
          <button className="btn ghost" onClick={never}>
            Don't ask again
          </button>
          <span className="grow" />
          <button className="btn ghost" onClick={close}>
            Not now
          </button>
          <button className="btn primary" disabled={!picked.length} onClick={start}>
            Import {picked.length} profile{picked.length === 1 ? "" : "s"}
          </button>
        </>
      }
    >
      <div>
        {managers} {candidates.length === 1 ? "has a profile" : `have ${candidates.length} profiles`} on this computer. Importing them takes a moment:
      </div>
      <ol className="welcome-steps">
        <li>Each profile is copied here with its mods and their settings. {managers} keep{managers.includes(" and ") ? "" : "s"} theirs as they are.</li>
        <li>Mods from Thunderstore and Hexium update from here; your own builds show up as local mods.</li>
        <li>Then pick a profile in the sidebar and press Launch.</li>
      </ol>
      {games.map(([game, list]) => (
        <div key={game}>
          <div className="row" style={{ marginBottom: 6 }}>
            <b>{game}</b>
            <span className="grow" />
            <a href="#" onClick={(e) => (e.preventDefault(), setChosen(new Set([...chosen, ...list.map((c) => c.path)])))}>
              All
            </a>
            <a href="#" onClick={(e) => (e.preventDefault(), setChosen(new Set([...chosen].filter((p) => !list.some((c) => c.path === p)))))}>
              None
            </a>
          </div>
          <div className="plan-list" style={{ maxHeight: 280 }}>
            {list.map((c) => (
              <label key={c.path} className={`plan-item pick${chosen.has(c.path) ? " on" : ""}`}>
                <input type="checkbox" checked={chosen.has(c.path)} onChange={(e) => toggle(c.path, e.target.checked)} />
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
    </Modal>
  );
}

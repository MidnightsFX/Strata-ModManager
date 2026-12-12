import { useEffect, useState } from "react";
import { api, type ImportCandidate } from "../api";
import { useShell } from "./store";
import { switchGame } from "../games/registry";
import { Modal } from "../components/ui";
import { firstChoice, firstImported, ImportOutcome, ImportPicker, ImportProgress, managersOf, useImport } from "./imports";

/**
 * On start-up, offers to copy the profiles other mod managers have on this computer, once per
 * profile. The welcome setup offers them on the first start; Profiles → Import does the same by
 * hand later.
 */
export function ImportWelcome() {
  const booted = useShell((s) => s.booted);
  const shell = useShell();
  const [candidates, setCandidates] = useState<ImportCandidate[] | null>(null);
  const [chosen, setChosen] = useState<Set<string>>(new Set());
  const imp = useImport();

  useEffect(() => {
    if (!booted) return;
    api
      .importCandidates(true)
      .then((c) => {
        if (!c.length) return;
        setCandidates(c);
        setChosen(firstChoice(c));
      })
      .catch(() => {});
  }, [booted]);

  if (!candidates) return null;
  const picked = candidates.filter((c) => chosen.has(c.path));
  const managers = managersOf(candidates);

  const close = () => setCandidates(null);
  const never = async () => {
    await api.importNever().catch(() => {});
    close();
  };
  const showProfiles = async () => {
    close();
    const game = firstImported(imp.result);
    if (game && game !== shell.game) await switchGame(game);
    shell.setView("profiles");
  };

  if (imp.running) {
    return (
      <Modal title="Importing your profiles" onClose={() => {}}>
        <ImportProgress progress={imp.progress} />
      </Modal>
    );
  }

  if (imp.result || imp.error) {
    const any = !!firstImported(imp.result);
    return (
      <Modal
        title={any ? "Your profiles are here" : "Nothing was imported"}
        onClose={close}
        footer={
          <>
            <button className="btn ghost" onClick={close}>
              Close
            </button>
            {any && (
              <button className="btn primary" onClick={showProfiles}>
                Show the profiles
              </button>
            )}
          </>
        }
      >
        <ImportOutcome result={imp.result} error={imp.error} />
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
          <button className="btn primary" disabled={!picked.length} onClick={() => imp.run(picked, candidates)}>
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
        <li>Mods from Thunderstore and the other sites update from here; your own builds show up as local mods.</li>
        <li>Then pick a profile in the sidebar and press Launch.</li>
      </ol>
      <ImportPicker candidates={candidates} chosen={chosen} setChosen={setChosen} />
    </Modal>
  );
}

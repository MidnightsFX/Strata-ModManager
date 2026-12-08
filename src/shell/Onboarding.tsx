import { useRef, useState, type Dispatch, type ReactNode, type SetStateAction } from "react";
import { ArrowLeft, Check, Compass, Gamepad2, Layers, Loader2, Play, Settings2, Users } from "lucide-react";
import logo from "../assets/logo.png";
import { api, errorText, type GameId, type GameInfo, type ImportCandidate } from "../api";
import { useShell } from "./store";
import { gameUi } from "../games/registry";
import { Switch } from "../components/parts";
import { firstChoice, firstImported, ImportOutcome, ImportPicker, ImportProgress, managersOf, useImport } from "./imports";

type Step = "games" | "import" | "tour";

const STEPS: [Step, string][] = [
  ["games", "Games"],
  ["import", "Profiles"],
  ["tour", "Get started"],
];

/** At the first start the games found are on; run again, the setup starts from the games that are on now. */
function firstOn(games: GameInfo[], again: boolean): Set<GameId> {
  if (again) return new Set(games.filter((g) => g.enabled).map((g) => g.id));
  const found = games.filter((g) => g.installed);
  return new Set((found.length ? found : games).map((g) => g.id));
}

/**
 * The welcome setup, in place of the app: which games Strata shows, the profiles other mod
 * managers have for them, and a short tour. It shows at the first start, and from Settings → Games.
 */
export function Onboarding() {
  const again = useShell((s) => s.onboarding) === "again";
  const games = useShell((s) => s.games);
  const endOnboarding = useShell((s) => s.endOnboarding);
  const [step, setStep] = useState<Step>("games");
  const [on, setOn] = useState<Set<GameId>>(() => firstOn(games, again));
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [candidates, setCandidates] = useState<ImportCandidate[] | null>(null);
  const [chosen, setChosen] = useState<Set<string>>(new Set());
  const imp = useImport();
  // Going back while profiles are looked for drops what that search finds.
  const search = useRef(0);

  const found = games.filter((g) => g.installed);
  const missing = games.filter((g) => !g.installed);
  const picked = candidates?.filter((c) => chosen.has(c.path)) ?? [];
  const imported = !!imp.result || !!imp.error;

  const finish = async () => {
    setBusy(true);
    const show = firstImported(imp.result);
    await endOnboarding(show);
    if (show) await useShell.getState().setView("profiles");
  };

  const toProfiles = async () => {
    setBusy(true);
    setError(null);
    try {
      await api.setGames(games.filter((g) => !on.has(g.id)).map((g) => g.id));
    } catch (e) {
      setError(errorText(e));
      setBusy(false);
      return;
    }
    setBusy(false);
    if (imported) return setStep("import");
    const id = ++search.current;
    setCandidates(null);
    setStep("import");
    const c = await api.importCandidates(false).catch(() => [] as ImportCandidate[]);
    if (id !== search.current) return;
    setCandidates(c);
    setChosen(firstChoice(c));
    if (!c.length) setStep("tour");
  };

  const skipImport = async () => {
    // Offered here counts as offered: the start-up question does not bring them up again.
    if (candidates?.length) await api.importProfiles([], candidates.map((c) => c.path)).catch(() => {});
    setStep("tour");
  };

  const back = () => {
    search.current++;
    setStep(step === "tour" && candidates?.length ? "import" : "games");
  };

  let body: ReactNode;
  let foot: ReactNode;
  if (step === "games") {
    body = (
      <>
        <p className="dim">
          Strata looked for the games it supports on this computer. {found.length ? "Those it found are ready to mod now. " : ""}Each game you keep on gets a button in the strip on
          the left; you can change this later in Settings → Games.
        </p>
        {found.length > 0 && <GameList title="Found on this computer" games={found} on={on} setOn={setOn} />}
        {missing.length > 0 && <GameList title={found.length ? "Not found" : "Not found on this computer"} games={missing} on={on} setOn={setOn} />}
        {error && <div className="sev-warning">{error}</div>}
      </>
    );
    foot = (
      <>
        <button className="btn ghost" disabled={busy} onClick={() => endOnboarding()}>
          {again ? "Cancel" : "Skip setup"}
        </button>
        <span className="grow" />
        <span className="faint">{on.size ? `${on.size} of ${games.length} games on` : "Turn on at least one game"}</span>
        <button className="btn primary" disabled={busy || !on.size} onClick={toProfiles}>
          Next
        </button>
      </>
    );
  } else if (step === "import") {
    const managers = managersOf(candidates ?? []);
    body = !candidates ? (
      <div className="row dim">
        <Loader2 size={15} className="spin" /> Looking for profiles in other mod managers…
      </div>
    ) : imp.running ? (
      <ImportProgress progress={imp.progress} />
    ) : imported ? (
      <>
        <ImportOutcome result={imp.result} error={imp.error} />
        <div className="dim">The sidebar shows the profile in use; Profiles → Import brings in more whenever you like.</div>
      </>
    ) : (
      <>
        <p className="dim">
          {managers} {candidates.length === 1 ? "has a profile" : `have ${candidates.length} profiles`} for your games. Choose the ones to copy into Strata, with their mods and
          settings; {managers} keep{managers.includes(" and ") ? "" : "s"} theirs as they are.
        </p>
        <ImportPicker candidates={candidates} chosen={chosen} setChosen={setChosen} height={240} />
      </>
    );
    foot = imported ? (
      <>
        <span className="grow" />
        <button className="btn primary" onClick={() => setStep("tour")}>
          Next
        </button>
      </>
    ) : (
      <>
        <button className="btn ghost" disabled={imp.running} onClick={back}>
          <ArrowLeft size={14} /> Back
        </button>
        <span className="grow" />
        <button className="btn ghost" disabled={!candidates || imp.running} onClick={skipImport}>
          Skip
        </button>
        <button className="btn primary" disabled={!picked.length || imp.running} onClick={() => imp.run(picked, candidates ?? [])}>
          Import {picked.length} profile{picked.length === 1 ? "" : "s"}
        </button>
      </>
    );
  } else {
    const unset = games.filter((g) => on.has(g.id) && !g.installed).map((g) => g.name);
    body = (
      <>
        <p className="dim">Strata is ready. A quick look around:</p>
        <ul className="tour-list">
          <Tour icon={<Gamepad2 size={16} />} title="Games">
            The strip on the far left has a button for each game you turned on. Drag them into the order you like; a badge shows a game's problems or updates.
          </Tour>
          <Tour icon={<Users size={16} />} title="Profiles">
            Each profile is its own set of mods. The sidebar shows the one in use: switch it there, or make and import more on the Profiles page.
          </Tour>
          <Tour icon={<Layers size={16} />} title="Mods">
            Turn mods on and off, put them in order where the game needs one, and see what is missing or out of date.
          </Tour>
          <Tour icon={<Compass size={16} />} title="Browse">
            Find new mods in the places each game's mods come from, and install them into the profile in use.
          </Tour>
          <Tour icon={<Play size={16} />} title="Launch">
            The button at the foot of the sidebar starts the game with the profile's mods.
          </Tour>
          <Tour icon={<Settings2 size={16} />} title="Settings">
            Game folders and mod sources. Settings → Games runs this setup again.
          </Tour>
        </ul>
        {unset.length > 0 && (
          <div className="faint">
            Strata did not find {unset.join(" or ")}: set {unset.length === 1 ? "its folder in its" : "their folders in their"} Settings.
          </div>
        )}
      </>
    );
    foot = (
      <>
        {!imported && (
          <button className="btn ghost" disabled={busy} onClick={back}>
            <ArrowLeft size={14} /> Back
          </button>
        )}
        <span className="grow" />
        <button className="btn primary" disabled={busy} onClick={finish}>
          Start modding
        </button>
      </>
    );
  }

  const at = STEPS.findIndex(([s]) => s === step);
  return (
    <div className="onboarding">
      <div className="onboarding-card">
        <div className="onboarding-head">
          <img src={logo} alt="" />
          <div className="grow">
            <h1>{again ? "Set up Strata" : "Welcome to Strata"}</h1>
            <div className="faint">{again ? "Choose your games again and bring in more profiles." : "Two quick choices, then you can start modding."}</div>
          </div>
        </div>
        <ol className="onboarding-steps">
          {STEPS.map(([s, label], i) => (
            <li key={s} className={i === at ? "on" : i < at ? "done" : ""}>
              <span>{i < at ? <Check size={12} /> : i + 1}</span>
              {label}
            </li>
          ))}
        </ol>
        <div className="onboarding-body">{body}</div>
        <div className="onboarding-foot">{foot}</div>
      </div>
    </div>
  );
}

function GameList(props: { title: string; games: GameInfo[]; on: Set<GameId>; setOn: Dispatch<SetStateAction<Set<GameId>>> }) {
  const set = (id: GameId, v: boolean) =>
    props.setOn((on) => {
      const next = new Set(on);
      if (v) next.add(id);
      else next.delete(id);
      return next;
    });
  return (
    <div>
      <div className="plan-group" style={{ padding: "0 0 6px" }}>
        {props.title}
      </div>
      <div className="source-list game-picks">
        {props.games.map((g) => {
          const ui = gameUi(g.id);
          const isOn = props.on.has(g.id);
          return (
            <div key={g.id} className={`game-pick${g.installed ? "" : " missing"}`} onClick={() => set(g.id, !isOn)}>
              <img src={ui.logo} alt="" draggable={false} />
              <div className="grow" style={{ minWidth: 0 }}>
                <div className="row" style={{ gap: 8 }}>
                  <b>{g.name}</b>
                  {g.installed && <span className="chip good">Ready</span>}
                </div>
                <div className="dim">{ui.about}</div>
                {g.installed ? (
                  g.dir && (
                    <div className="mono faint ellipsis" title={g.dir}>
                      {g.dir}
                    </div>
                  )
                ) : (
                  <div className="faint">Turn it on to set its folder in its Settings.</div>
                )}
              </div>
              <Switch on={isOn} onChange={(v) => set(g.id, v)} title={isOn ? `Turn ${g.name} off` : `Turn ${g.name} on`} />
            </div>
          );
        })}
      </div>
    </div>
  );
}

function Tour({ icon, title, children }: { icon: ReactNode; title: string; children: ReactNode }) {
  return (
    <li>
      <span className="tour-icon">{icon}</span>
      <div>
        <b>{title}</b>
        <div className="dim">{children}</div>
      </div>
    </li>
  );
}

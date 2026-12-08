import { useShell } from "../shell/store";
import { SettingsSection } from "../pages/Settings";

/** Which games are on, and the welcome setup that changes them. */
export function GamesSettings() {
  const games = useShell((s) => s.games);
  const runOnboarding = useShell((s) => s.runOnboarding);
  const names = (on: boolean) => games.filter((g) => g.enabled === on).map((g) => g.name);
  const off = names(false);
  return (
    <SettingsSection title="Games" note="every game">
      <div className="field">
        <div className="field-label">Games shown</div>
        <div className="col" style={{ gap: 4 }}>
          <div className="row">
            <span className="grow">{names(true).join(", ")}</span>
            <button className="btn" onClick={runOnboarding}>
              Run setup again…
            </button>
          </div>
          <div className="field-help">
            {off.length ? `Turned off: ${off.join(", ")}. ` : ""}The setup from the first start turns games on and off and brings in profiles from other mod managers.
          </div>
        </div>
      </div>
    </SettingsSection>
  );
}

import { useShell } from "../shell/store";
import { checkForUpdate, openUpdate, useUpdate } from "../shell/update";
import { SettingsSection } from "../pages/Settings";

/** Strata's version, and checking for and installing a new one. */
export function UpdateSettings() {
  const version = useShell((s) => s.appVersion);
  const updates = useShell((s) => s.appUpdates);
  const { found, checking, checkedAt, error, installing } = useUpdate();
  const at = checkedAt && new Date(checkedAt).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
  const status = !updates ? (
    <span className="faint">This copy was started with npm run dev and does not update itself.</span>
  ) : checking ? (
    <span className="faint">Checking GitHub…</span>
  ) : found ? (
    <span>Strata {found.version} is available.</span>
  ) : error ? (
    <span className="sev-warning">{error}</span>
  ) : at ? (
    <span>Up to date, checked at {at}.</span>
  ) : (
    <span className="faint">Not checked yet.</span>
  );
  return (
    <SettingsSection title="Updates" note="every game">
      <div className="field">
        <div className="field-label">Strata {version}</div>
        <div className="col" style={{ gap: 4 }}>
          <div className="row">
            <span className="grow">{status}</span>
            {found ? (
              <button className="btn primary" disabled={installing} onClick={openUpdate}>
                Update to {found.version}…
              </button>
            ) : (
              <button className="btn" disabled={!updates || checking} onClick={checkForUpdate}>
                Check now
              </button>
            )}
          </div>
          <div className="field-help">Strata looks for a new version on GitHub when it starts and every few hours, and installs it only when you say so.</div>
        </div>
      </div>
    </SettingsSection>
  );
}

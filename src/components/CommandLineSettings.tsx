import { Copy, ExternalLink } from "lucide-react";
import { api } from "../api";
import { useShell } from "../shell/store";
import { SettingsSection } from "../pages/Settings";

const DOCS = "https://github.com/MidnightsFX/Strata-ModManager/blob/main/docs/cli.md";
const RELEASES = "https://github.com/MidnightsFX/Strata-ModManager/releases/latest";

/** How to start strata-cli, which the installers put beside the app. */
export function CommandLineSettings() {
  const cli = useShell((s) => s.cli);
  const version = useShell((s) => s.appVersion);
  if (!cli || (!cli.path && !cli.appimage)) return null;

  const path = cli.path ?? "";
  const link = `sudo mkdir -p /usr/local/bin && sudo ln -sf '${path.replaceAll("'", `'\\''`)}' /usr/local/bin/strata-cli`;
  const help =
    cli.os === "macos" ? (
      <>To type strata-cli in Terminal, link it once with this command, which asks for your password.</>
    ) : cli.appimage ? (
      <>
        The AppImage cannot put strata-cli where a terminal finds it. Download strata-cli_{version}_x86_64-linux.tar.gz from the
        release instead: it runs on any Linux, with or without Strata.
      </>
    ) : cli.os === "windows" ? (
      <>The installer put strata-cli on your PATH: open a new terminal and type strata-cli --help.</>
    ) : (
      <>Open a terminal and type strata-cli --help.</>
    );

  return (
    <SettingsSection title="Command line" note="every game">
      <div className="field">
        <div className="field-label">strata-cli</div>
        <div className="col" style={{ gap: 4 }}>
          {cli.os === "macos" && path ? (
            <div className="row">
              <input className="input grow mono selectable" readOnly value={link} onFocus={(e) => e.target.select()} />
              <button
                className="btn"
                onClick={() => {
                  navigator.clipboard.writeText(link);
                  useShell.getState().toast("success", "Command copied.");
                }}
              >
                <Copy size={14} /> Copy
              </button>
            </div>
          ) : (
            path && <div className="mono dim selectable">{path}</div>
          )}
          <div className="row">
            <span className="field-help grow">
              {help} It searches, installs and updates mods and manages profiles, for every game.
            </span>
            {cli.appimage && (
              <button className="btn" onClick={() => api.openUrl(RELEASES)}>
                <ExternalLink size={14} /> Release
              </button>
            )}
            <button className="btn" onClick={() => api.openUrl(DOCS)}>
              <ExternalLink size={14} /> Commands
            </button>
          </div>
        </div>
      </div>
    </SettingsSection>
  );
}

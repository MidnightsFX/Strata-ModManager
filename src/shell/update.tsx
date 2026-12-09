import { useEffect } from "react";
import { create } from "zustand";
import { listen } from "@tauri-apps/api/event";
import { ask } from "@tauri-apps/plugin-dialog";
import { ArrowUpCircle, Loader2 } from "lucide-react";
import { api, errorText, type AppUpdate, type UpdateProgress } from "../api";
import { Modal } from "../components/ui";
import { Html } from "../components/parts";
import { closeWarnings } from "../games/registry";
import { useShell } from "./store";

const FIRST_CHECK_MS = 10_000;
const CHECK_EVERY_MS = 6 * 60 * 60 * 1000;
const RELEASES = "https://github.com/MidnightsFX/Strata-ModManager/releases";

interface UpdateState {
  /** A newer version on GitHub. */
  found: AppUpdate | null;
  checking: boolean;
  /** When the last check ended, in milliseconds. */
  checkedAt: number | null;
  /** Why the last check failed. */
  error: string | null;
  installing: boolean;
  /** The dialog about `found` shows. */
  open: boolean;
}

export const useUpdate = create<UpdateState>(() => ({ found: null, checking: false, checkedAt: null, error: null, installing: false, open: false }));

export async function checkForUpdate() {
  if (useUpdate.getState().checking) return;
  useUpdate.setState({ checking: true });
  try {
    useUpdate.setState({ found: await api.updateCheck(), error: null });
  } catch (e) {
    useUpdate.setState({ error: errorText(e) });
  } finally {
    useUpdate.setState({ checking: false, checkedAt: Date.now() });
  }
}

/** Downloads and installs the update found, then the app starts again on the new version. */
async function installUpdate() {
  const { found, installing } = useUpdate.getState();
  if (!found || installing) return;
  const warnings = await closeWarnings();
  if (warnings.length) {
    const go = await ask(`${warnings.join("\n")}\nUpdate and restart anyway?`, {
      title: "Update Strata?",
      kind: "warning",
      okLabel: "Update",
      cancelLabel: "Not now",
    });
    if (!go) return;
  }
  useUpdate.setState({ installing: true, open: false });
  await useShell.getState().run(`Updating Strata to ${found.version}`, async (job) => {
    const un = await listen<UpdateProgress>("app-update-progress", ({ payload: { done, total } }) =>
      job.update({ detail: total && done >= total ? "Installing…" : "Downloading…", progress: total ? done / total : null }),
    );
    try {
      await api.updateInstall();
    } finally {
      un();
    }
  });
  useUpdate.setState({ installing: false });
}

/** Looks for a new version a little after start-up, then every few hours. */
export function useUpdateChecks() {
  const on = useShell((s) => s.booted && s.appUpdates);
  useEffect(() => {
    if (!on) return;
    const first = window.setTimeout(checkForUpdate, FIRST_CHECK_MS);
    const every = window.setInterval(checkForUpdate, CHECK_EVERY_MS);
    return () => {
      window.clearTimeout(first);
      window.clearInterval(every);
    };
  }, [on]);
}

export function openUpdate() {
  useUpdate.setState({ open: true });
}

/** At the top right of every page while a new version waits. */
export function UpdateButton() {
  const found = useUpdate((s) => s.found);
  const installing = useUpdate((s) => s.installing);
  if (!found) return null;
  return (
    <button className="btn primary small update-corner" title={`Strata ${found.version} is available`} disabled={installing} onClick={openUpdate}>
      {installing ? <Loader2 size={14} className="spin" /> : <ArrowUpCircle size={14} />}
      {installing ? "Updating…" : "Update Strata"}
    </button>
  );
}

export function UpdateHost() {
  const found = useUpdate((s) => s.found);
  const open = useUpdate((s) => s.open);
  const current = useShell((s) => s.appVersion);
  if (!found || !open) return null;
  const close = () => useUpdate.setState({ open: false });
  return (
    <Modal
      title={`Strata ${found.version} is available`}
      onClose={close}
      footer={
        <>
          <button className="btn ghost" style={{ marginRight: "auto" }} onClick={() => api.openUrl(`${RELEASES}/tag/v${found.version}`)}>
            Release page
          </button>
          <button className="btn" onClick={close}>
            Later
          </button>
          <button className="btn primary" onClick={installUpdate}>
            Update and restart
          </button>
        </>
      }
    >
      <p className="dim" style={{ margin: 0 }}>
        You have {current}. Strata downloads the update, installs it over this copy and starts again. Your profiles and settings stay as they are.
      </p>
      {found.changes.map((c) => (
        <section key={c.version} className="update-notes">
          <h3>{c.version}</h3>
          <Html html={c.notes} />
        </section>
      ))}
    </Modal>
  );
}

import { useEffect, useRef, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Boxes, Check, MoreHorizontal } from "lucide-react";
import { useShell } from "../shell/store";
import { Dropdown, Modal } from "../components/ui";
import { gameUi } from "../games/registry";
import { changeCount, fileName, packTitle, plural, someOf, usePacks } from "./follow";
import { useAuthor } from "./publish";
import type { FileChange, ModChange, PackStatus } from "../api";

const FOCUS_CHECK_MS = 2 * 60_000;
const POLL_MS = 10 * 60_000;

/** Keeps the active profile's modpack in step. The one it follows is checked when the profile
 *  changes, on focus and every ten minutes; the one it publishes is checked when the profile
 *  changes, and published (with live sync on) after `content` changes or on focus. `content`
 *  is something new whenever the profile's mods change. */
export function ModpackWatch({ content }: { content: unknown }) {
  const game = useShell((s) => s.game);
  const { profiles, current } = gameUi(game).profiles.useProfiles();
  const p = profiles.find((x) => x.id === current);
  const linked = !!p?.modpack;
  const publishes = !!p?.publishes;
  const seen = useRef<{ profile: string | null; content: unknown }>({ profile: null, content });
  useEffect(() => {
    usePacks.getState().check();
    useAuthor.getState().check();
  }, [current, linked, publishes]);
  useEffect(() => {
    const was = seen.current;
    seen.current = { profile: current, content };
    if (was.profile === current && was.content !== content) useAuthor.getState().schedule();
  }, [current, content]);
  useEffect(() => {
    const un = getCurrentWindow().onFocusChanged(({ payload: focused }) => {
      if (!focused || useShell.getState().game !== game) return;
      if (Date.now() - usePacks.getState().checkedAt > FOCUS_CHECK_MS) usePacks.getState().check();
      useAuthor.getState().schedule();
    });
    const timer = window.setInterval(() => usePacks.getState().check(), POLL_MS);
    return () => {
      un.then((f) => f());
      window.clearInterval(timer);
    };
  }, [game]);
  return null;
}

export function PackBar() {
  const p = usePacks();
  const s = p.status;
  if (!s) return null;
  const n = changeCount(s);
  const newer = !!s.latest && s.latest !== s.applied;
  const missing = s.missingSources;
  const code = s.origin.kind === "code";
  // A code has no updates, so it shows only until everything in it is installed.
  if (code && !n && !missing.length && !s.error) return null;
  const addSources = async () => {
    if (await p.addSources(missing)) await p.check(false);
  };
  let state: React.ReactNode;
  if (s.error) state = <span className="sev-warning ellipsis">{s.error}</span>;
  else if (missing.length)
    state = (
      <span className="sev-warning ellipsis">
        Its mods also come from {missing.map((m) => m.name).join(", ")}, which {missing.length === 1 ? "is not one of your mod sources" : "are not among your mod sources"}
      </span>
    );
  else if (n && newer && !code) state = <span>Version {s.latest} is out · {plural(n, "change")}{s.conflicts ? ", some you changed too" : ""}</span>;
  else if (n) state = <span>{code ? `${plural(n, "item")} not installed yet` : `${plural(n, "change")} not applied yet`}</span>;
  else state = <span className="faint">{p.checking ? "Checking…" : "Up to date"}</span>;
  return (
    <div className="banner pack">
      <Boxes size={15} />
      <span className="ellipsis">
        {code ? "Imported from the code for" : "Follows"} <b>{packTitle(s.origin)}</b> {!code && s.applied && <span className="faint">version {s.applied}</span>}
      </span>
      <span className="grow ellipsis">{state}</span>
      {missing.length > 0 && !s.error && (
        <button className="btn small" title={missing.map((m) => m.api_base).join(", ")} onClick={addSources}>
          Add {missing.length === 1 ? "source" : "sources"}
        </button>
      )}
      {n > 0 && (
        <button className="btn small primary" disabled={!!s.inUse} title={s.inUse ? `${s.inUse} is running with this profile` : undefined} onClick={() => p.review()}>
          Review
        </button>
      )}
      <Dropdown
        align="right"
        button={(toggle) => (
          <button className="btn small ghost icon" onClick={toggle} title={code ? "Code options" : "Modpack options"}>
            <MoreHorizontal size={14} />
          </button>
        )}
        items={code ? [{ label: "Leave out the rest…", danger: true, onClick: () => p.unlink() }] : [
          { label: "Check for updates", onClick: () => p.review() },
          { label: "Update automatically", icon: s.auto ? <Check size={14} /> : <span style={{ width: 14 }} />, onClick: () => p.setOptions(!s.auto, s.mirror) },
          { label: "Match the modpack exactly", icon: s.mirror ? <Check size={14} /> : <span style={{ width: 14 }} />, onClick: () => p.setOptions(s.auto, !s.mirror) },
          { separator: true },
          { label: "Stop following…", danger: true, onClick: () => p.unlink() },
        ]}
      />
    </div>
  );
}

export function PackReviewHost() {
  const p = usePacks();
  if (!p.reviewing || !p.status) return null;
  return <PackUpdateDialog status={p.status} onApply={(c) => p.apply(c)} onClose={() => p.closeReview()} />;
}

/** `pack` is what the change comes from: "modpack" or "code". */
function modText(c: ModChange, pack: string): React.ReactNode {
  const on = c.enabled === false ? " (off)" : "";
  switch (c.action) {
    case "install":
      return <>Add <b>{c.name}</b> {c.version}{on}</>;
    case "adopt":
      return <>Use the {pack}'s <b>{c.name}</b>{c.version ? ` ${c.local} → ${c.version}` : ""}{c.enabled != null ? (c.enabled ? ", turned on" : ", turned off") : ""}</>;
    case "update":
      return <><b>{c.name}</b> {c.local} → {c.version}{c.enabled != null ? (c.enabled ? ", turned on" : ", turned off") : ""}</>;
    case "reinstall":
      return <>Reinstall <b>{c.name}</b> {c.version}{on} <span className="faint">(you removed it)</span></>;
    case "remove":
      return <>Remove <b>{c.name}</b> <span className="faint">(the {pack} dropped it)</span></>;
    case "toggle":
      return <>Turn <b>{c.name}</b> {c.enabled ? "on" : "off"}</>;
  }
}

function fileText(f: FileChange): React.ReactNode {
  const name = fileName(f.path);
  if (name) return <>Take {name}{f.conflict ? <span className="faint"> (you changed it too)</span> : null}</>;
  return f.action === "create" ? <>Add <b>{f.path}</b></> : <>Replace <b>{f.path}</b>{f.conflict ? <span className="faint"> (you edited it too)</span> : null}</>;
}

export function PackUpdateDialog({ status, onApply, onClose }: { status: PackStatus; onApply: (choices: Record<string, boolean>) => void; onClose: () => void }) {
  const [choices, setChoices] = useState(status.choices);
  const toggle = (id: string) => setChoices((c) => ({ ...c, [id]: !c[id] }));
  const taken = Object.values(choices).filter(Boolean).length;
  const row = (id: string, text: React.ReactNode, conflict: boolean) => (
    <label key={id} className={`plan-item check${conflict ? " conflict" : ""}`}>
      <input type="checkbox" checked={!!choices[id]} onChange={() => toggle(id)} />
      <span className="grow">{text}</span>
      {conflict && <span className="chip tiny accent">You changed it too</span>}
    </label>
  );
  const code = status.origin.kind === "code";
  const pack = code ? "code" : "modpack";
  const newer = !code && status.latest && status.latest !== status.applied;
  const { order, environment: env } = status.plan;
  return (
    <Modal
      wide
      title={newer ? `Update ${packTitle(status.origin)} to version ${status.latest}` : code ? `Install the rest of ${packTitle(status.origin)}` : `Apply ${packTitle(status.origin)}'s changes`}
      onClose={onClose}
      footer={
        <>
          <button className="btn ghost" onClick={onClose}>
            Cancel
          </button>
          <button className="btn primary" disabled={!!status.inUse} onClick={() => onApply(choices)}>
            {taken ? `Apply ${plural(taken, "change")}` : "Skip these changes"}
          </button>
        </>
      }
    >
      <div className="dim">
        {status.mirror
          ? "This profile matches the modpack exactly, so everything different from it is changed."
          : `Changes you made yourself stay. Ticked changes are applied; unticked ones are skipped for good${env?.choice ? ", except the game switch, which is offered again" : ""}. Where you and the ${pack} changed the same thing, the ${pack}'s change is ticked.`}
      </div>
      {status.inUse && <div className="sev-warning">{status.inUse} is running with this profile. Close it to apply the update.</div>}
      {env && !env.choice && (
        <div className="sev-warning">
          The {pack} is made for {env.to}, and this profile has {env.from}.
        </div>
      )}
      {env?.choice && (
        <div className="plan-list">
          <div className="plan-group">Game</div>
          {row(
            "environment",
            <>
              Switch to <b>{env.to}</b> <span className="faint">(this profile has {env.from}; until it switches, the mods this version adds or updates wait)</span>
            </>,
            false,
          )}
        </div>
      )}
      {status.plan.mods.length > 0 && (
        <div className="plan-list">
          <div className="plan-group">Mods</div>
          {status.plan.mods.map((c) =>
            row(c.id, <>{modText(c, pack)}{c.conflict && c.local ? <span className="faint"> · yours is {c.local}</span> : null}</>, c.conflict),
          )}
        </div>
      )}
      {order && (
        <div className="plan-list">
          <div className="plan-group">Load order</div>
          {row(
            "order",
            <>
              Take the {pack}'s load order <span className="faint">(moves {someOf(order.moved)})</span>
            </>,
            order.conflict,
          )}
        </div>
      )}
      {status.plan.files.length > 0 && (
        <div className="plan-list">
          <div className="plan-group">Settings</div>
          {status.plan.files.map((f) =>
            f.action === "settings" ? (
              <div key={f.id}>
                <div className="plan-item mono faint">{f.path}</div>
                {f.settings.map((x) =>
                  row(
                    x.id,
                    <>
                      <span className="faint">[{x.section}]</span> {x.key}: <span className="mono">{x.local ?? "—"}</span> → <span className="mono">{x.value || '""'}</span>
                    </>,
                    x.conflict,
                  ),
                )}
              </div>
            ) : (
              row(f.id, fileText(f), f.conflict)
            ),
          )}
        </div>
      )}
    </Modal>
  );
}

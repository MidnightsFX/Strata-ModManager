import { useEffect, useState } from "react";
import { errorText } from "../api";
import { useShell } from "../shell/store";
import { Modal } from "../components/ui";
import type { Bep } from "./store";
import type { BepProfile, Graphics, LaunchMode, LaunchOptions, WindowMode } from "./api";

const MODES: [LaunchMode, string][] = [
  ["direct", "Directly (needs Steam running)"],
  ["steam", "Through Steam"],
];
const WINDOWS: [WindowMode, string][] = [
  ["default", "As the game last ran"],
  ["fullscreen", "Fullscreen"],
  ["borderless", "Borderless window"],
  ["windowed", "Window"],
];
const GRAPHICS: [Graphics, string][] = [
  ["default", "Game's choice"],
  ["vulkan", "Vulkan"],
  ["d3d11", "DirectX 11"],
  ["d3d12", "DirectX 12"],
];

/**
 * Launch options of a profile (each field inherits the game's default unless set), or with
 * `defaults` the game's defaults themselves.
 */
export function LaunchDialog({ b, profileId, defaults, onClose }: { b: Bep; profileId: string; defaults?: boolean; onClose: () => void }) {
  const v = b.useGame();
  const vh = b.api;
  const shell = useShell();
  const base = v.settings?.launch ?? {};
  const [profile, setProfile] = useState<BepProfile | null>(v.profile?.id === profileId ? v.profile : null);
  const [draft, setDraft] = useState<LaunchOptions>(defaults ? base : (profile?.launch ?? {}));
  const [command, setCommand] = useState("");
  const [consoleWin, setConsoleWin] = useState<boolean | null>(null);
  const [consoleWas, setConsoleWas] = useState<boolean | null>(null);

  useEffect(() => {
    if (profile) return;
    vh.getProfile(profileId).then((p) => {
      setProfile(p);
      if (!defaults) setDraft(p.launch);
    });
  }, [profileId, profile, defaults]);

  useEffect(() => {
    if (defaults) return;
    vh.loaderConsole(profileId).then((c) => {
      setConsoleWin(c);
      setConsoleWas(c);
    });
  }, [profileId, defaults]);

  useEffect(() => {
    const t = window.setTimeout(() => {
      const [own, def] = defaults ? [null, draft] : [draft, null];
      vh.launchCommand(profileId, false, own, def)
        .then(setCommand)
        .catch((e) => setCommand(errorText(e)));
    }, 150);
    return () => window.clearTimeout(t);
  }, [draft, profileId, defaults]);

  const set = (patch: Partial<LaunchOptions>) => setDraft({ ...draft, ...patch });
  const inherit = (label: string | undefined) => (defaults ? null : <option value="">From Settings{label ? ` (${label})` : ""}</option>);
  const labelOf = <T extends string>(list: [T, string][], value: T | null | undefined) => list.find(([k]) => k === value)?.[1];
  const num = (x: string) => (x.trim() === "" ? null : Math.max(0, parseInt(x, 10) || 0));

  const save = async () => {
    if (defaults) {
      if (v.settings && (await v.saveSettings({ ...v.settings, launch: draft }))) onClose();
      return;
    }
    if (!profile) return;
    const p = await shell.run("Saving launch options…", () => vh.updateProfile(profile.id, draft, profile.notes));
    if (!p) return;
    if (consoleWin !== null && consoleWin !== consoleWas) {
      try {
        await vh.setLoaderConsole(profile.id, consoleWin);
      } catch (e) {
        shell.toast("error", errorText(e));
      }
    }
    if (v.profile?.id === p.id) v.setProfile(p);
    onClose();
  };

  const consoleValue = draft.console === undefined || draft.console === null ? "" : draft.console ? "on" : "off";
  return (
    <Modal
      wide
      title={defaults ? "Launch options for every profile" : `Launch options for ${profile?.name ?? ""}`}
      onClose={onClose}
      footer={
        <>
          <button className="btn ghost" onClick={onClose}>
            Cancel
          </button>
          <button className="btn primary" onClick={save} disabled={!defaults && !profile}>
            Save
          </button>
        </>
      }
    >
      {!defaults && <div className="dim">Options left on "From Settings" follow Settings → Launch options, which every profile shares.</div>}
      <div className="form-grid">
        <label>Start</label>
        <select className="select" value={draft.mode ?? ""} onChange={(e) => set({ mode: (e.target.value || null) as LaunchMode | null })}>
          {inherit(labelOf(MODES, base.mode ?? "direct"))}
          {MODES.map(([k, l]) => (
            <option key={k} value={k}>
              {l}
            </option>
          ))}
        </select>

        {b.loader.unity && (
          <>
            <label>Window</label>
            <select className="select" value={draft.windowMode ?? ""} onChange={(e) => set({ windowMode: (e.target.value || null) as WindowMode | null })}>
              {inherit(labelOf(WINDOWS, base.windowMode ?? "default"))}
              {WINDOWS.map(([k, l]) => (
                <option key={k} value={k}>
                  {l}
                </option>
              ))}
            </select>

            <label>Resolution</label>
            <div className="row">
              <input className="input num" placeholder={!defaults && base.width ? String(base.width) : "width"} value={draft.width ?? ""} onChange={(e) => set({ width: num(e.target.value) })} />
              <span className="faint">×</span>
              <input className="input num" placeholder={!defaults && base.height ? String(base.height) : "height"} value={draft.height ?? ""} onChange={(e) => set({ height: num(e.target.value) })} />
              <span className="faint">Monitor</span>
              <input className="input num" placeholder={!defaults && base.monitor ? String(base.monitor) : "1, 2…"} value={draft.monitor ?? ""} onChange={(e) => set({ monitor: num(e.target.value) })} />
            </div>

            <label>Graphics</label>
            <select className="select" value={draft.graphics ?? ""} onChange={(e) => set({ graphics: (e.target.value || null) as Graphics | null })}>
              {inherit(labelOf(GRAPHICS, base.graphics ?? "default"))}
              {GRAPHICS.map(([k, l]) => (
                <option key={k} value={k}>
                  {l}
                </option>
              ))}
            </select>
          </>
        )}

        {b.joins && (
          <>
            <label>Game console</label>
            <select className="select" value={consoleValue} onChange={(e) => set({ console: e.target.value === "" ? null : e.target.value === "on" })}>
              {defaults ? <option value="">Off</option> : inherit(base.console ? "on" : "off")}
              <option value="on">On (-console, F5 in game)</option>
              {!defaults && <option value="off">Off</option>}
            </select>

            <label>Join a server</label>
            <div className="row">
              <input className="input grow mono" placeholder={!defaults && base.connect ? base.connect : "ip:port, e.g. 127.0.0.1:2456"} value={draft.connect ?? ""} onChange={(e) => set({ connect: e.target.value || null })} />
              <input className="input mono" style={{ width: 150 }} type="password" placeholder="password" value={draft.password ?? ""} onChange={(e) => set({ password: e.target.value || null })} />
            </div>
          </>
        )}

        <label>More options</label>
        <input className="input mono" placeholder={b.loader.unity ? "e.g. -popupwindow" : ""} value={draft.extraArgs ?? ""} onChange={(e) => set({ extraArgs: e.target.value || null })} />

        {!defaults && (
          <>
            <label>{b.loader.name} console</label>
            <label className="check">
              <input type="checkbox" disabled={consoleWin === null} checked={!!consoleWin} onChange={(e) => setConsoleWin(e.target.checked)} />
              <span>{consoleWin === null ? "Available once the game has started with this profile" : `Show ${b.loader.name}'s log window while playing`}</span>
            </label>
          </>
        )}
      </div>
      <div>
        <div className="label">Starts as</div>
        <div className="command-preview mono">{command}</div>
      </div>
    </Modal>
  );
}

import { useEffect, useState } from "react";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { Check, FileText, ImageIcon, MoreHorizontal, Upload, X } from "lucide-react";
import { api, errorText, type AuthorStatus, type FileEdit, type GameId, type ModEdit, type PackContents, type PackServer, type PublishRequest, type SettingRef } from "../api";
import type { ShareMod } from "../bindings/ShareMod";
import { formatBytes } from "../format";
import { useShell } from "../shell/store";
import { confirmAction, Dropdown, Modal } from "../components/ui";
import { ModIcon } from "../components/parts";
import { gameUi } from "../games/registry";
import { switchProfile } from "../pages/Profiles";
import { editCount, sameSetting, useAuthor } from "./publish";
import { active, fileName, packOf, packTitle, plural, someOf } from "./follow";

/** A settings file's path in the modpack, from the game's settings folder. */
function shortPath(p: string): string {
  const dir = gameUi(useShell.getState().game).config?.packDir;
  return dir && p.startsWith(dir) ? p.slice(dir.length) : p;
}

/** What a settings file is, for lists. */
function fileLabel(p: string): React.ReactNode {
  return fileName(p) ?? <span className="mono">{shortPath(p)}</span>;
}

/** Modpack and team names on a Strata Mod Host server. */
const NAME = /^[A-Za-z0-9_]{1,64}$/;
const packName = (s: string) => s.trim().replace(/[^A-Za-z0-9_]+/g, "_").replace(/^_+|_+$/g, "").slice(0, 64);

async function chooseFile(title: string, filter: { name: string; extensions: string[] }): Promise<string | null> {
  const f = await openDialog({ multiple: false, title, filters: [filter] });
  return typeof f === "string" ? f : null;
}
const chooseReadme = () => chooseFile("The modpack's README", { name: "Markdown", extensions: ["md", "markdown"] });
const chooseIcon = () => chooseFile("The modpack's icon", { name: "Images", extensions: ["png", "jpg", "jpeg", "webp"] });

function pageUrl(s: AuthorStatus): string | null {
  const o = s.origin;
  return o.kind === "modhost" ? `${o.server}/c/${o.community}/modpacks/${o.owner}/${o.name}/` : null;
}

export function AuthorBar() {
  const a = useAuthor();
  const s = a.status;
  if (!s) return null;
  const n = editCount(s);
  const server = s.origin.kind === "modhost" ? s.origin.server : "";
  const page = pageUrl(s);
  let state: React.ReactNode;
  if (!s.signedIn) state = <span className="sev-warning ellipsis">Sign in to {server} to publish changes</span>;
  else if (a.pushing) state = <span className="faint">Publishing…</span>;
  else if (n)
    state = (
      <span>
        {plural(n, "change")} not published
        {s.auto && (a.held ? " · waiting for you: the modpack has a newer version" : s.newFiles.length ? " · new settings files wait for your OK" : s.inUse ? ` · publishing after ${s.inUse} closes` : " · publishing shortly")}
      </span>
    );
  else state = <span className="faint">{a.checking ? "Checking…" : "Published"}</span>;

  const setAuto = async () => {
    const p = active();
    if (!p) return;
    try {
      await api.packSetOptions(useShell.getState().game, p.id, !s.auto, false);
      a.schedule();
      await a.check();
    } catch (e) {
      useShell.getState().toast("error", errorText(e));
    }
  };
  const stop = async () => {
    const p = active();
    if (!p) return;
    const ok = await confirmAction(
      `Stop publishing ${packTitle(s.origin)}?`,
      "The modpack stays on the server as it is, and its subscribers keep it. Changes to this profile are no longer published.",
      "Stop publishing",
      true,
    );
    if (!ok) return;
    const game = useShell.getState().game;
    const saved = await useShell.getState().run("Saving…", () => api.packUnlink(game, p.id).then(() => true));
    if (saved) {
      await gameUi(game).modpacks!.changed(p.id);
      await a.check();
    }
  };
  const replace = async (what: string, choose: () => Promise<string | null>, send: (game: GameId, profile: string, path: string) => Promise<void>) => {
    const p = active();
    const path = p && (await choose());
    if (!p || !path) return;
    const ok = await useShell.getState().run(`Uploading the ${what}…`, () => send(useShell.getState().game, p.id, path).then(() => true));
    if (ok) useShell.getState().toast("success", `Changed the ${what} of ${packTitle(s.origin)}.`);
  };
  const signOut = async () => {
    const ok = await useShell.getState().run("Signing out…", () => api.modhostSignOut(server).then(() => true));
    if (!ok) return;
    await a.loadAccounts();
    await a.check();
  };

  return (
    <div className="banner pack">
      <Upload size={15} />
      <span className="ellipsis">
        Publishes <b>{packTitle(s.origin)}</b> <span className="faint">version {s.applied}</span>
      </span>
      <span className="grow ellipsis">{state}</span>
      {!s.signedIn && (
        <button className="btn small" onClick={() => a.startSignIn(server)}>
          Sign in
        </button>
      )}
      {n > 0 && s.signedIn && (
        <button className="btn small primary" disabled={a.pushing} onClick={() => a.setReviewing(true)}>
          Review
        </button>
      )}
      <Dropdown
        align="right"
        button={(toggle) => (
          <button className="btn small ghost icon" onClick={toggle} title="Modpack options">
            <MoreHorizontal size={14} />
          </button>
        )}
        items={[
          { label: "Publish changes automatically", icon: s.auto ? <Check size={14} /> : <span style={{ width: 14 }} />, onClick: setAuto },
          { label: "Choose what is shared…", onClick: () => a.setChoosing(true) },
          ...(s.signedIn
            ? [
                { label: "Change the README…", onClick: () => replace("README", chooseReadme, api.packSetReadme) },
                { label: "Change the icon…", onClick: () => replace("icon", chooseIcon, api.packSetIcon) },
              ]
            : []),
          ...(page ? [{ label: "Open its page", onClick: () => api.openUrl(page) }] : []),
          ...(s.signedIn ? [{ label: `Sign out of ${server}`, onClick: signOut }] : []),
          { separator: true },
          { label: "Stop publishing…", danger: true, onClick: stop },
        ]}
      />
    </div>
  );
}

export function AuthorHost() {
  const a = useAuthor();
  return (
    <>
      {a.reviewing && a.status && <AuthorReviewDialog status={a.status} />}
      {a.choosing && a.status && <ShareChooser status={a.status} />}
      {a.publishing && <PublishDialog initial={a.publishing} onClose={() => a.setPublishing(null)} />}
    </>
  );
}

/** The Mod Host sign-in dialog, which Settings opens in any game. */
export function SignInHost() {
  const signIn = useAuthor((s) => s.signIn);
  return signIn && <SignInDialog server={signIn.server} browser={!!signIn.state} />;
}

function SignInDialog({ server, browser }: { server: string; browser: boolean }) {
  const a = useAuthor();
  const [code, setCode] = useState("");
  const [token, setToken] = useState<string | null>(browser ? null : "");
  const close = () => useAuthor.setState({ signIn: null });
  const finish = async () => {
    if (token === null) {
      await a.finishSignIn(code);
      return;
    }
    const account = await useShell.getState().run("Checking the token…", () => api.modhostSetToken(server, token));
    if (!account) return;
    close();
    await a.loadAccounts();
    useShell.getState().toast("success", `Signed in to ${account.server} as ${account.name}.`);
    a.schedule();
  };
  return (
    <Modal
      title={`Sign in to ${server}`}
      onClose={close}
      footer={
        <>
          <button className="btn ghost" onClick={close}>
            Cancel
          </button>
          <button className="btn primary" disabled={!(token ?? code).trim()} onClick={finish}>
            Sign in
          </button>
        </>
      }
    >
      {token === null ? (
        <>
          <div className="dim">Approve Strata on the page that opened in your browser. Strata hears back by itself; if it does not, paste the code the page shows.</div>
          <input className="input" style={{ width: "100%" }} autoFocus placeholder="Code" value={code} onChange={(e) => setCode(e.target.value)} />
          <button className="btn ghost small" style={{ alignSelf: "flex-start" }} onClick={() => setToken("")}>
            Use an API token instead
          </button>
        </>
      ) : (
        <>
          <div className="dim">Create an API token on your account page on {server}, or use a publisher token from the server's settings.</div>
          <input className="input" style={{ width: "100%" }} autoFocus placeholder="API token" type="password" value={token} onChange={(e) => setToken(e.target.value)} />
        </>
      )}
    </Modal>
  );
}

/** A settings file as a list's row names it. */
export const fileTitle = (path: string): React.ReactNode => fileName(path)?.replace(/^./, (c) => c.toUpperCase()) ?? <span className="mono">{shortPath(path)}</span>;

/** `list` with `key` added, or taken out if it was there. */
export const flip = (list: string[], key: string) => (list.includes(key) ? list.filter((x) => x !== key) : [...list, key]);

/** A profile's mods to share, all but the ones whose key is in `out`, and under `localTitle` the ones nobody else could get. */
export function ModPicks({ mods, out, onOut, localTitle }: { mods: ShareMod[]; out: string[]; onOut: (keys: string[]) => void; localTitle: string }) {
  const local = mods.filter((m) => m.unshareable);
  return (
    <>
      <div className="plan-group">Mods</div>
      {mods
        .filter((m) => !m.unshareable)
        .map((m) => (
          <label key={m.key} className="plan-item check">
            <input type="checkbox" checked={!out.includes(m.key)} onChange={() => onOut(flip(out, m.key))} />
            <span className="grow">
              {m.name} <span className="faint mono">{m.version}</span>
            </span>
            <NeededBy mod={m} />
          </label>
        ))}
      {local.length > 0 && <ModNotes title={localTitle} mods={local} />}
    </>
  );
}

/** Single settings to share, all but the ones in `out`. */
export function SettingPicks({ settings, out, onOut }: { settings: SettingRef[]; out: SettingRef[]; onOut: (refs: SettingRef[]) => void }) {
  return settings.map((x) => {
    const kept = out.some((y) => sameSetting(x, y));
    return (
      <label key={`${x.path}|${x.section}|${x.key}`} className="plan-item check">
        <input type="checkbox" checked={!kept} onChange={() => onOut(kept ? out.filter((y) => !sameSetting(x, y)) : [...out, x])} />
        <span className="grow">
          <span className="faint">[{x.section}]</span> {x.key}
        </span>
        <span className="faint mono">{shortPath(x.path)}</span>
      </label>
    );
  });
}

function ShareLists({ contents, mods, files, onMods, onFiles }: { contents: PackContents; mods: string[]; files: string[]; onMods: (v: string[]) => void; onFiles: (v: string[]) => void }) {
  return (
    <>
      <div className="plan-list">
        <ModPicks mods={contents.mods} out={mods} onOut={onMods} localTitle="Can't be in a modpack" />
      </div>
      <div className="plan-list">
        <div className="plan-group">Settings files</div>
        <div className="plan-item faint">Settings files can hold passwords or webhook addresses: untick any that should stay private.</div>
        {contents.files.map((f) => (
          <label key={f.path} className="plan-item check">
            <input type="checkbox" checked={!files.includes(f.path)} onChange={() => onFiles(flip(files, f.path))} />
            <span className="grow">{fileTitle(f.path)}</span>
            <span className="faint">{formatBytes(f.size)}</span>
          </label>
        ))}
      </div>
    </>
  );
}

export function NeededBy({ mod }: { mod: ShareMod }) {
  if (!mod.neededBy.length) return null;
  return (
    <span className="faint ellipsis" style={{ maxWidth: "45%" }} title={`Needed by ${mod.neededBy.join(", ")}`}>
      needed by {someOf(mod.neededBy, 2)}
    </span>
  );
}

/** A group of mods in a plan list, each with why it is there or left out. */
export function ModNotes({ title, mods }: { title: string; mods: ShareMod[] }) {
  return (
    <>
      <div className="plan-group">{title}</div>
      {mods.map((m) => (
        <div key={m.key} className="plan-item">
          <span className="grow ellipsis">
            {m.name} {m.version && <span className="faint mono">{m.version}</span>}
          </span>
          {m.unshareable ? (
            <span className="faint ellipsis" style={{ maxWidth: "55%" }} title={m.unshareable}>
              {m.unshareable}
            </span>
          ) : (
            <NeededBy mod={m} />
          )}
        </div>
      ))}
    </>
  );
}

function ShareChooser({ status }: { status: AuthorStatus }) {
  const a = useAuthor();
  const game = useShell((s) => s.game);
  const id = gameUi(game).profiles.useProfiles().current;
  const [contents, setContents] = useState<PackContents | null>(null);
  const [mods, setMods] = useState(status.excludeMods);
  const [files, setFiles] = useState(status.excludeFiles);
  const [settings, setSettings] = useState(status.excludeSettings);
  useEffect(() => {
    if (id) api.packContents(game, id).then(setContents, (e) => useShell.getState().toast("error", errorText(e)));
  }, [id]);
  const save = async () => {
    if (!id) return;
    const ok = await useShell.getState().run("Saving…", () => api.packSetExclusions(game, id, mods, files, settings).then(() => true));
    if (!ok) return;
    a.setChoosing(false);
    a.schedule();
    await a.check();
  };
  return (
    <Modal
      wide
      title={`What ${packTitle(status.origin)} shares`}
      onClose={() => a.setChoosing(false)}
      footer={
        <>
          <button className="btn ghost" onClick={() => a.setChoosing(false)}>
            Cancel
          </button>
          <button className="btn primary" disabled={!contents} onClick={save}>
            Save
          </button>
        </>
      }
    >
      <div className="dim">Ticked mods and settings files are published. What you untick stays in this profile only, and leaves the modpack with the next version.</div>
      {contents ? <ShareLists contents={contents} mods={mods} files={files} onMods={setMods} onFiles={setFiles} /> : <div className="faint">Reading the profile…</div>}
      {status.excludeSettings.length > 0 ? (
        <div className="plan-list">
          <div className="plan-group">Settings kept out</div>
          <SettingPicks settings={status.excludeSettings} out={settings} onOut={setSettings} />
        </div>
      ) : (
        <div className="faint">To keep a single setting private, use the button beside it on the Config page.</div>
      )}
    </Modal>
  );
}

function modEditText(m: ModEdit): React.ReactNode {
  if (!m.from) return <>Add <b>{m.name}</b> {m.to}{m.enabled === false ? " (off)" : ""}</>;
  if (!m.to) return <>Remove <b>{m.name}</b></>;
  const toggle = m.enabled == null ? "" : m.enabled ? ", turned on" : ", turned off";
  if (m.from !== m.to || m.enabled == null) return <><b>{m.name}</b> {m.from} → {m.to}{toggle}</>;
  return <>Turn <b>{m.name}</b> {m.enabled ? "on" : "off"}</>;
}

function fileEditText(f: FileEdit): React.ReactNode {
  const name = fileLabel(f.path);
  if (f.action === "add") return <>Share {name} for the first time</>;
  if (f.action === "remove") return <>Stop sharing {name}</>;
  if (fileName(f.path)) return <>Changes {name}</>;
  return <>Settings in {name}{f.settings.length ? "" : " changed"}</>;
}

function AuthorReviewDialog({ status }: { status: AuthorStatus }) {
  const a = useAuthor();
  const [changelog, setChangelog] = useState(status.changelog);
  const [share, setShare] = useState<Record<string, boolean>>(() => Object.fromEntries(status.newFiles.map((f) => [f, true])));
  const toggle = (path: string) => {
    const on = !share[path];
    setShare((x) => ({ ...x, [path]: on }));
    const named = fileName(path);
    const line = named ? `- Shares ${named}` : `- Adds the settings file ${shortPath(path)}`;
    setChangelog((c) => {
      const lines = c.split("\n").filter((l) => l !== line);
      return (on ? [...lines.filter((l) => l.trim()), line] : lines).join("\n");
    });
  };
  const publish = async () => {
    const p = active();
    if (!p) return;
    const dropped = status.newFiles.filter((f) => !share[f]);
    if (dropped.length) {
      const ok = await useShell.getState().run("Saving…", () => api.packSetExclusions(useShell.getState().game, p.id, status.excludeMods, [...status.excludeFiles, ...dropped], status.excludeSettings).then(() => true));
      if (!ok) return;
    }
    await a.push(changelog);
  };
  const next = Number(status.applied) + 1;
  return (
    <Modal
      wide
      title={`Publish version ${Number.isFinite(next) ? next : ""} of ${packTitle(status.origin)}`}
      onClose={() => a.setReviewing(false)}
      footer={
        <>
          <button className="btn ghost" onClick={() => a.setReviewing(false)}>
            Cancel
          </button>
          <button className="btn primary" disabled={a.pushing} onClick={publish}>
            Publish
          </button>
        </>
      }
    >
      <div className="dim">Subscribers get these changes with their next update. Changes they made themselves stay theirs.</div>
      {status.edits.mods.length > 0 && (
        <div className="plan-list">
          <div className="plan-group">Mods</div>
          {status.edits.mods.map((m) => (
            <div key={m.key} className="plan-item">
              {modEditText(m)}
            </div>
          ))}
        </div>
      )}
      {(status.edits.order || status.edits.environment) && (
        <div className="plan-list">
          {status.edits.environment && <div className="plan-item">Moves to {status.edits.environment.to}</div>}
          {status.edits.order && <div className="plan-item">The mods are in a different load order</div>}
        </div>
      )}
      {status.edits.files.length > 0 && (
        <div className="plan-list">
          <div className="plan-group">Settings</div>
          {status.edits.files.map((f) => (
            <div key={f.path}>
              {f.action === "add" ? (
                <label className="plan-item check conflict">
                  <input type="checkbox" checked={!!share[f.path]} onChange={() => toggle(f.path)} />
                  <span className="grow">{fileEditText(f)}</span>
                  <span className="chip tiny accent">New</span>
                </label>
              ) : (
                <div className="plan-item">{fileEditText(f)}</div>
              )}
              {f.action !== "remove" &&
                f.settings.map((x) => (
                  <div key={`${x.section}|${x.key}`} className="plan-item" style={{ paddingLeft: 34 }}>
                    <span className="faint">[{x.section}]</span> {x.key}: <span className="mono">{x.from ?? "—"}</span> → <span className="mono">{x.to ?? "removed"}</span>
                  </div>
                ))}
            </div>
          ))}
        </div>
      )}
      {status.newFiles.length > 0 && <div className="faint">Settings files can hold passwords or webhook addresses. Untick a new file to keep it private; it stays out of later versions too.</div>}
      {status.unshareable.length > 0 && <div className="faint">Not in the modpack: {status.unshareable.join(", ")} (mods others could not download).</div>}
      {status.tooBig.length > 0 && <div className="sev-warning">Too big to share: {status.tooBig.map(shortPath).join(", ")}.</div>}
      <div>
        <div className="label">What changed (shown to subscribers)</div>
        <textarea className="input" style={{ width: "100%", minHeight: 90 }} value={changelog} onChange={(e) => setChangelog(e.target.value)} />
      </div>
    </Modal>
  );
}

function PublishDialog({ initial, onClose }: { initial: string; onClose: () => void }) {
  const a = useAuthor();
  const shell = useShell();
  const ui = gameUi(shell.game);
  const { profiles } = ui.profiles.useProfiles();
  const free = profiles.filter((p) => !packOf(p));
  const [id, setId] = useState(free.some((p) => p.id === initial) ? initial : (free[0]?.id ?? ""));
  const profile = profiles.find((p) => p.id === id);
  const [hosts, setHosts] = useState<PackServer[]>([]);
  const [contents, setContents] = useState<PackContents | null>(null);
  const [server, setServer] = useState("");
  const [newServer, setNewServer] = useState("");
  const [owner, setOwner] = useState("");
  const [name, setName] = useState(packName(profile?.name ?? ""));
  const [description, setDescription] = useState("");
  const [readme, setReadme] = useState("");
  const [icon, setIcon] = useState("");
  const [auto, setAuto] = useState(true);
  const [mods, setMods] = useState<string[]>([]);
  const [files, setFiles] = useState<string[]>([]);
  const account = a.accounts.find((x) => x.server === server);

  useEffect(() => {
    a.loadAccounts();
    api.packServers(ui.id).then((list) => setHosts(list.filter((s) => s.total != null)), () => {});
  }, []);
  useEffect(() => {
    if (!server && a.accounts[0]) setServer(a.accounts[0].server);
  }, [a.accounts, server]);
  useEffect(() => {
    setOwner(account?.teams[0] ?? "");
  }, [account]);
  useEffect(() => {
    setContents(null);
    setMods([]);
    setFiles([]);
    if (!id) return;
    setName(packName(profiles.find((p) => p.id === id)?.name ?? ""));
    api.packContents(ui.id, id).then(setContents, (e) => shell.toast("error", errorText(e)));
  }, [id]);

  const signInTo = (s: string) => s.trim() && a.startSignIn(s.trim());
  const pick = (choose: () => Promise<string | null>, set: (path: string) => void) => async () => {
    const f = await choose();
    if (f) set(f);
  };
  const valid = !!account && NAME.test(name) && NAME.test(owner) && description.length <= 250 && !!contents;
  const publish = async () => {
    const req: PublishRequest = { id, server, owner, name, description, readme: readme || null, icon: icon || null, auto, excludeMods: mods, excludeFiles: files, overwrite: false };
    const title = name.replace(/_/g, " ");
    const once = (overwrite: boolean) => shell.run("Publishing…", () => api.packPublish(ui.id, { ...req, overwrite }));
    const r = await once(false);
    if (!r) return;
    const ok = await a.outcome(r, title, async () => {
      const again = await once(true);
      return !!again && a.outcome(again, title, async () => false);
    });
    if (!ok) return;
    onClose();
    if (active()?.id !== id) await switchProfile(ui, id);
    await a.check();
  };

  return (
    <Modal
      wide
      title="Publish a profile as a modpack"
      onClose={onClose}
      footer={
        <>
          <button className="btn ghost" onClick={onClose}>
            Cancel
          </button>
          <button className="btn primary" disabled={!valid} onClick={publish}>
            Publish
          </button>
        </>
      }
    >
      <div className="dim">Subscribers get the profile's mods at these exact versions and its settings. With live sync, what you change in the profile reaches them too.</div>
      {free.length === 0 && <div className="sev-warning">Every profile follows or publishes a modpack already. Make a new profile, or a copy of one, to publish.</div>}
      <div className="form-grid">
        <label>Profile</label>
        <select className="select" value={id} onChange={(e) => setId(e.target.value)}>
          {free.map((p) => (
            <option key={p.id} value={p.id}>
              {p.name} · {plural(p.modCount, "mod")}
            </option>
          ))}
        </select>
        <label>Strata Mod Host</label>
        {a.accounts.length ? (
          <select
            className="select"
            value={server}
            onChange={(e) => {
              if (e.target.value === "+") setServer("");
              else setServer(e.target.value);
            }}
          >
            {a.accounts.map((x) => (
              <option key={x.server} value={x.server}>
                {x.server} · signed in as {x.name}
              </option>
            ))}
            <option value="+">Sign in to another Strata Mod Host server…</option>
          </select>
        ) : (
          <span className="faint">To publish, sign in to a Strata Mod Host server.</span>
        )}
        {!account && (
          <>
            <label>Sign in to</label>
            <div className="row" style={{ gap: 8 }}>
              <input className="input grow" list="mod-hosts" placeholder="https://mods.example.com" value={newServer} onChange={(e) => setNewServer(e.target.value)} />
              <datalist id="mod-hosts">
                {hosts.map((h) => (
                  <option key={h.server} value={h.server}>
                    {h.name}
                  </option>
                ))}
              </datalist>
              <button className="btn" disabled={!newServer.trim()} onClick={() => signInTo(newServer)}>
                Sign in with the browser
              </button>
              <button className="btn ghost" disabled={!newServer.trim()} onClick={() => a.signInWithToken(newServer.trim())}>
                Use an API token
              </button>
            </div>
          </>
        )}
        {account && (
          <>
            <label>Owner</label>
            {account.anyTeam ? (
              <input className="input" value={owner} placeholder="Team name" onChange={(e) => setOwner(e.target.value)} />
            ) : account.teams.length ? (
              <select className="select" value={owner} onChange={(e) => setOwner(e.target.value)}>
                {account.teams.map((t) => (
                  <option key={t} value={t}>
                    {t}
                  </option>
                ))}
              </select>
            ) : (
              <span className="sev-warning">Your account is in no team on this server yet. Join or make one on its site first.</span>
            )}
            <label>Name</label>
            <input className="input" value={name} onChange={(e) => setName(e.target.value)} placeholder="Letters, digits and _" />
            <label>Description</label>
            <input className="input" value={description} maxLength={250} onChange={(e) => setDescription(e.target.value)} placeholder="One line about the modpack" />
            <label>README</label>
            <div className="row" style={{ gap: 8 }}>
              <input className={`input grow${readme ? " mono" : ""}`} readOnly value={readme} title={readme} placeholder="Optional markdown file, shown on the modpack's page" />
              <button className="btn" onClick={pick(chooseReadme, setReadme)}>
                <FileText size={14} /> Choose…
              </button>
              {readme && (
                <button className="btn ghost icon" title="No README" onClick={() => setReadme("")}>
                  <X size={14} />
                </button>
              )}
            </div>
            <label>Icon</label>
            <div className="row" style={{ gap: 8 }}>
              <ModIcon src={icon || null} name={name || "?"} size={30} />
              <input className={`input grow${icon ? " mono" : ""}`} readOnly value={icon} title={icon} placeholder="Optional PNG, JPEG or WebP image, at most 1024 pixels a side" />
              <button className="btn" onClick={pick(chooseIcon, setIcon)}>
                <ImageIcon size={14} /> Choose…
              </button>
              {icon && (
                <button className="btn ghost icon" title="No icon" onClick={() => setIcon("")}>
                  <X size={14} />
                </button>
              )}
            </div>
            <span />
            <label className="check">
              <input type="checkbox" checked={auto} onChange={(e) => setAuto(e.target.checked)} />
              Publish changes automatically (new settings files still ask first)
            </label>
          </>
        )}
      </div>
      {account && contents && <ShareLists contents={contents} mods={mods} files={files} onMods={setMods} onFiles={setFiles} />}
    </Modal>
  );
}

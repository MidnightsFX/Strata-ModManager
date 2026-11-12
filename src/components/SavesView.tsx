import { useCallback, useEffect, useMemo, useState } from "react";
import { convertFileSrc } from "@tauri-apps/api/core";
import { open as openFile } from "@tauri-apps/plugin-dialog";
import { CircleAlert, ExternalLink, FileInput, FolderOpen, Loader2, Minus, Plus, RefreshCw, Replace, Save, Search, TriangleAlert } from "lucide-react";
import { api, errorText, workshopUrl, type ProfileEntry, type SaveDetails, type SaveList, type SaveSummary } from "../api";
import { formatBytes, formatDate, timeAgo, useStore } from "../store";
import { confirmAction, Modal } from "./ui";
import { askToLeave } from "./ProfilesView";

/** Where a save is: an isolated profile's folder, the game's own, or somewhere else. */
type Place = { kind: "game" } | { kind: "profile"; id: string } | { kind: "other" };

const majorMinor = (v?: string | null) => v?.split(" ")[0].split(".").slice(0, 2).join(".") ?? "";

function playTime(seconds?: number | null): string {
  if (seconds == null) return "";
  const m = Math.floor(seconds / 60);
  return m >= 60 ? `${Math.floor(m / 60)} h ${m % 60} m` : `${m} m`;
}

/** The date and time a save was written, with how long ago when that is recent. */
function savedText(ts?: number | null): string {
  if (!ts) return "";
  const when = new Date(ts * 1000).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });
  const ago = timeAgo(ts);
  return ago === formatDate(ts) ? when : `${when} (${ago})`;
}

function daysText(days?: number | null): string {
  if (days == null) return "";
  return days === 0 ? "first day" : `${days} day${days === 1 ? "" : "s"} in`;
}

export function SavesView() {
  const s = useStore();
  const [list, setList] = useState<SaveList | null>(null);
  /** Saves opened from other folders with "Open a save file…". */
  const [opened, setOpened] = useState<SaveSummary[]>([]);
  const [loading, setLoading] = useState(false);
  const [search, setSearch] = useState("");
  const [where, setWhere] = useState("all");
  const [selected, setSelected] = useState<string | null>(null);
  const [details, setDetails] = useState<SaveDetails | null>(null);
  const [detailsError, setDetailsError] = useState<string | null>(null);
  const [creating, setCreating] = useState(false);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      const l = await api.listSaves();
      setList(l);
      setSelected((cur) => cur ?? l.saves[0]?.path ?? null);
    } catch (e) {
      s.toast("error", errorText(e));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    load();
  }, [load]);

  useEffect(() => {
    if (!selected) return;
    let live = true;
    setDetails(null);
    setDetailsError(null);
    api
      .readSave(selected)
      .then((d) => live && setDetails(d))
      .catch((e) => live && setDetailsError(errorText(e)));
    return () => {
      live = false;
    };
    // The mod list is matched against installed mods, so read it again after a rescan.
  }, [selected, s.mods]);

  const gameSaves = list?.folders.find((f) => !f.profileId)?.path;
  const placeOf = useCallback(
    (save: SaveSummary): Place => {
      if (save.profileId) return { kind: "profile", id: save.profileId };
      if (gameSaves && save.path.toLowerCase().startsWith(gameSaves.toLowerCase())) return { kind: "game" };
      return { kind: "other" };
    },
    [gameSaves],
  );
  const placeLabel = useCallback(
    (p: Place) =>
      p.kind === "game" ? "Game's saves" : p.kind === "profile" ? (s.profiles.find((x) => x.id === p.id)?.name ?? p.id) : "Other folder",
    [s.profiles],
  );

  const shown = useMemo(() => {
    const q = search.trim().toLowerCase();
    const all = [...opened.filter((o) => !list?.saves.some((x) => x.path === o.path)), ...(list?.saves ?? [])];
    return all.filter((save) => {
      const p = placeOf(save);
      if (where === "game" && p.kind !== "game") return false;
      if (where !== "all" && where !== "game" && !(p.kind === "profile" && p.id === where)) return false;
      return !q || save.name.toLowerCase().includes(q) || (save.scenario ?? "").toLowerCase().includes(q);
    });
  }, [list, opened, search, where, placeOf]);

  const browse = async () => {
    const path = await openFile({
      title: "Open a RimWorld save",
      multiple: false,
      defaultPath: gameSaves,
      filters: [{ name: "RimWorld saves", extensions: ["rws"] }],
    });
    if (typeof path !== "string") return;
    try {
      const d = await api.readSave(path);
      setOpened((o) => [d.save, ...o.filter((x) => x.path !== d.save.path)]);
      setWhere("all");
      setSearch("");
      setSelected(d.save.path);
    } catch (e) {
      s.toast("error", errorText(e));
    }
  };

  const isolatedWithSaves = (list?.folders ?? []).filter((f) => f.profileId).map((f) => f.profileId!);
  const current = list?.saves.find((x) => x.path === selected) ?? opened.find((x) => x.path === selected) ?? null;

  return (
    <>
      <div className="toolbar">
        <h1>Saves</h1>
        <div className="search">
          <Search size={14} />
          <input
            className="input"
            placeholder="Search colonies, scenarios…"
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            onKeyDown={(e) => e.key === "Escape" && setSearch("")}
          />
        </div>
        <select className="select" style={{ maxWidth: 220 }} value={where} onChange={(e) => setWhere(e.target.value)}>
          <option value="all">Everywhere</option>
          <option value="game">The game's saves</option>
          {isolatedWithSaves.map((id) => (
            <option key={id} value={id}>
              {placeLabel({ kind: "profile", id })}
            </option>
          ))}
        </select>
        <span className="grow" />
        <button className="btn ghost icon" title="Read the saves again" onClick={load} disabled={loading}>
          <RefreshCw size={15} className={loading ? "spin" : undefined} />
        </button>
        <button className="btn" onClick={browse}>
          <FileInput size={14} /> Open a save file…
        </button>
      </div>
      <div className="saves-body">
        <div className="pane">
          <div className="pane-head">
            Saves <span className="count">{shown.length}</span>
          </div>
          <div className="list saves-list">
            {!list && loading && (
              <div className="list-empty">
                <Loader2 size={16} className="spin" />
              </div>
            )}
            {list && !shown.length && (
              <div className="list-empty">{list.saves.length ? "No saves match." : "No saves found. Play a game, or open a save file from another folder."}</div>
            )}
            {shown.map((save) => (
              <SaveRow key={save.path} save={save} place={placeLabel(placeOf(save))} selected={save.path === selected} onSelect={() => setSelected(save.path)} />
            ))}
          </div>
        </div>
        <div className="details save-details">
          {!current && <div className="details-empty">Choose a save to see the mods it was played with.</div>}
          {current && (
            <SaveInfo
              save={details?.save.path === current.path ? details.save : current}
              mods={details?.save.path === current.path ? details.mods : null}
              error={detailsError}
              place={placeOf(current)}
              placeLabel={placeLabel}
              onNewProfile={() => setCreating(true)}
            />
          )}
        </div>
      </div>
      {creating && current && details && details.save.path === current.path && (
        <FromSaveDialog
          save={details.save}
          mods={details.mods}
          settingsFrom={settingsSource(placeOf(current), placeLabel)}
          onClose={() => setCreating(false)}
          onCreated={load}
        />
      )}
    </>
  );
}

function SaveRow({ save, place, selected, onSelect }: { save: SaveSummary; place: string; selected: boolean; onSelect: () => void }) {
  const env = useStore((s) => s.env);
  const [thumbFailed, setThumbFailed] = useState(false);
  const old = save.gameVersion && env && majorMinor(save.gameVersion) !== env.version;
  return (
    <div className={`save-row${selected ? " selected" : ""}`} onClick={onSelect}>
      <div className="save-thumb">
        {save.preview && !thumbFailed ? (
          <img src={convertFileSrc(save.preview)} alt="" loading="lazy" draggable={false} onError={() => setThumbFailed(true)} />
        ) : (
          <Save size={16} />
        )}
      </div>
      <div className="grow">
        <div className="row" style={{ gap: 6 }}>
          <span className="save-name ellipsis grow">{save.name}</span>
          <span className="faint save-when" title={save.modified ? new Date(save.modified * 1000).toLocaleString() : ""}>
            {timeAgo(save.modified)}
          </span>
        </div>
        <div className="save-sub ellipsis">
          {save.problem ? (
            <span className="sev-error">Could not read this save</span>
          ) : (
            <>
              <span className={old ? "sev-warning" : undefined}>{majorMinor(save.gameVersion) || "?"}</span>
              {" · "}
              {save.modCount} mods
              {save.scenario ? ` · ${save.scenario}` : ""}
              {save.days != null ? ` · ${daysText(save.days)}` : ""}
            </>
          )}
        </div>
      </div>
      <span className="chip save-place" title={place}>
        {place}
      </span>
    </div>
  );
}

type Tab = "all" | "missing" | "diff";

function SaveInfo(props: {
  save: SaveSummary;
  mods: ProfileEntry[] | null;
  error: string | null;
  place: Place;
  placeLabel: (p: Place) => string;
  onNewProfile: () => void;
}) {
  const { save, mods, place } = props;
  const s = useStore();
  const [tab, setTab] = useState<Tab>("all");
  const [previewFailed, setPreviewFailed] = useState(false);
  useEffect(() => {
    setTab("all");
    setPreviewFailed(false);
  }, [save.path]);

  const version = majorMinor(save.gameVersion);
  const oldVersion = !!version && !!s.env && version !== s.env.version;
  const profile = s.profile;

  const diff = useMemo(() => {
    if (!mods) return null;
    const saveIds = mods.map((m) => m.id);
    const inSave = new Set(saveIds);
    const inProfile = new Set(s.active);
    const added = mods.filter((m) => !inProfile.has(m.id));
    const removed = s.active.filter((id) => !inSave.has(id));
    const commonSave = saveIds.filter((id) => inProfile.has(id));
    const commonProfile = s.active.filter((id) => inSave.has(id));
    const sameOrder = commonSave.every((id, i) => id === commonProfile[i]);
    const missing = mods.filter((m) => !s.byId.has(m.id));
    return { added, removed, sameOrder, missing };
  }, [mods, s.active, s.byId]);

  const profilePlace: Place | null = profile ? (profile.isolated ? { kind: "profile", id: profile.id } : { kind: "game" }) : null;
  const elsewhere =
    profilePlace && (place.kind !== profilePlace.kind || (place.kind === "profile" && profilePlace.kind === "profile" && place.id !== profilePlace.id));

  const useInProfile = async () => {
    if (!mods || !profile || !diff) return;
    const ok = await confirmAction(
      `Use this save's mods in ${profile.name}?`,
      <>
        The {s.active.length} mods in {profile.name}'s list are replaced by the save's {mods.length}, in the save's order. Nothing is saved until
        you press Save, and Undo (Ctrl+Z) brings the old list back.
        {diff.missing.length
          ? ` ${diff.missing.length === 1 ? "One of the save's mods is" : `${diff.missing.length} of the save's mods are`} not installed; the Mods page offers to subscribe to ${diff.missing.length === 1 ? "it" : "them"}.`
          : ""}
      </>,
      "Replace the list",
    );
    if (!ok) return;
    s.replaceList(mods);
    s.setView("mods");
    s.toast(
      "success",
      `Loaded ${mods.length} mods from ${save.name}.${diff.missing.length ? ` ${diff.missing.length} not installed.` : ""} Save to keep it.`,
    );
  };

  const position = useMemo(() => new Map((mods ?? []).map((m, i) => [m.id, i + 1])), [mods]);
  const folder = save.path.replace(/[\\/][^\\/]*$/, "");
  const nameOf = (e: ProfileEntry) => s.byId.get(e.id)?.name ?? e.name ?? e.id;
  const nameOfId = (id: string) => s.byId.get(id)?.name ?? s.entryInfo.get(id)?.name ?? id;

  return (
    <>
      {save.preview && !previewFailed && (
        <div className="preview">
          <img src={convertFileSrc(save.preview)} alt="" draggable={false} onError={() => setPreviewFailed(true)} />
        </div>
      )}
      <div className="details-body">
        <div>
          <h2>{save.name}</h2>
          <div className="chips" style={{ marginTop: 8 }}>
            {version && (
              <span className={`chip${oldVersion ? " bad" : ""}`} title={save.gameVersion ?? ""}>
                {oldVersion ? <TriangleAlert size={11} /> : null}
                {oldVersion ? `Made with ${version}; you have ${s.env?.version}` : `RimWorld ${version}`}
              </span>
            )}
            <span className="chip">{props.placeLabel(place)}</span>
            <span className="chip">{save.modCount} mods</span>
          </div>
        </div>

        {(save.problem || props.error) && (
          <div className="banner error" style={{ borderRadius: 8, border: 0 }}>
            <CircleAlert size={15} /> {save.problem ?? props.error}
          </div>
        )}

        <div className="kv">
          <span>Saved</span>
          <span>{savedText(save.modified)}</span>
          {save.scenario && (
            <>
              <span>Scenario</span>
              <span>{save.scenario}</span>
            </>
          )}
          {save.storyteller && (
            <>
              <span>Storyteller</span>
              <span>{[save.storyteller, save.difficulty].filter(Boolean).join(", ")}</span>
            </>
          )}
          {(save.days != null || save.playSeconds != null) && (
            <>
              <span>Progress</span>
              <span>{[save.days != null ? daysText(save.days) : "", save.playSeconds != null ? `${playTime(save.playSeconds)} played` : ""].filter(Boolean).join(" · ")}</span>
            </>
          )}
          <span>Size</span>
          <span>{formatBytes(save.size)}</span>
          <span>File</span>
          <span className="mono" style={{ fontSize: 11.5 }}>
            {save.path}
          </span>
        </div>

        {mods && diff && profile && (
          <div>
            <div className="section-title">Compared with {profile.name}</div>
            <div className="dim" style={{ fontSize: 12.5 }}>
              {!diff.added.length && !diff.removed.length
                ? diff.sameOrder
                  ? "Same mods, in the same order."
                  : "Same mods, in a different order."
                : [
                    diff.added.length ? `${diff.added.length} mod${diff.added.length > 1 ? "s" : ""} not in the profile` : "",
                    diff.removed.length ? `${diff.removed.length} only in the profile` : "",
                    !diff.sameOrder ? "a different order" : "",
                  ]
                    .filter(Boolean)
                    .join(" · ")}
              {diff.missing.length ? (
                <>
                  {" · "}
                  <span className="sev-error">{diff.missing.length} not installed</span>
                </>
              ) : null}
            </div>
          </div>
        )}

        <div className="actions">
          <button className="btn primary" disabled={!mods} onClick={props.onNewProfile}>
            <Plus size={14} /> New profile from this save
          </button>
          <button className="btn" disabled={!mods || !profile} onClick={useInProfile} title="Replace the current profile's list with this save's mods">
            <Replace size={14} /> Use in {profile?.name ?? "this profile"}
          </button>
          <button className="btn ghost" onClick={() => api.openFolder(folder).catch((e) => s.toast("error", errorText(e)))}>
            <FolderOpen size={14} /> Folder
          </button>
        </div>
        {elsewhere && profile && (
          <div className="faint" style={{ fontSize: 12, marginTop: -6 }}>
            {profile.name} {profile.isolated ? "keeps its own saves" : "uses the game's saves"}, so RimWorld will not list this save while it is in use. A
            new profile made from it can take a copy.
          </div>
        )}

        {!mods && !props.error && !save.problem && (
          <div className="row dim">
            <Loader2 size={14} className="spin" /> Reading the mod list…
          </div>
        )}
        {mods && diff && (
          <div>
            <div className="tabs" style={{ marginBottom: 8 }}>
              {(
                [
                  ["all", `All ${mods.length}`],
                  ["missing", `Not installed ${diff.missing.length}`],
                  ["diff", `Differences ${diff.added.length + diff.removed.length}`],
                ] as const
              ).map(([k, label]) => (
                <button key={k} className={`tab${tab === k ? " active" : ""}`} onClick={() => setTab(k)}>
                  {label}
                </button>
              ))}
            </div>
            <div className="save-mods">
              {tab !== "diff" &&
                (tab === "all" ? mods : diff.missing).map((e) => <SaveModRow key={e.id} entry={e} index={position.get(e.id)} name={nameOf(e)} />)}
              {tab === "diff" && (
                <>
                  {diff.added.map((e) => (
                    <SaveModRow key={`+${e.id}`} entry={e} index={position.get(e.id)} name={nameOf(e)} mark="added" />
                  ))}
                  {diff.removed.map((id) => (
                    <SaveModRow key={`-${id}`} entry={{ id }} name={nameOfId(id)} mark="removed" />
                  ))}
                  {!diff.added.length && !diff.removed.length && (
                    <div className="faint" style={{ padding: "8px 4px" }}>
                      {diff.sameOrder ? "No differences." : "The same mods, in a different order."}
                    </div>
                  )}
                </>
              )}
              {tab === "missing" && !diff.missing.length && (
                <div className="faint" style={{ padding: "8px 4px" }}>
                  Every mod this save uses is installed.
                </div>
              )}
            </div>
          </div>
        )}
      </div>
    </>
  );
}

function SaveModRow({ entry, index, name, mark }: { entry: ProfileEntry; index?: number; name: string; mark?: "added" | "removed" }) {
  const s = useStore();
  const mod = s.byId.get(entry.id);
  const official = mod?.source === "core" || mod?.source === "dlc";
  const ws = entry.workshopId ?? mod?.workshopId;
  return (
    <div className={`save-mod${mod ? "" : " missing"}`} title={entry.id}>
      <span className="mod-index">{index ?? ""}</span>
      {mark === "added" && <Plus size={13} className="sev-info" aria-label="Not in the profile" />}
      {mark === "removed" && <Minus size={13} className="faint" aria-label="Only in the profile" />}
      <span className="mod-name">{name}</span>
      {mark === "added" && <span className="faint save-mod-note">not in the profile</span>}
      {mark === "removed" && <span className="faint save-mod-note">only in the profile</span>}
      {!mod && mark !== "removed" && <span className="sev-error save-mod-note">not installed</span>}
      {mod && !official && !mod.supportsCurrent && (
        <span title={`Not marked for RimWorld ${s.env?.version}`}>
          <TriangleAlert size={13} className="sev-warning" />
        </span>
      )}
      {!mod && ws && (
        <button className="btn ghost icon small" title="Open its Workshop page" onClick={() => api.openUrl(workshopUrl(ws))}>
          <ExternalLink size={13} />
        </button>
      )}
    </div>
  );
}

/** Where a new isolated profile's mod settings are copied from, in words. */
function settingsSource(p: Place, label: (p: Place) => string): string {
  if (p.kind === "game") return "the game's data folder";
  if (p.kind === "profile") return label(p);
  return "the save's folder (or the game's, if it has none)";
}

function FromSaveDialog(props: { save: SaveSummary; mods: ProfileEntry[]; settingsFrom: string; onClose: () => void; onCreated: () => void }) {
  const { save, mods } = props;
  const s = useStore();
  const freeName = useMemo(() => {
    const taken = new Set(s.profiles.map((p) => p.name.toLowerCase()));
    let name = save.name;
    for (let n = 2; taken.has(name.toLowerCase()); n++) name = `${save.name} (${n})`;
    return name;
  }, [s.profiles, save.name]);
  const [name, setName] = useState(freeName);
  const [isolated, setIsolated] = useState(true);
  const [copySave, setCopySave] = useState(true);
  const [copySettings, setCopySettings] = useState(true);
  const [switchTo, setSwitchTo] = useState(true);
  const missing = mods.filter((m) => !s.byId.has(m.id)).length;

  const create = async () => {
    const r = await s.run(copySave && isolated ? "Creating profile and copying the save…" : "Creating profile…", () =>
      api.createProfile({ name, from: "save", save: save.path, isolated, copySettings, copySave }),
    );
    if (!r) return;
    s.setProfiles(r.profiles);
    props.onClose();
    s.toast("success", `Created ${r.profile.name} with ${r.profile.mods.length} mods${missing ? `, ${missing} not installed yet` : ""}.`);
    props.onCreated();
    if (switchTo && (await askToLeave())) {
      await s.switchProfile(r.profile.id);
      s.setView("mods");
    }
  };

  return (
    <Modal
      title={`New profile from ${save.name}`}
      onClose={props.onClose}
      footer={
        <>
          <button className="btn ghost" onClick={props.onClose}>
            Cancel
          </button>
          <button className="btn primary" disabled={!name.trim()} onClick={create}>
            Create
          </button>
        </>
      }
    >
      <div className="dim">
        The profile starts with the {mods.length} mods this save was played with, in the same order
        {missing ? `. ${missing === 1 ? "One is" : `${missing} are`} not installed; the Mods page offers to subscribe to ${missing === 1 ? "it" : "them"}` : ""}.
      </div>
      <div>
        <div className="label">Name</div>
        <input className="input" style={{ width: "100%" }} autoFocus value={name} onChange={(e) => setName(e.target.value)} />
      </div>
      <div className="radio-cards">
        <label className={`radio-card${isolated ? " on" : ""}`}>
          <input type="radio" checked={isolated} onChange={() => setIsolated(true)} />
          <div>
            <div>Own saves and mod settings</div>
            <div className="faint" style={{ fontSize: 12 }}>
              The game runs with this profile's own data folder, so this colony and its mod settings stay with this mod list.
            </div>
          </div>
        </label>
        <label className={`radio-card${!isolated ? " on" : ""}`}>
          <input type="radio" checked={!isolated} onChange={() => setIsolated(false)} />
          <div>
            <div>Use the game's saves and mod settings</div>
            <div className="faint" style={{ fontSize: 12 }}>
              Only the mod list changes.
            </div>
          </div>
        </label>
      </div>
      {isolated && (
        <div className="col">
          <label className="check">
            <input type="checkbox" checked={copySave} onChange={(e) => setCopySave(e.target.checked)} />
            <span>
              Copy this save into the profile ({formatBytes(save.size)}), to play on there
              <div className="faint" style={{ fontSize: 12 }}>
                The original stays where it is.
              </div>
            </span>
          </label>
          <label className="check">
            <input type="checkbox" checked={copySettings} onChange={(e) => setCopySettings(e.target.checked)} />
            <span>Start with a copy of the mod settings from {props.settingsFrom}</span>
          </label>
        </div>
      )}
      <label className="check">
        <input type="checkbox" checked={switchTo} onChange={(e) => setSwitchTo(e.target.checked)} />
        <span>Switch to it now</span>
      </label>
    </Modal>
  );
}

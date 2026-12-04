import { useEffect, useMemo, useState } from "react";
import { X } from "lucide-react";
import { errorText } from "../../api";
import { rw, type ModInfo, type Rule } from "./api";
import { useRimWorld } from "./store";
import { useShell } from "../../shell/store";
import { Modal } from "../../components/ui";

const EMPTY: Rule = { loadAfter: [], loadBefore: [], incompatibleWith: [], loadTop: false, loadBottom: false };

/** Edits the user's own load order rule for one mod (stored in userRules.json). */
export function RulesDialog({ mod, onClose }: { mod: ModInfo; onClose: () => void }) {
  const mods = useRimWorld((s) => s.mods);
  const byId = useRimWorld((s) => s.byId);
  const setRules = useRimWorld((s) => s.setRules);
  const toast = useShell((s) => s.toast);
  const [rule, setRule] = useState<Rule | null>(null);
  const key = mod.packageId.toLowerCase();

  useEffect(() => {
    rw.getUserRule(key).then(setRule, (e) => toast("error", errorText(e)));
  }, [key, toast]);

  const options = useMemo(
    () => mods.filter((m) => m.id !== mod.id).map((m) => ({ id: m.packageId.toLowerCase(), name: m.name })),
    [mods, mod.id],
  );

  if (!rule) return null;
  const save = async () => {
    try {
      setRules(await rw.setUserRule(key, rule));
      toast("success", `Rules for ${mod.name} saved.`);
      onClose();
    } catch (e) {
      toast("error", errorText(e));
    }
  };

  const list = (field: "loadAfter" | "loadBefore" | "incompatibleWith", label: string) => (
    <IdList
      label={label}
      ids={rule[field]}
      options={options}
      nameOf={(id) => byId.get(id)?.name ?? byId.get(`${id}_steam`)?.name ?? id}
      onChange={(ids) => setRule({ ...rule, [field]: ids })}
    />
  );

  return (
    <Modal
      title={`Your rules for ${mod.name}`}
      onClose={onClose}
      wide
      footer={
        <>
          <button className="btn ghost" onClick={() => setRule(EMPTY)}>
            Clear
          </button>
          <span className="grow" />
          <button className="btn ghost" onClick={onClose}>
            Cancel
          </button>
          <button className="btn primary" onClick={save}>
            Save rules
          </button>
        </>
      }
    >
      <div className="dim">
        These rules apply in every profile, on top of what the mod's author and the community rules say. Your rules win
        when they disagree.
      </div>
      {list("loadAfter", "Load after")}
      {list("loadBefore", "Load before")}
      {list("incompatibleWith", "Does not work with")}
      <label className="check">
        <input
          type="checkbox"
          checked={rule.loadTop}
          onChange={(e) => setRule({ ...rule, loadTop: e.target.checked, loadBottom: e.target.checked ? false : rule.loadBottom })}
        />
        <span>Load near the top, with the frameworks</span>
      </label>
      <label className="check">
        <input
          type="checkbox"
          checked={rule.loadBottom}
          onChange={(e) => setRule({ ...rule, loadBottom: e.target.checked, loadTop: e.target.checked ? false : rule.loadTop })}
        />
        <span>Load at the bottom</span>
      </label>
    </Modal>
  );
}

function IdList(props: {
  label: string;
  ids: string[];
  options: { id: string; name: string }[];
  nameOf: (id: string) => string;
  onChange: (ids: string[]) => void;
}) {
  const [text, setText] = useState("");
  const listId = `opts-${props.label.replace(/\W/g, "")}`;
  const add = () => {
    const t = text.trim().toLowerCase();
    if (!t) return;
    const match = props.options.find((o) => o.id === t || o.name.toLowerCase() === t);
    const id = match?.id ?? t;
    if (!props.ids.includes(id)) props.onChange([...props.ids, id]);
    setText("");
  };
  return (
    <div>
      <div className="label">{props.label}</div>
      <div className="chips" style={{ marginBottom: props.ids.length ? 6 : 0 }}>
        {props.ids.map((id) => (
          <span className="chip" key={id} title={id}>
            {props.nameOf(id)}
            <X size={12} style={{ cursor: "pointer" }} onClick={() => props.onChange(props.ids.filter((x) => x !== id))} />
          </span>
        ))}
      </div>
      <div className="row">
        <input
          className="input grow"
          list={listId}
          placeholder="Mod name or package id"
          value={text}
          onChange={(e) => setText(e.target.value)}
          onKeyDown={(e) => e.key === "Enter" && add()}
        />
        <button className="btn" onClick={add} disabled={!text.trim()}>
          Add
        </button>
      </div>
      <datalist id={listId}>
        {props.options.map((o) => (
          <option key={o.id} value={o.id}>
            {o.name}
          </option>
        ))}
      </datalist>
    </div>
  );
}

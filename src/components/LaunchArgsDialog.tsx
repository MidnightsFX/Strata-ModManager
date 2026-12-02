import { useEffect, useState } from "react";
import { api } from "../api";
import { useStore } from "../store";
import { Modal } from "./ui";

/** RimWorld: a profile's own launch options, added after the ones in Settings. */
export function LaunchArgsDialog({ profileId, onClose }: { profileId: string; onClose: () => void }) {
  const s = useStore();
  const [args, setArgs] = useState<string | null>(null);
  const [isolated, setIsolated] = useState(false);
  const [name, setName] = useState("");

  useEffect(() => {
    if (s.profile?.id === profileId) {
      setArgs(s.profile.launchArgs);
      setIsolated(s.profile.isolated);
      setName(s.profile.name);
      return;
    }
    api
      .getProfile(profileId)
      .then((p) => {
        setArgs(p.launchArgs);
        setIsolated(p.isolated);
        setName(p.name);
      })
      .catch(() => setArgs(""));
    // Only the profile it opened for.
  }, [profileId]);

  const exe = s.env?.exe?.split(/[\\/]/).pop() ?? "RimWorld";
  const command = [exe, isolated ? "-savedatafolder=<the profile's data folder>" : "", s.settings?.launchArgs ?? "", args ?? ""]
    .map((p) => p.trim())
    .filter(Boolean)
    .join(" ");

  const save = async () => {
    if (args === null) return;
    if (await s.setLaunchArgs(profileId, args)) onClose();
  };

  return (
    <Modal
      title={`Launch options for ${name}`}
      onClose={onClose}
      footer={
        <>
          <button className="btn ghost" onClick={onClose}>
            Cancel
          </button>
          <button className="btn primary" disabled={args === null} onClick={save}>
            Save
          </button>
        </>
      }
    >
      <div>
        <div className="label">This profile's options</div>
        <input
          className="input mono"
          style={{ width: "100%" }}
          autoFocus
          value={args ?? ""}
          placeholder="e.g. -popupwindow -quicktest"
          onChange={(e) => setArgs(e.target.value)}
        />
        <div className="field-help">Added after the options in Settings, which every profile uses.</div>
      </div>
      <div>
        <div className="label">Starts as</div>
        <div className="command-preview mono">{command}</div>
      </div>
    </Modal>
  );
}

import type { Plan } from "../api";
import { Modal } from "../components/ui";
import { formatBytes, packageOwner } from "../format";
import { itemName } from "./store";
import type { ModsUi } from "../games/registry";

/** Asks before an install that brings more than the one package asked for. */
export function PlanDialogHost({ mods }: { mods: ModsUi }) {
  const pending = mods.store((s) => s.pendingPlan);
  if (!pending) return null;
  return <PlanDialog title={pending.title} plan={pending.plan} sourceShort={mods.sourceShort} onDone={pending.resolve} />;
}

function PlanDialog({ title, plan, sourceShort, onDone }: { title: string; plan: Plan; sourceShort: (source: string) => string; onDone: (ok: boolean) => void }) {
  const size = plan.items.reduce((n, i) => n + i.size, 0);
  const count = plan.items.length + plan.pending.length;
  const why = { requested: "", dependency: "needed by another", update: "update" } as const;
  return (
    <Modal
      title={title}
      onClose={() => onDone(false)}
      footer={
        <>
          <button className="btn ghost" onClick={() => onDone(false)}>
            Cancel
          </button>
          <button className="btn primary" disabled={!count} onClick={() => onDone(true)}>
            Install {count} package{count === 1 ? "" : "s"}
          </button>
        </>
      }
    >
      <div className="dim">These go into the profile{size ? ` (${formatBytes(size)} to download, less what is cached)` : ""}:</div>
      <div className="plan-list">
        {plan.items.map((i) => (
          <div key={i.fullName} className="plan-item">
            <span className="grow ellipsis">
              <b>{itemName(i)}</b> {!i.name && <span className="faint">by {packageOwner(i.fullName)}</span>}
            </span>
            <span className="faint">{why[i.reason]}</span>
            <span className="mono">{i.replaces ? `${i.replaces} → ${i.version}` : i.version}</span>
            <span className="chip">{sourceShort(i.source)}</span>
          </div>
        ))}
      </div>
      {plan.pending.length > 0 && (
        <div className="dim">
          Download {plan.pending.length === 1 ? "this one" : "these"} on {plan.pending.length === 1 ? "its site" : "their sites"} yourself; Strata shows where next:{" "}
          {plan.pending.map((p) => p.name).join(", ")}.
        </div>
      )}
      {plan.missing.length > 0 && (
        <div className="sev-warning">No source has {plan.missing.join(", ")}. The rest can still be installed, but may not work without it.</div>
      )}
    </Modal>
  );
}

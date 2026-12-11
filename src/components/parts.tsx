import { useEffect, useState } from "react";
import { convertFileSrc } from "@tauri-apps/api/core";
import { ArrowUpCircle, Check, Download, Loader2 } from "lucide-react";
import { useShell } from "../shell/store";
import { api, errorText, type PackSummary } from "../api";

/** A mod's icon: a local file, a URL, or its first letter. */
export function ModIcon({ src, name, size = 32 }: { src?: string | null; name: string; size?: number }) {
  const [failed, setFailed] = useState(false);
  useEffect(() => setFailed(false), [src]);
  const url = !src ? null : /^https?:/.test(src) ? src : convertFileSrc(src);
  return (
    <span className="entry-icon" style={{ width: size, height: size }}>
      {url && !failed ? <img src={url} alt="" loading="lazy" draggable={false} onError={() => setFailed(true)} /> : <span>{name.slice(0, 1).toUpperCase()}</span>}
    </span>
  );
}

/** A modpack's icon, owner and description, as its server has them. */
export function PackHeader({ pack }: { pack: PackSummary }) {
  return (
    <div className="row" style={{ gap: 12, alignItems: "flex-start" }}>
      <ModIcon src={pack.iconUrl} name={pack.name} size={56} />
      <div style={{ minWidth: 0 }}>
        <div className="faint">
          by {pack.owner} · version {pack.latestRevision}
        </div>
        {pack.description && <div className="dim">{pack.description}</div>}
      </div>
    </div>
  );
}

/** A README or changelog, loaded by `load`. */
export function Markdown({ load, deps }: { load: () => Promise<string | null>; deps: unknown[] }) {
  const [state, setState] = useState<{ html: string | null; error: string | null; loading: boolean }>({ html: null, error: null, loading: true });
  useEffect(() => {
    let live = true;
    setState({ html: null, error: null, loading: true });
    load()
      .then((html) => live && setState({ html, error: null, loading: false }))
      .catch((e) => live && setState({ html: null, error: errorText(e), loading: false }));
    return () => {
      live = false;
    };
    // The caller lists what the content depends on.
  }, deps);
  if (state.loading) {
    return (
      <div className="faint row">
        <Loader2 size={14} className="spin" /> Loading…
      </div>
    );
  }
  if (state.error) return <div className="sev-warning">{state.error}</div>;
  if (!state.html) return <div className="faint">Nothing here.</div>;
  return <Html html={state.html} />;
}

/** Sanitized HTML from the backend. Links open in the system browser. */
export function Html({ html }: { html: string }) {
  return (
    <div
      className="markdown"
      onClick={(e) => {
        const a = (e.target as HTMLElement).closest("a");
        if (!a) return;
        e.preventDefault();
        const href = a.getAttribute("href");
        if (href && /^https?:/.test(href)) api.openUrl(href);
      }}
      dangerouslySetInnerHTML={{ __html: html }}
    />
  );
}

export function Switch({ on, onChange, disabled, title }: { on: boolean; onChange: (on: boolean) => void; disabled?: boolean; title?: string }) {
  return (
    <button
      className={`switch${on ? " on" : ""}`}
      role="switch"
      aria-checked={on}
      disabled={disabled}
      title={title}
      onClick={(e) => {
        e.stopPropagation();
        onChange(!on);
      }}
    >
      <span />
    </button>
  );
}

/** In a browse row's title: the version the profile has, or the update waiting for it. */
export function InstalledChip({ version, update }: { version: string | null | undefined; update?: string | null }) {
  if (update) return <span className="chip accent">→ {update}</span>;
  return (
    <span className="chip good">
      <Check size={10} /> {version || "Installed"}
    </span>
  );
}

/** A browse row's Install or Update button. It waits while another job runs, since two installs
 * into one profile at once would race. */
export function RowAction({ update, onClick }: { update?: boolean; onClick: () => void }) {
  const busy = useShell((s) => !!s.busy);
  return (
    <button
      className={`btn small row-action${update ? " primary" : ""}`}
      disabled={busy}
      onClick={(e) => {
        e.stopPropagation();
        onClick();
      }}
    >
      {update ? <ArrowUpCircle size={13} /> : <Download size={13} />} {update ? "Update" : "Install"}
    </button>
  );
}

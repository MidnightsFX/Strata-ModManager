import { setAppearance, useAppearance, type Theme } from "../appearance";

const THEMES: [Theme, string][] = [
  ["strata", "Strata"],
  ["blue", "Blue"],
  ["obsidian", "Obsidian"],
];

/** The app-wide part of each game's Settings page. Changes apply at once; there is nothing to save. */
export function AppearanceSettings({ card }: { card?: boolean }) {
  const a = useAppearance();

  const scaleField = (key: "browseScale" | "installedScale", label: string, help: string) => (
    <div className="field">
      <div className="field-label">{label}</div>
      <div className="col" style={{ gap: 4 }}>
        <div className="row">
          <input
            className="grow"
            type="range"
            min={0.75}
            max={1.5}
            step={0.05}
            value={a[key]}
            onChange={(e) => setAppearance({ [key]: Math.round(Number(e.target.value) * 100) / 100 })}
          />
          <span className="scale-value mono">{Math.round(a[key] * 100)}%</span>
          <button className="btn ghost small" disabled={a[key] === 1} onClick={() => setAppearance({ [key]: 1 })}>
            Reset
          </button>
        </div>
        <div className="field-help">{help}</div>
      </div>
    </div>
  );

  const fields = (
    <>
      <div className="field">
        <div className="field-label">Colours</div>
        <div className="theme-cards">
          {THEMES.map(([id, name]) => (
            <button key={id} className={`theme-card${a.theme === id ? " on" : ""}`} onClick={() => setAppearance({ theme: id })}>
              <span className="theme-preview" data-theme={id}>
                <i />
                <span>
                  <span className="tp-row on" />
                  <span className="tp-row" />
                  <span className="tp-accent" />
                </span>
              </span>
              <b>{name}</b>
            </button>
          ))}
        </div>
      </div>
      {scaleField("browseScale", "Browse list", "How large each mod is when browsing for mods.")}
      {scaleField("installedScale", "Installed list", "How large each mod is in a profile's mod list.")}
    </>
  );

  return (
    <section className="settings-section">
      <h2>
        Appearance <span className="faint" style={{ fontWeight: 400 }}>· every game</span>
      </h2>
      {card ? (
        <div className="card" style={{ padding: "4px 16px" }}>
          {fields}
        </div>
      ) : (
        fields
      )}
    </section>
  );
}

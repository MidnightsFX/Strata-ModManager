import { create } from "zustand";

export type Theme = "strata" | "blue" | "obsidian";

export interface Appearance {
  theme: Theme;
  browseScale: number;
  installedScale: number;
}

const KEY = "appearance";
const DEFAULTS: Appearance = { theme: "strata", browseScale: 1, installedScale: 1 };

// Kept in the webview's storage rather than app.json so the theme is known before the first paint.
function load(): Appearance {
  try {
    return { ...DEFAULTS, ...JSON.parse(localStorage.getItem(KEY) ?? "{}") };
  } catch {
    return DEFAULTS;
  }
}

export const useAppearance = create<Appearance>(load);

export function setAppearance(change: Partial<Appearance>) {
  useAppearance.setState(change);
  localStorage.setItem(KEY, JSON.stringify(useAppearance.getState()));
}

document.documentElement.dataset.theme = useAppearance.getState().theme;
useAppearance.subscribe((a) => (document.documentElement.dataset.theme = a.theme));

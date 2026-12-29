import { useSyncExternalStore } from "react";

/** App themes: id, name, a few words, and the swatch colors shown in Settings. */
export const THEMES: { id: string; name: string; blurb: string; swatch: [string, string, string] }[] = [
  { id: "celestial", name: "Celestial", blurb: "The divine skin theme", swatch: ["#0b0a0f", "#783cb5", "#c084fc"] },
  { id: "gmod", name: "GMod", blurb: "Full-screen menu like Garry's Mod, with Deadlock art behind it", swatch: ["#08060c", "#6a2bc2", "#ffffff"] },
  { id: "purple", name: "Dark purple", blurb: "Purple on black", swatch: ["#08060c", "#6a2bc2", "#b98cff"] },
  { id: "deadlock", name: "Deadlock", blurb: "Brass, copper and old paper", swatch: ["#100d09", "#b8692e", "#e8c27a"] },
  { id: "christmas", name: "Christmas", blurb: "Red, pine green, gold and snow", swatch: ["#08110d", "#c8303c", "#f3c969"] },
  { id: "league", name: "League", blurb: "Navy, gold and a touch of teal", swatch: ["#010a13", "#c8aa6e", "#0ac8b9"] },
  { id: "midnight", name: "Midnight", blurb: "Deep blue", swatch: ["#070a12", "#3b6fe0", "#8ab4ff"] },
  { id: "emerald", name: "Emerald", blurb: "Calm green", swatch: ["#07100c", "#1f9d6b", "#6ee7b7"] },
  { id: "crimson", name: "Crimson", blurb: "Dark red", swatch: ["#110809", "#b3263a", "#fb7185"] },
  { id: "sakura", name: "Sakura", blurb: "Soft pink", swatch: ["#120a10", "#d0508e", "#f9a8d4"] },
  { id: "ocean", name: "Ocean", blurb: "Cyan and deep sea", swatch: ["#061015", "#0e8fb0", "#67e8f9"] },
  { id: "sunset", name: "Sunset", blurb: "Warm orange", swatch: ["#120b07", "#e0662a", "#fdba74"] },
  { id: "toxic", name: "Toxic", blurb: "Acid lime", swatch: ["#0a0f06", "#65a30d", "#bef264"] },
  { id: "royal", name: "Royal", blurb: "Gold on violet", swatch: ["#0d0814", "#6d28d9", "#facc15"] },
  { id: "arctic", name: "Arctic", blurb: "Ice blue and frost", swatch: ["#0a0f14", "#4f8fb8", "#cfe8f7"] },
  { id: "mono", name: "Mono", blurb: "Plain grey, no color", swatch: ["#0b0b0c", "#52525b", "#e4e4e7"] },
];

/** The theme that brings a layout of its own: a main menu and a bottom bar in place of the sidebar. */
export const GMOD = "gmod";

/** Ways to lay out the app around the pages. */
export const LAYOUTS: { id: string; name: string; blurb: string }[] = [
  { id: "classic", name: "Classic", blurb: "Sidebar with names" },
  { id: "rail", name: "Rail", blurb: "Slim icon bar, more room" },
  { id: "topbar", name: "Top bar", blurb: "Pages across the top" },
  { id: "floating", name: "Floating", blurb: "Glass panels with space around" },
];

export type Settings = {
  theme: string;
  /** How the navigation sits: classic, rail, topbar or floating. */
  layout: string;
  /** Spacing: comfortable or compact. */
  density: string;
  /** Corners: round or sharp. */
  corners: string;
  /** Interface size, 0.85 to 1.25. */
  scale: number;
  /** Turn off animations and moving effects (snow). */
  reduceMotion: boolean;
  /** Theme effects such as Christmas snow. */
  effects: boolean;
  /** Open the last mod again when the app starts. */
  reopenLast: boolean;
  /** Come back to the page that was open last. */
  rememberPage: boolean;
  /** The welcome tutorial was finished or skipped. */
  tutorialDone: boolean;
  /** What to call the user ("" = no name). */
  userName: string;
  /** The question for a name was skipped: do not ask again. */
  nameSkipped: boolean;
  /** Greet at start and ask: continue the last session or start a new one. */
  welcome: boolean;
};

const DEFAULTS: Settings = {
  theme: "celestial",
  layout: "classic",
  density: "comfortable",
  corners: "round",
  scale: 1,
  reduceMotion: false,
  effects: true,
  reopenLast: true,
  rememberPage: true,
  tutorialDone: false,
  userName: "",
  nameSkipped: false,
  welcome: true,
};

const KEY = "dl.settings";
function load(): Settings {
  try {
    const v = JSON.parse(localStorage.getItem(KEY) ?? "{}");
    const s = { ...DEFAULTS, ...(v && typeof v === "object" ? v : {}) };
    if (s.theme === "deadforge") s.theme = "celestial"; // its name before
    return s;
  } catch {
    return { ...DEFAULTS };
  }
}

let current = load();
const listeners = new Set<() => void>();

/** Put the theme, size and motion settings on the page. */
export function applySettings(s: Settings = current) {
  const el = document.documentElement;
  el.dataset.theme = THEMES.some((t) => t.id === s.theme) ? s.theme : "celestial";
  // Its menu takes the place of every layout, and its panels are square.
  const gmod = el.dataset.theme === GMOD;
  el.dataset.layout = gmod ? "menu" : LAYOUTS.some((l) => l.id === s.layout) ? s.layout : "classic";
  el.dataset.density = s.density === "compact" ? "compact" : "comfortable";
  el.dataset.corners = gmod || s.corners === "sharp" ? "sharp" : "round";
  el.style.setProperty("zoom", String(Math.min(1.25, Math.max(0.85, s.scale))));
  el.classList.toggle("reduce-motion", s.reduceMotion);
}

export function getSettings() {
  return current;
}

export function setSettings(patch: Partial<Settings>) {
  current = { ...current, ...patch };
  try {
    localStorage.setItem(KEY, JSON.stringify(current));
  } catch {
    /* storage is optional */
  }
  applySettings();
  listeners.forEach((f) => f());
}

export function resetSettings() {
  setSettings({ ...DEFAULTS, tutorialDone: true, userName: current.userName, nameSkipped: current.nameSkipped });
}

// The viewer window shares storage: follow changes made in the main window.
window.addEventListener("storage", (e) => {
  if (e.key !== KEY) return;
  current = load();
  applySettings();
  listeners.forEach((f) => f());
});

export function useSettings(): Settings {
  return useSyncExternalStore(
    (f) => {
      listeners.add(f);
      return () => listeners.delete(f);
    },
    () => current,
  );
}

// ---- Memory: small things the app keeps between runs ------------------------------------------

const MEM = "dl.memory";
export type Memory = {
  page?: string;
  lastVpk?: string;
  /** The hero picked last, on any page. */
  hero?: string;
  /** The effect opened last on the Effects page. */
  effect?: string;
  /** Effects with a star, and those opened last, the newest first. */
  effectStars?: string[];
  effectRecent?: string[];
  /** The list of effects shows pictures, unless this is false. */
  effectPictures?: boolean;
  /** The widths of the lists that were dragged wider, by page. */
  panes?: Record<string, number>;
  /** The effect that one played inside. */
  within?: string;
  /** The abilities or items it was picked at. */
  from?: string[];
  /** The system of it that was picked, and how that played. */
  system?: { place: number[]; path: string; together: boolean; inside: boolean };
};
export function memory(): Memory {
  try {
    return JSON.parse(localStorage.getItem(MEM) ?? "{}") ?? {};
  } catch {
    return {};
  }
}
export function remember(patch: Partial<Memory>) {
  try {
    localStorage.setItem(MEM, JSON.stringify({ ...memory(), ...patch }));
  } catch {
    /* storage is optional */
  }
}
export function forget() {
  try {
    localStorage.removeItem(MEM);
    localStorage.removeItem("dl.recent");
  } catch {
    /* storage is optional */
  }
}

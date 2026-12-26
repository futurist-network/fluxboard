import { useSyncExternalStore } from "react";

/** Оформление: тема, оттенок поверхностей, цвет акцента и прозрачность фона окна. */
export type Mode = "dark" | "light" | "system";
export type Tone = "neutral" | "warm" | "cool";
export type Accent = "gold" | "blue" | "green" | "violet" | "coral" | "teal";

export interface Look {
  mode: Mode;
  tone: Tone;
  accent: Accent;
  /** Прозрачность фона в процентах: 0 — фон плотный. */
  glass: number;
}

export const ACCENTS: Accent[] = ["gold", "blue", "green", "violet", "coral", "teal"];
export const MAX_GLASS = 70;

const STORAGE_KEY = "fluxboard.look";
const DEFAULT: Look = { mode: "dark", tone: "neutral", accent: "gold", glass: 0 };
const system = window.matchMedia("(prefers-color-scheme: light)");

function load(): Look {
  try {
    const raw = JSON.parse(localStorage.getItem(STORAGE_KEY) ?? "{}") as Partial<Look>;
    return {
      mode: raw.mode === "light" || raw.mode === "system" ? raw.mode : "dark",
      tone: raw.tone === "warm" || raw.tone === "cool" ? raw.tone : "neutral",
      accent: ACCENTS.includes(raw.accent as Accent) ? (raw.accent as Accent) : "gold",
      glass: Math.min(MAX_GLASS, Math.max(0, Number(raw.glass) || 0)),
    };
  } catch {
    return DEFAULT;
  }
}

let look = load();
// Снимок для подписчиков: меняется и при смене настроек, и при смене темы системы.
let state = { look, light: false };
const listeners = new Set<() => void>();

function apply() {
  const light = look.mode === "light" || (look.mode === "system" && system.matches);
  const root = document.documentElement;
  root.dataset.theme = light ? "light" : "dark";
  root.dataset.tone = look.tone;
  root.dataset.accent = look.accent;
  root.style.setProperty("--bg-alpha", String(1 - look.glass / 100));
  state = { look, light };
  listeners.forEach((fn) => fn());
}

apply();
system.addEventListener("change", apply);

export function setLook(patch: Partial<Look>) {
  look = { ...look, ...patch };
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(look));
  } catch {
    // Хранилище недоступно — оформление действует до закрытия окна.
  }
  apply();
}

const subscribe = (fn: () => void) => {
  listeners.add(fn);
  return () => listeners.delete(fn);
};

/** Текущее оформление; `light` — какая тема действует на деле (с учётом темы системы). */
export function useLook() {
  return useSyncExternalStore(subscribe, () => state);
}

/** Значение переменной оформления, как оно действует сейчас. */
export const themeColor = (name: string) => getComputedStyle(document.documentElement).getPropertyValue(name).trim();

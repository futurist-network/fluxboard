import { useSyncExternalStore } from "react";
import { EN } from "./i18n.en";

/** Язык интерфейса. Русский — исходный: его строки служат ключами словаря. */
export type Lang = "ru" | "en";

/** Языки для выбора в настройках: код и самоназвание (не переводится). */
export const LANGS: [Lang, string][] = [
  ["ru", "Русский"],
  ["en", "English"],
];

const STORAGE_KEY = "fluxboard.lang";

function stored(): Lang {
  try {
    return localStorage.getItem(STORAGE_KEY) === "en" ? "en" : "ru";
  } catch {
    return "ru";
  }
}

let current: Lang = stored();
const listeners = new Set<() => void>();
document.documentElement.lang = current;

export const getLang = (): Lang => current;

/** Меняет язык сразу во всём интерфейсе и запоминает выбор до следующего запуска. */
export function setLang(lang: Lang) {
  if (lang === current) return;
  current = lang;
  document.documentElement.lang = lang;
  try {
    localStorage.setItem(STORAGE_KEY, lang);
  } catch {
    // Хранилище недоступно — язык действует до закрытия окна.
  }
  listeners.forEach((notify) => notify());
}

const subscribe = (notify: () => void) => {
  listeners.add(notify);
  return () => {
    listeners.delete(notify);
  };
};

/** Текущий язык; компонент, вызвавший хук, перерисовывается при смене языка. */
export const useLang = (): Lang => useSyncExternalStore(subscribe, getLang, getLang);

/**
 * Строка интерфейса на текущем языке. Ключ — русский текст; если перевода нет, остаётся он.
 * Подстановки пишутся как `{имя}`: `t("изменено: {n}", { n: 3 })`.
 */
export function t(ru: string, vars?: Record<string, string | number>): string {
  const text = current === "en" ? (EN[ru] ?? ru) : ru;
  if (!vars) return text;
  return text.replace(/\{(\w+)\}/g, (whole, name: string) => (name in vars ? String(vars[name]) : whole));
}

/**
 * Помечает строку как ключ перевода, не переводя её: для списков на уровне модуля,
 * которые создаются один раз. Перевод — при отрисовке: `t(label)`.
 */
export const tk = (ru: string): string => ru;

/** Локаль для дат и чисел на текущем языке. */
export const locale = (): string => (current === "en" ? "en-US" : "ru-RU");

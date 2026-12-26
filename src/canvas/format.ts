import type { CellValue } from "../core";
import { getLang, locale } from "../i18n";

// Запись чисел зависит от языка: «12 000,5» по-русски, "12,000.5" по-английски.
const formats = new Map<string, Intl.NumberFormat>();
function number(): Intl.NumberFormat {
  const key = locale();
  let found = formats.get(key);
  if (!found) {
    found = new Intl.NumberFormat(key, { maximumFractionDigits: 2 });
    formats.set(key, found);
  }
  return found;
}

export const formatNumber = (x: number) => number().format(x);

/** Разница со знаком: «+12 000», «−3,5». */
export const formatDelta = (x: number) => (x > 0 ? "+" : x < 0 ? "−" : "") + number().format(Math.abs(x));

export const numberOf = (v: CellValue | undefined) => (v && "value" in v ? v.value : undefined);

/**
 * Число из поля ввода: пробелы-разделители игнорируются, запятая считается точкой.
 * В английском интерфейсе запятая перед тройкой цифр — разделитель тысяч ("12,000.5").
 */
export function parseNumber(text: string): number | null {
  let cleaned = text.replace(/[\s\u00a0\u202f]/g, "");
  if (getLang() === "en") cleaned = cleaned.replace(/,(?=\d{3}(?:\D|$))/g, "");
  cleaned = cleaned.replace(",", ".");
  if (cleaned === "") return null;
  const x = Number(cleaned);
  return Number.isFinite(x) ? x : null;
}

import { invoke } from "@tauri-apps/api/core";

export interface Pong {
  message: string;
  core_version: string;
  received_at_ms: number;
}

export interface BenchConfig {
  autorun: boolean;
  nodes: number;
  /** Показывать ли фон-сетку, мини-карту и кнопки управления (для поиска узких мест). */
  background: boolean;
  minimap: boolean;
  controls: boolean;
  /** `auto` — программные сценарии; `input` — замер настоящих жестов мыши (xdotool). */
  mode: "auto" | "input";
  /** Список сценариев; пустой — набор по умолчанию. */
  phases: string[];
  duration_ms: number;
  /** Произвольная метка конфигурации, попадает в отчёт. */
  label: string;
  /** Профиль питания системы; при `power-saver` WebKitGTK держит 30 кадров/с. */
  power_profile: string;
  /** Переменные окружения, которые ядро выставило само. */
  applied_env: string[];
}

export interface BenchPhase {
  name: string;
  frames: number;
  avg_fps: number;
  p50_ms: number;
  p95_ms: number;
  max_ms: number;
  slow_frames: number;
  /** Среднее время синхронной работы скрипта в кадре, мс. */
  script_ms: number;
  /** Число событий ввода за сценарий (только для режима `input`). */
  events?: number;
}

export interface BenchReport {
  nodes: number;
  edges: number;
  user_agent: string;
  phases: BenchPhase[];
  [extra: string]: unknown;
}

export const inTauri = "__TAURI_INTERNALS__" in window;

export const ping = (message: string) => invoke<Pong>("ping", { message });

/** В приложении настройки замера приходят из ядра (переменные окружения), в браузере — из адресной строки. */
export async function benchConfig(): Promise<BenchConfig> {
  if (inTauri) return invoke<BenchConfig>("bench_config");
  const q = new URLSearchParams(location.search);
  const on = (key: string) => q.get(key) !== "0";
  return {
    autorun: q.get("bench") === "1",
    nodes: Number(q.get("nodes") ?? 200) || 200,
    background: on("bg"),
    minimap: on("minimap"),
    controls: on("controls"),
    mode: q.get("mode") === "input" ? "input" : "auto",
    phases: (q.get("phases") ?? "").split(",").filter(Boolean),
    duration_ms: Number(q.get("ms") ?? 4000) || 4000,
    label: q.get("label") ?? "",
    power_profile: "",
    applied_env: [],
  };
}

/** В браузере отчёт уходит в консоль той же строкой `BENCH {json}`, что и в приложении. */
export async function benchReport(report: BenchReport): Promise<void> {
  if (inTauri) return invoke<void>("bench_report", { report });
  console.log(`BENCH ${JSON.stringify(report)}`);
  document.title = "BENCH_DONE";
}

/** Служебная строка в stdout ядра (в браузере — в консоль). */
export async function benchLog(line: string): Promise<void> {
  if (inTauri) return invoke<void>("bench_log", { line });
  console.log(line);
}

/** Профиль питания системы: `power-saver`, `balanced`, `performance` или пусто, если неизвестен. */
export const powerProfileGet = () => invoke<string>("power_profile_get");

/** Настройка «Энергосбережение»: возвращает профиль, который получился на деле. */
export const powerSaverSet = (enabled: boolean) => invoke<string>("power_saver_set", { enabled });

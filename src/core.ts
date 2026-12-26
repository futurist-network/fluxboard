import { invoke } from "@tauri-apps/api/core";
import { getLang, t, type Lang } from "./i18n";

/** Документ полотна в том виде, в каком его хранит ядро (`fluxboard-core`). */
export interface DocNode {
  id: string;
  type: string;
  position: { x: number; y: number };
  size: { w: number; h: number };
  props: Record<string, unknown>;
  formulas: Record<string, string>;
  layer: string | null;
  parent: string | null;
}

export interface DocEdge {
  id: string;
  from: { node: string; port: string };
  to: { node: string; port: string };
}

export interface DocScenario {
  id: string;
  name: string;
  /** узел → ключ свойства → значение, отличающееся от базы. */
  overrides: Record<string, Record<string, unknown>>;
}

export interface Doc {
  version: number;
  nodes: Record<string, DocNode>;
  edges: Record<string, DocEdge>;
  groups: Record<string, unknown>;
  scenarios: Record<string, DocScenario>;
}

export interface ValueError {
  code: string;
  message: string;
}

/** Значение ячейки: число либо причина, по которой его нет. */
export type CellValue = { value: number } | { error: ValueError };

/** узел → порт → значение. */
export type ScopeValues = Record<string, Record<string, CellValue>>;

export interface ProjectInfo {
  id: number;
  title: string;
  updated_ms: number;
}

/** Полное состояние открытого проекта: ядро отдаёт его после каждой команды. */
export interface CanvasState {
  projects: ProjectInfo[];
  project: number;
  document: Doc;
  values: { base: ScopeValues; scenarios: Record<string, ScopeValues> };
  /** Зависимости по формулам на уровне узлов: `to` читает `from`. */
  refs: { from: string; to: string }[];
  can_undo: boolean;
  can_redo: boolean;
}

/** Операция над документом — тот же формат, которым будет отвечать ИИ. */
export type Op = { op: string; [field: string]: unknown };

export const batch = (ops: Op[]): Op => ({ op: "batch", ops });

/** Порт, который узел показывает как своё значение: `@узел` ≡ `@узел.value`. */
export const VALUE_PORT = "value";
/** Порт, в который приходят связи; в формуле узла читается как `@self.in`. */
export const INPUT_PORT = "in";

export const canvasState = () => invoke<CanvasState>("canvas_state");
/** `origin: "auto"` — правка самой программы вслед за действием человека: отменяется вместе с ним. */
export const canvasApply = (op: Op, origin: "ui" | "auto" = "ui") => invoke<CanvasState>("canvas_apply", { op, origin });
/** Наводит порядок: карточки и этапы переставляются компактно, одним отменяемым шагом. */
export const canvasTidy = (sizes: Record<string, [number, number]> = {}) =>
  invoke<CanvasState>("canvas_tidy", { sizes });
export const canvasUndo = () => invoke<CanvasState>("canvas_undo");
export const canvasRedo = () => invoke<CanvasState>("canvas_redo");
export const projectOpen = (id: number) => invoke<CanvasState>("project_open", { id });
export const projectCreate = (title: string) => invoke<CanvasState>("project_create", { title });
export const projectRename = (id: number, title: string) =>
  invoke<CanvasState>("project_rename", { id, title });
export const projectDelete = (id: number) => invoke<CanvasState>("project_delete", { id });

/** Ядро возвращает ошибку готовой строкой; всё остальное приводим к строке. */
export const errorText = (e: unknown) => (typeof e === "string" ? e : String(e));

// ---------- чат с ИИ ----------

export interface ChatMessage {
  role: "user" | "assistant";
  text: string;
}

/** Шаг работы ИИ: приходит событием `ai-step`, пока идёт запрос. */
export interface AiStep {
  kind: "search" | "read" | "think" | "shots" | "build";
  text: string;
}

export interface AiAnswer {
  reply: string;
  /** Сколько карточек добавлено на полотно. */
  added: number;
  /** Сколько существующих карточек изменено и сколько узлов удалено. */
  changed: number;
  removed: number;
  /** Новое состояние полотна; `null`, если полотно не менялось. */
  state: CanvasState | null;
}

export type AiProvider = "claude_code" | "anthropic" | "openai" | "command";

export interface AiSettings {
  /**
   * `claude_code` — Claude Code на этом компьютере; `anthropic` — Claude по ключу;
   * `openai` — сервис с интерфейсом «как у OpenAI»; `command` — своя команда.
   */
  provider: AiProvider;
  anthropic_model: string;
  openai_url: string;
  openai_model: string;
  command: string;
  screenshots: boolean;
}

/** Что готово к работе. Сами ключи в интерфейс не приходят. */
export interface AiStatus {
  claude_code: boolean;
  anthropic_key: boolean;
  openai_key: boolean;
  /** Можно ли задавать вопросы выбранному провайдеру. */
  ready: boolean;
}

/** `selected` — id выделенных узлов: к ним относятся «это», «эту карточку». Ответ придёт на языке интерфейса. */
export const aiAsk = (text: string, history: ChatMessage[], selected: string[] = [], images: SavedImage[] = []) =>
  invoke<AiAnswer>("ai_ask", { text, history, selected, lang: getLang(), images });
/** Правка куска текста в редакторе: `action` — improve, shorter, longer, fix, simple, translate, continue. */
export const aiText = (action: string, text: string) => invoke<string>("ai_text", { action, text, lang: getLang() });
/** Проект с демо-доской: создаётся и сразу открывается. */
export const demoCreate = () => invoke<CanvasState>("demo_create");
/** Сохранить открытый проект в файл; `false` — окно выбора закрыли. */
export const projectExport = () => invoke<boolean>("project_export");
/** Открыть файл проекта как новый проект (или вернуть текущее состояние, если окно закрыли). */
export const projectImport = () => invoke<CanvasState>("project_import");
/** Сохранить снимок полотна: `data` — PNG в base64 без приставки. */
export const exportPng = (data: string, name: string) => invoke<boolean>("export_png", { data, name });
export const chatLoad = (project: number) => invoke<unknown[]>("chat_load", { project });
export const chatSave = (project: number, entries: unknown[]) => invoke<void>("chat_save", { project, entries });
/** Текст в буфере обмена системы (пусто, если там не текст). */
export const clipboardText = () => invoke<string>("clipboard_text");

export const aiCancel = () => invoke<void>("ai_cancel");
export const aiSettingsGet = () => invoke<AiSettings>("ai_settings_get");
export const aiSettingsSet = (settings: AiSettings) => invoke<AiSettings>("ai_settings_set", { settings });
export const aiStatus = () => invoke<AiStatus>("ai_status");
/** Сохраняет ключ провайдера в хранилище паролей системы; пустая строка удаляет его. */
export const aiKeySet = (provider: "anthropic" | "openai", key: string) => invoke<void>("ai_key_set", { provider, key });
/** Список моделей сервиса «как у OpenAI» по сохранённому адресу. */
export const aiModels = () => invoke<string[]>("ai_models", { lang: getLang() });
/** Короткий настоящий запрос выбранному провайдеру; возвращает его ответ. */
export const aiCheck = () => invoke<string>("ai_check", { lang: getLang() });
/** Просит открыть окно настроек на разделе ИИ (слушает `Settings`). */
export const openAiSettings = () => window.dispatchEvent(new CustomEvent("fluxboard:settings", { detail: "ai" }));
/** Сообщает остальному интерфейсу, что подключение ИИ изменилось. */
export const aiChanged = () => window.dispatchEvent(new CustomEvent("fluxboard:ai"));
export const openUrl = (url: string) => invoke<void>("open_url", { url });

const shots = new Map<string, Promise<string>>();
/** Картинка скриншота по имени файла; повторные запросы берутся из памяти. */
export function shotData(name: string): Promise<string> {
  let found = shots.get(name);
  if (!found) {
    found = invoke<string>("shot_data", { name });
    shots.set(name, found);
  }
  return found;
}

// ---------- история изменений ----------

/** Запись ленты истории открытого проекта. */
export interface HistoryEntry {
  seq: number;
  ts_ms: number;
  /** Кто сделал запись: `ui`, `ai`, `revert`, `undo`, `redo`, `voice`… */
  origin: string;
  kind: "apply" | "undo" | "redo";
  /** Что запись сделала — коротко, на языке интерфейса. */
  summary: string;
  /** Текст запроса к ИИ, если запись — его ответ. */
  label: string | null;
  /** Для отката: к какой записи вернулись (0 — к пустому полотну) и когда она сделана. */
  target: number | null;
  target_ts_ms: number | null;
}

/** Полотно в прошлом — ничего не меняет. */
export interface HistoryPreview {
  seq: number;
  nodes: number;
  edges: number;
  document: Doc;
}

/** Лента от новых записей к старым; `before` — номер, старше которого нужны записи; `lang` — язык описаний. */
export const historyList = (before: number | null, limit: number, lang: Lang = getLang()) =>
  invoke<HistoryEntry[]>("history_list", { before, limit, lang });
/** Откат к состоянию сразу после записи `seq`: новая запись журнала, отменяется как любое действие. */
export const historyRevert = (seq: number) => invoke<CanvasState>("history_revert", { seq });
/** Новый проект с полотном как после записи `seq`; он сразу открывается. */
export const historyBranch = (seq: number, title: string) =>
  invoke<CanvasState>("history_branch", { seq, title });
export const historyPreview = (seq: number) => invoke<HistoryPreview>("history_preview", { seq });

/** Сохраняет картинку в каталоге данных приложения; возвращает имя файла для `shotData`. */
export const imageSave = (data: string, mime: string) => invoke<string>("image_save", { data, mime });

/** Картинка, сохранённая в каталоге приложения: имя файла и размер в точках. */
export interface SavedImage {
  name: string;
  w: number;
  h: number;
}

/** Картинка из буфера обмена системы; `null`, если там нет картинки или лежит текст. */
export const clipboardImage = () => invoke<SavedImage | null>("clipboard_image");

/** Нажато Ctrl+V (или ⌘V), в любой раскладке. */
export const isPasteKey = (e: { key: string; code?: string; ctrlKey: boolean; metaKey: boolean; altKey: boolean }) =>
  (e.ctrlKey || e.metaKey) && !e.altKey && (e.code === "KeyV" || e.key.toLowerCase() === "v" || e.key.toLowerCase() === "м");

export const IMAGE_TYPES = ["image/png", "image/jpeg", "image/webp", "image/gif"];

/** Картинки из буфера обмена или перетаскивания. Часть систем кладёт их только в `items`. */
export function imageFiles(data: DataTransfer | null): File[] {
  if (!data) return [];
  const files = Array.from(data.files).filter((f) => IMAGE_TYPES.includes(f.type));
  if (files.length > 0) return files;
  return Array.from(data.items)
    .filter((item) => item.kind === "file" && IMAGE_TYPES.includes(item.type))
    .map((item) => item.getAsFile())
    .filter((f): f is File => f !== null);
}

/** Сохраняет файл картинки и возвращает его имя и размер. */
export async function saveImageFile(file: File): Promise<SavedImage> {
  if (!IMAGE_TYPES.includes(file.type)) throw new Error(t("поддерживаются картинки PNG, JPEG, WebP и GIF"));
  if (file.size > 12 * 1024 * 1024) throw new Error(t("картинка больше 12 МБ"));
  const bytes = new Uint8Array(await file.arrayBuffer());
  let binary = "";
  for (let i = 0; i < bytes.length; i += 0x8000) binary += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  const name = await imageSave(btoa(binary), file.type);
  const size = await new Promise<{ w: number; h: number }>((resolve) => {
    const probe = new Image();
    const url = URL.createObjectURL(file);
    const done = (w: number, h: number) => {
      URL.revokeObjectURL(url);
      resolve({ w, h });
    };
    probe.onload = () => done(probe.naturalWidth, probe.naturalHeight);
    probe.onerror = () => done(4, 3);
    probe.src = url;
  });
  return { name, ...size };
}

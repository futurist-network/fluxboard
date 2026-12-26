import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  errorText,
  historyBranch,
  historyList,
  historyRevert,
  type CanvasState,
  type HistoryEntry,
} from "../core";
import "./history.css";
import { getLang, locale, t, useLang } from "../i18n";

interface Props {
  /** Открытый проект; при смене лента загружается заново. */
  project: number | null;
  /** Название открытого проекта — для названия ветки по умолчанию. */
  title?: string;
  /** Любое значение, которое меняется вместе с полотном (счётчик или само состояние): лента обновляется. */
  version?: unknown;
  /** Новое состояние полотна после отката или создания ветки. */
  onCanvas: (state: CanvasState) => void;
  onClose: () => void;
}

/** Размер страницы ленты и предел, до которого лента перечитывается целиком при обновлении. */
const PAGE = 60;
const REFRESH_MAX = 200;

/** Строка ленты: одиночная запись либо свёрнутая пачка ручных правок подряд. */
type Item =
  | { type: "entry"; entry: HistoryEntry }
  | { type: "group"; key: number; entries: HistoryEntry[] };

interface Day {
  key: string;
  label: string;
  items: Item[];
}

const pad = (n: number) => String(n).padStart(2, "0");
const dayKey = (d: Date) => `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
const timeOf = (ms: number) => {
  const d = new Date(ms);
  return `${pad(d.getHours())}:${pad(d.getMinutes())}`;
};

function dayLabel(d: Date, now: Date): string {
  const key = dayKey(d);
  if (key === dayKey(now)) return t("Сегодня");
  const yesterday = new Date(now.getFullYear(), now.getMonth(), now.getDate() - 1);
  if (key === dayKey(yesterday)) return t("Вчера");
  return d.toLocaleDateString(locale(), {
    day: "numeric",
    month: "long",
    ...(d.getFullYear() === now.getFullYear() ? {} : { year: "numeric" }),
  });
}

/** Запрос к ИИ и откат стоят в ленте отдельно; всё остальное — ручные правки, они склеиваются. */
const standsAlone = (e: HistoryEntry) => e.origin === "ai" || e.origin === "revert";

function groupByDay(entries: HistoryEntry[], now: Date): Day[] {
  const days: Day[] = [];
  for (const entry of entries) {
    const date = new Date(entry.ts_ms);
    const key = dayKey(date);
    let day = days[days.length - 1];
    if (!day || day.key !== key) {
      day = { key, label: dayLabel(date, now), items: [] };
      days.push(day);
    }
    const last = day.items[day.items.length - 1];
    if (standsAlone(entry)) {
      day.items.push({ type: "entry", entry });
    } else if (last?.type === "group") {
      last.entries.push(entry);
    } else {
      day.items.push({ type: "group", key: entry.seq, entries: [entry] });
    }
  }
  // Пачка из одной правки — обычная строка.
  for (const day of days) {
    day.items = day.items.map((item) =>
      item.type === "group" && item.entries.length === 1 ? { type: "entry", entry: item.entries[0] } : item,
    );
  }
  return days;
}

function summaryOf(entry: HistoryEntry): string {
  if (entry.origin === "revert" && entry.target_ts_ms != null) {
    const target = new Date(entry.target_ts_ms);
    const sameDay = dayKey(target) === dayKey(new Date(entry.ts_ms));
    const when = sameDay
      ? timeOf(entry.target_ts_ms)
      : `${target.toLocaleDateString(locale(), { day: "numeric", month: "long" })}, ${timeOf(entry.target_ts_ms)}`;
    return t("Откат к состоянию от {when}", { when });
  }
  return entry.summary;
}

/**
 * История изменений открытого проекта: лента по дням, откат к любой точке
 * и ветка от неё (новый проект с тем же полотном).
 */
export function Timeline({ project, title, version, onCanvas, onClose }: Props) {
  // Описания записей приходят из ядра уже на нужном языке — при смене языка лента перечитывается.
  const lang = useLang();
  const [entries, setEntries] = useState<HistoryEntry[]>([]);
  /** `true`, когда загружено всё до самого начала проекта. */
  const [complete, setComplete] = useState(false);
  const [loading, setLoading] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // Выбранная точка (номер записи; 0 — начало проекта) и что с ней делают.
  const [selected, setSelected] = useState<number | null>(null);
  const [confirming, setConfirming] = useState(false);
  const [branching, setBranching] = useState<string | null>(null);
  const [expanded, setExpanded] = useState<Set<number>>(new Set());

  // Ответ устаревшего запроса (сменился проект, пришло новое состояние) отбрасывается.
  const request = useRef(0);
  const loadedCount = useRef(0);
  loadedCount.current = entries.length;

  const select = (seq: number | null) => {
    setSelected(seq);
    setConfirming(false);
    setBranching(null);
  };

  const refresh = useCallback(async (keep: boolean) => {
    const id = ++request.current;
    const limit = keep ? Math.min(Math.max(loadedCount.current, PAGE), REFRESH_MAX) : PAGE;
    setLoading(true);
    try {
      const rows = await historyList(null, limit, getLang());
      if (id !== request.current) return;
      setEntries(rows);
      setComplete(rows.length < limit);
      setError(null);
    } catch (e) {
      if (id === request.current) setError(errorText(e));
    } finally {
      if (id === request.current) setLoading(false);
    }
  }, []);

  // Другой проект — лента с чистого листа; то же полотно изменилось —
  // перечитывается уже показанная часть.
  const shown = useRef<number | null | undefined>(undefined);
  useEffect(() => {
    const same = shown.current === project;
    shown.current = project;
    if (!same) {
      setEntries([]);
      setComplete(false);
      setExpanded(new Set());
      select(null);
    }
    if (project != null) void refresh(same);
  }, [project, version, refresh, lang]);

  const loadMore = async () => {
    const oldest = entries[entries.length - 1];
    if (!oldest || loading) return;
    const id = ++request.current;
    setLoading(true);
    try {
      const rows = await historyList(oldest.seq, PAGE, getLang());
      if (id !== request.current) return;
      setEntries((current) => [...current, ...rows]);
      setComplete(rows.length < PAGE);
      setError(null);
    } catch (e) {
      if (id === request.current) setError(errorText(e));
    } finally {
      if (id === request.current) setLoading(false);
    }
  };

  const act = async (run: () => Promise<CanvasState>) => {
    if (busy) return;
    setBusy(true);
    try {
      const state = await run();
      setError(null);
      select(null);
      onCanvas(state);
      // Если проект тот же (откат), лента обновится и без смены `version` снаружи.
      if (state.project === project) void refresh(true);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  };

  const days = useMemo(() => groupByDay(entries, new Date()), [entries, lang]);
  const head = entries[0]?.seq ?? 0;
  const defaultBranch = t("{title} — ветка", { title: title?.trim() || t("Проект") });

  const actions = (seq: number) => {
    if (selected !== seq) return null;
    if (branching != null) {
      return (
        <form
          className="timeline-branch"
          onSubmit={(e) => {
            e.preventDefault();
            const name = branching.trim();
            if (name) void act(() => historyBranch(seq, name));
          }}
        >
          <input
            autoFocus
            value={branching}
            aria-label={t("Название ветки")}
            disabled={busy}
            onChange={(e) => setBranching(e.target.value)}
            onFocus={(e) => e.target.select()}
            onKeyDown={(e) => {
              if (e.key === "Escape") {
                e.stopPropagation();
                setBranching(null);
              }
            }}
          />
          <button type="submit" disabled={busy || !branching.trim()}>
            {t("Создать")}
          </button>
        </form>
      );
    }
    return (
      <div className="timeline-actions">
        {seq === head ? (
          <span className="timeline-current">{t("Текущее состояние")}</span>
        ) : confirming ? (
          <button
            type="button"
            className="danger"
            disabled={busy}
            onClick={() => void act(() => historyRevert(seq))}
          >
            {t("Откатить?")}
          </button>
        ) : (
          <button type="button" disabled={busy} onClick={() => setConfirming(true)}>
            {t("Откатить сюда")}
          </button>
        )}
        <button
          type="button"
          disabled={busy}
          onClick={() => {
            setConfirming(false);
            setBranching(defaultBranch);
          }}
        >
          {t("Ветка отсюда")}
        </button>
      </div>
    );
  };

  const row = (entry: HistoryEntry, nested = false) => {
    const ai = entry.origin === "ai";
    const kind = ai ? "ai" : entry.origin === "revert" ? "revert" : "edit";
    return (
      <li
        key={entry.seq}
        className={`timeline-item ${kind}${nested ? " nested" : ""}`}
        aria-current={selected === entry.seq || undefined}
      >
        <button
          type="button"
          className="timeline-row"
          aria-expanded={selected === entry.seq}
          onClick={() => select(selected === entry.seq ? null : entry.seq)}
        >
          <span className="timeline-time">{timeOf(entry.ts_ms)}</span>
          <span className="timeline-text">
            {ai && <span className="timeline-caption">{t("Запрос")}</span>}
            {ai && <span className="timeline-title">{entry.label ?? t("Запрос к ИИ")}</span>}
            <span className={ai ? "timeline-sub" : "timeline-title"}>{summaryOf(entry)}</span>
          </span>
        </button>
        {actions(entry.seq)}
      </li>
    );
  };

  const group = (item: Extract<Item, { type: "group" }>) => {
    const open = expanded.has(item.key);
    const newest = item.entries[0];
    const oldest = item.entries[item.entries.length - 1];
    const n = item.entries.length;
    const from = timeOf(oldest.ts_ms);
    const to = timeOf(newest.ts_ms);
    return (
      <li key={`g${item.key}`} className="timeline-item edit group" aria-current={selected === newest.seq || undefined}>
        <div className="timeline-row-wrap">
          <button
            type="button"
            className="timeline-row"
            aria-expanded={!open && selected === newest.seq}
            onClick={() => select(selected === newest.seq ? null : newest.seq)}
          >
            <span className="timeline-time">{to}</span>
            <span className="timeline-text">
              <span className="timeline-title">
                {t("Правок вручную: {n}", { n })}
              </span>
              <span className="timeline-sub">{from === to ? newest.summary : `${from} – ${to}`}</span>
            </span>
          </button>
          <button
            type="button"
            className="timeline-toggle"
            aria-expanded={open}
            aria-label={open ? t("Свернуть правки") : t("Показать правки по одной")}
            title={open ? t("Свернуть") : t("Показать по одной")}
            onClick={() =>
              setExpanded((current) => {
                const next = new Set(current);
                if (open) next.delete(item.key);
                else next.add(item.key);
                return next;
              })
            }
          >
            <span aria-hidden>{open ? "▴" : "▾"}</span>
          </button>
        </div>
        {/* Свёрнутая пачка — это её последнее состояние; развёрнутая показывает действия у каждой правки. */}
        {open ? <ul className="timeline-nested">{item.entries.map((e) => row(e, true))}</ul> : actions(newest.seq)}
      </li>
    );
  };

  return (
    <aside className="timeline" aria-label={t("История изменений")}>
      <header className="timeline-head">
        <h2>{t("История")}</h2>
        <button type="button" className="timeline-close" aria-label={t("Закрыть историю")} title={t("Закрыть")} onClick={onClose}>
          <span aria-hidden>✕</span>
        </button>
      </header>
      {error && (
        <p className="timeline-error" role="alert">
          {error}
        </p>
      )}
      <div className="timeline-scroll">
        {days.map((day) => (
          <section key={day.key} className="timeline-day">
            <h3>{day.label}</h3>
            <ul>{day.items.map((item) => (item.type === "group" ? group(item) : row(item.entry)))}</ul>
          </section>
        ))}
        {complete && (
          <section className="timeline-day">
            <ul>
              <li className="timeline-item start" aria-current={selected === 0 || undefined}>
                <button
                  type="button"
                  className="timeline-row"
                  aria-expanded={selected === 0}
                  onClick={() => select(selected === 0 ? null : 0)}
                >
                  <span className="timeline-time" />
                  <span className="timeline-text">
                    <span className="timeline-title">{t("Начало проекта")}</span>
                    {entries.length === 0 && <span className="timeline-sub">{t("Изменений пока нет")}</span>}
                  </span>
                </button>
                {actions(0)}
              </li>
            </ul>
          </section>
        )}
        {!complete && entries.length > 0 && (
          <button type="button" className="timeline-more" disabled={loading} onClick={() => void loadMore()}>
            {loading ? t("Загрузка…") : t("Показать ещё")}
          </button>
        )}
        {!complete && entries.length === 0 && !error && <p className="timeline-empty">{t("Загрузка…")}</p>}
      </div>
    </aside>
  );
}

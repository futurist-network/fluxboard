import { useEffect, useState } from "react";
import { batch, openUrl, VALUE_PORT, type CellValue, type DocNode, type DocScenario, type Op } from "../core";
import { formatNumber, parseNumber } from "./format";
import { BlockIcon, iconCount, searchIcons, type IconHit } from "./icons";
import { DEVICES } from "./Rich";
import { FIELDS, KIND_TITLES } from "./catalog";
import { t, tk, useLang } from "../i18n";

/** Фигуры блоков и их размер на полотне. */
export const SHAPES: [string, string, number, number][] = [
  ["box", tk("Блок"), 230, 76],
  ["triangle", tk("Треугольник"), 170, 140],
  ["ellipse", tk("Овал"), 220, 110],
  ["star", tk("Звезда"), 160, 160],
  ["pill", tk("Начало / конец"), 230, 76],
  ["diamond", tk("Решение (ромб)"), 210, 130],
  ["circle", tk("Событие (круг)"), 130, 130],
  ["hexagon", tk("Подготовка (шестиугольник)"), 240, 76],
  ["parallelogram", tk("Ввод / вывод"), 240, 76],
  ["cylinder", tk("Хранилище (цилиндр)"), 230, 104],
  ["document", tk("Документ"), 230, 92],
  ["cloud", tk("Облако"), 240, 130],
];

/** Поиск значка: логотипы сервисов и общие пиктограммы. */
function IconPicker({ value, onPick }: { value: string; onPick: (name: string) => void }) {
  useLang();
  const [query, setQuery] = useState("");
  const [hits, setHits] = useState<IconHit[]>([]);
  const [total, setTotal] = useState<number | null>(null);
  useEffect(() => {
    void iconCount().then(setTotal);
  }, []);
  useEffect(() => {
    let alive = true;
    const timer = setTimeout(() => void searchIcons(query, 40).then((found) => alive && setHits(found)), 120);
    return () => {
      alive = false;
      clearTimeout(timer);
    };
  }, [query]);
  return (
    <div className="field icon-picker">
      <span>
        {t("Значок")}
        {value ? `: ${value}` : ""}
      </span>
      <input
        value={query}
        placeholder={total ? t("Поиск среди {n}: kafka, vercel, database…", { n: total }) : t("Поиск значка…")}
        onChange={(e) => setQuery(e.target.value)}
      />
      <div className="icon-grid">
        <button type="button" title={t("Без значка")} aria-pressed={value === "none"} onClick={() => onPick("none")}>
          ∅
        </button>
        {hits.map((hit) => (
          <button key={hit.name} type="button" title={hit.title} aria-pressed={hit.name === value} onClick={() => onPick(hit.name)}>
            <BlockIcon name={hit.name} size={20} />
          </button>
        ))}
      </div>
    </div>
  );
}

interface Props {
  node: DocNode;
  /** Выбранный сценарий; `null` — база. */
  scenario: DocScenario | null;
  value: CellValue | undefined;
  apply: (op: Op) => void;
  onDelete: () => void;
  /** Войти внутрь этапа. */
  onEnter: () => void;
  /** Убрать рамку этапа, оставив содержимое. */
  onUngroup: () => void;
  /** Открыть редактор текста. */
  onEdit: () => void;
}

/** Поле, которое отправляет значение по Enter или при уходе фокуса, а по Escape возвращает прежнее. */
function Field({
  label,
  value,
  placeholder,
  multiline,
  invalid,
  onCommit,
}: {
  label: string;
  value: string;
  placeholder?: string;
  multiline?: boolean;
  invalid?: (text: string) => string | null;
  onCommit: (text: string) => void;
}) {
  const [draft, setDraft] = useState(value);
  useEffect(() => setDraft(value), [value]);
  const problem = draft !== value ? (invalid?.(draft) ?? null) : null;
  const commit = () => {
    if (draft === value) return;
    if (problem) return;
    onCommit(draft);
  };
  return (
    <label className="field">
      <span>{label}</span>
      {multiline ? (
        <textarea
          value={draft}
          rows={7}
          placeholder={placeholder}
          onChange={(e) => setDraft(e.target.value)}
          onBlur={commit}
          onKeyDown={(e) => {
            if (e.key === "Escape") setDraft(value);
          }}
        />
      ) : (
        <input
          value={draft}
          placeholder={placeholder}
          aria-invalid={problem !== null}
          onChange={(e) => setDraft(e.target.value)}
          onBlur={commit}
          onKeyDown={(e) => {
            if (e.key === "Enter") commit();
            if (e.key === "Escape") setDraft(value);
          }}
        />
      )}
      {problem && <span className="field-problem">{problem}</span>}
    </label>
  );
}

/** Панель свойств выбранного узла. Каждая правка — одна операция (одно действие отката). */
export function Inspector({ node, scenario, value, apply, onDelete, onEnter, onUngroup, onEdit }: Props) {
  useLang();
  const formula = node.formulas[VALUE_PORT];
  const isFormula = formula !== undefined;
  const override = scenario?.overrides[node.id]?.[VALUE_PORT];
  const overridden = override !== undefined;
  const stored = overridden ? override : node.props[VALUE_PORT];
  const text = (v: unknown) => (typeof v === "string" ? v : "");

  const setProp = (key: string, v: string) =>
    apply({ op: "set_prop", id: node.id, key, value: v.trim() === "" ? null : v.trim() });

  const points = (Array.isArray(node.props.points) ? node.props.points : []) as { title: string; text?: string; lat: number; lon: number }[];
  const screen = (Array.isArray(node.props.screen) ? node.props.screen : []) as { kind: string; text: string }[];

  /** Строки «название; широта; долгота» → отметки; строки без координат пропускаются. */
  const setPoints = (raw: string) => {
    const next = raw
      .split("\n")
      .map((line) => line.split(";").map((part) => part.trim()))
      .map(([title, lat, lon]) => ({
        title: title ?? "",
        text: points.find((p) => p.title === title)?.text ?? "",
        lat: parseFloat((lat ?? "").replace(",", ".")),
        lon: parseFloat((lon ?? "").replace(",", ".")),
      }))
      .filter((p) => p.title && Math.abs(p.lat) <= 90 && Math.abs(p.lon) <= 180);
    apply({ op: "set_prop", id: node.id, key: "points", value: next });
  };

  const setScreen = (raw: string) => {
    const next = raw
      .split("\n")
      .filter((line) => line.trim() !== "")
      .map((line) => {
        const at = line.indexOf(":");
        return at === -1 ? { kind: "text", text: line.trim() } : { kind: line.slice(0, at).trim().toLowerCase(), text: line.slice(at + 1).trim() };
      });
    apply({ op: "set_prop", id: node.id, key: "screen", value: next });
  };

  const strings = (v: unknown): string[] => (Array.isArray(v) ? v.map((cell) => (cell == null ? "" : String(cell))) : []);
  const cells = (line: string) => line.split("|").map((cell) => cell.trim());

  /** Строки «подпись; число» → подписи и значения диаграммы; строки без числа пропускаются. */
  const setSeries = (raw: string) => {
    const labels: string[] = [];
    const values: number[] = [];
    for (const line of raw.split("\n")) {
      const at = line.lastIndexOf(";");
      if (at === -1) continue;
      const x = parseNumber(line.slice(at + 1));
      if (x === null) continue;
      labels.push(line.slice(0, at).trim());
      values.push(x);
    }
    apply(
      batch([
        { op: "set_prop", id: node.id, key: "labels", value: labels },
        { op: "set_prop", id: node.id, key: "values", value: values },
      ]),
    );
  };

  const setDevice = (device: string) => {
    const size = DEVICES.find(([id]) => id === device);
    apply(
      batch([
        { op: "set_prop", id: node.id, key: "device", value: device },
        ...(size ? [{ op: "resize_node", id: node.id, size: { w: size[2], h: size[3] } } as Op] : []),
      ]),
    );
  };

  /** Фигура меняет и размер блока: ромбу и кругу нужна высота. */
  const setShape = (shape: string) => {
    const size = SHAPES.find(([id]) => id === shape);
    apply(
      batch([
        { op: "set_prop", id: node.id, key: "shape", value: shape === "box" ? null : shape },
        ...(size ? [{ op: "resize_node", id: node.id, size: { w: size[2], h: size[3] } } as Op] : []),
      ]),
    );
  };

  const setNumber = (raw: string) => {
    const x = parseNumber(raw);
    if (x === null) return;
    apply(
      scenario
        ? { op: "set_override", scenario: scenario.id, id: node.id, key: VALUE_PORT, value: x }
        : { op: "set_prop", id: node.id, key: VALUE_PORT, value: x },
    );
  };

  const toNumber = () => {
    // Формула убирается, на её место встаёт то число, которое она давала.
    const current = value && "value" in value ? value.value : 0;
    apply(
      batch([
        { op: "set_formula", id: node.id, port: VALUE_PORT, expr: null },
        { op: "set_prop", id: node.id, key: VALUE_PORT, value: current },
      ]),
    );
  };

  const toFormula = () => {
    const current = typeof node.props[VALUE_PORT] === "number" ? String(node.props[VALUE_PORT]) : "0";
    apply({ op: "set_formula", id: node.id, port: VALUE_PORT, expr: current });
  };

  const headings: Record<string, string> = {
    stage: t("Этап"),
    note: t("Заметка"),
    link: t("Ссылка"),
    block: t("Блок схемы"),
    table: t("Таблица"),
    pyramid: t("Пирамида"),
    map: t("Карта"),
    device: t("Макет"),
    doc: t("Текст"),
    chart: t("Диаграмма"),
  };
  const board = FIELDS[node.type];
  const kind = board ? "board" : node.type in headings ? node.type : "value";
  const heading = board ? t(KIND_TITLES[node.type] ?? "") : (headings[kind] ?? t("Число"));
  const hasText = kind === "note" || kind === "link" || kind === "block";
  const layerField = (
    <Field
      label={t("Слой")}
      value={node.layer ?? ""}
      placeholder={t("источники, факты, выводы…")}
      onCommit={(v) => apply({ op: "set_layer", id: node.id, layer: v.trim() === "" ? null : v.trim() })}
    />
  );

  if (kind !== "value") {
    return (
      <aside className="inspector" aria-label={t("Свойства карточки")}>
        <div className="inspector-head">
          <strong>{heading}</strong>
        </div>
        {/* У стикера и комментария названия нет: на карточке виден только текст. */}
        {node.type !== "sticker" && node.type !== "comment" && (
          <Field label={t("Название")} value={text(node.props.title)} onCommit={(v) => setProp("title", v)} />
        )}
        {kind === "link" && (
          <Field label={t("Адрес")} value={text(node.props.url)} placeholder="https://…" onCommit={(v) => setProp("url", v)} />
        )}
        {(kind === "link" || kind === "device") && text(node.props.url) && (
          <button type="button" className="ghost open-site" onClick={() => void openUrl(text(node.props.url)).catch(() => {})}>
            {t("Перейти на сайт ↗")}
          </button>
        )}
        {kind === "block" && (
          <>
            <label className="field">
              <span>{t("Фигура")}</span>
              <select value={text(node.props.shape) || "box"} onChange={(e) => setShape(e.target.value)}>
                {SHAPES.map(([id, label]) => (
                  <option key={id} value={id}>
                    {t(label)}
                  </option>
                ))}
              </select>
            </label>
            <IconPicker value={text(node.props.icon)} onPick={(v) => setProp("icon", v)} />
          </>
        )}
        {hasText && (
          <Field
            label={kind === "block" ? t("Роль") : t("Текст")}
            value={text(node.props.text)}
            multiline={kind !== "block"}
            onCommit={(v) => setProp("text", v)}
          />
        )}
        {kind === "doc" && (
          <button type="button" className="ghost" onClick={onEdit}>
            {t("Открыть редактор (двойной щелчок)")}
          </button>
        )}
        {kind === "map" && (
          <>
            <Field
              label={t("Отметки: название; широта; долгота")}
              value={points.map((p) => `${p.title}; ${p.lat}; ${p.lon}`).join("\n")}
              placeholder={t("Кишинёв; 47.0105; 28.8638")}
              multiline
              onCommit={setPoints}
            />
            <label className="check-row">
              <input
                type="checkbox"
                checked={node.props.route === true}
                onChange={(e) => apply({ op: "set_prop", id: node.id, key: "route", value: e.target.checked ? true : null })}
              />
              <span>{t("Соединить отметки маршрутом")}</span>
            </label>
          </>
        )}
        {kind === "device" && (
          <>
            <label className="field">
              <span>{t("Устройство")}</span>
              <select value={text(node.props.device) || "phone"} onChange={(e) => setDevice(e.target.value)}>
                {DEVICES.map(([id, label]) => (
                  <option key={id} value={id}>
                    {t(label)}
                  </option>
                ))}
              </select>
            </label>
            <Field
              label={t("Экран: вид: текст (по строке)")}
              value={screen.map((s) => `${s.kind}: ${s.text}`).join("\n")}
              placeholder={t("header: Магазин\nimage:\ntitle: Кроссовки\nbutton: Купить")}
              multiline
              onCommit={setScreen}
            />
            <p className="hint">{t("Виды: header, title, text, image, button, input, list, tabs, card. Снимок настоящего сайта в рамку ставит ИИ: «покажи сайт … на телефоне».")}</p>
          </>
        )}
        {kind === "table" && (
          <>
            <Field
              label={t("Столбцы через |")}
              value={strings(node.props.columns).join(" | ")}
              onCommit={(v) => apply({ op: "set_prop", id: node.id, key: "columns", value: cells(v) })}
            />
            <Field
              label={t("Строки — по одной, ячейки через |")}
              value={(Array.isArray(node.props.rows) ? node.props.rows : []).map((row) => strings(row).join(" | ")).join("\n")}
              placeholder={t("Цена | 100 | 120")}
              multiline
              onCommit={(v) =>
                apply({ op: "set_prop", id: node.id, key: "rows", value: v.split("\n").filter((line) => line.trim() !== "").map(cells) })
              }
            />
          </>
        )}
        {kind === "pyramid" && (
          <Field
            label={t("Уровни сверху вниз — «Название: пояснение»")}
            value={(Array.isArray(node.props.levels) ? (node.props.levels as Record<string, unknown>[]) : [])
              .map((level) => (text(level.text) ? `${text(level.title)}: ${text(level.text)}` : text(level.title)))
              .join("\n")}
            multiline
            onCommit={(v) =>
              apply({
                op: "set_prop",
                id: node.id,
                key: "levels",
                value: v
                  .split("\n")
                  .filter((line) => line.trim() !== "")
                  .map((line) => {
                    const at = line.indexOf(":");
                    return at === -1 ? { title: line.trim(), text: "" } : { title: line.slice(0, at).trim(), text: line.slice(at + 1).trim() };
                  }),
              })
            }
          />
        )}
        {kind === "chart" && (
          <>
            <label className="field">
              <span>{t("Вид")}</span>
              <select value={text(node.props.chart) || "bar"} onChange={(e) => setProp("chart", e.target.value)}>
                <option value="bar">{t("Столбцы")}</option>
                <option value="line">{t("Линия")}</option>
                <option value="pie">{t("Доли")}</option>
              </select>
            </label>
            <Field
              label={t("Данные — по строке «подпись; число»")}
              value={strings(node.props.labels)
                .map((label, i) => `${label}; ${String((node.props.values as unknown[] | undefined)?.[i] ?? 0)}`)
                .join("\n")}
              placeholder={t("Январь; 120")}
              multiline
              onCommit={setSeries}
            />
            <Field label={t("Единица")} value={text(node.props.unit)} placeholder={t("шт., MDL…")} onCommit={(v) => setProp("unit", v)} />
          </>
        )}
        {board?.map((field) => {
          const value = node.props[field.key];
          const shown = field.get ? field.get(value) : typeof value === "string" || typeof value === "number" ? String(value) : "";
          const commit = (raw: string) =>
            apply({ op: "set_prop", id: node.id, key: field.key, value: field.set ? field.set(raw) : raw.trim() === "" ? null : raw });
          return field.kind === "select" ? (
            <label key={field.key} className="field">
              <span>{t(field.label)}</span>
              <select value={shown || field.options?.[0]?.[0]} onChange={(e) => commit(e.target.value)}>
                {field.options?.map(([id, label]) => (
                  <option key={id} value={id}>
                    {t(label)}
                  </option>
                ))}
              </select>
            </label>
          ) : (
            <Field key={field.key} label={t(field.label)} value={shown} multiline={field.kind === "area"} onCommit={commit} />
          );
        })}
        {kind !== "stage" && layerField}
        {kind === "stage" && (
          <>
            <button type="button" className="ghost" onClick={onEnter}>
              {t("Войти внутрь (двойной щелчок)")}
            </button>
            <button type="button" className="ghost" onClick={onUngroup}>
              {t("Разгруппировать")}
            </button>
            <p className="hint">{t("Удаление этапа удаляет и карточки внутри него. Это можно отменить.")}</p>
          </>
        )}
        <button type="button" className="danger" onClick={onDelete}>
          {kind === "stage" ? t("Удалить этап") : t("Удалить карточку")}
        </button>
      </aside>
    );
  }

  return (
    <aside className="inspector" aria-label={t("Свойства узла")}>
      <div className="inspector-head">
        <strong>{t("Число")}</strong>
        <code>@{node.id}</code>
      </div>
      <Field label={t("Название")} value={text(node.props.title)} onCommit={(v) => setProp("title", v)} />

      <div className="segmented" role="radiogroup" aria-label={t("Откуда значение")}>
        <button type="button" role="radio" aria-checked={!isFormula} onClick={() => isFormula && toNumber()}>
          {t("Число")}
        </button>
        <button type="button" role="radio" aria-checked={isFormula} onClick={() => !isFormula && toFormula()}>
          {t("Формула")}
        </button>
      </div>

      {isFormula ? (
        <>
          <Field
            label={t("Формула")}
            value={formula}
            placeholder="@n1 * @n2"
            invalid={(v) => (v.trim() === "" ? t("Формула не может быть пустой") : null)}
            onCommit={(v) => apply({ op: "set_formula", id: node.id, port: VALUE_PORT, expr: v.trim() })}
          />
          <p className="hint">
            {t("Ссылки:")} <code>{t("@узел")}</code>, {t("сумма входящих связей —")} <code>@self.in</code>. {t("Функции:")}{" "}
            <code>sum</code>, <code>min</code>, <code>max</code>, <code>abs</code>, <code>round</code>.
          </p>
          {scenario && <p className="hint">{t("Формула общая для всех сценариев.")}</p>}
        </>
      ) : (
        <>
          <Field
            label={scenario ? t("Значение в сценарии «{name}»", { name: scenario.name }) : t("Значение")}
            value={typeof stored === "number" ? formatNumber(stored) : ""}
            placeholder="0"
            invalid={(v) => (parseNumber(v) === null ? t("Нужно число") : null)}
            onCommit={setNumber}
          />
          {scenario && overridden && (
            <button
              type="button"
              className="ghost"
              onClick={() =>
                apply({ op: "clear_override", scenario: scenario.id, id: node.id, key: VALUE_PORT })
              }
            >
              {t("Вернуть значение из базы")}
              {typeof node.props[VALUE_PORT] === "number" && ` (${formatNumber(node.props[VALUE_PORT])})`}
            </button>
          )}
          {scenario && !overridden && <p className="hint">{t("Сейчас берётся из базы. Измените — и значение станет своим у сценария.")}</p>}
        </>
      )}

      <Field label={t("Единица")} value={text(node.props.unit)} placeholder={t("шт., MDL…")} onCommit={(v) => setProp("unit", v)} />
      {layerField}

      {value && "error" in value && <p className="inspector-error">{value.error.message}</p>}

      <button type="button" className="danger" onClick={onDelete}>
        {t("Удалить узел")}
      </button>
    </aside>
  );
}

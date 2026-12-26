import { memo, useEffect, useState } from "react";
import { Handle, NodeResizer, Position, type Node, type NodeProps } from "@xyflow/react";
import { openUrl, shotData } from "../core";
import { formatNumber } from "./format";
import { BlockIcon } from "./icons";
import { t, useLang } from "../i18n";
import { Editable } from "./Editable";

export interface CardData extends Record<string, unknown> {
  title: string;
  text: string;
  url: string;
  /** Имя файла скриншота. */
  image: string;
  layer: string;
  /** Блок схемы: имя значка. */
  icon: string;
  shape: string;
  /** Таблица. */
  columns: string[];
  rows: string[][];
  /** Диаграмма: `bar`, `line` или `pie`; подписи и значения одной длины. */
  chart: string;
  labels: string[];
  values: number[];
  unit: string;
  /** Пирамида: уровни от вершины к основанию. */
  levels: { title: string; text: string }[];
  /** Карта: отметки и признак маршрута. */
  points: { title: string; text: string; lat: number; lon: number }[];
  route: boolean;
  /** Макет устройства: вид и набросок экрана. */
  device: string;
  screen: { kind: string; text: string }[];
  /** Оформленный текст. */
  html: string;
  /** Свойства узла как есть — для карточек доски (`Blocks.tsx`). */
  props?: Record<string, unknown>;
  /** Правка свойства прямо с карточки. */
  onPatch?: (id: string, key: string, value: unknown) => void;
  /** Открыть редактор текста. */
  onEdit?: (id: string) => void;
  /** Изменение размера этапа мышью. */
  onResize?: (id: string, w: number, h: number) => void;
}

export type NoteNode = Node<CardData, "note">;
export type LinkNode = Node<CardData, "link">;
export type StageNode = Node<CardData, "stage">;
export type AnyCardNode = Node<CardData>;

const host = (url: string) => {
  try {
    return new URL(url).host.replace(/^www\./, "");
  } catch {
    return url;
  }
};

const LayerTag = ({ layer }: { layer: string }) => (layer ? <span className="card-layer">{layer}</span> : null);

/** Заметка: заголовок и короткий текст. */
export const NoteCard = memo(({ id, data, selected }: NodeProps<NoteNode>) => {
  useLang();
  return (
  <div className={`card note${selected ? " selected" : ""}`}>
    <Handle type="target" position={Position.Left} />
    <Editable id={id} field="title" value={data.title} fallback={t("Заметка")} className="card-title" onPatch={data.onPatch} />
    <Editable id={id} field="text" value={data.text} fallback={selected ? t("Двойной щелчок — добавить текст") : undefined} className={`card-text${data.text ? "" : " ghost-text"}`} onPatch={data.onPatch} />
    <LayerTag layer={data.layer} />
    <Handle type="source" position={Position.Right} />
  </div>
  );
});

function Shot({ name }: { name: string }) {
  const [src, setSrc] = useState<string | null>(null);
  useEffect(() => {
    let alive = true;
    shotData(name)
      .then((data) => alive && setSrc(data))
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, [name]);
  return <div className="card-shot">{src && <img src={src} alt="" draggable={false} />}</div>;
}

/** Найденный сайт: скриншот, заголовок, суть и адрес. */
export const LinkCard = memo(({ data, selected }: NodeProps<LinkNode>) => {
  useLang();
  return (
  <div className={`card link${selected ? " selected" : ""}`}>
    <Handle type="target" position={Position.Left} />
    {data.image && (
      <div className="card-shot-link" title={t("Открыть сайт")} onDoubleClick={() => data.url && void openUrl(data.url).catch(() => {})}>
        <Shot name={data.image} />
      </div>
    )}
    <div className="card-title">{data.title || host(data.url) || t("Ссылка")}</div>
    {data.text && <div className="card-text">{data.text}</div>}
    <div className="card-foot">
      {data.url && (
        <button
          type="button"
          className="card-url nodrag"
          title={data.url}
          onClick={() => void openUrl(data.url).catch(() => {})}
        >
          <svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
            <path d="M14 5h5v5M19 5l-8 8M11 6H7a2 2 0 0 0-2 2v9a2 2 0 0 0 2 2h9a2 2 0 0 0 2-2v-4" />
          </svg>
          <span>{host(data.url)}</span>
        </button>
      )}
      <LayerTag layer={data.layer} />
    </div>
    <Handle type="source" position={Position.Right} />
  </div>
  );
});

/** Этап: подписанная зона, внутри которой лежат карточки. */
export const StageFrame = memo(({ id, data, selected }: NodeProps<StageNode>) => {
  useLang();
  return (
  <div className={`stage${selected ? " selected" : ""}`}>
    <NodeResizer
      isVisible={selected}
      minWidth={320}
      minHeight={160}
      onResizeEnd={(_, size) => data.onResize?.(id, Math.round(size.width), Math.round(size.height))}
    />
    <Editable id={id} field="title" value={data.title} fallback={t("Этап")} className="stage-title" onPatch={data.onPatch} />
  </div>
  );
});

/** Контуры фигур блок-схем в поле 100×100; растягиваются под размер блока. */
const SHAPE_PATHS: Record<string, string[]> = {
  diamond: ["M50 1 99 50 50 99 1 50Z"],
  circle: ["M50 1A49 49 0 1 1 50 99A49 49 0 1 1 50 1Z"],
  hexagon: ["M9 1H91L99 50 91 99H9L1 50Z"],
  parallelogram: ["M11 1H99L89 99H1Z"],
  cylinder: ["M1 15C1 -3 99 -3 99 15V85C99 103 1 103 1 85Z", "M1 15C1 33 99 33 99 15"],
  document: ["M1 1H99V86C74 72 58 104 1 88Z"],
  cloud: ["M25 92C5 92 -4 64 14 54C8 28 34 14 46 28C54 4 90 10 86 42C104 48 102 92 78 92Z"],
  triangle: ["M50 2 98 98H2Z"],
  ellipse: ["M50 1C77 1 99 23 99 50S77 99 50 99 1 77 1 50 23 1 50 1Z"],
  star: ["M50 2 62 36 98 37 69 59 80 95 50 74 20 95 31 59 2 37 38 36Z"],
};

/** Блок схемы: фигура, значок технологии, название и роль. */
export const BlockCard = memo(({ id, data, selected }: NodeProps<AnyCardNode>) => {
  useLang();
  const shape = data.shape || "box";
  const paths = SHAPE_PATHS[shape];
  return (
    <div className={`block shape-${shape}${paths ? " drawn" : ""}${selected ? " selected" : ""}`}>
      {paths && (
        <svg className="block-shape" viewBox="0 0 100 100" preserveAspectRatio="none" aria-hidden>
          {paths.map((d, i) => (
            <path key={i} d={d} vectorEffect="non-scaling-stroke" className={i > 0 ? "inner" : undefined} />
          ))}
        </svg>
      )}
      <Handle type="target" position={Position.Left} />
      {data.icon && data.icon !== "none" && <BlockIcon name={data.icon} />}
      <div className="block-text">
        <Editable id={id} field="title" value={data.title} fallback={t("Блок")} className="block-title" onPatch={data.onPatch} />
        <Editable id={id} field="text" value={data.text} className="block-role" onPatch={data.onPatch} />
      </div>
      <Handle type="source" position={Position.Right} />
    </div>
  );
});

/** Таблица сравнения. */
export const TableCard = memo(({ data, selected }: NodeProps<AnyCardNode>) => (
  <div className={`card wide${selected ? " selected" : ""}`}>
    <Handle type="target" position={Position.Left} />
    {data.title && <div className="card-title">{data.title}</div>}
    <table className="card-table">
      {data.columns.length > 0 && (
        <thead>
          <tr>
            {data.columns.map((column, i) => (
              <th key={i}>{column}</th>
            ))}
          </tr>
        </thead>
      )}
      <tbody>
        {data.rows.map((row, i) => (
          <tr key={i}>
            {row.map((cell, j) => (
              <td key={j}>{cell}</td>
            ))}
          </tr>
        ))}
      </tbody>
    </table>
    <LayerTag layer={data.layer} />
    <Handle type="source" position={Position.Right} />
  </div>
));

/** Пирамида: слева фигура с названиями уровней, справа пояснения. */
export const PyramidCard = memo(({ data, selected }: NodeProps<AnyCardNode>) => {
  const levels = data.levels;
  const n = Math.max(levels.length, 1);
  const W = 270;
  const H = 52;
  const GAP = 6;
  const top = 120;
  const widthAt = (i: number) => top + ((W - top) * i) / n;
  return (
    <div className={`card wide${selected ? " selected" : ""}`}>
      <Handle type="target" position={Position.Left} />
      {data.title && <div className="card-title">{data.title}</div>}
      <div className="pyramid">
        {levels.map((level, i) => {
          const a = widthAt(i);
          const b = widthAt(i + 1);
          return (
            <div key={i} className="pyramid-row" style={{ height: H, marginBottom: GAP }}>
              <svg width={W} height={H} viewBox={`0 0 ${W} ${H}`} aria-hidden>
                <path
                  d={`M${(W - a) / 2} 0H${(W + a) / 2}L${(W + b) / 2} ${H}H${(W - b) / 2}Z`}
                  className="pyramid-step"
                  style={{ fillOpacity: 0.34 - (0.22 * i) / n }}
                />
              </svg>
              <span className="pyramid-name" style={{ width: W, maxWidth: W }}>
                <span style={{ maxWidth: (a + b) / 2 - 16 }} title={level.title}>{level.title}</span>
              </span>
              <span className="pyramid-note">{level.text}</span>
            </div>
          );
        })}
      </div>
      <LayerTag layer={data.layer} />
      <Handle type="source" position={Position.Right} />
    </div>
  );
});

// Цвета серий — проверенный набор для тёмной поверхности, в фиксированном порядке.
const SERIES = ["#338ced", "#e76624", "#00a888", "#d28e05", "#e24d8b"];
const CHART_W = 536;

function Bars({ labels, values, unit }: { labels: string[]; values: number[]; unit: string }) {
  const max = Math.max(...values.map(Math.abs), 1e-9);
  const row = Math.min(30, Math.max(18, 216 / Math.max(values.length, 1)));
  const labelW = 150;
  const valueW = 84;
  const plot = CHART_W - labelW - valueW;
  return (
    <svg width={CHART_W} height={row * values.length + 6} role="img">
      {values.map((v, i) => {
        const w = Math.max((Math.abs(v) / max) * plot, 2);
        const y = i * row + 3;
        const h = Math.min(row - 6, 16);
        return (
          <g key={i}>
            <title>{`${labels[i]}: ${formatNumber(v)} ${unit}`}</title>
            <text x={labelW - 10} y={y + h / 2} className="chart-label" textAnchor="end" dominantBaseline="central">
              {labels[i].length > 22 ? `${labels[i].slice(0, 21)}…` : labels[i]}
            </text>
            <path d={`M${labelW} ${y}h${w - 4}a4 4 0 014 4v${h - 8}a4 4 0 01-4 4h${-(w - 4)}z`} fill={SERIES[0]} />
            <text x={labelW + w + 8} y={y + h / 2} className="chart-value" dominantBaseline="central">
              {formatNumber(v)}
            </text>
          </g>
        );
      })}
      <path d={`M${labelW - 0.5} 0V${row * values.length + 6}`} className="chart-axis" />
    </svg>
  );
}

function Line({ labels, values, unit }: { labels: string[]; values: number[]; unit: string }) {
  const H = 216;
  const left = 52;
  const right = 60;
  const topPad = 14;
  const bottom = 26;
  const lo = Math.min(...values, 0);
  const hi = Math.max(...values, lo + 1e-9);
  const x = (i: number) => left + (values.length < 2 ? 0.5 : i / (values.length - 1)) * (CHART_W - left - right);
  const y = (v: number) => topPad + (1 - (v - lo) / (hi - lo)) * (H - topPad - bottom);
  const ticks = [lo, (lo + hi) / 2, hi];
  // Подписи по оси: до восьми точек — все, дальше только края и середина, чтобы не слипались.
  const shown = new Set(values.length <= 8 ? values.map((_, i) => i) : [0, Math.floor((values.length - 1) / 2), values.length - 1]);
  const last = values.length - 1;
  return (
    <svg width={CHART_W} height={H} role="img">
      {ticks.map((t, i) => (
        <g key={i}>
          <path d={`M${left} ${y(t)}H${CHART_W - right}`} className={i === 0 ? "chart-axis" : "chart-grid"} />
          <text x={left - 8} y={y(t)} className="chart-label" textAnchor="end" dominantBaseline="central">
            {formatNumber(t)}
          </text>
        </g>
      ))}
      <polyline points={values.map((v, i) => `${x(i)},${y(v)}`).join(" ")} fill="none" stroke={SERIES[0]} strokeWidth="2" strokeLinejoin="round" />
      {values.map((v, i) => (
        <g key={i}>
          <title>{`${labels[i]}: ${formatNumber(v)} ${unit}`}</title>
          <circle cx={x(i)} cy={y(v)} r="9" fill="transparent" />
          <circle cx={x(i)} cy={y(v)} r="4" fill={SERIES[0]} className="chart-dot" />
          {shown.has(i) && (
            <text x={x(i)} y={H - 8} className="chart-label" textAnchor={i === 0 ? "start" : i === last ? "end" : "middle"}>
              {labels[i]}
            </text>
          )}
        </g>
      ))}
      {last >= 0 && (
        <text x={x(last) + 9} y={y(values[last])} className="chart-value" dominantBaseline="central">
          {formatNumber(values[last])}
        </text>
      )}
    </svg>
  );
}

function Donut({ labels, values, unit }: { labels: string[]; values: number[]; unit: string }) {
  // Больше пяти долей не различить по цвету: хвост складывается в «Прочее».
  let parts = labels.map((label, i) => ({ label, value: Math.max(values[i], 0) })).sort((a, b) => b.value - a.value);
  if (parts.length > 5) {
    const rest = parts.slice(4).reduce((sum, p) => sum + p.value, 0);
    parts = [...parts.slice(0, 4), { label: t("Прочее"), value: rest }];
  }
  const total = parts.reduce((sum, p) => sum + p.value, 0) || 1;
  const R = 92;
  const r = 56;
  const c = 104;
  let angle = -Math.PI / 2;
  const arc = (from: number, to: number) => {
    const large = to - from > Math.PI ? 1 : 0;
    const p = (a: number, radius: number) => `${c + radius * Math.cos(a)} ${c + radius * Math.sin(a)}`;
    return `M${p(from, R)}A${R} ${R} 0 ${large} 1 ${p(to, R)}L${p(to, r)}A${r} ${r} 0 ${large} 0 ${p(from, r)}Z`;
  };
  return (
    <div className="chart-donut">
      <svg width={c * 2} height={c * 2} role="img">
        {parts.map((part, i) => {
          const from = angle;
          angle += (part.value / total) * Math.PI * 2;
          const to = Math.min(angle, from + Math.PI * 2 - 0.0001);
          return (
            <path key={i} d={arc(from, to)} fill={SERIES[i]} className="chart-slice">
              <title>{`${part.label}: ${formatNumber(part.value)} ${unit}`}</title>
            </path>
          );
        })}
      </svg>
      <ul className="chart-legend">
        {parts.map((part, i) => (
          <li key={i}>
            <i style={{ background: SERIES[i] }} />
            <span>{part.label}</span>
            <b>
              {formatNumber(part.value)} {unit}
            </b>
            <small>{Math.round((part.value / total) * 100)}%</small>
          </li>
        ))}
      </ul>
    </div>
  );
}

/** Диаграмма: столбцы, линия или доли. Одна серия; значения подписаны, остальное — по наведению. */
export const ChartCard = memo(({ data, selected }: NodeProps<AnyCardNode>) => {
  // Язык меняет и подписи, и запись чисел.
  useLang();
  const n = Math.min(data.labels.length, data.values.length);
  const labels = data.labels.slice(0, n);
  const values = data.values.slice(0, n);
  return (
    <div className={`card wide${selected ? " selected" : ""}`}>
      <Handle type="target" position={Position.Left} />
      <div className="card-title">
        {data.title || t("Диаграмма")}
        {data.unit && data.chart !== "pie" && <span className="card-unit">, {data.unit}</span>}
      </div>
      <div className="chart nodrag">
        {n === 0 ? (
          <div className="card-text">{t("Нет данных")}</div>
        ) : data.chart === "line" ? (
          <Line labels={labels} values={values} unit={data.unit} />
        ) : data.chart === "pie" ? (
          <Donut labels={labels} values={values} unit={data.unit} />
        ) : (
          <Bars labels={labels} values={values} unit={data.unit} />
        )}
      </div>
      <LayerTag layer={data.layer} />
      <Handle type="source" position={Position.Right} />
    </div>
  );
});

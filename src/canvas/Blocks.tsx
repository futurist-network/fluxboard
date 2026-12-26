import { memo, useEffect, useState, type ReactNode } from "react";
import { Handle, Position, type NodeProps } from "@xyflow/react";
import { shotData } from "../core";
import { t, useLang } from "../i18n";
import type { AnyCardNode, CardData } from "./Cards";
import "./blocks.css";
import { Editable } from "./Editable";

// Карточки «доски»: стикеры, задачи, чек-листы, код, картинки, выноски, показатели,
// матрицы, дорожные карты, интеллект-карты, персоны, комментарии и надписи.
// Все читают свойства узла как есть (`data.props`) и правят их через `data.onPatch`.

type Props = NodeProps<AnyCardNode>;
type Patch = (id: string, key: string, value: unknown) => void;

const raw = (data: CardData) => (data.props ?? {}) as Record<string, unknown>;
const str = (v: unknown) => (typeof v === "string" ? v : typeof v === "number" ? String(v) : "");
const arr = (v: unknown): unknown[] => (Array.isArray(v) ? v : []);
const obj = (v: unknown) => (v && typeof v === "object" ? (v as Record<string, unknown>) : {});
const patch = (data: CardData) => data.onPatch as Patch | undefined;

function Shell({ kind, selected, children, layer }: { kind: string; selected: boolean; children: ReactNode; layer?: string }) {
  return (
    <div className={`card bk bk-${kind}${selected ? " selected" : ""}`}>
      <Handle type="target" position={Position.Left} />
      {children}
      {layer && <span className="card-layer">{layer}</span>}
      <Handle type="source" position={Position.Right} />
    </div>
  );
}

// ---------- стикер ----------

export const STICKER_COLORS = ["yellow", "pink", "blue", "green", "violet", "gray"];

export const StickerCard = memo(({ id, data, selected }: Props) => {
  const p = raw(data);
  const color = STICKER_COLORS.includes(str(p.color)) ? str(p.color) : "yellow";
  return (
    <div className={`sticker sticker-${color}${selected ? " selected" : ""}`}>
      <Handle type="target" position={Position.Left} />
      <Editable id={id} field="text" value={str(p.text)} fallback={data.title || " "} className="sticker-text" onPatch={data.onPatch} />
      {str(p.author) && <div className="sticker-author">{str(p.author)}</div>}
      <Handle type="source" position={Position.Right} />
    </div>
  );
});

// ---------- задача и чек-лист ----------

export const TASK_STATUSES: [string, string][] = [
  ["todo", "К выполнению"],
  ["doing", "В работе"],
  ["review", "На проверке"],
  ["done", "Готово"],
];

export const TaskCard = memo(({ id, data, selected }: Props) => {
  useLang();
  const p = raw(data);
  const status = TASK_STATUSES.some(([s]) => s === p.status) ? str(p.status) : "todo";
  const done = status === "done";
  return (
    <Shell kind="task" selected={selected} layer={data.layer}>
      <div className="task-row">
        <button
          type="button"
          className={`task-check nodrag${done ? " on" : ""}`}
          aria-pressed={done}
          aria-label={t("Готово")}
          onClick={() => patch(data)?.(id, "status", done ? "todo" : "done")}
        >
          {done && "✓"}
        </button>
        <div className={`card-title${done ? " struck" : ""}`}>{data.title || t("Задача")}</div>
      </div>
      {data.text && <div className="card-text">{data.text}</div>}
      <div className="task-meta">
        <span className={`task-status s-${status}`}>{t(TASK_STATUSES.find(([s]) => s === status)![1])}</span>
        {str(p.priority) && <span className={`task-prio p-${str(p.priority)}`}>{str(p.priority)}</span>}
        {str(p.due) && <span className="task-due">{str(p.due)}</span>}
        {str(p.assignee) && (
          <span className="task-who" title={str(p.assignee)}>
            {str(p.assignee).slice(0, 2).toUpperCase()}
          </span>
        )}
      </div>
    </Shell>
  );
});

export const ChecklistCard = memo(({ id, data, selected }: Props) => {
  const items = arr(raw(data).items).map((it) => ({ text: str(obj(it).text), done: obj(it).done === true }));
  const done = items.filter((it) => it.done).length;
  return (
    <Shell kind="checklist" selected={selected} layer={data.layer}>
      <div className="check-head">
        {data.title && <div className="card-title">{data.title}</div>}
        <span>
          {done}/{items.length}
        </span>
      </div>
      <div className="check-bar">
        <i style={{ width: `${items.length ? (done / items.length) * 100 : 0}%` }} />
      </div>
      <ul className="check-list">
        {items.map((it, i) => (
          <li key={i} className={it.done ? "on" : undefined}>
            <button
              type="button"
              className={`task-check nodrag${it.done ? " on" : ""}`}
              aria-pressed={it.done}
              aria-label={it.text}
              onClick={() =>
                patch(data)?.(
                  id,
                  "items",
                  items.map((other, j) => (j === i ? { ...other, done: !other.done } : other)),
                )
              }
            >
              {it.done && "✓"}
            </button>
            <span>{it.text}</span>
          </li>
        ))}
      </ul>
    </Shell>
  );
});

// ---------- код ----------

export const CodeCard = memo(({ data, selected }: Props) => {
  const p = raw(data);
  return (
    <Shell kind="code" selected={selected} layer={data.layer}>
      <div className="code-head">
        <i />
        <i />
        <i />
        <span>{data.title}</span>
        {str(p.lang) && <b>{str(p.lang)}</b>}
      </div>
      <pre className="code-body nowheel">{str(p.code)}</pre>
    </Shell>
  );
});

// ---------- картинка ----------

export const ImageCard = memo(({ data, selected }: Props) => {
  useLang();
  const [src, setSrc] = useState<string | null>(null);
  useEffect(() => {
    if (!data.image) return setSrc(null);
    let alive = true;
    void shotData(data.image).then(
      (url) => alive && setSrc(url),
      () => alive && setSrc(null),
    );
    return () => {
      alive = false;
    };
  }, [data.image]);
  return (
    <div className={`picture${selected ? " selected" : ""}`}>
      <Handle type="target" position={Position.Left} />
      {src ? <img src={src} alt={data.title} draggable={false} /> : <div className="picture-empty">{t("Вставьте картинку из буфера (Ctrl+V) или перетащите файл")}</div>}
      {data.title && <div className="picture-title">{data.title}</div>}
      <Handle type="source" position={Position.Right} />
    </div>
  );
});

// ---------- выноска и цитата ----------

export const CALLOUT_KINDS: [string, string][] = [
  ["info", "Справка"],
  ["success", "Удача"],
  ["warn", "Внимание"],
  ["danger", "Риск"],
  ["quote", "Цитата"],
];

const CALLOUT_ICON: Record<string, string> = { info: "i", success: "✓", warn: "!", danger: "×", quote: "“" };

export const CalloutCard = memo(({ id, data, selected }: Props) => {
  const p = raw(data);
  const tone = str(p.tone) in CALLOUT_ICON ? str(p.tone) : "info";
  return (
    <div className={`callout tone-${tone}${selected ? " selected" : ""}`}>
      <Handle type="target" position={Position.Left} />
      <i className="callout-icon">{CALLOUT_ICON[tone]}</i>
      <div className="callout-body">
        {data.title && tone !== "quote" && <div className="card-title">{data.title}</div>}
        <Editable id={id} field="text" value={data.text} fallback=" " className="callout-text" onPatch={data.onPatch} />
        {tone === "quote" && data.title && <div className="callout-by">— {data.title}</div>}
      </div>
      <Handle type="source" position={Position.Right} />
    </div>
  );
});

// ---------- показатель ----------

export const MetricCard = memo(({ data, selected }: Props) => {
  const p = raw(data);
  const delta = str(p.delta);
  const down = delta.trim().startsWith("-") || delta.trim().startsWith("−");
  const progress = typeof p.progress === "number" ? Math.max(0, Math.min(100, p.progress)) : null;
  return (
    <Shell kind="metric" selected={selected} layer={data.layer}>
      <div className="metric-name">{data.title}</div>
      <div className="metric-value">
        {str(p.value)}
        {data.unit && <small>{data.unit}</small>}
      </div>
      {delta && <div className={`metric-delta ${down ? "down" : "up"}`}>{down ? "▼" : "▲"} {delta.replace(/^[+\-−]\s*/, "")}</div>}
      {data.text && <div className="metric-note">{data.text}</div>}
      {progress !== null && (
        <div className="check-bar">
          <i style={{ width: `${progress}%` }} />
        </div>
      )}
    </Shell>
  );
});

// ---------- матрица 2×2 (SWOT, приоритеты) ----------

export const MatrixCard = memo(({ data, selected }: Props) => {
  const p = raw(data);
  const cells = arr(p.cells).slice(0, 4).map((c) => ({ title: str(obj(c).title), items: arr(obj(c).items).map(str) }));
  while (cells.length < 4) cells.push({ title: "", items: [] });
  return (
    <Shell kind="matrix" selected={selected} layer={data.layer}>
      {data.title && <div className="card-title">{data.title}</div>}
      <div className="matrix-wrap">
        {str(p.axisY) && <div className="matrix-y">{str(p.axisY)}</div>}
        <div className="matrix-grid">
          {cells.map((cell, i) => (
            <div key={i} className={`matrix-cell q${i}`}>
              <b>{cell.title}</b>
              <ul>
                {cell.items.map((item, j) => (
                  <li key={j}>{item}</li>
                ))}
              </ul>
            </div>
          ))}
        </div>
      </div>
      {str(p.axisX) && <div className="matrix-x">{str(p.axisX)}</div>}
    </Shell>
  );
});

// ---------- дорожная карта ----------

export const RoadmapCard = memo(({ data, selected }: Props) => {
  const p = raw(data);
  const scale = arr(p.scale).map(str);
  const items = arr(p.items).map((it) => {
    const o = obj(it);
    const from = Number(o.from);
    const to = Number(o.to);
    return { title: str(o.title), from: Number.isFinite(from) ? from : 0, to: Number.isFinite(to) ? to : 1, tone: str(o.tone) };
  });
  const columns = Math.max(scale.length, ...items.map((it) => it.to), 1);
  return (
    <Shell kind="roadmap" selected={selected} layer={data.layer}>
      {data.title && <div className="card-title">{data.title}</div>}
      <div className="roadmap" style={{ gridTemplateColumns: `repeat(${columns}, 1fr)` }}>
        {Array.from({ length: columns }, (_, i) => (
          <div key={`h${i}`} className="roadmap-head" style={{ gridColumn: i + 1 }}>
            {scale[i] ?? i + 1}
          </div>
        ))}
        {items.map((it, i) => {
          const start = Math.max(1, Math.min(columns, Math.floor(it.from) + 1));
          const end = Math.max(start + 1, Math.min(columns + 1, Math.ceil(it.to) + 1));
          return (
            <div key={i} className={`roadmap-bar tone-${it.tone || i % 5}`} style={{ gridColumn: `${start} / ${end}`, gridRow: i + 2 }} title={it.title}>
              {it.title}
            </div>
          );
        })}
      </div>
    </Shell>
  );
});

// ---------- интеллект-карта ----------

const BRANCH_H = 26;

export const MindmapCard = memo(({ data, selected }: Props) => {
  const branches = arr(raw(data).branches).map((b) => ({ title: str(obj(b).title), items: arr(obj(b).items).map(str) }));
  // Ветви делятся на правую и левую половины примерно поровну по высоте.
  const rows = (b: { items: string[] }) => Math.max(1, b.items.length);
  const total = branches.reduce((sum, b) => sum + rows(b), 0);
  const right: typeof branches = [];
  const left: typeof branches = [];
  let acc = 0;
  for (const b of branches) {
    (acc < total / 2 ? right : left).push(b);
    acc += rows(b);
  }
  const side = (list: typeof branches, dir: "l" | "r") => (
    <div className={`mind-side mind-${dir}`}>
      {list.map((b, i) => (
        <div key={i} className={`mind-branch tone-${(dir === "l" ? right.length + i : i) % 5}`} style={{ minHeight: rows(b) * BRANCH_H }}>
          <b>{b.title}</b>
          {b.items.length > 0 && (
            <ul>
              {b.items.map((item, j) => (
                <li key={j}>{item}</li>
              ))}
            </ul>
          )}
        </div>
      ))}
    </div>
  );
  return (
    <Shell kind="mindmap" selected={selected} layer={data.layer}>
      <div className="mind">
        {side(left, "l")}
        <div className="mind-root">{data.title}</div>
        {side(right, "r")}
      </div>
    </Shell>
  );
});

// ---------- персона ----------

export const PersonaCard = memo(({ data, selected }: Props) => {
  const p = raw(data);
  const initials = data.title.split(/\s+/).filter(Boolean).slice(0, 2).map((w) => w[0]).join("").toUpperCase();
  return (
    <Shell kind="persona" selected={selected} layer={data.layer}>
      <div className="persona-head">
        <i>{initials || "?"}</i>
        <div>
          <div className="card-title">{data.title}</div>
          {str(p.role) && <div className="persona-role">{str(p.role)}</div>}
        </div>
      </div>
      {data.text && <div className="card-text">{data.text}</div>}
      {arr(p.traits).length > 0 && (
        <div className="persona-traits">
          {arr(p.traits).map((trait, i) => (
            <span key={i}>{str(trait)}</span>
          ))}
        </div>
      )}
    </Shell>
  );
});

// ---------- комментарий и надпись ----------

export const CommentCard = memo(({ data, selected }: Props) => {
  const p = raw(data);
  return (
    <div className={`comment${selected ? " selected" : ""}`}>
      <Handle type="target" position={Position.Left} />
      <i>{(str(p.author) || "?").slice(0, 1).toUpperCase()}</i>
      <div>
        {str(p.author) && <b>{str(p.author)}</b>}
        <p>{data.text || data.title}</p>
      </div>
      <Handle type="source" position={Position.Right} />
    </div>
  );
});

export const LabelCard = memo(({ id, data, selected }: Props) => {
  const p = raw(data);
  const size = ["s", "m", "l"].includes(str(p.size)) ? str(p.size) : "m";
  return (
    <div className={`label label-${size}${selected ? " selected" : ""}`}>
      <Handle type="target" position={Position.Left} />
      <Editable id={id} field="title" value={data.title} fallback=" " className="label-title" onPatch={data.onPatch} />
      {data.text && <p>{data.text}</p>}
      <Handle type="source" position={Position.Right} />
    </div>
  );
});

/** Виды узлов этого файла — для `nodeTypes` полотна. */
export const BOARD_NODE_TYPES = {
  sticker: StickerCard,
  task: TaskCard,
  checklist: ChecklistCard,
  code: CodeCard,
  image: ImageCard,
  callout: CalloutCard,
  metric: MetricCard,
  matrix: MatrixCard,
  roadmap: RoadmapCard,
  mindmap: MindmapCard,
  persona: PersonaCard,
  comment: CommentCard,
  label: LabelCard,
};

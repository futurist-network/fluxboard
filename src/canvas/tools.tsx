import { useEffect, useMemo, useRef, useState } from "react";
import type { Doc as CanvasDocument, Op } from "../core";
import { t, tk, useLang } from "../i18n";

// Инструменты полотна: копирование карточек, меню по правой кнопке, поиск и выравнивание.

type DocNode = CanvasDocument["nodes"][string];
type DocEdge = CanvasDocument["edges"][string];

// ---------- копирование ----------

/** Скопированные карточки: снимок на момент копирования (переживает смену этапа и проекта). */
export interface Copied {
  nodes: DocNode[];
  edges: DocEdge[];
  /** Текст, положенный в буфер системы: по нему видно, что там всё ещё наши карточки. */
  marker: string | null;
  /** Сколько раз уже вставляли — каждая вставка ложится со сдвигом. */
  pastes: number;
}

/** Выделенное вместе с содержимым этапов и связями внутри набора. */
export function collect(doc: CanvasDocument, ids: string[]): { nodes: DocNode[]; edges: DocEdge[] } {
  const picked = new Set(ids.filter((id) => doc.nodes[id]));
  let grew = true;
  while (grew) {
    grew = false;
    for (const n of Object.values(doc.nodes)) {
      if (n.parent && picked.has(n.parent) && !picked.has(n.id)) {
        picked.add(n.id);
        grew = true;
      }
    }
  }
  return {
    nodes: Object.values(doc.nodes).filter((n) => picked.has(n.id)),
    edges: Object.values(doc.edges).filter((e) => picked.has(e.from.node) && picked.has(e.to.node)),
  };
}

let stamp = 0;

/**
 * Операции, кладущие копии на полотно. Верхние узлы набора сдвигаются на `shift`
 * и ложатся в `parent`, если их прежнего родителя нет (или вставляют на другом уровне).
 * Формулы копий ссылаются на копии, а не на оригиналы.
 */
export function cloneOps(doc: CanvasDocument, copied: Pick<Copied, "nodes" | "edges">, shift: number, level: string | null, keepParent: boolean): { ops: Op[]; ids: string[] } {
  const run = `k${Date.now().toString(36)}${(stamp++).toString(36)}`;
  const fresh = new Map(copied.nodes.map((n, i) => [n.id, `${run}_${i}`]));
  const inSet = (id: string | null) => id !== null && fresh.has(id);
  const depth = (n: DocNode): number => {
    const parent = copied.nodes.find((p) => p.id === n.parent);
    return parent ? depth(parent) + 1 : 0;
  };
  const rename = (expr: string) =>
    expr.replace(/@([A-Za-z_][A-Za-z0-9_]*)/g, (whole, name: string) => (fresh.has(name) ? `@${fresh.get(name)}` : whole));
  const ops: Op[] = [...copied.nodes]
    .sort((a, b) => depth(a) - depth(b))
    .map((n) => {
      const top = !inSet(n.parent);
      const parent = top ? (keepParent && n.parent && doc.nodes[n.parent] ? n.parent : level) : fresh.get(n.parent as string);
      return {
        op: "add_node",
        id: fresh.get(n.id),
        type: n.type,
        position: top ? { x: n.position.x + shift, y: n.position.y + shift } : n.position,
        size: n.size,
        props: n.props,
        ...(Object.keys(n.formulas).length > 0 ? { formulas: Object.fromEntries(Object.entries(n.formulas).map(([port, e]) => [port, rename(e)])) } : {}),
        ...(n.layer ? { layer: n.layer } : {}),
        ...(parent ? { parent } : {}),
      };
    });
  for (const e of copied.edges) {
    ops.push({
      op: "add_edge",
      from: { node: fresh.get(e.from.node), port: e.from.port },
      to: { node: fresh.get(e.to.node), port: e.to.port },
    });
  }
  return { ops, ids: [...fresh.values()] };
}

// ---------- выравнивание ----------

export interface Box {
  id: string;
  x: number;
  y: number;
  w: number;
  h: number;
}

export type AlignMode = "left" | "center" | "right" | "top" | "middle" | "bottom" | "spread-x" | "spread-y";

/** Сдвиги, выравнивающие карточки одного уровня. */
export function alignOps(boxes: Box[], mode: AlignMode): Op[] {
  if (boxes.length < 2) return [];
  const left = Math.min(...boxes.map((b) => b.x));
  const right = Math.max(...boxes.map((b) => b.x + b.w));
  const top = Math.min(...boxes.map((b) => b.y));
  const bottom = Math.max(...boxes.map((b) => b.y + b.h));
  const target = new Map<string, { x: number; y: number }>();
  for (const b of boxes) {
    const at = { x: b.x, y: b.y };
    if (mode === "left") at.x = left;
    if (mode === "right") at.x = right - b.w;
    if (mode === "center") at.x = (left + right) / 2 - b.w / 2;
    if (mode === "top") at.y = top;
    if (mode === "bottom") at.y = bottom - b.h;
    if (mode === "middle") at.y = (top + bottom) / 2 - b.h / 2;
    target.set(b.id, at);
  }
  if (mode === "spread-x" || mode === "spread-y") {
    const horizontal = mode === "spread-x";
    const sorted = [...boxes].sort((a, b) => (horizontal ? a.x - b.x : a.y - b.y));
    const total = sorted.reduce((sum, b) => sum + (horizontal ? b.w : b.h), 0);
    const span = horizontal ? right - left : bottom - top;
    // Одинаковые промежутки; если карточкам тесно — ставим вплотную с шагом 20.
    const gap = Math.max((span - total) / (sorted.length - 1), 20);
    let at = horizontal ? left : top;
    for (const b of sorted) {
      target.set(b.id, horizontal ? { x: at, y: b.y } : { x: b.x, y: at });
      at += (horizontal ? b.w : b.h) + gap;
    }
  }
  return boxes
    .filter((b) => Math.round(target.get(b.id)!.x) !== b.x || Math.round(target.get(b.id)!.y) !== b.y)
    .map((b) => ({ op: "move_node", id: b.id, position: { x: Math.round(target.get(b.id)!.x), y: Math.round(target.get(b.id)!.y) } }));
}

const ALIGN: [AlignMode, string, string][] = [
  ["left", tk("По левому краю"), "M4 3v18M8 7h10v4H8zM8 13h6v4H8z"],
  ["center", tk("По центру"), "M12 3v18M6 7h12v4H6zM8 13h8v4H8z"],
  ["right", tk("По правому краю"), "M20 3v18M6 7h10v4H6zM10 13h6v4h-6z"],
  ["top", tk("По верхнему краю"), "M3 4h18M7 8h4v10H7zM13 8h4v6h-4z"],
  ["middle", tk("По середине"), "M3 12h18M7 6h4v12H7zM13 8h4v8h-4z"],
  ["bottom", tk("По нижнему краю"), "M3 20h18M7 6h4v10H7zM13 10h4v6h-4z"],
  ["spread-x", tk("Равные промежутки по горизонтали"), "M4 3v18M20 3v18M9 8h6v8H9z"],
  ["spread-y", tk("Равные промежутки по вертикали"), "M3 4h18M3 20h18M8 9h8v6H8z"],
];

/** Кнопки выравнивания для двух и более выделенных карточек. */
export function AlignBar({ onAlign }: { onAlign: (mode: AlignMode) => void }) {
  useLang();
  return (
    <div className="align-bar" role="toolbar" aria-label={t("Выравнивание")}>
      {ALIGN.map(([mode, label, d]) => (
        <button key={mode} type="button" title={t(label)} aria-label={t(label)} onClick={() => onAlign(mode)}>
          <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinejoin="round" strokeLinecap="round" aria-hidden>
            <path d={d} />
          </svg>
        </button>
      ))}
    </div>
  );
}

// ---------- меню ----------

export interface MenuItem {
  label: string;
  hint?: string;
  danger?: boolean;
  disabled?: boolean;
  onClick: () => void;
}

/** Меню у точки экрана (правая кнопка, кнопка «Ещё»). `null` в списке — разделитель. */
export function Menu({ x, y, items, onClose }: { x: number; y: number; items: (MenuItem | null)[]; onClose: () => void }) {
  const box = useRef<HTMLDivElement>(null);
  const [at, setAt] = useState({ x, y });
  useEffect(() => {
    // Не даём меню уйти за край окна.
    const rect = box.current?.getBoundingClientRect();
    if (rect) setAt({ x: Math.max(8, Math.min(x, window.innerWidth - rect.width - 8)), y: Math.max(8, Math.min(y, window.innerHeight - rect.height - 8)) });
    const away = (e: Event) => {
      if (!(e.target instanceof Node) || !box.current?.contains(e.target)) onClose();
    };
    const key = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("pointerdown", away, true);
    window.addEventListener("wheel", away, true);
    window.addEventListener("keydown", key);
    window.addEventListener("blur", onClose);
    return () => {
      window.removeEventListener("pointerdown", away, true);
      window.removeEventListener("wheel", away, true);
      window.removeEventListener("keydown", key);
      window.removeEventListener("blur", onClose);
    };
  }, [x, y, onClose]);
  return (
    <div ref={box} className="ctx-menu" role="menu" style={{ left: at.x, top: at.y }} onContextMenu={(e) => e.preventDefault()}>
      {items.map((item, i) =>
        item === null ? (
          <hr key={i} />
        ) : (
          <button
            key={i}
            type="button"
            role="menuitem"
            className={item.danger ? "danger" : undefined}
            disabled={item.disabled}
            onClick={() => {
              onClose();
              item.onClick();
            }}
          >
            <span>{item.label}</span>
            {item.hint && <kbd>{item.hint}</kbd>}
          </button>
        ),
      )}
    </div>
  );
}

// ---------- поиск ----------

const plain = (html: string) => html.replace(/<[^>]+>/g, " ");

/** Весь текст карточки одной строкой — по нему идёт поиск. */
function haystack(n: DocNode): string {
  const parts: string[] = [];
  const walk = (value: unknown, key = "") => {
    if (typeof value === "string") parts.push(key === "html" ? plain(value) : key === "image" ? "" : value);
    else if (typeof value === "number") parts.push(String(value));
    else if (Array.isArray(value)) value.forEach((v) => walk(v));
    else if (value && typeof value === "object") Object.entries(value).forEach(([k, v]) => walk(v, k));
  };
  walk(n.props);
  return parts.join(" ").replace(/\s+/g, " ").trim();
}

/** Поиск по содержимому полотна: Ctrl+F, стрелки и Enter — перейти к карточке. */
export function SearchBox({ doc, onGo, onClose }: { doc: CanvasDocument; onGo: (id: string) => void; onClose: () => void }) {
  useLang();
  const [query, setQuery] = useState("");
  const [index, setIndex] = useState(0);
  const texts = useMemo(() => Object.values(doc.nodes).map((n) => ({ n, text: haystack(n) })), [doc]);
  const found = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return [];
    return texts.filter(({ text }) => text.toLowerCase().includes(q)).slice(0, 40);
  }, [query, texts]);
  useEffect(() => setIndex(0), [query]);
  const title = (n: DocNode) => (typeof n.props.title === "string" && n.props.title) || "";
  const snippet = (text: string) => {
    const at = text.toLowerCase().indexOf(query.trim().toLowerCase());
    const from = Math.max(0, at - 30);
    return `${from > 0 ? "…" : ""}${text.slice(from, from + 90)}${from + 90 < text.length ? "…" : ""}`;
  };
  return (
    <div className="search-box" role="search">
      <input
        autoFocus
        value={query}
        placeholder={t("Найти на полотне")}
        aria-label={t("Найти на полотне")}
        onChange={(e) => setQuery(e.target.value)}
        onKeyDown={(e) => {
          e.stopPropagation();
          if (e.key === "Escape") onClose();
          else if (e.key === "ArrowDown") {
            e.preventDefault();
            setIndex((i) => Math.min(i + 1, found.length - 1));
          } else if (e.key === "ArrowUp") {
            e.preventDefault();
            setIndex((i) => Math.max(i - 1, 0));
          } else if (e.key === "Enter" && found[index]) {
            onGo(found[index].n.id);
            // Enter ещё раз — следующая находка.
            setIndex((i) => (i + 1) % found.length);
          }
        }}
      />
      <span className="search-count">{query.trim() ? t("найдено: {n}", { n: found.length }) : t("Enter — перейти, Esc — закрыть")}</span>
      <button type="button" aria-label={t("Закрыть")} title={t("Закрыть")} onClick={onClose}>
        ✕
      </button>
      {found.length > 0 && (
        <ul>
          {found.map(({ n, text }, i) => {
            const stage = n.parent ? title(doc.nodes[n.parent] ?? n) : "";
            return (
              <li key={n.id}>
                <button type="button" className={i === index ? "current" : undefined} onClick={() => onGo(n.id)} onMouseEnter={() => setIndex(i)}>
                  <b>{title(n) || snippet(text)}</b>
                  {title(n) && text !== title(n) && <span>{snippet(text)}</span>}
                  {stage && <i>{stage}</i>}
                </button>
              </li>
            );
          })}
        </ul>
      )}
    </div>
  );
}

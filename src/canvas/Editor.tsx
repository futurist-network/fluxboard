import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { aiText, errorText } from "../core";
import { t, tk, useLang } from "../i18n";
import { sanitizeHtml } from "./Rich";
import "./editor.css";

// Редактор оформленного текста. Три способа оформить без похода в панель:
// всплывающая полоска над выделением, меню по «/» и сокращения в духе Markdown («# », «- », «> »).

interface Props {
  title: string;
  html: string;
  onSave: (title: string, html: string) => void;
  onClose: () => void;
}

// ---------- значки ----------

const ICONS: Record<string, ReactNode> = {
  undo: <path d="M9 14 4 9l5-5M4 9h10a6 6 0 0 1 0 12h-3" />,
  redo: <path d="m15 14 5-5-5-5M20 9H10a6 6 0 0 0 0 12h3" />,
  bold: <path d="M7 5h6a3.5 3.5 0 0 1 0 7H7zM7 12h7a3.5 3.5 0 0 1 0 7H7z" />,
  italic: <path d="M10 5h8M6 19h8M14 5l-4 14" />,
  underline: <path d="M7 4v7a5 5 0 0 0 10 0V4M5 20h14" />,
  strike: <path d="M4 12h16M16 7a4 4 0 0 0-4-2c-2.5 0-4 1.3-4 3 0 1.2.700 2 2 2.600M8 17a4 4 0 0 0 4 2c2.5 0 4-1.3 4-3" />,
  code: <path d="m9 8-4 4 4 4M15 8l4 4-4 4" />,
  mark: <path d="m5 19 3-1 9-9-2-2-9 9zM14 6l3 3M4 21h16" />,
  link: <path d="M10 14a4 4 0 0 0 6 0l3-3a4 4 0 0 0-6-6l-1 1M14 10a4 4 0 0 0-6 0l-3 3a4 4 0 0 0 6 6l1-1" />,
  ul: <path d="M9 6h11M9 12h11M9 18h11M4.5 6h.010M4.5 12h.010M4.5 18h.01" />,
  ol: <path d="M10 6h10M10 12h10M10 18h10M4 5h1v4M4 9h2M4 15h2l-2 3h2" />,
  check: <path d="M11 6h9M11 12h9M11 18h9M3.5 6l1.5 1.500L7.5 5M3.5 12l1.5 1.5 2.5-2.500M3.5 18l1.5 1.5 2.5-2.5" />,
  quote: <path d="M6 17c2 0 3-1.5 3-4V8H4v5h3M16 17c2 0 3-1.5 3-4V8h-5v5h3" />,
  pre: <path d="M4 5h16v14H4zM8 10l2 2-2 2M12.5 14.500H16" />,
  table: <path d="M4 5h16v14H4zM4 10h16M4 14.500h16M10 5v14" />,
  hr: <path d="M4 12h16" />,
  left: <path d="M4 6h16M4 12h10M4 18h13" />,
  center: <path d="M4 6h16M7 12h10M5.5 18h13" />,
  right: <path d="M4 6h16M10 12h10M7 18h13" />,
  clear: <path d="M6 5h12M12 5v9M8 19h8M4 4l16 16" />,
  ai: <path d="M12 4l1.8 5.200L19 11l-5.2 1.800L12 18l-1.8-5.200L5 11l5.2-1.800zM18.5 16l.700 1.8 1.8.700-1.8.700-.700 1.8-.700-1.8-1.8-.700 1.8-.700z" />,
  wide: <path d="M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5" />,
  rowPlus: <path d="M4 5h16v8H4zM12 16v5M9.5 18.500h5" />,
  colPlus: <path d="M5 4h8v16H5zM16 12h5M18.5 9.500v5" />,
  rowMinus: <path d="M4 5h16v8H4zM9.5 18.500h5" />,
  colMinus: <path d="M5 4h8v16H5zM16 12h5" />,
  h2: <path d="M4 6v12M11 6v12M4 12h7M15 10a2 2 0 1 1 3.5 1.300L15 18h5" />,
  h3: <path d="M4 6v12M11 6v12M4 12h7M15 8h4l-2.5 4a2.5 2.5 0 1 1-2 4" />,
  text: <path d="M5 6h14M12 6v13M9 19h6" />,
};

const Ico = ({ name }: { name: string }) => (
  <svg viewBox="0 0 24 24" width="17" height="17" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
    {ICONS[name]}
  </svg>
);

// ---------- команды ----------

interface Tool {
  id: string;
  icon: string;
  label: string;
  keys?: string;
}

const MARKS: Tool[] = [
  { id: "bold", icon: "bold", label: tk("Полужирный"), keys: "Ctrl+B" },
  { id: "italic", icon: "italic", label: tk("Курсив"), keys: "Ctrl+I" },
  { id: "underline", icon: "underline", label: tk("Подчёркнутый"), keys: "Ctrl+U" },
  { id: "strikeThrough", icon: "strike", label: tk("Зачёркнутый") },
  { id: "code", icon: "code", label: tk("Код в строке"), keys: "Ctrl+E" },
  { id: "mark", icon: "mark", label: tk("Маркер") },
  { id: "link", icon: "link", label: tk("Ссылка"), keys: "Ctrl+K" },
];

const BLOCKS: Tool[] = [
  { id: "p", icon: "text", label: tk("Абзац") },
  { id: "h2", icon: "h2", label: tk("Заголовок"), keys: "# " },
  { id: "h3", icon: "h3", label: tk("Подзаголовок"), keys: "## " },
  { id: "ul", icon: "ul", label: tk("Маркированный список"), keys: "- " },
  { id: "ol", icon: "ol", label: tk("Нумерованный список"), keys: "1. " },
  { id: "check", icon: "check", label: tk("Список дел"), keys: "[] " },
  { id: "quote", icon: "quote", label: tk("Цитата"), keys: "> " },
  { id: "pre", icon: "pre", label: tk("Блок кода"), keys: "``` " },
  { id: "table", icon: "table", label: tk("Таблица") },
  { id: "hr", icon: "hr", label: tk("Разделитель"), keys: "--- " },
];

const ALIGN: Tool[] = [
  { id: "justifyLeft", icon: "left", label: tk("По левому краю") },
  { id: "justifyCenter", icon: "center", label: tk("По центру") },
  { id: "justifyRight", icon: "right", label: tk("По правому краю") },
];

const AI_ACTIONS: [id: string, label: string][] = [
  ["improve", tk("Улучшить текст")],
  ["shorter", tk("Сократить")],
  ["longer", tk("Развернуть подробнее")],
  ["fix", tk("Исправить ошибки")],
  ["simple", tk("Сказать проще")],
  ["translate", tk("Перевести (рус ⇄ англ)")],
];

/** Сокращения: текст в начале абзаца + пробел → вид блока. */
const SHORTCUTS: Record<string, string> = {
  "#": "h2", "##": "h3", "###": "h3", "-": "ul", "*": "ul", "1.": "ol", ">": "quote", "[]": "check", "```": "pre", "---": "hr",
};

const INKS = ["#f3f1ec", "#d9b979", "#ef8a7c", "#53c556", "#6fb1f5", "#9887ef"];
// Шапка — первой строкой тела: отдельный <thead> браузер при вставке отрывает в свою таблицу.
const TABLE_HTML =
  "<table data-new><tbody><tr><th><br></th><th><br></th><th><br></th></tr>" +
  "<tr><td><br></td><td><br></td><td><br></td></tr><tr><td><br></td><td><br></td><td><br></td></tr></tbody></table><p><br></p>";

const escapeHtml = (text: string) => text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
const textToHtml = (text: string) =>
  text
    .split(/\n{2,}/)
    .map((part) => `<p>${escapeHtml(part.trim()).replace(/\n/g, "<br>")}</p>`)
    .join("");

interface Floating {
  x: number;
  y: number;
}

export function RichEditor({ title, html, onSave, onClose }: Props) {
  useLang();
  const shell = useRef<HTMLDivElement>(null);
  const page = useRef<HTMLDivElement>(null);
  const saved = useRef<Range | null>(null);
  const [name, setName] = useState(title);
  const [active, setActive] = useState<Set<string>>(new Set());
  const [block, setBlock] = useState("p");
  const [inTable, setInTable] = useState(false);
  const [stats, setStats] = useState({ words: 0, chars: 0 });
  const [outline, setOutline] = useState<{ text: string; level: number; index: number }[]>([]);
  const [dirty, setDirty] = useState(false);
  const [confirmClose, setConfirmClose] = useState(false);
  const [wide, setWide] = useState(false);
  const [bubble, setBubble] = useState<Floating | null>(null);
  const [slash, setSlash] = useState<(Floating & { query: string; index: number }) | null>(null);
  const [linkBox, setLinkBox] = useState<(Floating & { href: string }) | null>(null);
  const [aiMenu, setAiMenu] = useState(false);
  const [aiBusy, setAiBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  // ---------- положение курсора и выделение ----------

  const selection = () => {
    const sel = document.getSelection();
    return sel && sel.rangeCount > 0 && page.current?.contains(sel.anchorNode) ? sel : null;
  };

  /** Ближайший предок курсора с одним из тегов, внутри страницы. */
  const closest = (tags: string[], from?: Node | null): HTMLElement | null => {
    let node: Node | null = from ?? selection()?.anchorNode ?? null;
    while (node && node !== page.current) {
      if (node instanceof HTMLElement && tags.includes(node.tagName)) return node;
      node = node.parentNode;
    }
    return null;
  };

  /** Точка относительно окна редактора — для всплывающих панелей. */
  const place = (rect: DOMRect, below: boolean): Floating => {
    const base = shell.current?.getBoundingClientRect() ?? new DOMRect();
    return { x: Math.max(12, Math.min(rect.left - base.left, base.width - 320)), y: (below ? rect.bottom : rect.top) - base.top };
  };

  const caretRect = (): DOMRect | null => {
    const sel = selection();
    if (!sel) return null;
    const range = sel.getRangeAt(0);
    const rects = range.getClientRects();
    if (rects.length > 0) return rects[0];
    const host = range.startContainer instanceof Element ? range.startContainer : range.startContainer.parentElement;
    return host?.getBoundingClientRect() ?? null;
  };

  const measure = useCallback(() => {
    const el = page.current;
    if (!el) return;
    const text = el.innerText;
    setStats({ words: (text.match(/[\p{L}\p{N}]+/gu) ?? []).length, chars: text.replace(/\s/g, "").length });
    setOutline(
      Array.from(el.querySelectorAll("h2, h3")).map((h, index) => ({ text: h.textContent ?? "", level: h.tagName === "H2" ? 2 : 3, index })),
    );
  }, []);

  const refresh = useCallback(() => {
    const sel = selection();
    if (!sel) {
      setBubble(null);
      return;
    }
    const on = new Set<string>();
    for (const tool of [...MARKS, ...ALIGN]) {
      try {
        if (document.queryCommandState(tool.id)) on.add(tool.id);
      } catch {
        // Команда недоступна в этом месте — просто не подсвечиваем.
      }
    }
    if (closest(["CODE"])) on.add("code");
    if (closest(["MARK"])) on.add("mark");
    if (closest(["A"])) on.add("link");
    // Тот же набор — то же состояние: набор текста не должен перерисовывать панель.
    setActive((was) => (was.size === on.size && [...on].every((id) => was.has(id)) ? was : on));
    const list = closest(["UL", "OL"]);
    const host = closest(["H2", "H3", "BLOCKQUOTE", "PRE"]);
    setBlock(
      host
        ? { H2: "h2", H3: "h3", BLOCKQUOTE: "quote", PRE: "pre" }[host.tagName]!
        : list
          ? list.tagName === "OL"
            ? "ol"
            : list.hasAttribute("data-check")
              ? "check"
              : "ul"
          : "p",
    );
    setInTable(closest(["TABLE"]) !== null);
    // Полоска над выделением — только когда выделен текст.
    if (sel.isCollapsed || sel.toString().trim() === "") setBubble(null);
    else {
      const at = place(sel.getRangeAt(0).getBoundingClientRect(), false);
      setBubble((was) => (was && was.x === at.x && was.y === at.y ? was : at));
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    const el = page.current;
    if (!el) return;
    el.innerHTML = sanitizeHtml(html) || "<p><br></p>";
    document.execCommand("defaultParagraphSeparator", false, "p");
    el.focus();
    measure();
    // Несколько сдвигов курсора за кадр — один пересчёт.
    let frame = 0;
    const onSelection = () => {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(refresh);
    };
    document.addEventListener("selectionchange", onSelection);
    return () => {
      cancelAnimationFrame(frame);
      window.clearTimeout(measureTimer.current);
      document.removeEventListener("selectionchange", onSelection);
    };
    // Только при открытии: дальше страницей владеет пользователь.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const measureTimer = useRef(0);
  const touched = () => {
    setDirty(true);
    setConfirmClose(false);
    // Подсчёт слов и оглавление — после паузы в наборе, а не на каждую букву.
    window.clearTimeout(measureTimer.current);
    measureTimer.current = window.setTimeout(measure, 250);
  };

  const exec = (command: string, value?: string) => {
    page.current?.focus();
    document.execCommand(command, false, value);
    touched();
    refresh();
  };

  const keep = () => {
    const sel = selection();
    saved.current = sel ? sel.getRangeAt(0).cloneRange() : null;
  };

  const restore = () => {
    page.current?.focus();
    if (!saved.current) return;
    const sel = document.getSelection();
    sel?.removeAllRanges();
    sel?.addRange(saved.current);
  };

  // ---------- оформление ----------

  /** Оборачивает выделение в тег или снимает его, если курсор уже внутри. */
  const toggleInline = (tag: "CODE" | "MARK") => {
    const inside = closest([tag]);
    if (inside) {
      inside.replaceWith(...Array.from(inside.childNodes));
      touched();
      return refresh();
    }
    const text = selection()?.toString();
    if (text) exec("insertHTML", `<${tag.toLowerCase()}>${escapeHtml(text)}</${tag.toLowerCase()}>`);
  };

  const mark = (id: string) => {
    if (id === "code") return toggleInline("CODE");
    if (id === "mark") return toggleInline("MARK");
    if (id === "link") {
      const existing = closest(["A"]);
      const rect = caretRect();
      keep();
      const guess = selection()?.toString() ?? "";
      return setLinkBox({ ...place(rect ?? new DOMRect(), true), href: existing?.getAttribute("href") ?? (/^https?:\/\//.test(guess) ? guess : "https://") });
    }
    exec(id);
  };

  const setBlockKind = (id: string) => {
    const list = closest(["UL", "OL"]);
    switch (id) {
      case "p":
        if (list) exec(list.tagName === "OL" ? "insertOrderedList" : "insertUnorderedList");
        return exec("formatBlock", "<p>");
      case "h2":
      case "h3":
        return exec("formatBlock", `<${id}>`);
      case "quote":
        return exec("formatBlock", block === "quote" ? "<p>" : "<blockquote>");
      case "pre":
        return exec("formatBlock", block === "pre" ? "<p>" : "<pre>");
      case "ul":
      case "check": {
        if (!list || list.tagName === "OL") exec("insertUnorderedList");
        const made = closest(["UL"]);
        if (made) {
          if (id === "check") made.setAttribute("data-check", "");
          else made.removeAttribute("data-check");
        }
        touched();
        return refresh();
      }
      case "ol":
        return exec("insertOrderedList");
      case "table": {
        // Таблица ставится узлами, а не вставкой разметки: та вкладывает её в абзац и ломает ширину.
        const holder = document.createElement("div");
        holder.innerHTML = TABLE_HTML;
        const table = holder.firstElementChild!;
        table.removeAttribute("data-new");
        let host: Node | null = selection()?.anchorNode ?? null;
        while (host && host.parentNode !== page.current) host = host.parentNode;
        if (host instanceof HTMLElement) {
          if ((host.textContent ?? "") === "") host.replaceWith(table);
          else host.after(table);
        } else page.current?.appendChild(table);
        if (!table.nextElementSibling) table.after(Object.assign(document.createElement("p"), { innerHTML: "<br>" }));
        // Курсор — в первую ячейку: дальше по таблице ходят клавишей Tab.
        document.getSelection()?.selectAllChildren(table.querySelector("th")!);
        document.getSelection()?.collapseToStart();
        touched();
        return refresh();
      }
      case "hr":
        return exec("insertHTML", "<hr><p><br></p>");
    }
  };

  const applyLink = (href: string) => {
    restore();
    setLinkBox(null);
    if (href.trim() === "" || href.trim() === "https://") return exec("unlink");
    const url = /^(https?:|mailto:)/i.test(href.trim()) ? href.trim() : `https://${href.trim()}`;
    if (selection()?.isCollapsed) exec("insertHTML", `<a href="${escapeHtml(url)}">${escapeHtml(url)}</a>`);
    else exec("createLink", url);
  };

  // ---------- таблица ----------

  const tableEdit = (action: "rowPlus" | "colPlus" | "rowMinus" | "colMinus") => {
    const cell = closest(["TD", "TH"]) as HTMLTableCellElement | null;
    const row = cell?.parentElement as HTMLTableRowElement | null;
    const table = closest(["TABLE"]) as HTMLTableElement | null;
    if (!cell || !row || !table) return;
    const rows = Array.from(table.rows);
    const column = cell.cellIndex;
    if (action === "rowPlus") {
      const fresh = document.createElement("tr");
      for (let i = 0; i < row.cells.length; i++) fresh.appendChild(document.createElement("td")).innerHTML = "<br>";
      const body = table.tBodies[0] ?? table.appendChild(document.createElement("tbody"));
      if (row.parentElement === body) row.after(fresh);
      else body.prepend(fresh);
    } else if (action === "colPlus") {
      for (const r of rows) {
        const fresh = document.createElement(r.cells[column]?.tagName === "TH" ? "th" : "td");
        fresh.innerHTML = "<br>";
        r.cells[column]?.after(fresh);
      }
    } else if (action === "rowMinus") {
      if (rows.length <= 1) table.remove();
      else row.remove();
    } else {
      if (row.cells.length <= 1) table.remove();
      else for (const r of rows) r.cells[column]?.remove();
    }
    touched();
    refresh();
  };

  // ---------- ИИ ----------

  const runAi = async (action: string) => {
    setAiMenu(false);
    const sel = selection();
    const picked = sel && !sel.isCollapsed ? sel.toString() : "";
    const whole = page.current?.innerText ?? "";
    const source = action === "continue" ? whole : picked;
    if (source.trim() === "") return;
    keep();
    setAiBusy(action);
    setError(null);
    try {
      const result = (await aiText(action, source)).trim();
      if (!result) return;
      restore();
      if (action === "continue") {
        document.getSelection()?.collapseToEnd();
        exec("insertHTML", textToHtml(result));
      } else {
        exec("insertHTML", result.includes("\n\n") ? textToHtml(result) : escapeHtml(result).replace(/\n/g, "<br>"));
      }
    } catch (e) {
      setError(errorText(e));
    } finally {
      setAiBusy(null);
    }
  };

  // ---------- меню по «/» ----------

  const slashItems = useMemo(() => {
    const all: (Tool & { run: () => void })[] = [
      ...BLOCKS.filter((b) => b.id !== "p").map((b) => ({ ...b, run: () => setBlockKind(b.id) })),
      { id: "ai-continue", icon: "ai", label: tk("ИИ: продолжить текст"), run: () => void runAi("continue") },
    ];
    const q = slash?.query.toLowerCase() ?? "";
    return all.filter((item) => !q || t(item.label).toLowerCase().includes(q) || item.label.toLowerCase().includes(q) || item.id.includes(q));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [slash?.query, block]);

  /** Текст от начала текущего блока до курсора. */
  const beforeCaret = (): string => {
    const sel = selection();
    if (!sel) return "";
    const host = closest(["P", "H2", "H3", "LI", "BLOCKQUOTE", "PRE", "TD", "TH"]) ?? page.current!;
    const range = sel.getRangeAt(0).cloneRange();
    range.collapse(true);
    range.setStart(host, 0);
    return range.toString();
  };

  /** Стирает `count` знаков перед курсором. */
  const eraseBack = (count: number) => {
    const sel = selection();
    if (!sel) return;
    for (let i = 0; i < count; i++) sel.modify("extend", "backward", "character");
    document.execCommand("delete");
  };

  const pickSlash = (index: number) => {
    const item = slashItems[index];
    if (!slash || !item) return setSlash(null);
    eraseBack(slash.query.length + 1);
    setSlash(null);
    item.run();
  };

  const onInput = () => {
    touched();
    if (!slash) return;
    const text = beforeCaret();
    const at = text.lastIndexOf("/");
    if (at === -1 || /\s/.test(text.slice(at + 1))) setSlash(null);
    else setSlash({ ...slash, query: text.slice(at + 1), index: 0 });
  };

  const onKeyDown = (e: React.KeyboardEvent) => {
    const mod = e.ctrlKey || e.metaKey;
    if (slash) {
      if (e.key === "ArrowDown" || e.key === "ArrowUp") {
        e.preventDefault();
        const n = slashItems.length || 1;
        return setSlash({ ...slash, index: (slash.index + (e.key === "ArrowDown" ? 1 : n - 1)) % n });
      }
      if (e.key === "Enter" || e.key === "Tab") {
        e.preventDefault();
        return pickSlash(slash.index);
      }
      if (e.key === "Escape") {
        e.stopPropagation();
        return setSlash(null);
      }
    }
    if (mod && e.key.toLowerCase() === "k") {
      e.preventDefault();
      return mark("link");
    }
    if (mod && e.key.toLowerCase() === "e") {
      e.preventDefault();
      return toggleInline("CODE");
    }
    if (e.key === "/" && !mod) {
      const text = beforeCaret();
      if (block !== "pre" && (text === "" || /\s$/.test(text))) {
        const rect = caretRect();
        if (rect) setSlash({ ...place(rect, true), query: "", index: 0 });
      }
      return;
    }
    // Сокращения: «# », «- », «> »… в начале абзаца.
    if (e.key === " " && block === "p" && !inTable) {
      const kind = SHORTCUTS[beforeCaret()];
      if (kind) {
        e.preventDefault();
        eraseBack(beforeCaret().length);
        return setBlockKind(kind);
      }
    }
    if (e.key === "Tab") {
      const cell = closest(["TD", "TH"]) as HTMLTableCellElement | null;
      if (cell) {
        // В таблице Tab ходит по ячейкам, а в последней — добавляет строку.
        e.preventDefault();
        const cells = Array.from(closest(["TABLE"])!.querySelectorAll("td, th"));
        let next = cells[cells.indexOf(cell) + (e.shiftKey ? -1 : 1)];
        if (!next && !e.shiftKey) {
          tableEdit("rowPlus");
          const again = Array.from(closest(["TABLE"])!.querySelectorAll("td, th"));
          next = again[again.indexOf(cell) + 1];
        }
        if (next) document.getSelection()?.selectAllChildren(next);
        return document.getSelection()?.collapseToStart();
      }
      if (closest(["LI"])) {
        e.preventDefault();
        return exec(e.shiftKey ? "outdent" : "indent");
      }
      if (block === "pre") {
        e.preventDefault();
        return exec("insertText", "  ");
      }
    }
    // Enter в пустой цитате или блоке кода выводит обратно в обычный абзац.
    if (e.key === "Enter" && !e.shiftKey && (block === "quote" || block === "h2" || block === "h3")) {
      const host = closest(["BLOCKQUOTE", "H2", "H3"]);
      if (host && (host.textContent ?? "") === "" && block === "quote") {
        e.preventDefault();
        return exec("formatBlock", "<p>");
      }
      if (block !== "quote") {
        // После заголовка идёт обычный абзац, а не ещё один заголовок.
        setTimeout(() => exec("formatBlock", "<p>"), 0);
      }
    }
  };

  const save = () => onSave(name.trim(), sanitizeHtml(page.current?.innerHTML ?? ""));
  const close = () => (dirty && !confirmClose ? setConfirmClose(true) : onClose());

  const button = (tool: Tool, onClick: () => void, pressed?: boolean) => (
    <button
      key={tool.id}
      type="button"
      title={tool.keys ? `${t(tool.label)} · ${tool.keys}` : t(tool.label)}
      aria-label={t(tool.label)}
      aria-pressed={pressed}
      onMouseDown={(e) => e.preventDefault()}
      onClick={onClick}
    >
      <Ico name={tool.icon} />
    </button>
  );

  const minutes = Math.max(1, Math.round(stats.words / 200));

  return (
    <div
      className="editor-veil nodrag nowheel"
      onMouseDown={(e) => e.target === e.currentTarget && close()}
      onKeyDown={(e) => {
        if (e.key === "Escape") {
          if (linkBox) setLinkBox(null);
          else if (aiMenu) setAiMenu(false);
          else close();
        }
        if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "s") {
          e.preventDefault();
          save();
        }
        e.stopPropagation();
      }}
    >
      <div ref={shell} className={`editor ed${wide ? " ed-wide" : ""}`} role="dialog" aria-label={t("Редактор текста")}>
        <div className="editor-head">
          <input value={name} placeholder={t("Название")} aria-label={t("Название")} onChange={(e) => (setName(e.target.value), setDirty(true))} />
          <button type="button" className="ed-icon" title={t("Во весь экран")} aria-pressed={wide} onClick={() => setWide((v) => !v)}>
            <Ico name="wide" />
          </button>
          <button type="button" onClick={close}>
            {confirmClose ? t("Закрыть без сохранения?") : t("Закрыть")}
          </button>
          <button type="button" className="editor-save" title="Ctrl+S" onClick={save}>
            {t("Сохранить")}
          </button>
        </div>

        <div className="editor-bar" role="toolbar" aria-label={t("Оформление")}>
          <div className="editor-group">
            {button({ id: "undo", icon: "undo", label: tk("Отменить"), keys: "Ctrl+Z" }, () => exec("undo"))}
            {button({ id: "redo", icon: "redo", label: tk("Повторить"), keys: "Ctrl+Shift+Z" }, () => exec("redo"))}
          </div>
          <i className="ed-sep" />
          <div className="editor-group">{BLOCKS.slice(0, 3).map((b) => button(b, () => setBlockKind(b.id), block === b.id))}</div>
          <i className="ed-sep" />
          <div className="editor-group">{MARKS.map((m) => button(m, () => mark(m.id), active.has(m.id)))}</div>
          <i className="ed-sep" />
          <div className="editor-group">{BLOCKS.slice(3).map((b) => button(b, () => setBlockKind(b.id), block === b.id))}</div>
          <i className="ed-sep" />
          <div className="editor-group">{ALIGN.map((a) => button(a, () => exec(a.id), active.has(a.id)))}</div>
          <i className="ed-sep" />
          <div className="editor-group editor-inks" aria-label={t("Цвет текста")}>
            {INKS.map((ink) => (
              <button key={ink} type="button" title={t("Цвет текста")} onMouseDown={(e) => e.preventDefault()} onClick={() => exec("foreColor", ink)}>
                <i style={{ background: ink === INKS[0] ? "var(--ink)" : ink }} />
              </button>
            ))}
          </div>
          <div className="editor-group">
            {button({ id: "clear", icon: "clear", label: tk("Снять оформление") }, () => (exec("removeFormat"), exec("formatBlock", "<p>")))}
          </div>
          {inTable && (
            <>
              <i className="ed-sep" />
              <div className="editor-group ed-table-tools">
                {button({ id: "rowPlus", icon: "rowPlus", label: tk("Добавить строку") }, () => tableEdit("rowPlus"))}
                {button({ id: "colPlus", icon: "colPlus", label: tk("Добавить столбец") }, () => tableEdit("colPlus"))}
                {button({ id: "rowMinus", icon: "rowMinus", label: tk("Удалить строку") }, () => tableEdit("rowMinus"))}
                {button({ id: "colMinus", icon: "colMinus", label: tk("Удалить столбец") }, () => tableEdit("colMinus"))}
              </div>
            </>
          )}
        </div>

        <div className="ed-body">
          {outline.length > 1 && (
            <nav className="ed-outline" aria-label={t("Содержание")}>
              <b>{t("Содержание")}</b>
              {outline.map((item) => (
                <button
                  key={item.index}
                  type="button"
                  className={item.level === 3 ? "sub" : undefined}
                  onClick={() => page.current?.querySelectorAll("h2, h3")[item.index]?.scrollIntoView({ behavior: "smooth", block: "start" })}
                >
                  {item.text || "—"}
                </button>
              ))}
            </nav>
          )}
          <div className="ed-scroll">
            <div
              ref={page}
              className="editor-page doc-body"
              contentEditable
              suppressContentEditableWarning
              spellCheck
              data-placeholder={t("Пишите текст. «/» — меню блоков, выделите слова — появится оформление.")}
              onInput={onInput}
              onKeyDown={onKeyDown}
              onBlur={() => setSlash(null)}
              onClick={(e) => {
                // Галочка пункта списка дел — щелчок по полю слева от текста.
                const item = (e.target as HTMLElement).closest("li");
                if (item?.parentElement?.hasAttribute("data-check") && e.clientX < item.getBoundingClientRect().left + 4) {
                  if (item.hasAttribute("data-done")) item.removeAttribute("data-done");
                  else item.setAttribute("data-done", "");
                  touched();
                }
              }}
              onPaste={(e) => {
                // Вставка проходит ту же очистку, что и текст от ИИ.
                e.preventDefault();
                const rich = e.clipboardData.getData("text/html");
                const plain = e.clipboardData.getData("text/plain");
                if (rich && block !== "pre") exec("insertHTML", sanitizeHtml(rich));
                else exec("insertText", plain);
              }}
            />
          </div>
        </div>

        <div className="ed-foot">
          <span>
            {t("слов: {n}", { n: stats.words })} · {t("знаков: {n}", { n: stats.chars })} · {t("≈ {n} мин чтения", { n: minutes })}
          </span>
          {error && <span className="ed-error">{error}</span>}
          {aiBusy && (
            <span className="ed-ai-busy">
              <span className="orb busy" aria-hidden /> {t("ИИ работает над текстом…")}
            </span>
          )}
          <span className="ed-hint">{dirty ? t("Есть несохранённые правки · Ctrl+S") : t("Сохранено")}</span>
        </div>

        {bubble && !linkBox && !slash && (
          <div className="ed-bubble" style={{ left: bubble.x, top: bubble.y }} onMouseDown={(e) => e.preventDefault()}>
            {MARKS.map((m) => button(m, () => mark(m.id), active.has(m.id)))}
            <i className="ed-sep" />
            <button type="button" className="ed-ai" aria-expanded={aiMenu} onClick={() => setAiMenu((v) => !v)} disabled={aiBusy !== null}>
              <Ico name="ai" /> {t("ИИ")}
            </button>
            {aiMenu && (
              <div className="ed-menu ed-ai-menu">
                {AI_ACTIONS.map(([id, label]) => (
                  <button key={id} type="button" onClick={() => void runAi(id)}>
                    {t(label)}
                  </button>
                ))}
              </div>
            )}
          </div>
        )}

        {slash && slashItems.length > 0 && (
          <div className="ed-menu ed-slash" style={{ left: slash.x, top: slash.y + 6 }} onMouseDown={(e) => e.preventDefault()}>
            {slashItems.map((item, i) => (
              <button key={item.id} type="button" className={i === slash.index ? "on" : undefined} onClick={() => pickSlash(i)}>
                <Ico name={item.icon} />
                <span>{t(item.label)}</span>
                {item.keys && <kbd>{item.keys.trim()}</kbd>}
              </button>
            ))}
          </div>
        )}

        {linkBox && (
          <form
            className="ed-menu ed-link"
            style={{ left: linkBox.x, top: linkBox.y + 6 }}
            onSubmit={(e) => {
              e.preventDefault();
              applyLink(linkBox.href);
            }}
          >
            <input autoFocus value={linkBox.href} placeholder="https://…" aria-label={t("Адрес ссылки")} onChange={(e) => setLinkBox({ ...linkBox, href: e.target.value })} />
            <button type="submit">{t("Готово")}</button>
            <button type="button" onClick={() => applyLink("")}>
              {t("Убрать")}
            </button>
          </form>
        )}
      </div>
    </div>
  );
}

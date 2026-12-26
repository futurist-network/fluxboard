import type { Op } from "../core";
import { tk } from "../i18n";

// Каталог того, что можно положить на полотно: группы палитры, размеры и стартовые свойства,
// готовые наборы (шаблоны) и описание полей для панели свойств.
// Подписи — ключи перевода (`tk`), переводятся при показе.

export interface CatalogItem {
  id: string;
  group: string;
  label: string;
  hint: string;
  /** Имя значка для `BlockIcon`. */
  glyph: string;
  /** Тип узла документа. */
  type: string;
  w: number;
  h: number;
  props: Record<string, unknown>;
  /** Шаблон из нескольких узлов вместо одного. */
  template?: TemplateNode[];
}

/** Узел шаблона: положение относительно родителя (или точки вставки). */
export interface TemplateNode {
  key: string;
  parent?: string;
  type: string;
  x: number;
  y: number;
  w: number;
  h: number;
  props: Record<string, unknown>;
}

const G = {
  notes: tk("Заметки и текст"),
  media: tk("Источники и медиа"),
  data: tk("Данные"),
  plan: tk("Планирование"),
  analysis: tk("Анализ и идеи"),
  flow: tk("Фигуры схем"),
  tech: tk("Технологии"),
  devices: tk("Макеты устройств"),
  structure: tk("Структура и шаблоны"),
};

export const GROUPS: string[] = Object.values(G);

const item = (
  id: string,
  group: string,
  label: string,
  hint: string,
  glyph: string,
  type: string,
  w: number,
  h: number,
  props: Record<string, unknown>,
): CatalogItem => ({ id, group, label, hint, glyph, type, w, h, props });

const block = (id: string, label: string, hint: string, shape: string, w: number, h: number, icon = "none"): CatalogItem =>
  item(`shape-${id}`, G.flow, label, hint, "shapes", "block", w, h, { title: label, text: "", icon, ...(shape === "box" ? {} : { shape }) });

const tech = (id: string, label: string, hint: string, icon: string, shape = "box"): CatalogItem =>
  item(`tech-${id}`, G.tech, label, hint, icon, "block", shape === "cylinder" ? 230 : 230, shape === "cylinder" ? 104 : 76, {
    title: label,
    text: hint,
    icon,
    ...(shape === "box" ? {} : { shape }),
  });

const stage = (key: string, title: string, x: number, w = 300, h = 420): TemplateNode => ({
  key,
  type: "stage",
  x,
  y: 0,
  w,
  h,
  props: { title },
});

const sticker = (key: string, parent: string, text: string, color: string, y: number): TemplateNode => ({
  key,
  parent,
  type: "sticker",
  x: 50,
  y,
  w: 200,
  h: 140,
  props: { text, color },
});

export const CATALOG: CatalogItem[] = [
  // ---------- заметки и текст ----------
  item("note", G.notes, tk("Заметка"), tk("заголовок и текст"), "notebookpen", "note", 280, 110, { title: tk("Заметка"), text: "" }),
  item("sticker", G.notes, tk("Стикер"), tk("цветной листок"), "stickynote", "sticker", 200, 200, { text: tk("Идея"), color: "yellow" }),
  item("doc", G.notes, tk("Текст"), tk("статья с оформлением"), "filetext", "doc", 580, 200, { title: tk("Текст"), html: "" }),
  item("label", G.notes, tk("Надпись"), tk("крупный заголовок"), "type", "label", 420, 50, { title: tk("Заголовок"), size: "m" }),
  item("quote", G.notes, tk("Цитата"), tk("слова и автор"), "quote", "callout", 320, 110, { title: tk("Автор"), text: tk("Текст цитаты"), tone: "quote" }),
  item("callout", G.notes, tk("Выноска"), tk("справка, риск, удача"), "info", "callout", 320, 90, { title: tk("Важно"), text: "", tone: "info" }),
  item("comment", G.notes, tk("Комментарий"), tk("реплика к карточке"), "messagecircle", "comment", 250, 60, { author: "", text: tk("Комментарий") }),
  item("code", G.notes, tk("Код"), tk("фрагмент с подсветкой рамкой"), "code", "code", 580, 160, { title: "example.ts", lang: "ts", code: "const answer = 42;" }),

  // ---------- источники и медиа ----------
  item("link", G.media, tk("Ссылка"), tk("сайт с описанием"), "link", "link", 280, 110, { title: tk("Ссылка"), url: "", text: "" }),
  item("image", G.media, tk("Картинка"), tk("из буфера или файла"), "image", "image", 320, 240, { title: "" }),
  item("map", G.media, tk("Карта"), tk("отметки и маршрут"), "mappin", "map", 580, 420, { title: tk("Карта"), points: [] }),

  // ---------- данные ----------
  item("table", G.data, tk("Таблица"), tk("сравнение по признакам"), "table", "table", 580, 170, {
    title: tk("Таблица"),
    columns: [tk("Признак"), tk("Вариант А"), tk("Вариант Б")],
    rows: [["", "", ""], ["", "", ""]],
  }),
  item("chart-bar", G.data, tk("Столбцы"), tk("сравнить величины"), "chartbar", "chart", 580, 250, {
    title: tk("Диаграмма"),
    chart: "bar",
    labels: ["A", "B", "C"],
    values: [3, 5, 2],
  }),
  item("chart-line", G.data, tk("Линия"), tk("изменение во времени"), "chartline", "chart", 580, 300, {
    title: tk("Динамика"),
    chart: "line",
    labels: ["1", "2", "3", "4"],
    values: [2, 4, 3, 6],
  }),
  item("chart-pie", G.data, tk("Доли"), tk("части целого"), "chartpie", "chart", 580, 290, {
    title: tk("Доли"),
    chart: "pie",
    labels: ["A", "B", "C"],
    values: [50, 30, 20],
  }),
  item("metric", G.data, tk("Показатель"), tk("число с динамикой"), "gauge", "metric", 220, 130, { title: tk("Показатель"), value: "0", delta: "", unit: "" }),
  item("param", G.data, tk("Число"), tk("параметр расчёта"), "hash", "param", 200, 80, { title: tk("Параметр"), value: 0 }),
  item("formula", G.data, tk("Формула"), tk("считает по другим числам"), "sigma", "formula", 200, 80, { title: tk("Формула") }),

  // ---------- планирование ----------
  item("task", G.plan, tk("Задача"), tk("статус, срок, исполнитель"), "squarecheck", "task", 280, 110, { title: tk("Задача"), status: "todo" }),
  item("checklist", G.plan, tk("Чек-лист"), tk("список с галочками"), "listchecks", "checklist", 280, 160, {
    title: tk("Чек-лист"),
    items: [
      { text: tk("Первый пункт"), done: false },
      { text: tk("Второй пункт"), done: false },
    ],
  }),
  item("roadmap", G.plan, tk("Дорожная карта"), tk("полосы по периодам"), "calendarrange", "roadmap", 580, 220, {
    title: tk("Дорожная карта"),
    scale: ["Q1", "Q2", "Q3", "Q4"],
    items: [
      { title: tk("Исследование"), from: 0, to: 1 },
      { title: tk("Разработка"), from: 1, to: 3 },
      { title: tk("Запуск"), from: 3, to: 4 },
    ],
  }),
  {
    ...item("kanban", G.plan, tk("Канбан"), tk("три колонки с задачами"), "kanban", "stage", 1020, 420, {}),
    // Колонка шире задачи с запасом: иначе этап тут же подрастает, и это лишний шаг в истории.
    template: [
      stage("todo", tk("К выполнению"), 0, 320),
      stage("doing", tk("В работе"), 350, 320),
      stage("done", tk("Готово"), 700, 320),
      { key: "t1", parent: "todo", type: "task", x: 16, y: 64, w: 280, h: 110, props: { title: tk("Первая задача"), status: "todo" } },
      { key: "t2", parent: "doing", type: "task", x: 16, y: 64, w: 280, h: 110, props: { title: tk("Вторая задача"), status: "doing" } },
    ],
  },
  {
    ...item("retro", G.plan, tk("Ретроспектива"), tk("хорошо, плохо, что делать"), "refreshccw", "stage", 960, 420, {}),
    template: [
      stage("good", tk("Что получилось"), 0),
      stage("bad", tk("Что мешало"), 330),
      stage("next", tk("Что сделаем"), 660),
      sticker("s1", "good", tk("Запишите удачу"), "green", 70),
      sticker("s2", "bad", tk("Запишите проблему"), "pink", 70),
      sticker("s3", "next", tk("Запишите действие"), "blue", 70),
    ],
  },

  // ---------- анализ и идеи ----------
  item("pyramid", G.analysis, tk("Пирамида"), tk("уровни и иерархия"), "pyramid", "pyramid", 580, 250, {
    title: tk("Пирамида"),
    levels: [
      { title: tk("Вершина"), text: "" },
      { title: tk("Середина"), text: "" },
      { title: tk("Основание"), text: "" },
    ],
  }),
  item("matrix", G.analysis, tk("Матрица 2×2"), tk("важность и срочность"), "grid2x2", "matrix", 580, 360, {
    title: tk("Матрица приоритетов"),
    axisX: tk("Срочность"),
    axisY: tk("Важность"),
    cells: [
      { title: tk("Важно, не срочно"), items: [] },
      { title: tk("Важно и срочно"), items: [] },
      { title: tk("Не важно, не срочно"), items: [] },
      { title: tk("Срочно, не важно"), items: [] },
    ],
  }),
  item("swot", G.analysis, "SWOT", tk("сильные, слабые, шансы, угрозы"), "grid2x2", "matrix", 580, 360, {
    title: "SWOT",
    cells: [
      { title: tk("Сильные стороны"), items: [] },
      { title: tk("Слабые стороны"), items: [] },
      { title: tk("Возможности"), items: [] },
      { title: tk("Угрозы"), items: [] },
    ],
  }),
  item("mindmap", G.analysis, tk("Интеллект-карта"), tk("тема и ветви"), "network", "mindmap", 580, 220, {
    title: tk("Тема"),
    branches: [
      { title: tk("Ветвь 1"), items: [tk("мысль"), tk("мысль")] },
      { title: tk("Ветвь 2"), items: [tk("мысль")] },
      { title: tk("Ветвь 3"), items: [tk("мысль")] },
      { title: tk("Ветвь 4"), items: [tk("мысль")] },
    ],
  }),
  item("persona", G.analysis, tk("Персона"), tk("портрет пользователя"), "usersearch", "persona", 280, 200, {
    title: tk("Имя Фамилия"),
    role: tk("Роль"),
    text: "",
    traits: [],
  }),

  // ---------- фигуры схем ----------
  block("box", tk("Блок"), tk("шаг или сервис"), "box", 230, 76),
  block("pill", tk("Начало / конец"), tk("границы процесса"), "pill", 230, 76),
  block("diamond", tk("Решение"), tk("условие, развилка"), "diamond", 210, 130),
  block("circle", tk("Событие"), tk("точка, сигнал"), "circle", 130, 130),
  block("hexagon", tk("Подготовка"), tk("настройка перед шагом"), "hexagon", 240, 76),
  block("parallelogram", tk("Ввод / вывод"), tk("данные на входе"), "parallelogram", 240, 76),
  block("cylinder", tk("Хранилище"), tk("база, диск"), "cylinder", 230, 104),
  block("document", tk("Документ"), tk("отчёт, файл"), "document", 230, 92),
  block("cloud", tk("Облако"), tk("внешняя система"), "cloud", 240, 130),
  block("triangle", tk("Треугольник"), tk("внимание, слияние"), "triangle", 170, 140),
  block("ellipse", tk("Овал"), tk("состояние"), "ellipse", 220, 110),
  block("star", tk("Звезда"), tk("главное, цель"), "star", 160, 160),

  // ---------- технологии ----------
  tech("user", tk("Пользователь"), tk("человек или клиент"), "user"),
  tech("web", tk("Сайт"), tk("веб-интерфейс"), "web"),
  tech("mobile", tk("Приложение"), tk("мобильный клиент"), "mobile"),
  tech("api", "API", tk("точка входа"), "api"),
  tech("service", tk("Сервис"), tk("бизнес-логика"), "service"),
  tech("postgres", "PostgreSQL", tk("основная база"), "postgresql", "cylinder"),
  tech("redis", "Redis", tk("кэш и сессии"), "redis"),
  tech("kafka", "Kafka", tk("журнал событий"), "kafka"),
  tech("rabbitmq", "RabbitMQ", tk("очередь задач"), "rabbitmq"),
  tech("kubernetes", "Kubernetes", tk("оркестрация"), "kubernetes"),
  tech("docker", "Docker", tk("контейнеры"), "docker"),
  tech("flux", "Flux", tk("выкладка из Git"), "flux"),
  tech("git", "GitLab", tk("код и сборка"), "gitlab"),
  tech("grafana", "Grafana", tk("мониторинг"), "grafana"),
  tech("storage", tk("Файлы"), tk("объектное хранилище"), "storage"),
  tech("ai", tk("ИИ"), tk("модель или агент"), "ai"),

  // ---------- макеты устройств ----------
  ...(
    [
      ["phone", tk("Телефон"), "smartphone", 280, 590],
      ["tablet", tk("Планшет"), "tablet", 580, 470],
      ["desktop", tk("Монитор"), "monitor", 580, 452],
      ["browser", tk("Браузер"), "appwindow", 580, 412],
      ["server", tk("Сервер"), "server", 280, 300],
    ] as [string, string, string, number, number][]
  ).map(([device, label, glyph, w, h]) =>
    item(`device-${device}`, G.devices, label, device === "server" ? tk("стойка с оборудованием") : tk("экран с наброском"), glyph, "device", w, h, {
      title: label,
      device,
      screen:
        device === "server"
          ? [{ kind: "text", text: tk("Сервер приложений") }, { kind: "text", text: tk("База данных") }, { kind: "text", text: tk("Хранилище") }]
          : [
              { kind: "header", text: tk("Приложение") },
              { kind: "image", text: "" },
              { kind: "title", text: tk("Заголовок") },
              { kind: "text", text: tk("Короткое описание экрана") },
              { kind: "button", text: tk("Действие") },
            ],
    }),
  ),

  // ---------- структура ----------
  item("stage", G.structure, tk("Этап"), tk("зона для карточек"), "frame", "stage", 628, 420, { title: tk("Новый этап") }),
];

let counter = 0;

/** Операции вставки шаблона в точку (x, y); `parent` — открытый этап, если вставляют внутрь него. */
export function templateOps(nodes: TemplateNode[], x: number, y: number, parent: string | null): Op[] {
  const stamp = `${Date.now().toString(36)}${(counter++).toString(36)}`;
  const id = (key: string) => `t${stamp}_${key}`;
  return nodes.map((n) => ({
    op: "add_node",
    id: id(n.key),
    type: n.type,
    position: n.parent ? { x: n.x, y: n.y } : { x: Math.round(x + n.x), y: Math.round(y + n.y) },
    size: { w: n.w, h: n.h },
    props: n.props,
    ...(n.parent ? { parent: id(n.parent) } : parent ? { parent } : {}),
  }));
}

// ---------- поля панели свойств ----------

export interface FieldSpec {
  key: string;
  label: string;
  kind: "text" | "area" | "select";
  options?: [string, string][];
  hint?: string;
  /** Свойство → текст поля; по умолчанию строка как есть. */
  get?: (value: unknown) => string;
  /** Текст поля → значение свойства. */
  set?: (text: string) => unknown;
}

const lines = (text: string) => text.split("\n").map((l) => l.trim()).filter(Boolean);
const list = (value: unknown): Record<string, unknown>[] => (Array.isArray(value) ? (value as Record<string, unknown>[]) : []);
const parts = (text: string) => text.split(";").map((p) => p.trim()).filter(Boolean);

/** «Заголовок: пункт; пункт» построчно ↔ [{title, items}]. */
const titled: Pick<FieldSpec, "get" | "set"> = {
  get: (value) => list(value).map((c) => `${c.title ?? ""}: ${(Array.isArray(c.items) ? c.items : []).join("; ")}`).join("\n"),
  set: (text) =>
    lines(text).map((line) => {
      const at = line.indexOf(":");
      return at === -1 ? { title: line, items: [] } : { title: line.slice(0, at).trim(), items: parts(line.slice(at + 1)) };
    }),
};

const commaList: Pick<FieldSpec, "get" | "set"> = {
  get: (value) => (Array.isArray(value) ? value.join(", ") : ""),
  set: (text) => text.split(",").map((p) => p.trim()).filter(Boolean),
};

export const FIELDS: Record<string, FieldSpec[]> = {
  sticker: [
    { key: "text", label: tk("Текст"), kind: "area" },
    {
      key: "color",
      label: tk("Цвет"),
      kind: "select",
      options: [
        ["yellow", tk("Жёлтый")],
        ["pink", tk("Розовый")],
        ["blue", tk("Голубой")],
        ["green", tk("Зелёный")],
        ["violet", tk("Сиреневый")],
        ["gray", tk("Серый")],
      ],
    },
    { key: "author", label: tk("Автор"), kind: "text" },
  ],
  task: [
    { key: "text", label: tk("Описание"), kind: "area" },
    {
      key: "status",
      label: tk("Статус"),
      kind: "select",
      options: [
        ["todo", tk("К выполнению")],
        ["doing", tk("В работе")],
        ["review", tk("На проверке")],
        ["done", tk("Готово")],
      ],
    },
    { key: "assignee", label: tk("Исполнитель"), kind: "text" },
    { key: "due", label: tk("Срок"), kind: "text" },
    { key: "priority", label: tk("Приоритет"), kind: "text" },
  ],
  checklist: [
    {
      key: "items",
      label: tk("Пункты (по строке; [x] — выполнен)"),
      kind: "area",
      get: (value) => list(value).map((it) => `${it.done ? "[x] " : ""}${it.text ?? ""}`).join("\n"),
      set: (text) =>
        lines(text).map((line) => {
          const done = /^\[[xXхХ]\]/.test(line);
          return { text: line.replace(/^\[[ xXхХ]?\]\s*/, ""), done };
        }),
    },
  ],
  code: [
    { key: "lang", label: tk("Язык"), kind: "text" },
    { key: "code", label: tk("Код"), kind: "area" },
  ],
  image: [],
  callout: [
    { key: "text", label: tk("Текст"), kind: "area" },
    {
      key: "tone",
      label: tk("Вид"),
      kind: "select",
      options: [
        ["info", tk("Справка")],
        ["success", tk("Удача")],
        ["warn", tk("Внимание")],
        ["danger", tk("Риск")],
        ["quote", tk("Цитата")],
      ],
    },
  ],
  metric: [
    { key: "value", label: tk("Значение"), kind: "text" },
    { key: "unit", label: tk("Единица"), kind: "text" },
    { key: "delta", label: tk("Изменение (+12 %, −3)"), kind: "text" },
    { key: "text", label: tk("Пояснение"), kind: "text" },
    {
      key: "progress",
      label: tk("Заполнение, % (пусто — без полосы)"),
      kind: "text",
      get: (value) => (typeof value === "number" ? String(value) : ""),
      set: (text) => (text.trim() === "" || Number.isNaN(Number(text)) ? null : Number(text)),
    },
  ],
  matrix: [
    { key: "cells", label: tk("Четыре поля — «Название: пункт; пункт»"), kind: "area", ...titled },
    { key: "axisX", label: tk("Подпись по горизонтали"), kind: "text" },
    { key: "axisY", label: tk("Подпись по вертикали"), kind: "text" },
  ],
  roadmap: [
    { key: "scale", label: tk("Периоды через запятую"), kind: "text", ...commaList },
    {
      key: "items",
      label: tk("Полосы — «Название; с; по» (номера периодов с нуля)"),
      kind: "area",
      get: (value) => list(value).map((it) => `${it.title ?? ""}; ${it.from ?? 0}; ${it.to ?? 1}`).join("\n"),
      set: (text) =>
        lines(text).map((line) => {
          const [title, from, to] = line.split(";").map((p) => p.trim());
          const a = Number(from);
          const b = Number(to);
          return { title: title ?? "", from: Number.isFinite(a) ? a : 0, to: Number.isFinite(b) ? b : (Number.isFinite(a) ? a : 0) + 1 };
        }),
    },
  ],
  mindmap: [{ key: "branches", label: tk("Ветви — «Название: мысль; мысль»"), kind: "area", ...titled }],
  persona: [
    { key: "role", label: tk("Роль"), kind: "text" },
    { key: "text", label: tk("Описание"), kind: "area" },
    { key: "traits", label: tk("Черты через запятую"), kind: "text", ...commaList },
  ],
  comment: [
    { key: "author", label: tk("Автор"), kind: "text" },
    { key: "text", label: tk("Текст"), kind: "area" },
  ],
  label: [
    { key: "text", label: tk("Подзаголовок"), kind: "text" },
    {
      key: "size",
      label: tk("Размер"),
      kind: "select",
      options: [
        ["s", tk("Малый")],
        ["m", tk("Средний")],
        ["l", tk("Крупный")],
      ],
    },
  ],
};

/** Названия видов для заголовка панели свойств. */
export const KIND_TITLES: Record<string, string> = {
  sticker: tk("Стикер"),
  task: tk("Задача"),
  checklist: tk("Чек-лист"),
  code: tk("Код"),
  image: tk("Картинка"),
  callout: tk("Выноска"),
  metric: tk("Показатель"),
  matrix: tk("Матрица"),
  roadmap: tk("Дорожная карта"),
  mindmap: tk("Интеллект-карта"),
  persona: tk("Персона"),
  comment: tk("Комментарий"),
  label: tk("Надпись"),
};

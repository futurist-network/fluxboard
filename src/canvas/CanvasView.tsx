import { useCallback, useDeferredValue, useEffect, useMemo, useRef, useState } from "react";
import {
  Controls,
  MiniMap,
  ReactFlow,
  ReactFlowProvider,
  useEdgesState,
  useNodesState,
  ViewportPortal,
  getNodesBounds,
  type OnNodesChange,
  useOnViewportChange,
  useReactFlow,
  MarkerType,
  type Connection,
  type Edge,
  type Node,
} from "@xyflow/react";
import "@xyflow/react/dist/style.css";
import "./canvas.css";
import {
  batch,
  canvasApply,
  canvasRedo,
  canvasState,
  canvasTidy,
  canvasUndo,
  errorText,
  INPUT_PORT,
  projectCreate,
  projectDelete,
  projectOpen,
  projectRename,
  VALUE_PORT,
  type AiStep,
  type CanvasState,
  type Op,
  clipboardImage,
  clipboardText,
  demoCreate,
  exportPng,
  projectExport,
  projectImport,
  imageFiles,
  isPasteKey,
  saveImageFile,
  type SavedImage,
} from "../core";
import { ChatPanel } from "../chat/ChatPanel";
import { Popover } from "../menu/Popover";
import { Settings } from "../menu/Settings";
import { Switcher } from "../menu/Switcher";
import { Inspector } from "./Inspector";
import { BlockCard, ChartCard, LinkCard, NoteCard, PyramidCard, StageFrame, TableCard } from "./Cards";
import { DeviceCard, DocCard, MapCard } from "./Rich";
import { RichEditor } from "./Editor";
import { BOARD_NODE_TYPES } from "./Blocks";
import { CATALOG, templateOps, type CatalogItem } from "./catalog";
import { Palette } from "./Palette";
import { Timeline } from "../history/Timeline";
import { Widget } from "./Widget";
import { toPng } from "html-to-image";
import { AlignBar, alignOps, cloneOps, collect, Menu, SearchBox, type AlignMode, type Box, type Copied, type MenuItem } from "./tools";
import { locale, t, useLang } from "../i18n";
import { themeColor, useLook } from "../theme";

/** Точка сетки фона, нарисованная один раз на тему: браузер только раскладывает готовую картинку. */
const gridDots = new Map<boolean, string>();
function gridDot(light: boolean): string {
  const ready = gridDots.get(light);
  if (ready) return ready;
  const tile = document.createElement("canvas");
  tile.width = tile.height = 40;
  const ctx = tile.getContext("2d");
  if (!ctx) return "none";
  ctx.fillStyle = light ? "rgb(40 34 24 / 0.2)" : "rgb(255 255 255 / 0.11)";
  ctx.beginPath();
  ctx.arc(20, 20, 2, 0, Math.PI * 2);
  ctx.fill();
  const url = `url(${tile.toDataURL()})`;
  gridDots.set(light, url);
  return url;
}

const nodeTypes = {
  widget: Widget,
  note: NoteCard,
  link: LinkCard,
  stage: StageFrame,
  block: BlockCard,
  table: TableCard,
  pyramid: PyramidCard,
  map: MapCard,
  device: DeviceCard,
  doc: DocCard,
  chart: ChartCard,
  ...BOARD_NODE_TYPES,
};

/** Вид узла React Flow по типу узла документа; всё незнакомое рисуется как число. */
const viewOf = (type: string) => (type in nodeTypes && type !== "widget" ? type : "widget");

const list = (value: unknown): unknown[] => (Array.isArray(value) ? value : []);

/** Узлы без слоя в панели слоёв. */
const NO_LAYER = "";
const MIN_ZOOM = 0.1;
const MAX_ZOOM = 2;


/** Идентификатор строки «База» в переключателе сценариев. */
const BASE = "";
/** Приставка у нарисованных зависимостей по формулам: это не связи документа. */
const REF_PREFIX = "ref:";

interface Props {
  onBench: () => void;
}

function Canvas({ onBench }: Props) {
  const lang = useLang();
  const { light } = useLook();
  const flow = useReactFlow<Node, Edge>();
  const [state, setState] = useState<CanvasState | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [scenarioId, setScenarioId] = useState<string | null>(null);
  const [nodes, setNodes, applyNodeChanges] = useNodesState<Node>([]);
  // Направляющие выравнивания в координатах полотна, пока тянут одну карточку.
  const [guides, setGuides] = useState<{ v?: { x: number; y1: number; y2: number }; h?: { y: number; x1: number; x2: number } }>({});
  // Перетаскиваемая карточка «прилипает» к краям и центрам соседей того же уровня.
  const onNodesChange = useCallback<OnNodesChange<Node>>(
    (changes) => {
      const moves = changes.getByType("position");
      const move = moves.length === 1 ? moves[0] : null;
      if (!move || !move.dragging || !move.position) {
        if (moves.some((c) => !c.dragging)) setGuides((old) => (old.v || old.h ? {} : old));
        return applyNodeChanges(changes);
      }
      const all = flow.getNodes();
      const me = all.find((n) => n.id === move.id);
      const w = me?.measured?.width ?? 0;
      const h = me?.measured?.height ?? 0;
      if (!me || !w || !h) return applyNodeChanges(changes);
      const limit = 8 / flow.getZoom();
      const origin = me.parentId ? (flow.getInternalNode(me.parentId)?.internals.positionAbsolute ?? { x: 0, y: 0 }) : { x: 0, y: 0 };
      const { x, y } = move.position;
      let bestX: { d: number; at: number; y1: number; y2: number } | null = null;
      let bestY: { d: number; at: number; x1: number; x2: number } | null = null;
      for (const other of all) {
        if (other.id === me.id || other.parentId !== me.parentId || other.hidden) continue;
        const ow = other.measured?.width;
        const oh = other.measured?.height;
        if (!ow || !oh) continue;
        const ox = other.position.x;
        const oy = other.position.y;
        // Сравниваются левый край, центр и правый край; затем верх, центр и низ.
        for (const target of [ox, ox + ow / 2, ox + ow]) {
          for (const mine of [0, w / 2, w]) {
            const d = target - (x + mine);
            if (Math.abs(d) <= limit && (!bestX || Math.abs(d) < Math.abs(bestX.d))) {
              bestX = { d, at: target, y1: Math.min(y, oy), y2: Math.max(y + h, oy + oh) };
            }
          }
        }
        for (const target of [oy, oy + oh / 2, oy + oh]) {
          for (const mine of [0, h / 2, h]) {
            const d = target - (y + mine);
            if (Math.abs(d) <= limit && (!bestY || Math.abs(d) < Math.abs(bestY.d))) {
              bestY = { d, at: target, x1: Math.min(x, ox), x2: Math.max(x + w, ox + ow) };
            }
          }
        }
      }
      if (bestX || bestY) {
        // Заменяем сдвиг на притянутый: правка «на месте» до полотна может не дойти.
        changes.remove(move);
        changes.add({ ...move, position: { x: x + (bestX?.d ?? 0), y: y + (bestY?.d ?? 0) } });
      }
      // Пока направляющих нет, состояние не трогаем: лишняя запись — лишняя перерисовка.
      setGuides((old) =>
        !bestX && !bestY && !old.v && !old.h
          ? old
          : {
              v: bestX ? { x: origin.x + bestX.at, y1: origin.y + bestX.y1, y2: origin.y + bestX.y2 } : undefined,
              h: bestY ? { y: origin.y + bestY.at, x1: origin.x + bestY.x1, x2: origin.x + bestY.x2 } : undefined,
            },
      );
      applyNodeChanges(changes);
    },
    [applyNodeChanges, flow],
  );
  const [edges, setEdges, onEdgesChange] = useEdgesState<Edge>([]);
  const pane = useRef<HTMLDivElement>(null);
  // Сетка фона — отдельный слой с готовой картинкой-точкой: камера двигает только его фон.
  // Слой с узором перерисовывался на каждом кадре, а переменные стилей на общем
  // контейнере заставляли браузер заново считать стили всех карточек.
  const grid = useRef<HTMLDivElement>(null);
  const growSeen = useRef(0);
  const growTimer = useRef(0);
  useOnViewportChange({
    onChange: ({ x, y, zoom }) => {
      // Подписи этапов при отдалении растут, чтобы оставаться читаемыми. Множитель пишется
      // прямо на подписи и только когда заметно изменился: переменная на общем контейнере
      // заставляла браузер на каждом кадре масштаба пересчитывать стили всех карточек.
      const grow = Math.round(Math.min(2.8, Math.max(1, 0.72 / zoom)) * 25) / 25;
      if (grow !== growSeen.current) {
        growSeen.current = grow;
        pane.current?.querySelectorAll<HTMLElement>(".stage-title").forEach((el) => el.style.setProperty("--grow", String(grow)));
        // Общая переменная — для подписей, которые появятся позже; обновляется, когда камера встала.
        window.clearTimeout(growTimer.current);
        growTimer.current = window.setTimeout(() => pane.current?.style.setProperty("--inv-zoom", String(grow / 0.72)), 200);
      }
      const layer = grid.current;
      if (!layer) return;
      // При сильном отдалении точки слились бы в сплошной фон — шаг сетки удваивается.
      let step = 20 * zoom;
      while (step < 12) step *= 2;
      layer.style.backgroundSize = `${step}px ${step}px`;
      layer.style.backgroundPosition = `${x % step}px ${y % step}px`;
    },
  });
  // Плавный масштаб колесом: щелчок колеса задаёт цель, камера доезжает до неё за несколько
  // кадров. Без этого каждый щелчок — скачок на ~15%, и масштаб выглядит рывками.
  useEffect(() => {
    const host = pane.current;
    if (!host) return;
    const calm = window.matchMedia("(prefers-reduced-motion: reduce)");
    let frame = 0;
    let goal = 0;
    let last = 0;
    // Точка полотна под курсором и её место в окне: она остаётся на месте, пока меняется масштаб.
    let at = { px: 0, py: 0, fx: 0, fy: 0 };
    const stop = () => {
      cancelAnimationFrame(frame);
      frame = 0;
    };
    const place = (zoom: number) => void flow.setViewport({ x: at.px - at.fx * zoom, y: at.py - at.fy * zoom, zoom });
    const tick = (now: number) => {
      const zoom = flow.getZoom();
      const left = Math.log(goal / zoom);
      if (Math.abs(left) < 0.002) {
        frame = 0;
        place(goal);
        return;
      }
      const k = 1 - Math.exp(-Math.min(now - last, 50) / 55);
      last = now;
      place(zoom * Math.exp(left * k));
      frame = requestAnimationFrame(tick);
    };
    const onWheel = (e: WheelEvent) => {
      const target = e.target as Element | null;
      const root = target?.closest?.(".react-flow");
      if (!root || target?.closest(".nowheel, .react-flow__panel")) return;
      e.preventDefault();
      const view = flow.getViewport();
      const box = root.getBoundingClientRect();
      const px = e.clientX - box.left;
      const py = e.clientY - box.top;
      at = { px, py, fx: (px - view.x) / view.zoom, fy: (py - view.y) / view.zoom };
      const delta = -e.deltaY * (e.deltaMode === 1 ? 0.05 : e.deltaMode ? 1 : 0.002) * (e.ctrlKey ? 10 : 1);
      goal = Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, (frame ? goal : view.zoom) * 2 ** delta));
      if (calm.matches) {
        place(goal);
      } else if (!frame) {
        last = performance.now();
        frame = requestAnimationFrame(tick);
      }
    };
    host.addEventListener("wheel", onWheel, { passive: false });
    // Начали тянуть полотно или карточку — масштаб не доезжает, иначе он спорил бы с рукой.
    host.addEventListener("pointerdown", stop, true);
    return () => {
      stop();
      host.removeEventListener("wheel", onWheel);
      host.removeEventListener("pointerdown", stop, true);
    };
  }, [flow]);
  // Слои, скрытые с полотна (как слои на карте). Это только вид: документ не меняется.
  const [hiddenLayers, setHiddenLayers] = useState<Set<string>>(new Set());
  // Узлы и сценарии, бывшие до команды: то, что появилось после неё, выделяем.
  const selectNewNodes = useRef<Set<string> | null>(null);
  const selectNewScenario = useRef<Set<string> | null>(null);

  /** Выполняет команду ядра; ядро отвечает полным состоянием либо текстом ошибки. */
  // Идёт отмена или повтор: автоподгонка этапов в это время молчит, иначе она тут же
  // заново применяла бы отменённый шаг и отмена застревала бы на месте.
  const rewinding = useRef(false);
  const run = useCallback(async (command: Promise<CanvasState>, rewind = false) => {
    rewinding.current = rewind;
    try {
      const next = await command;
      setState(next);
      setError(null);
      return next;
    } catch (e) {
      selectNewNodes.current = null;
      selectNewScenario.current = null;
      setError(errorText(e));
      return null;
    }
  }, []);

  const apply = useCallback((op: Op) => run(canvasApply(op)), [run]);

  useEffect(() => {
    void run(canvasState());
  }, [run]);

  const doc = state?.document;
  const projectId = state?.project;

  // Другой проект — другое полотно: показываем его целиком.
  useEffect(() => {
    if (projectId === undefined) return;
    const timer = setTimeout(() => fit(200), 60);
    return () => clearTimeout(timer);
  }, [flow, projectId]);
  const scenario = (scenarioId !== null && doc?.scenarios[scenarioId]) || null;

  // Сценарий удалили или сменили проект — возвращаемся к базе.
  useEffect(() => {
    if (scenarioId !== null && doc && !doc.scenarios[scenarioId]) setScenarioId(null);
  }, [doc, scenarioId]);

  // Только что созданный сценарий сразу становится выбранным.
  useEffect(() => {
    const before = selectNewScenario.current;
    if (!before || !doc) return;
    selectNewScenario.current = null;
    const created = Object.keys(doc.scenarios).find((id) => !before.has(id));
    if (created) setScenarioId(created);
  }, [doc]);

  // Ассистент по умолчанию — одно поле внизу; переписку целиком открывают кнопкой.
  const [chatOpen, setChatOpenState] = useState(() => localStorage.getItem("fluxboard.chat") === "open");
  const setChatOpen = (open: boolean) => {
    localStorage.setItem("fluxboard.chat", open ? "open" : "dock");
    setChatOpenState(open);
  };
  const chatOpenRef = useRef(chatOpen);
  chatOpenRef.current = chatOpen;
  /** Поля камеры: карточки не уезжают под шапку и чат. */
  const fit = useCallback(
    (duration: number) =>
      void flow.fitView({
        maxZoom: 1,
        duration,
        padding: chatOpenRef.current
          ? { top: "84px", bottom: "56px", right: "32px", left: "392px" }
          : { top: "84px", bottom: "150px", right: "32px", left: "32px" },
      }),
    [flow],
  );
  // Чем ИИ занят сейчас — для плашки над полотном.
  const [activity, setActivity] = useState<AiStep | null>(null);
  // Узлы, которых не было до ответа ИИ: они появляются с анимацией.
  const appearing = useRef<Set<string> | null>(null);
  const [spaceHeld, setSpaceHeld] = useState(false);

  // Пробел превращает курсор в «руку»: полотно тянется как камера.
  useEffect(() => {
    const typing = (e: KeyboardEvent) => e.target instanceof HTMLElement && !!e.target.closest("input, textarea");
    const down = (e: KeyboardEvent) => {
      if (e.code !== "Space" || typing(e)) return;
      e.preventDefault();
      setSpaceHeld(true);
    };
    const up = (e: KeyboardEvent) => e.code === "Space" && setSpaceHeld(false);
    const blur = () => setSpaceHeld(false);
    window.addEventListener("keydown", down);
    window.addEventListener("keyup", up);
    window.addEventListener("blur", blur);
    return () => {
      window.removeEventListener("keydown", down);
      window.removeEventListener("keyup", up);
      window.removeEventListener("blur", blur);
    };
  }, []);

  // Путь «провала»: этапы, внутрь которых вошли двойным щелчком (последний — открытый сейчас).
  const [path, setPath] = useState<string[]>([]);
  const focusId = path.length > 0 ? path[path.length - 1] : null;

  // Этап удалили, отменили или сменили проект — выходим до ближайшего существующего уровня.
  useEffect(() => {
    if (!doc) return;
    const alive = path.findIndex((id) => doc.nodes[id]?.type !== "stage");
    if (alive !== -1) setPath(path.slice(0, alive));
  }, [doc, path]);

  // Камера подстраивается под уровень, в который вошли или из которого вышли.
  useEffect(() => {
    const timer = setTimeout(() => fit(250), 80);
    return () => clearTimeout(timer);
  }, [flow, focusId]);

  const [historyOpen, setHistoryOpen] = useState(false);
  // Карточка текста, открытая в редакторе.
  const [editing, setEditing] = useState<string | null>(null);
  const editRef = useRef<(id: string) => void>((id) => setEditing(id));
  // Правка свойства прямо с карточки (галочка задачи, пункт чек-листа).
  const patchRef = useRef<(id: string, key: string, value: unknown) => void>(() => {});
  patchRef.current = (id, key, value) => void apply({ op: "set_prop", id, key, value });
  const resizeRef = useRef<(id: string, w: number, h: number) => void>(() => {});
  resizeRef.current = (id, w, h) => void apply({ op: "resize_node", id, size: { w, h } });

  // Документ ядра → узлы и связи React Flow. Выделение и размеры узлов сохраняются.
  useEffect(() => {
    if (!state) return;
    const { document, values, refs } = state;
    const scoped = scenario ? (values.scenarios[scenario.id] ?? {}) : values.base;
    const fresh = selectNewNodes.current;
    selectNewNodes.current = null;
    const before = appearing.current;
    appearing.current = null;
    let order = 0;
    const hidden = (id: string): boolean => {
      const n = document.nodes[id];
      if (!n) return false;
      if (n.type !== "stage" && hiddenLayers.has(n.layer ?? NO_LAYER)) return true;
      return n.parent ? hidden(n.parent) : false;
    };
    setNodes((prev) => {
      const old = new Map(prev.map((n) => [n.id, n]));
      const depth = (id: string): number => {
        const parent = document.nodes[id]?.parent;
        return parent && document.nodes[parent] ? depth(parent) + 1 : 0;
      };
      const inside = (id: string): boolean => {
        const parent = document.nodes[id]?.parent;
        return parent === focusId || (!!parent && !!document.nodes[parent] && inside(parent));
      };
      // Внутри этапа видно только его содержимое. React Flow требует, чтобы родитель
      // шёл в списке раньше вложенных узлов, — отсюда порядок по глубине.
      const ordered = Object.values(document.nodes)
        .filter((n) => focusId === null || inside(n.id))
        .sort((a, b) => depth(a.id) - depth(b.id));
      return ordered.map((n): Node => {
        const view = viewOf(n.type);
        const text = (key: string) => (typeof n.props[key] === "string" ? (n.props[key] as string) : "");
        const isNew = before !== null && !before.has(n.id);
        const common = {
          ...old.get(n.id),
          id: n.id,
          type: view,
          className: isNew ? "appear" : old.get(n.id)?.className,
          // Задержка лесенкой: карточки проявляются одна за другой.
          position: { x: n.position.x, y: n.position.y },
          parentId: n.parent && n.parent !== focusId && document.nodes[n.parent] ? n.parent : undefined,
          hidden: hidden(n.id),
          selected: fresh ? !fresh.has(n.id) : (old.get(n.id)?.selected ?? false),
        };
        if (view === "widget") {
          return {
            ...common,
            style: { width: Math.max(n.size.w, 200) },
            data: {
              title: text("title"),
              unit: text("unit"),
              value: scoped[n.id]?.[VALUE_PORT],
              base: scenario ? values.base[n.id]?.[VALUE_PORT] : undefined,
              formula: n.formulas[VALUE_PORT],
              overridden: scenario?.overrides[n.id]?.[VALUE_PORT] !== undefined,
            },
          };
        }
        if (isNew) order += 1;
        const delay = isNew ? { animationDelay: `${Math.min(order, 40) * 45}ms` } : {};
        return {
          ...common,
          zIndex: view === "stage" ? -1 : undefined,
          style:
            ["stage", "block", "device", "sticker", "image"].includes(view)
              ? { width: n.size.w, height: n.size.h, ...delay }
              : { width: n.size.w, minHeight: n.size.h, ...delay },
          data: {
            title: text("title"),
            text: text("text"),
            url: text("url"),
            image: text("image"),
            layer: n.layer ?? "",
            icon: text("icon"),
            shape: text("shape"),
            columns: list(n.props.columns).map(String),
            rows: list(n.props.rows).map((row) => list(row).map(String)),
            chart: text("chart"),
            labels: list(n.props.labels).map(String),
            values: list(n.props.values).map(Number).map((v) => (Number.isFinite(v) ? v : 0)),
            unit: text("unit"),
            levels: list(n.props.levels).map((level) => {
              const l = (level ?? {}) as Record<string, unknown>;
              return { title: String(l.title ?? ""), text: String(l.text ?? "") };
            }),
            points: list(n.props.points).map((point) => {
              const p = (point ?? {}) as Record<string, unknown>;
              return { title: String(p.title ?? ""), text: String(p.text ?? ""), lat: Number(p.lat), lon: Number(p.lon) };
            }).filter((p) => Number.isFinite(p.lat) && Number.isFinite(p.lon)),
            route: n.props.route === true,
            device: text("device"),
            screen: list(n.props.screen).map((item) => {
              const it = (item ?? {}) as Record<string, unknown>;
              return { kind: String(it.kind ?? "text"), text: String(it.text ?? "") };
            }),
            html: text("html"),
            onEdit: editRef.current,
            props: n.props,
            onPatch: patchRef.current,
            onResize: resizeRef.current,
          },
        };
      });
    });
    setEdges((prev) => {
      const old = new Map(prev.map((e) => [e.id, e]));
      const shown = (id: string): boolean => {
        if (focusId === null) return true;
        const parent = document.nodes[id]?.parent;
        return !!parent && (parent === focusId || shown(parent));
      };
      const real: Edge[] = Object.values(document.edges)
        .filter((e) => shown(e.from.node) && shown(e.to.node))
        .map((e) => {
          // Подпись стрелки хранится у узла-источника: «куда → текст».
          const labels = document.nodes[e.from.node]?.props.arrow_labels as Record<string, unknown> | undefined;
          const label = typeof labels?.[e.to.node] === "string" ? (labels[e.to.node] as string) : undefined;
          return {
            ...old.get(e.id),
            id: e.id,
            source: e.from.node,
            target: e.to.node,
            label,
            labelShowBg: true,
            labelBgPadding: [7, 4] as [number, number],
            labelBgBorderRadius: 6,
            markerEnd: { type: MarkerType.ArrowClosed, width: 18, height: 18 },
          };
        });
      const linked = new Set(real.map((e) => `${e.source}>${e.target}`));
      const derived: Edge[] = refs
        .filter((r) => r.from !== r.to && !linked.has(`${r.from}>${r.to}`) && shown(r.from) && shown(r.to))
        .map((r) => ({
          id: `${REF_PREFIX}${r.from}>${r.to}`,
          source: r.from,
          target: r.to,
          className: "ref-edge",
          selectable: false,
          deletable: false,
          focusable: false,
        }));
      return [...real, ...derived];
    });
  }, [state, scenario, hiddenLayers, focusId, setNodes, setEdges]);

  /** Кладёт на полотно блок из каталога (или целый шаблон) в свободное место у центра экрана. */
  const addItem = useCallback(
    (item: CatalogItem, image?: string) => {
      if (!doc) return;
      const rect = pane.current?.getBoundingClientRect();
      const center = rect
        ? flow.screenToFlowPosition({ x: rect.left + rect.width / 2, y: rect.top + rect.height / 2 })
        : { x: 0, y: 0 };
      const size = { w: item.w, h: item.h };
      // Ищем свободное место среди узлов того же уровня: вниз от центра экрана, затем правее.
      const taken = Object.values(doc.nodes).filter((n) => (n.parent ?? null) === focusId);
      const free = (x: number, y: number) =>
        taken.every(
          (n) =>
            x + size.w + 20 <= n.position.x ||
            n.position.x + Math.max(n.size.w, 220) + 20 <= x ||
            y + size.h + 20 <= n.position.y ||
            n.position.y + Math.max(n.size.h, 90) + 20 <= y,
        );
      const startX = Math.round(center.x - size.w / 2);
      const startY = Math.round(center.y - size.h / 2);
      let x = startX;
      let y = startY;
      search: for (let column = 0; column < 30; column++) {
        for (let row = 0; row < 3; row++) {
          x = startX + column * (size.w + 40);
          y = startY + row * (size.h + 40);
          if (free(x, y)) break search;
        }
      }
      // Свободное место нашлось за краем окна — подводим вид, иначе новая карточка появится «в никуда».
      if (rect) {
        const zoom = flow.getZoom();
        const from = flow.screenToFlowPosition({ x: rect.left, y: rect.top });
        const to = flow.screenToFlowPosition({ x: rect.right, y: rect.bottom });
        const fits = size.w > to.x - from.x || size.h > to.y - from.y;
        // Справа место займёт панель свойств новой карточки, внизу — поле чата.
        const seen = x >= from.x && y >= from.y && x + size.w <= to.x - 310 / zoom && y + size.h <= to.y - 90 / zoom;
        if (!seen && !(fits && x === startX && y === startY)) void flow.setCenter(x + size.w / 2, y + size.h / 2, { zoom, duration: 300 });
      }
      // Стартовые подписи в каталоге — ключи перевода: переводим их на язык интерфейса.
      const localize = (value: unknown): unknown =>
        typeof value === "string"
          ? t(value)
          : Array.isArray(value)
            ? value.map(localize)
            : value && typeof value === "object"
              ? Object.fromEntries(Object.entries(value).map(([k, v]) => [k, localize(v)]))
              : value;
      selectNewNodes.current = new Set(Object.keys(doc.nodes));
      if (item.template) {
        void apply(batch(templateOps(item.template.map((n) => ({ ...n, props: localize(n.props) as Record<string, unknown> })), x, y, focusId)));
        return;
      }
      void apply({
        op: "add_node",
        type: item.type,
        position: { x, y },
        size,
        props: { ...(localize(item.props) as Record<string, unknown>), ...(image ? { image } : {}) },
        ...(focusId ? { parent: focusId } : {}),
        ...(item.type === "formula" ? { formulas: { [VALUE_PORT]: "0" } } : {}),
      });
    },
    [apply, doc, flow, focusId],
  );
  const addNode = (id: string) => {
    const item = CATALOG.find((entry) => entry.id === id);
    if (item) addItem(item);
  };

  /** Кладёт на полотно уже сохранённую картинку. */
  const addSaved = useCallback(
    (saved: SavedImage) => {
      const base = CATALOG.find((entry) => entry.id === "image");
      if (!base) return;
      const w = 360;
      addItem({ ...base, w, h: Math.round(Math.min(520, Math.max(120, (w * saved.h) / saved.w))) }, saved.name);
    },
    [addItem],
  );
  // Картинка из буфера обмена или перетащенный файл становится карточкой.
  const addImage = useCallback(
    async (file: File) => {
      addSaved(await saveImageFile(file));
    },
    [addSaved],
  );
  /** Несколько картинок подряд: по одной, чтобы каждая нашла своё свободное место. */
  const addImages = useCallback(
    async (files: File[]) => {
      for (const file of files) await addImage(file);
    },
    [addImage],
  );
  useEffect(() => {
    // Ctrl+V вне полей ввода кладёт картинку на полотно; в поле чата её забирает сам чат.
    // Картинку читаем из буфера системы сами: встроенный браузер не всегда отдаёт её странице.
    const inField = (target: EventTarget | null) =>
      target instanceof HTMLElement && !!target.closest("input, textarea, [contenteditable]");
    let pastedAt = 0;
    const onKey = (e: KeyboardEvent) => {
      if (!isPasteKey(e) || inField(e.target)) return;
      pastedAt = Date.now();
      void clipboardImage().then(
        (saved) => (saved ? addSaved(saved) : pasteCardsRef.current()),
        (err) => setError(errorText(err)),
      );
    };
    const onPaste = (e: ClipboardEvent) => {
      if (inField(e.target)) return;
      const files = imageFiles(e.clipboardData);
      if (files.length === 0) return;
      e.preventDefault();
      if (Date.now() - pastedAt > 800) void addImages(files).catch((err) => setError(errorText(err)));
    };
    window.addEventListener("keydown", onKey);
    window.addEventListener("paste", onPaste);
    return () => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("paste", onPaste);
    };
  }, [addImages, addSaved]);

  // ---------- копирование карточек ----------
  const copied = useRef<Copied | null>(null);
  const selectedNow = useCallback(() => flow.getNodes().filter((n) => n.selected && !n.hidden).map((n) => n.id), [flow]);
  // Копирование идёт через событие `copy`: только в нём буфер системы надёжно принимает наш текст.
  // В буфер кладём названия карточек — по ним при вставке видно, что там всё ещё они,
  // а не то, что пользователь скопировал позже в другом месте.
  const copyAsked = useRef<string[] | null>(null);
  const copyCards = useCallback((ids: string[]) => {
    copyAsked.current = ids;
    document.execCommand("copy");
    copyAsked.current = null;
  }, []);
  useEffect(() => {
    const onCopy = (e: ClipboardEvent) => {
      const asked = copyAsked.current;
      if (!asked) {
        if (e.target instanceof HTMLElement && e.target.closest("input, textarea, [contenteditable]")) return;
        if (window.getSelection()?.toString()) return;
      }
      const ids = asked ?? selectedNow();
      if (!doc || ids.length === 0) return;
      const set = collect(doc, ids);
      if (set.nodes.length === 0) return;
      const marker = set.nodes
        .map((n) => (typeof n.props.title === "string" && n.props.title) || (typeof n.props.text === "string" && n.props.text) || n.type)
        .join("\n");
      e.clipboardData?.setData("text/plain", marker);
      e.preventDefault();
      copied.current = { ...set, marker, pastes: 0 };
    };
    window.addEventListener("copy", onCopy);
    return () => window.removeEventListener("copy", onCopy);
  }, [doc, selectedNow]);
  const placeCopies = useCallback(
    (set: Pick<Copied, "nodes" | "edges">, shift: number, keepParent: boolean) => {
      if (!doc || set.nodes.length === 0) return;
      const { ops } = cloneOps(doc, set, shift, focusId, keepParent);
      selectNewNodes.current = new Set(Object.keys(doc.nodes));
      void apply(batch(ops));
    },
    [apply, doc, focusId],
  );
  const duplicateCards = useCallback(
    (ids: string[]) => {
      if (doc && ids.length > 0) placeCopies(collect(doc, ids), 30, true);
    },
    [doc, placeCopies],
  );
  const pasteCards = useCallback(async () => {
    const clip = copied.current;
    if (!clip || !doc) return;
    // В буфере системы уже другой текст — значит, карточки там больше не лежат.
    const now = (await clipboardText().catch(() => "")).replace(/\r/g, "").trim();
    if (clip.marker !== null && now !== "" && now !== clip.marker.trim()) return;
    clip.pastes += 1;
    // На своём уровне копия ложится рядом с оригиналом; на другом — в открытый этап.
    const sameLevel = clip.nodes.every((n) => !n.parent || clip.nodes.some((p) => p.id === n.parent) || (!!doc.nodes[n.parent] && (focusId === null || n.parent === focusId)));
    placeCopies(clip, 30 * clip.pastes, sameLevel);
  }, [doc, focusId, placeCopies]);
  const pasteCardsRef = useRef<() => void>(() => {});
  pasteCardsRef.current = () => void pasteCards();

  // ---------- выравнивание ----------
  const align = useCallback(
    (mode: AlignMode) => {
      if (!doc) return;
      const picked = flow.getNodes().filter((n) => n.selected && doc.nodes[n.id]);
      const parent = doc.nodes[picked[0]?.id]?.parent ?? null;
      const boxes: Box[] = picked
        .filter((n) => (doc.nodes[n.id].parent ?? null) === parent)
        .map((n) => ({
          id: n.id,
          x: doc.nodes[n.id].position.x,
          y: doc.nodes[n.id].position.y,
          w: n.measured?.width ?? doc.nodes[n.id].size.w,
          h: n.measured?.height ?? doc.nodes[n.id].size.h,
        }));
      const ops = alignOps(boxes, mode);
      if (ops.length > 0) void apply(batch(ops));
    },
    [apply, doc, flow],
  );

  // ---------- поиск ----------
  const [searching, setSearching] = useState(false);
  const goTo = useCallback(
    (id: string) => {
      setPath([]);
      setTimeout(() => {
        setNodes((all) => all.map((n) => (n.selected === (n.id === id) ? n : { ...n, selected: n.id === id })));
        void flow.fitView({ nodes: [{ id }], maxZoom: 1, duration: 350, padding: 0.8 });
      }, 120);
    },
    [flow, setNodes],
  );

  // ---------- снимок полотна ----------
  const [exporting, setExporting] = useState(false);
  const exportImage = useCallback(async () => {
    const shown = flow.getNodes().filter((n) => !n.hidden);
    const layer = pane.current?.querySelector<HTMLElement>(".react-flow__viewport");
    if (!layer || shown.length === 0) return;
    setExporting(true);
    try {
      const bounds = getNodesBounds(shown);
      const pad = 48;
      // Крупная доска снимается в уменьшении, чтобы картинка не вышла за пределы возможного.
      const scale = Math.min(2, 7000 / Math.max(bounds.width + pad * 2, bounds.height + pad * 2));
      const width = Math.ceil((bounds.width + pad * 2) * scale);
      const height = Math.ceil((bounds.height + pad * 2) * scale);
      const options = {
        backgroundColor: themeColor("--bg"),
        width,
        height,
        pixelRatio: 1,
        skipFonts: true,
        // Плитки карты приходят с чужого сервера: с ними снимок сохранить нельзя.
        filter: (el: HTMLElement) => !el.classList?.contains("leaflet-tile-pane") && !el.classList?.contains("react-flow__handle"),
        style: {
          width: `${width}px`,
          height: `${height}px`,
          transform: `translate(${(pad - bounds.x) * scale}px, ${(pad - bounds.y) * scale}px) scale(${scale})`,
        },
      };
      // Первый проход прогревает картинки: без него часть из них выходит пустой.
      await toPng(layer, options).catch(() => "");
      const url = await toPng(layer, options);
      const title = state?.projects.find((p) => p.id === state.project)?.title ?? "canvas";
      await exportPng(url.slice(url.indexOf(",") + 1), title);
    } catch (e) {
      setError(t("Не удалось сохранить снимок полотна: {error}", { error: errorText(e) }));
    } finally {
      setExporting(false);
    }
  }, [flow, state]);

  // ---------- меню и подпись стрелки ----------
  const [menu, setMenu] = useState<{ x: number; y: number; items: (MenuItem | null)[] } | null>(null);
  const closeMenu = useCallback(() => setMenu(null), []);
  const [arrowLabel, setArrowLabel] = useState<{ edge: string; x: number; y: number; value: string } | null>(null);
  const saveArrowLabel = (edgeId: string, value: string) => {
    const e = doc?.edges[edgeId];
    const from = e && doc?.nodes[e.from.node];
    if (!e || !from) return;
    const labels = { ...((from.props.arrow_labels as Record<string, string> | undefined) ?? {}) };
    if (value.trim()) labels[e.to.node] = value.trim();
    else delete labels[e.to.node];
    void apply({ op: "set_prop", id: from.id, key: "arrow_labels", value: Object.keys(labels).length > 0 ? labels : null });
  };

  const removeNodes = useCallback(
    (ids: string[], edgeIds: string[] = []) => {
      if (!doc) return;
      // Вместе с этапом уходят его карточки: ядро не удаляет узел, пока в нём что-то лежит.
      const children = Object.values(doc.nodes)
        .filter((n) => n.parent !== null && ids.includes(n.parent) && !ids.includes(n.id))
        .map((n) => n.id);
      ids = [...children, ...ids].sort(
        (a, b) => Number(doc.nodes[a]?.type === "stage") - Number(doc.nodes[b]?.type === "stage"),
      );
      const gone = new Set(ids);
      // Связи удаляемых узлов ядро уберёт само вместе с узлами.
      const loose = edgeIds.filter((id) => {
        const e = doc.edges[id];
        return e && !gone.has(e.from.node) && !gone.has(e.to.node);
      });
      const ops: Op[] = [
        ...loose.map((id) => ({ op: "remove_edge", id })),
        ...ids.filter((id) => doc.nodes[id]).map((id) => ({ op: "remove_node", id })),
      ];
      if (ops.length > 0) void apply(ops.length === 1 ? ops[0] : batch(ops));
    },
    [apply, doc],
  );

  /** Размеры карточек, как они нарисованы: раскладка считает по ним, а не по записанным. */
  const measuredSizes = useCallback(() => {
    const sizes: Record<string, [number, number]> = {};
    for (const n of flow.getNodes()) {
      if (n.type !== "stage" && !n.hidden && n.measured?.width && n.measured?.height) {
        sizes[n.id] = [Math.round(n.measured.width), Math.round(n.measured.height)];
      }
    }
    return sizes;
  }, [flow]);

  // Карточка выросла (ИИ дописал таблицу, текст стал длиннее) и вылезла за рамку этапа —
  // этап подрастает вслед за ней. Только в большую сторону, чтобы не спорить с ручным размером.
  useEffect(() => {
    if (!doc || rewinding.current) return;
    const timer = setTimeout(() => {
      if (rewinding.current) return;
      const ops: Op[] = [];
      for (const stage of Object.values(doc.nodes)) {
        if (stage.type !== "stage") continue;
        let bottom = 0;
        let right = 0;
        for (const child of flow.getNodes()) {
          if (child.parentId !== stage.id || child.hidden || !child.measured?.height) continue;
          bottom = Math.max(bottom, child.position.y + child.measured.height);
          right = Math.max(right, child.position.x + (child.measured.width ?? 0));
        }
        const h = Math.max(stage.size.h, Math.ceil(bottom + 24));
        const w = Math.max(stage.size.w, Math.ceil(right + 24));
        if (h > stage.size.h + 2 || w > stage.size.w + 2) ops.push({ op: "resize_node", id: stage.id, size: { w, h } });
      }
      // Не отдельный шаг для человека: «Отменить» уберёт его вместе с действием, которое его вызвало.
      if (ops.length > 0) void run(canvasApply(ops.length === 1 ? ops[0] : batch(ops), "auto"));
    }, 700);
    return () => clearTimeout(timer);
    // `focusId`: карточку добавили внутри этапа — рамка подгоняется, когда из него вышли.
  }, [run, doc, flow, focusId]);

  const onNodeDragStop = useCallback(
    (_: unknown, __: Node, dragged: Node[]) => {
      if (!doc) return;
      const ops: Op[] = [];
      for (const n of dragged) {
        const at = doc.nodes[n.id];
        if (!at) continue;
        let x = Math.round(n.position.x);
        let y = Math.round(n.position.y);
        // Одну карточку можно переложить: отпустили над этапом — она ложится в него,
        // вытащили за рамку — выходит на уровень выше.
        if (dragged.length === 1 && at.type !== "stage") {
          const self = flow.getInternalNode(n.id);
          const abs = self?.internals.positionAbsolute ?? n.position;
          const cx = abs.x + (self?.measured.width ?? at.size.w) / 2;
          const cy = abs.y + (self?.measured.height ?? at.size.h) / 2;
          let target: string | null = focusId;
          let origin = { x: 0, y: 0 };
          let best = -1;
          for (const stage of flow.getNodes()) {
            if (stage.type !== "stage" || stage.hidden) continue;
            const inner = flow.getInternalNode(stage.id);
            const p = inner?.internals.positionAbsolute;
            const w = inner?.measured.width ?? 0;
            const h = inner?.measured.height ?? 0;
            const z = inner?.internals.z ?? 0;
            if (p && cx >= p.x && cx <= p.x + w && cy >= p.y && cy <= p.y + h && z > best) {
              best = z;
              target = stage.id;
              origin = p;
            }
          }
          if (target !== (at.parent ?? null)) {
            x = Math.round(abs.x - origin.x);
            y = Math.round(abs.y - origin.y);
            ops.push({ op: "set_parent", id: n.id, parent: target });
          }
        }
        if (at.position.x !== x || at.position.y !== y || ops.length > 0) {
          ops.push({ op: "move_node", id: n.id, position: { x, y } });
        }
      }
      if (ops.length > 0) void apply(ops.length === 1 ? ops[0] : batch(ops));
    },
    [apply, doc, flow, focusId],
  );

  /** Собирает выделенные карточки в новый этап вокруг них. */
  const groupSelected = useCallback(() => {
    if (!doc) return;
    const picked = flow.getNodes().filter((n) => n.selected && doc.nodes[n.id]);
    const parent = doc.nodes[picked[0]?.id]?.parent ?? null;
    // Группируются узлы одного уровня: вложенные в выделенные этапы уедут вместе с ними.
    const members = picked.filter((n) => (doc.nodes[n.id].parent ?? null) === parent);
    if (members.length < 2) return;
    const box = members.map((n) => {
      const at = doc.nodes[n.id];
      return {
        id: n.id,
        x: at.position.x,
        y: at.position.y,
        w: n.measured?.width ?? at.size.w,
        h: n.measured?.height ?? at.size.h,
      };
    });
    const left = Math.min(...box.map((b) => b.x)) - 24;
    const top = Math.min(...box.map((b) => b.y)) - 64;
    const right = Math.max(...box.map((b) => b.x + b.w)) + 24;
    const bottom = Math.max(...box.map((b) => b.y + b.h)) + 24;
    const id = `g${Date.now().toString(36)}`;
    selectNewNodes.current = new Set(Object.keys(doc.nodes));
    void apply(
      batch([
        {
          op: "add_node",
          id,
          type: "stage",
          position: { x: Math.round(left), y: Math.round(top) },
          size: { w: Math.round(right - left), h: Math.round(bottom - top) },
          props: { title: t("Группа") },
          ...(parent ? { parent } : {}),
        },
        ...box.flatMap((b) => [
          { op: "set_parent", id: b.id, parent: id },
          { op: "move_node", id: b.id, position: { x: Math.round(b.x - left), y: Math.round(b.y - top) } },
        ]),
      ]),
    );
  }, [apply, doc, flow]);

  /** Убирает рамку этапа, оставляя его содержимое на том же месте уровнем выше. */
  const ungroup = useCallback(
    (id: string) => {
      const stage = doc?.nodes[id];
      if (!doc || !stage) return;
      const children = Object.values(doc.nodes).filter((n) => n.parent === id);
      void apply(
        batch([
          ...children.flatMap((n) => [
            { op: "set_parent", id: n.id, parent: stage.parent },
            {
              op: "move_node",
              id: n.id,
              position: { x: n.position.x + stage.position.x, y: n.position.y + stage.position.y },
            },
          ]),
          { op: "remove_node", id },
        ]),
      );
    },
    [apply, doc],
  );

  const onConnect = useCallback(
    (c: Connection) => {
      void apply({
        op: "add_edge",
        from: { node: c.source, port: VALUE_PORT },
        to: { node: c.target, port: INPUT_PORT },
      });
    },
    [apply],
  );

  // Отмена и повтор с клавиатуры; в полях ввода работает их собственная отмена.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.target instanceof HTMLElement && e.target.closest("input, textarea, [contenteditable]")) return;
      if (e.key === "Escape") setPath((p) => p.slice(0, -1));
      if (!(e.ctrlKey || e.metaKey)) return;
      const key = e.key.toLowerCase();
      if (key === "z" || key === "я") {
        e.preventDefault();
        void run(e.shiftKey ? canvasRedo() : canvasUndo(), true);
      } else if (key === "y" || key === "н") {
        e.preventDefault();
        void run(canvasRedo(), true);
      } else if (e.code === "KeyD" && selectedNow().length > 0) {
        e.preventDefault();
        duplicateCards(selectedNow());
      } else if (e.code === "KeyA") {
        e.preventDefault();
        setNodes((all) => all.map((n) => (n.hidden || n.selected ? n : { ...n, selected: true })));
      }
    };
    // Поиск открывается и из поля ввода.
    const onFind = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.code === "KeyF") {
        e.preventDefault();
        setSearching(true);
      }
    };
    window.addEventListener("keydown", onKey);
    window.addEventListener("keydown", onFind);
    return () => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("keydown", onFind);
    };
  }, [run, duplicateCards, selectedNow, setNodes]);

  const projectItems = useMemo(
    () =>
      (state?.projects ?? []).map((p) => ({
        id: String(p.id),
        // Название по умолчанию даёт ядро по-русски; показываем его на языке интерфейса.
        title: p.title === "Новый проект" ? t("Новый проект") : p.title,
        hint: p.updated_ms > 0 ? new Date(p.updated_ms).toLocaleDateString(locale()) : undefined,
      })),
    [state?.projects, lang],
  );

  const scenarioItems = useMemo(
    () => [
      { id: BASE, title: t("База") },
      ...Object.values(doc?.scenarios ?? {}).map((s) => {
        const count = Object.values(s.overrides).reduce((n, props) => n + Object.keys(props).length, 0);
        return { id: s.id, title: s.name, hint: count > 0 ? t("изменено: {n}", { n: count }) : undefined };
      }),
    ],
    [doc?.scenarios, lang],
  );

  const layers = useMemo(() => {
    const count = new Map<string, number>();
    for (const n of Object.values(doc?.nodes ?? {})) {
      if (n.type === "stage") continue;
      count.set(n.layer ?? NO_LAYER, (count.get(n.layer ?? NO_LAYER) ?? 0) + 1);
    }
    return [...count.entries()].sort(([a], [b]) => (a === NO_LAYER ? 1 : b === NO_LAYER ? -1 : a.localeCompare(b, "ru")));
  }, [doc?.nodes]);
  const shownLayers = layers.filter(([name]) => !hiddenLayers.has(name)).length;

  const selected = nodes.filter((n) => n.selected);
  const selectedKey = selected.map((n) => n.id).join(",");
  const selectedIds = useMemo(() => (selectedKey ? selectedKey.split(",") : []), [selectedKey]);
  // Панель свойств строится с низким приоритетом: карточку часто выделяют самим началом
  // перетаскивания, и сборка панели в тот же миг давала заметный рывок.
  const inspected = useDeferredValue(selected.length === 1 ? doc?.nodes[selected[0].id] : undefined);
  const scopedValues = state ? (scenario ? state.values.scenarios[scenario.id] : state.values.base) : undefined;
  const empty = doc !== undefined && Object.keys(doc.nodes).length === 0;
  // Сценарии нужны только расчётам: без чисел и формул переключатель не показываем.
  const hasNumbers =
    Object.keys(doc?.scenarios ?? {}).length > 0 ||
    Object.values(doc?.nodes ?? {}).some((n) => viewOf(n.type) === "widget");
  const emptyStage = focusId !== null && nodes.length === 0;
  const groupable =
    selected.length >= 2 &&
    selected.filter((n) => (doc?.nodes[n.id]?.parent ?? null) === (doc?.nodes[selected[0].id]?.parent ?? null)).length >= 2;

  const openDemo = () => {
    setScenarioId(null);
    void run(demoCreate()).then((next) => next && setTimeout(() => fit(500), 150));
  };

  /** Меню по правой кнопке: у карточки, у стрелки и на пустом месте. */
  const nodeMenu = (e: { clientX: number; clientY: number; preventDefault: () => void }, node: Node) => {
    e.preventDefault();
    const at = doc?.nodes[node.id];
    if (!at) return;
    // Щелчок по невыделенной карточке выделяет её одну; по выделенной — меню для всего выделения.
    let ids = selectedNow();
    if (!ids.includes(node.id)) {
      ids = [node.id];
      setNodes((all) => all.map((n) => (n.selected === (n.id === node.id) ? n : { ...n, selected: n.id === node.id })));
    }
    const many = ids.length > 1;
    setMenu({
      x: e.clientX,
      y: e.clientY,
      items: [
        ...(at.type === "stage" && !many ? [{ label: t("Войти в этап"), onClick: () => setPath((p) => [...p, node.id]) }] : []),
        ...(at.type === "doc" && !many ? [{ label: t("Открыть в редакторе"), onClick: () => setEditing(node.id) }] : []),
        { label: many ? t("Дублировать: {n}", { n: ids.length }) : t("Дублировать"), hint: "Ctrl+D", onClick: () => duplicateCards(ids) },
        { label: t("Копировать"), hint: "Ctrl+C", onClick: () => copyCards(ids) },
        ...(many && groupable ? [null, { label: t("Сгруппировать в этап"), onClick: groupSelected }] : []),
        ...(at.type === "stage" && !many ? [null, { label: t("Убрать рамку этапа"), onClick: () => ungroup(node.id) }] : []),
        null,
        { label: many ? t("Удалить: {n}", { n: ids.length }) : t("Удалить"), hint: "Del", danger: true, onClick: () => removeNodes(ids) },
      ],
    });
  };
  const paneMenu = (e: { clientX: number; clientY: number; preventDefault: () => void }) => {
    e.preventDefault();
    setMenu({
      x: e.clientX,
      y: e.clientY,
      items: [
        { label: t("Вставить"), hint: "Ctrl+V", onClick: () => void clipboardImage().then((saved) => (saved ? addSaved(saved) : pasteCardsRef.current()), (err) => setError(errorText(err))) },
        null,
        { label: t("+ Заметка"), onClick: () => addNode("note") },
        { label: t("+ Стикер"), onClick: () => addNode("sticker") },
        { label: t("+ Этап"), onClick: () => addNode("stage") },
        null,
        { label: t("Выделить всё"), hint: "Ctrl+A", onClick: () => setNodes((all) => all.map((n) => (n.hidden ? n : { ...n, selected: true }))) },
        { label: t("Упорядочить"), disabled: empty, onClick: () => void run(canvasTidy(measuredSizes())).then((next) => next && setTimeout(() => fit(400), 80)) },
        { label: t("Показать всё"), disabled: empty, onClick: () => fit(300) },
        { label: t("Найти на полотне"), hint: "Ctrl+F", onClick: () => setSearching(true) },
      ],
    });
  };
  const edgeMenu = (e: { clientX: number; clientY: number; preventDefault: () => void }, edge: Edge) => {
    e.preventDefault();
    if (edge.id.startsWith(REF_PREFIX)) return;
    setMenu({
      x: e.clientX,
      y: e.clientY,
      items: [
        { label: edge.label ? t("Изменить подпись") : t("Подписать стрелку"), onClick: () => setArrowLabel({ edge: edge.id, x: e.clientX, y: e.clientY, value: typeof edge.label === "string" ? edge.label : "" }) },
        null,
        { label: t("Удалить стрелку"), danger: true, onClick: () => removeNodes([], [edge.id]) },
      ],
    });
  };

  return (
    <div className={`app board${chatOpen ? " with-chat" : ""}${inspected || historyOpen ? " with-inspector" : ""}${historyOpen ? " with-history" : ""}`}>
      <header className="bar">
        <strong className="brand">Flux<em>board</em></strong>
        <Switcher
          label={t("Проект")}
          items={projectItems}
          currentId={state ? String(state.project) : null}
          disabled={!state}
          createPlaceholder={t("Новый проект")}
          onSelect={(id) => {
            setScenarioId(null);
            void run(projectOpen(Number(id)));
          }}
          onCreate={(title) => {
            setScenarioId(null);
            void run(projectCreate(title));
          }}
          onRename={(id, title) => void run(projectRename(Number(id), title))}
          onDelete={(id) => void run(projectDelete(Number(id)))}
        />
        {hasNumbers && (
        <Switcher
          label={t("Сценарий")}
          items={scenarioItems}
          currentId={scenario?.id ?? BASE}
          fixedIds={[BASE]}
          disabled={!state}
          createPlaceholder={t("Новый сценарий")}
          onSelect={(id) => setScenarioId(id === BASE ? null : id)}
          onCreate={(name) => {
            if (!doc) return;
            selectNewScenario.current = new Set(Object.keys(doc.scenarios));
            void apply({ op: "add_scenario", name });
          }}
          onDelete={(id) => void apply({ op: "remove_scenario", id })}
        />
        )}
        <Popover
          label={t("Слои")}
          title={layers.length === 0 ? t("нет") : shownLayers === layers.length ? t("все") : t("{n} из {total}", { n: shownLayers, total: layers.length })}
          disabled={!state}
        >
          {() =>
            layers.length === 0 ? (
              <div className="popover-empty">{t("Слои появятся вместе с карточками")}</div>
            ) : (
              layers.map(([name, count]) => (
                <label key={name} className="check-row">
                  <input
                    type="checkbox"
                    checked={!hiddenLayers.has(name)}
                    onChange={(e) =>
                      setHiddenLayers((prev) => {
                        const next = new Set(prev);
                        if (e.target.checked) next.delete(name);
                        else next.add(name);
                        return next;
                      })
                    }
                  />
                  <span>{name === NO_LAYER ? t("Без слоя") : name}</span>
                  <small>{count}</small>
                </label>
              ))
            )
          }
        </Popover>
        <span className="divider" />
        <Popover title={t("+ Добавить")} primary disabled={!state}>
          {(close) => (
            <Palette
              onPick={(item) => {
                close();
                addItem(item);
              }}
            />
          )}
        </Popover>
        <span className="divider" />
        <button
          type="button"
          className="ghost icon"
          title={t("Отменить (Ctrl+Z)")}
          aria-label={t("Отменить")}
          disabled={!state?.can_undo}
          onClick={() => void run(canvasUndo(), true)}
        >
          ↶
        </button>
        <button
          type="button"
          className="ghost icon"
          title={t("Повторить (Ctrl+Shift+Z)")}
          aria-label={t("Повторить")}
          disabled={!state?.can_redo}
          onClick={() => void run(canvasRedo(), true)}
        >
          ↷
        </button>
        <button
          type="button"
          className="ghost icon"
          title={t("Упорядочить: разложить карточки и этапы компактно")}
          aria-label={t("Упорядочить")}
          disabled={!doc || Object.keys(doc.nodes).length === 0}
          onClick={() => void run(canvasTidy(measuredSizes())).then((next) => next && setTimeout(() => fit(400), 80))}
        >
          <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" strokeWidth="1.7" strokeLinejoin="round" aria-hidden>
            <path d="M4 4h7v9H4zM13 4h7v5h-7zM13 11h7v9h-7zM4 15h7v5H4z" />
          </svg>
        </button>
        <span className="spacer" />
        {error && (
          <span className="error" role="alert">
            {error}
            <button type="button" className="ghost icon" aria-label={t("Скрыть ошибку")} onClick={() => setError(null)}>
              ✕
            </button>
          </span>
        )}
        <button
          type="button"
          className="ghost icon"
          title={t("Найти на полотне (Ctrl+F)")}
          aria-label={t("Найти на полотне")}
          disabled={!doc}
          onClick={() => setSearching((open) => !open)}
        >
          <svg viewBox="0 0 24 24" width="17" height="17" fill="none" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" aria-hidden>
            <circle cx="11" cy="11" r="6.5" />
            <path d="M16 16l4.5 4.5" />
          </svg>
        </button>
        <button
          type="button"
          className="ghost icon"
          title={t("Файл: снимок, сохранить, открыть")}
          aria-label={t("Файл")}
          aria-haspopup="menu"
          disabled={!state}
          onClick={(e) => {
            const rect = e.currentTarget.getBoundingClientRect();
            setMenu({
              x: rect.right - 250,
              y: rect.bottom + 8,
              items: [
                { label: exporting ? t("Снимаю полотно…") : t("Сохранить снимок полотна (PNG)"), disabled: empty || exporting, onClick: () => void exportImage() },
                null,
                { label: t("Сохранить проект в файл…"), onClick: () => void projectExport().catch((err) => setError(errorText(err))) },
                {
                  label: t("Открыть проект из файла…"),
                  onClick: () => {
                    setScenarioId(null);
                    void run(projectImport()).then((next) => next && setTimeout(() => fit(400), 120));
                  },
                },
                null,
                { label: t("Открыть демо-доску"), onClick: openDemo },
              ],
            });
          }}
        >
          <svg viewBox="0 0 24 24" width="17" height="17" fill="none" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
            <path d="M12 4v11M7.5 10.5L12 15l4.5-4.5M5 19h14" />
          </svg>
        </button>
        <button
          type="button"
          className="ghost icon history-button"
          title={t("История изменений")}
          aria-label={t("История изменений")}
          aria-pressed={historyOpen}
          disabled={!state}
          onClick={() => setHistoryOpen((open) => !open)}
        >
          <svg viewBox="0 0 24 24" width="17" height="17" fill="none" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
            <path d="M4 12a8 8 0 1 0 2.6-5.9M4 5v4h4" />
            <path d="M12 8v4.5l3 1.8" />
          </svg>
        </button>
        <Settings onBench={onBench} onError={setError} />
      </header>
      <div className="workspace">
        <ChatPanel
          project={state?.project ?? null}
          selected={selectedIds}
          onCanvas={(next, added) => {
            appearing.current = new Set(Object.keys(state?.document.nodes ?? {}));
            setState(next);
            // Правка на месте не должна уводить камеру: подстраиваемся только под новое.
            if (added === 0) return;
            setPath([]);
            setTimeout(() => fit(600), 160);
            // Анимация появления отыграла — снимаем её, чтобы карточки не оставались отдельными слоями.
            setTimeout(
              () =>
                setNodes((all) =>
                  all.map((n) =>
                    n.className === "appear"
                      ? { ...n, className: undefined, style: { ...n.style, animationDelay: undefined } }
                      : n,
                  ),
                ),
              3200,
            );
          }}
          onActivity={setActivity}
          onCollapse={() => setChatOpen(false)}
          compact={!chatOpen}
          onExpand={() => setChatOpen(true)}
        />
        <div
          className={`canvas${spaceHeld ? " space" : ""}`}
          ref={pane}
          onDragOver={(e) => {
            if (e.dataTransfer.types.includes("Files")) e.preventDefault();
          }}
          onDrop={(e) => {
            const files = imageFiles(e.dataTransfer);
            if (files.length === 0) return;
            e.preventDefault();
            void addImages(files).catch((err) => setError(errorText(err)));
          }}
        >
          {activity && chatOpen && (
            <div className="activity" role="status">
              <span className="orb busy" aria-hidden />
              <b>{{ think: t("Думаю"), search: t("Ищу"), read: t("Читаю"), shots: t("Снимаю"), build: t("Собираю") }[activity.kind]}</b>
              <span>{activity.text}</span>
            </div>
          )}
          <div className="grid" ref={grid} style={{ backgroundImage: gridDot(light) }} />
          <ReactFlow
            ariaLabelConfig={{
              "controls.zoomIn.ariaLabel": t("Приблизить"),
              "controls.zoomOut.ariaLabel": t("Отдалить"),
              "controls.fitView.ariaLabel": t("Показать всё"),
            }}
            nodes={nodes}
            edges={edges}
            nodeTypes={nodeTypes}
            onNodesChange={onNodesChange}
            onEdgesChange={onEdgesChange}
            onNodeDragStop={onNodeDragStop}
            onNodeDoubleClick={(_, node) => {
              if (node.type === "stage") setPath((p) => [...p, node.id]);
            }}
            onNodeContextMenu={nodeMenu}
            onPaneContextMenu={paneMenu}
            onSelectionContextMenu={(e, picked) => picked[0] && nodeMenu(e, picked[0])}
            onEdgeContextMenu={edgeMenu}
            onEdgeDoubleClick={(e, edge) =>
              !edge.id.startsWith(REF_PREFIX) && setArrowLabel({ edge: edge.id, x: e.clientX, y: e.clientY, value: typeof edge.label === "string" ? edge.label : "" })
            }
            onConnect={onConnect}
            // Камера: тянуть пустое место левой кнопкой или что угодно — средней;
            // с зажатым пробелом полотно тянется и поверх карточек.
            // Пока зажат пробел, карточки не перетаскиваются: мышь двигает только камеру.
            nodesDraggable={!spaceHeld}
            panOnDrag={[0, 1]}
            panActivationKeyCode="Space"
            zoomOnDoubleClick={false}
            zoomOnScroll={false}
            zoomOnPinch={false}
            selectionKeyCode="Shift"
            multiSelectionKeyCode={["Control", "Meta", "Shift"]}
            onBeforeDelete={async ({ nodes: gone, edges: cut }) => {
              removeNodes(
                gone.map((n) => n.id),
                cut.map((e) => e.id).filter((id) => !id.startsWith(REF_PREFIX)),
              );
              // Удаляет ядро; React Flow получит новое состояние вместе с остальным.
              return false;
            }}
            deleteKeyCode={["Delete", "Backspace"]}
            forceColorMode="dark"
            minZoom={MIN_ZOOM}
            maxZoom={MAX_ZOOM}
            fitView
            fitViewOptions={{ maxZoom: 1, padding: { top: "84px", bottom: "150px", right: "32px", left: "32px" } }}
          >
            <ViewportPortal>
              {guides.v && <div className="guide guide-v" style={{ left: guides.v.x, top: guides.v.y1 - 20, height: guides.v.y2 - guides.v.y1 + 40 }} />}
              {guides.h && <div className="guide guide-h" style={{ top: guides.h.y, left: guides.h.x1 - 20, width: guides.h.x2 - guides.h.x1 + 40 }} />}
            </ViewportPortal>
            <Controls position={chatOpen ? "bottom-center" : "bottom-left"} orientation="horizontal" showInteractive={false} />
            <MiniMap pannable zoomable />
          </ReactFlow>
          {searching && doc && <SearchBox doc={doc} onGo={goTo} onClose={() => setSearching(false)} />}
          {(path.length > 0 || groupable) && (
            <div className="crumbs">
              {path.length > 0 && (
                <nav aria-label={t("Уровень полотна")}>
                  <button type="button" onClick={() => setPath([])}>
                    {t("Всё полотно")}
                  </button>
                  {path.map((id, i) => (
                    <span key={id}>
                      <i aria-hidden>›</i>
                      <button
                        type="button"
                        aria-current={i === path.length - 1 ? "page" : undefined}
                        onClick={() => setPath(path.slice(0, i + 1))}
                      >
                        {(doc?.nodes[id]?.props.title as string) || t("Этап")}
                      </button>
                    </span>
                  ))}
                  <small>{t("Esc — назад")}</small>
                </nav>
              )}
              {groupable && (
                <>
                  <button type="button" className="crumbs-action" onClick={groupSelected}>
                    {t("Сгруппировать: {n}", { n: selected.length })}
                  </button>
                  <AlignBar onAlign={align} />
                </>
              )}
            </div>
          )}
          {emptyStage && <div className="empty">{t("Внутри этапа пусто — добавьте карточки через «+ Добавить»")}</div>}
          {empty && (
            <div className="empty">
              <p>{t("Полотно пустое")}</p>
              <p className="hint">{t("Напишите задачу в поле внизу — ИИ соберёт картину. Или добавьте карточки сами.")}</p>
              <div>
                <button type="button" onClick={() => addNode("note")}>
                  {t("+ Заметка")}
                </button>
                <button type="button" onClick={() => addNode("stage")}>
                  {t("+ Этап")}
                </button>
                <button type="button" className="primary" onClick={openDemo}>
                  {t("Открыть демо-доску")}
                </button>
              </div>
              <p className="hint keys">{t("Ctrl+V — вставить картинку · правая кнопка — меню · Ctrl+F — поиск")}</p>
            </div>
          )}
          {!state && !error && <div className="empty">{t("Открываю проект…")}</div>}
        </div>
        {inspected && (
          <Inspector
            key={inspected.id}
            node={inspected}
            scenario={scenario}
            value={scopedValues?.[inspected.id]?.[VALUE_PORT]}
            apply={(op) => void apply(op)}
            onDelete={() => removeNodes([inspected.id])}
            onEnter={() => setPath((p) => [...p, inspected.id])}
            onUngroup={() => ungroup(inspected.id)}
            onEdit={() => setEditing(inspected.id)}
          />
        )}
      </div>
      {menu && <Menu x={menu.x} y={menu.y} items={menu.items} onClose={closeMenu} />}
      {arrowLabel && (
        <input
          className="arrow-label-input"
          style={{ left: Math.min(arrowLabel.x - 90, window.innerWidth - 200), top: arrowLabel.y - 18 }}
          autoFocus
          defaultValue={arrowLabel.value}
          placeholder={t("Подпись стрелки")}
          aria-label={t("Подпись стрелки")}
          onFocus={(e) => e.target.select()}
          onBlur={(e) => {
            if (e.target.value.trim() !== arrowLabel.value) saveArrowLabel(arrowLabel.edge, e.target.value);
            setArrowLabel(null);
          }}
          onKeyDown={(e) => {
            e.stopPropagation();
            if (e.key === "Enter") e.currentTarget.blur();
            if (e.key === "Escape") {
              e.currentTarget.value = arrowLabel.value;
              e.currentTarget.blur();
            }
          }}
        />
      )}
      {historyOpen && (
        <Timeline
          project={state?.project ?? null}
          title={state?.projects.find((p) => p.id === state.project)?.title}
          version={state}
          onCanvas={(next) => {
            setState(next);
            setPath([]);
            setTimeout(() => fit(400), 120);
          }}
          onClose={() => setHistoryOpen(false)}
        />
      )}
      {editing && doc?.nodes[editing] && (
        <RichEditor
          key={editing}
          title={typeof doc.nodes[editing].props.title === "string" ? (doc.nodes[editing].props.title as string) : ""}
          html={typeof doc.nodes[editing].props.html === "string" ? (doc.nodes[editing].props.html as string) : ""}
          onClose={() => setEditing(null)}
          onSave={(title, html) => {
            void apply(
              batch([
                { op: "set_prop", id: editing, key: "title", value: title === "" ? null : title },
                { op: "set_prop", id: editing, key: "html", value: html },
              ]),
            );
            setEditing(null);
          }}
        />
      )}
    </div>
  );
}

/** Настоящее полотно: документ живёт в ядре, интерфейс шлёт операции и рисует ответ. */
export function CanvasView(props: Props) {
  return (
    <ReactFlowProvider>
      <Canvas {...props} />
    </ReactFlowProvider>
  );
}

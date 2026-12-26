import type { Edge, Node, ReactFlowInstance } from "@xyflow/react";
import type { BenchPhase } from "../ipc";
import { t as translate, tk } from "../i18n";

export type WidgetData = { title: string; value: number; unit: string };
export type WidgetNode = Node<WidgetData, "widget">;

const COLS = 20;
const STEP_X = 260;
const STEP_Y = 150;

/** Сетка из `count` виджетов; каждый связан с соседом справа и снизу. */
export function makeGraph(count: number): { nodes: WidgetNode[]; edges: Edge[] } {
  const nodes: WidgetNode[] = [];
  const edges: Edge[] = [];
  for (let i = 0; i < count; i++) {
    const col = i % COLS;
    const row = Math.floor(i / COLS);
    nodes.push({
      id: `n${i}`,
      type: "widget",
      position: { x: col * STEP_X, y: row * STEP_Y },
      data: { title: translate("Параметр {n}", { n: i + 1 }), value: (i * 37) % 1000, unit: "MDL" },
    });
    if (col + 1 < COLS && i + 1 < count) {
      edges.push({ id: `e${i}-r`, source: `n${i}`, target: `n${i + 1}` });
    }
    if (i + COLS < count) {
      edges.push({ id: `e${i}-d`, source: `n${i}`, target: `n${i + COLS}` });
    }
  }
  return { nodes, edges };
}

const SLOW_MS = 1000 / 30;
const round = (v: number) => Math.round(v * 10) / 10;

function summarize(name: string, deltas: number[], scriptMs: number): BenchPhase {
  const sorted = [...deltas].sort((a, b) => a - b);
  const total = deltas.reduce((s, d) => s + d, 0);
  return {
    name,
    frames: deltas.length,
    avg_fps: total > 0 ? round((deltas.length / total) * 1000) : 0,
    p50_ms: round(sorted[Math.floor(sorted.length * 0.5)] ?? 0),
    p95_ms: round(sorted[Math.floor(sorted.length * 0.95)] ?? 0),
    max_ms: round(sorted[sorted.length - 1] ?? 0),
    slow_frames: deltas.filter((d) => d > SLOW_MS).length,
    script_ms: deltas.length > 0 ? Math.round((scriptMs / deltas.length) * 100) / 100 : 0,
  };
}

/** Крутит `step` на каждом кадре в течение `durationMs` и собирает длительности кадров. */
function runPhase(
  name: string,
  durationMs: number,
  step: (t: number) => void,
): Promise<BenchPhase> {
  return new Promise((resolve) => {
    const deltas: number[] = [];
    let start = 0;
    let prev = 0;
    let script = 0;
    const tick = (now: number) => {
      if (!start) {
        start = now;
      } else {
        deltas.push(now - prev);
      }
      prev = now;
      const elapsed = now - start;
      if (elapsed < durationMs) {
        const t0 = performance.now();
        step(elapsed / durationMs);
        script += performance.now() - t0;
        requestAnimationFrame(tick);
        return;
      }
      resolve(summarize(name, deltas, script));
    };
    requestAnimationFrame(tick);
  });
}

/**
 * Пассивный счётчик кадров для настоящих жестов: считает кадры от `start()` до `stop()`.
 * Сам ничего не двигает — движение приходит от мыши.
 */
export function frameRecorder(name: string) {
  const deltas: number[] = [];
  let prev = 0;
  let id = 0;
  let events = 0;
  const tick = (now: number) => {
    if (prev) deltas.push(now - prev);
    prev = now;
    id = requestAnimationFrame(tick);
  };
  id = requestAnimationFrame(tick);
  return {
    event: () => void events++,
    stop: (): BenchPhase => {
      cancelAnimationFrame(id);
      return { ...summarize(name, deltas, 0), events };
    },
  };
}

export const DEFAULT_PHASES = ["idle", "pan", "zoom", "drag"];

/**
 * Сценарии: `idle` — пустой кадр (потолок частоты кадров), `paint` — перерисовка крошечного
 * элемента, `pancss` — сдвиг полотна напрямую через CSS в обход React Flow,
 * `pan`, `zoom`, `drag` — панорама, масштаб и перетаскивание узла через React Flow.
 * Движение задаётся программно, поэтому путь обработки ввода мышью сюда не входит
 * (для него есть режим `input`).
 */
export async function runBench(
  flow: ReactFlowInstance<WidgetNode, Edge>,
  nodeCount: number,
  names: string[] = DEFAULT_PHASES,
  durationMs = 4000,
): Promise<BenchPhase[]> {
  const rows = Math.ceil(nodeCount / COLS);
  const width = COLS * STEP_X;
  const height = rows * STEP_Y;
  const phases: BenchPhase[] = [];
  const panAt = (t: number) => {
    const a = t * Math.PI * 4;
    return {
      x: -width / 2 + Math.cos(a) * (width / 2) + 400,
      y: -height / 2 + Math.sin(a) * (height / 2) + 300,
    };
  };

  for (const name of names) {
    if (name === "idle") {
      phases.push(await runPhase(tk("Пустой кадр"), durationMs, () => {}));
    } else if (name === "paint") {
      const dot = document.createElement("div");
      dot.style.cssText =
        "position:fixed;left:0;top:0;width:8px;height:8px;background:#f0f;z-index:9999";
      document.body.appendChild(dot);
      phases.push(
        await runPhase(tk("Перерисовка точки"), durationMs, (t) => {
          dot.style.transform = `translateX(${Math.round(t * 400)}px)`;
        }),
      );
      dot.remove();
    } else if (name === "pancss") {
      const el = document.querySelector<HTMLElement>(".react-flow__viewport");
      if (!el) continue;
      const before = flow.getViewport();
      phases.push(
        await runPhase(tk("Панорама (чистый CSS)"), durationMs, (t) => {
          const p = panAt(t);
          el.style.transform = `translate(${p.x}px, ${p.y}px) scale(1)`;
        }),
      );
      // Возвращаем DOM к состоянию из хранилища React Flow.
      el.style.transform = `translate(${before.x}px, ${before.y}px) scale(${before.zoom})`;
    } else if (name === "pan") {
      phases.push(
        await runPhase(tk("Панорама"), durationMs, (t) => {
          void flow.setViewport({ ...panAt(t), zoom: 1 });
        }),
      );
    } else if (name === "zoom") {
      phases.push(
        await runPhase(tk("Масштаб"), durationMs, (t) => {
          const zoom = 0.25 + (Math.sin(t * Math.PI * 6) + 1) * 0.6;
          void flow.setViewport({
            x: 700 - (width / 2) * zoom,
            y: 450 - (height / 2) * zoom,
            zoom,
          });
        }),
      );
    } else if (name === "drag") {
      await flow.fitView();
      const dragged = `n${Math.floor(nodeCount / 2)}`;
      const origin = flow.getNode(dragged)?.position ?? { x: 0, y: 0 };
      phases.push(
        await runPhase(tk("Перетаскивание узла"), durationMs, (t) => {
          const a = t * Math.PI * 8;
          flow.updateNode(dragged, {
            position: { x: origin.x + Math.cos(a) * 600, y: origin.y + Math.sin(a) * 400 },
          });
        }),
      );
      flow.updateNode(dragged, { position: origin });
    }
  }

  return phases;
}

/** Сведения о среде отрисовки: попадают в отчёт, чтобы отличать конфигурации друг от друга. */
export function renderInfo(): Record<string, unknown> {
  let webgl = "none";
  try {
    const gl = document.createElement("canvas").getContext("webgl");
    const ext = gl?.getExtension("WEBGL_debug_renderer_info");
    if (gl) webgl = String(ext ? gl.getParameter(ext.UNMASKED_RENDERER_WEBGL) : gl.getParameter(gl.RENDERER));
  } catch {
    webgl = "error";
  }
  return {
    dpr: window.devicePixelRatio,
    viewport: `${window.innerWidth}x${window.innerHeight}`,
    webgl,
  };
}

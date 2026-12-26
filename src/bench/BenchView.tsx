import { memo, useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  Background,
  Controls,
  Handle,
  MiniMap,
  Position,
  ReactFlow,
  ReactFlowProvider,
  useEdgesState,
  useNodesState,
  useReactFlow,
  type Edge,
  type NodeProps,
} from "@xyflow/react";
import "@xyflow/react/dist/style.css";
import "../App.css";
import {
  DEFAULT_PHASES,
  frameRecorder,
  makeGraph,
  renderInfo,
  runBench,
  type WidgetNode,
} from "./bench";
import {
  benchConfig,
  benchLog,
  benchReport,
  ping,
  type BenchConfig,
  type BenchPhase,
} from "../ipc";
import { t, tk, useLang } from "../i18n";

/** Сколько настоящих жестов ждём в режиме `input`: узел, панорама, колесо. */
const INPUT_GESTURES = 3;

const Widget = memo(({ data }: NodeProps<WidgetNode>) => (
  <div className="widget">
    <Handle type="target" position={Position.Left} />
    <div className="widget-title">{data.title}</div>
    <div className="widget-value">
      {data.value} <span>{data.unit}</span>
    </div>
    <Handle type="source" position={Position.Right} />
  </div>
));

const nodeTypes = { widget: Widget };

function Canvas({ onClose }: { onClose?: () => void }) {
  useLang();
  const flow = useReactFlow<WidgetNode, Edge>();
  const [count, setCount] = useState(200);
  const initial = useMemo(() => makeGraph(200), []);
  const [nodes, setNodes, onNodesChange] = useNodesState(initial.nodes);
  const [edges, setEdges, onEdgesChange] = useEdgesState(initial.edges);
  const [core, setCore] = useState(() => t("проверка связи…"));
  const [running, setRunning] = useState(false);
  const [phases, setPhases] = useState<BenchPhase[]>([]);
  const started = useRef(false);
  const [cfg, setCfg] = useState<BenchConfig | null>(null);
  // Режим `input`: счётчик кадров текущего жеста и уже собранные жесты.
  const recorder = useRef<ReturnType<typeof frameRecorder> | null>(null);
  const gestures = useRef<BenchPhase[]>([]);
  const inputArmed = useRef(false);

  const rebuild = useCallback(
    (n: number) => {
      const g = makeGraph(n);
      setCount(n);
      setNodes(g.nodes);
      setEdges(g.edges);
      return g;
    },
    [setNodes, setEdges],
  );

  const bench = useCallback(
    async (n: number, edgeCount: number, c: BenchConfig | null) => {
      setRunning(true);
      setPhases([]);
      // Даём React Flow отрисовать и измерить узлы до начала замера.
      await new Promise((r) => setTimeout(r, 1500));
      const names = c && c.phases.length > 0 ? c.phases : DEFAULT_PHASES;
      const result = await runBench(flow, n, names, c?.duration_ms ?? 4000);
      setPhases(result);
      setRunning(false);
      await benchReport({
        ...renderInfo(),
        label: c?.label ?? "",
        power_profile: c?.power_profile ?? "",
        applied_env: c?.applied_env ?? [],
        background: c?.background ?? true,
        minimap: c?.minimap ?? true,
        controls: c?.controls ?? true,
        nodes: n,
        edges: edgeCount,
        user_agent: navigator.userAgent,
        phases: result,
      }).catch(() => {});
    },
    [flow],
  );

  /**
   * Режим `input`: ставим полотно в известное положение, сообщаем наружу координаты
   * пустого места и одного узла и ждём настоящих жестов мыши (их шлёт xdotool).
   */
  const armInput = useCallback(async () => {
    setRunning(true);
    await new Promise((r) => setTimeout(r, 1500));
    await flow.setViewport({ x: 500, y: 200, zoom: 1 });
    await new Promise((r) => setTimeout(r, 500));
    const pane = document.querySelector(".react-flow__pane")?.getBoundingClientRect();
    const node = document.querySelector('[data-id="n0"]')?.getBoundingClientRect();
    if (!pane || !node) return;
    inputArmed.current = true;
    await benchLog(
      `TARGETS ${JSON.stringify({
        pane: [Math.round(pane.left + 200), Math.round(pane.top + pane.height / 2)],
        node: [Math.round(node.left + node.width / 2), Math.round(node.top + node.height / 2)],
        dpr: window.devicePixelRatio,
      })}`,
    ).catch(() => {});
  }, [flow]);

  const gestureStart = useCallback((name: string) => {
    if (!inputArmed.current || recorder.current) return;
    recorder.current = frameRecorder(name);
  }, []);

  const gestureEnd = useCallback(() => {
    const rec = recorder.current;
    if (!rec) return;
    recorder.current = null;
    const done = rec.stop();
    gestures.current.push(done);
    void benchLog(`GESTURE ${JSON.stringify(done)}`).catch(() => {});
    setPhases([...gestures.current]);
    if (gestures.current.length < INPUT_GESTURES) return;
    inputArmed.current = false;
    setRunning(false);
    void benchReport({
      ...renderInfo(),
      label: cfg?.label ?? "",
      power_profile: cfg?.power_profile ?? "",
      applied_env: cfg?.applied_env ?? [],
      mode: "input",
      background: cfg?.background ?? true,
      minimap: cfg?.minimap ?? true,
      controls: cfg?.controls ?? true,
      nodes: count,
      edges: edges.length,
      user_agent: navigator.userAgent,
      phases: gestures.current,
    }).catch(() => {});
  }, [cfg, count, edges.length]);

  useEffect(() => {
    if (started.current) return;
    started.current = true;
    const sent = performance.now();
    ping(t("привет от интерфейса"))
      .then((pong) => {
        const ms = (performance.now() - sent).toFixed(1);
        setCore(t("ядро v{version} ответило «{message}» за {ms} мс", { version: pong.core_version, message: pong.message, ms }));
      })
      .catch((e) => setCore(t("ядро недоступно: {error}", { error: String(e) })));
    benchConfig()
      .then((c) => {
        setCfg(c);
        const g = c.nodes === 200 ? initial : rebuild(c.nodes);
        if (!c.autorun) return;
        if (c.mode === "input") void armInput();
        else void bench(c.nodes, g.edges.length, c);
      })
      .catch(() => {});
  }, [armInput, bench, initial, rebuild]);

  return (
    <div className="app">
      <header className="bar">
        {onClose && (
          <button type="button" className="ghost" disabled={running} onClick={onClose}>
            {t("← К полотну")}
          </button>
        )}
        <strong>{t("Замер скорости")}</strong>
        <span className="core">{core}</span>
        {cfg?.power_profile === "power-saver" && (
          <span
            className="warn"
            title={t("В режиме энергосбережения WebKit вдвое урезает частоту кадров. Переключите профиль питания системы на «Сбалансированный».")}
          >
            {t("Энергосбережение: не больше 30 кадров/с")}
          </span>
        )}
        <span className="spacer" />
        <label>
          {t("Узлов")}
          <select
            value={count}
            disabled={running}
            onChange={(e) => rebuild(Number(e.target.value))}
          >
            {[...new Set([50, 200, 500, 1000, count])]
              .sort((a, b) => a - b)
              .map((n) => (
                <option key={n} value={n}>
                  {n}
                </option>
              ))}
          </select>
        </label>
        <button disabled={running} onClick={() => bench(count, edges.length, cfg)}>
          {running ? t("Идёт замер…") : t("Замерить скорость")}
        </button>
      </header>
      {phases.length > 0 && (
        <table className="results">
          <thead>
            <tr>
              <th>{t("Сценарий")}</th>
              <th>{t("Кадров/с")}</th>
              <th>{t("95-й перцентиль, мс")}</th>
              <th>{t("Худший кадр, мс")}</th>
              <th>{t("Кадров дольше 33 мс")}</th>
            </tr>
          </thead>
          <tbody>
            {phases.map((p) => (
              <tr key={p.name}>
                <td>{t(p.name)}</td>
                <td>
                  {p.avg_fps}
                  {p.events !== undefined && ` (${t("событий: {n}", { n: p.events })})`}
                </td>
                <td>{p.p95_ms}</td>
                <td>{p.max_ms}</td>
                <td>
                  {t("{n} из {total}", { n: p.slow_frames, total: p.frames })}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      <div className="canvas">
        <ReactFlow
          nodes={nodes}
          edges={edges}
          nodeTypes={nodeTypes}
          onNodesChange={onNodesChange}
          onEdgesChange={onEdgesChange}
          forceColorMode="dark"
          minZoom={0.1}
          fitView
          onMoveStart={(e) => e && gestureStart(e.type === "wheel" ? tk("Мышь: колесо") : tk("Мышь: панорама"))}
          onMove={() => recorder.current?.event()}
          onMoveEnd={(e) => e && gestureEnd()}
          onNodeDragStart={() => gestureStart(tk("Мышь: перетаскивание узла"))}
          onNodeDrag={() => recorder.current?.event()}
          onNodeDragStop={gestureEnd}
        >
          {cfg?.background !== false && <Background />}
          {cfg?.controls !== false && <Controls />}
          {cfg?.minimap !== false && <MiniMap pannable zoomable />}
        </ReactFlow>
      </div>
    </div>
  );
}

/** Экран замера скорости полотна на синтетическом графе (этап 0). */
export function BenchView({ onClose }: { onClose?: () => void }) {
  return (
    <ReactFlowProvider>
      <Canvas onClose={onClose} />
    </ReactFlowProvider>
  );
}

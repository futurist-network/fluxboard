import { memo, useEffect, useRef, useState } from "react";
import { Handle, Position, type NodeProps } from "@xyflow/react";
import L from "leaflet";
import "leaflet/dist/leaflet.css";
import { openUrl, shotData } from "../core";
import type { AnyCardNode } from "./Cards";
import { t, tk, useLang } from "../i18n";

// ---------- безопасная разметка текста ----------

const BLOCKS = new Set(["H2", "H3", "P", "UL", "OL", "LI", "BLOCKQUOTE", "PRE", "HR", "BR", "TABLE", "THEAD", "TBODY", "TR", "TH", "TD"]);
const INLINE = new Set(["B", "I", "U", "S", "CODE", "A", "MARK", "SPAN"]);
/** Теги, которые браузер или вставка дают вместо разрешённых. */
const RENAME: Record<string, string> = {
  H1: "H2", H4: "H3", H5: "H3", H6: "H3", STRONG: "B", EM: "I", STRIKE: "S", DEL: "S", DIV: "P", FONT: "SPAN",
};
const SAFE_STYLE = /^[#a-z0-9(),.\s%-]+$/i;

/** Оставляет только разрешённые теги и свойства: текст приходит от ИИ и из буфера обмена. */
export function sanitizeHtml(html: string): string {
  const source = new DOMParser().parseFromString(`<body>${html}</body>`, "text/html");
  const out = document.implementation.createHTMLDocument("");
  const copy = (from: Node, to: Node) => {
    for (const child of Array.from(from.childNodes)) {
      if (child.nodeType === Node.TEXT_NODE) {
        to.appendChild(out.createTextNode(child.textContent ?? ""));
        continue;
      }
      if (!(child instanceof Element)) continue;
      const tag = RENAME[child.tagName] ?? child.tagName;
      if (["SCRIPT", "STYLE", "IFRAME", "OBJECT", "EMBED", "SVG", "TEMPLATE", "NOSCRIPT"].includes(child.tagName)) continue;
      if (!BLOCKS.has(tag) && !INLINE.has(tag)) {
        // Незнакомый тег убирается, его текст остаётся.
        copy(child, to);
        continue;
      }
      const el = out.createElement(tag);
      if (tag === "A") {
        const href = child.getAttribute("href") ?? "";
        if (/^(https?:|mailto:)/i.test(href)) el.setAttribute("href", href);
      }
      // Список дел: пометки самого редактора, значений у них нет.
      if (tag === "UL" && child.hasAttribute("data-check")) el.setAttribute("data-check", "");
      if (tag === "LI" && child.hasAttribute("data-done")) el.setAttribute("data-done", "");
      const style = (child as HTMLElement).style;
      const color = child.getAttribute("color") ?? style?.color;
      if (color && SAFE_STYLE.test(color)) el.style.color = color;
      if (style?.backgroundColor && SAFE_STYLE.test(style.backgroundColor)) el.style.backgroundColor = style.backgroundColor;
      const align = style?.textAlign || child.getAttribute("align") || "";
      if (["left", "center", "right"].includes(align) && BLOCKS.has(tag)) el.style.textAlign = align;
      copy(child, el);
      to.appendChild(el);
    }
  };
  copy(source.body, out.body);
  return out.body.innerHTML;
}

// ---------- текст ----------

/** Оформленный текст; двойной щелчок открывает редактор. */
export const DocCard = memo(({ id, data, selected }: NodeProps<AnyCardNode>) => {
  useLang();
  return (
  <div className={`card wide doc${selected ? " selected" : ""}`} onDoubleClick={() => data.onEdit?.(id)}>
    <Handle type="target" position={Position.Left} />
    {data.title && <div className="card-title">{data.title}</div>}
    {data.html ? (
      <div
        className="doc-body"
        onClick={(e) => {
          const link = (e.target as HTMLElement).closest("a");
          if (!link) return;
          e.preventDefault();
          const href = link.getAttribute("href");
          if (href) void openUrl(href);
        }}
        dangerouslySetInnerHTML={{ __html: sanitizeHtml(data.html) }}
      />
    ) : (
      <div className="doc-empty">{t("Двойной щелчок — открыть редактор")}</div>
    )}
    {data.layer && <span className="card-layer">{data.layer}</span>}
    <Handle type="source" position={Position.Right} />
  </div>
  );
});

// ---------- карта ----------

export interface MapPoint {
  title: string;
  text: string;
  lat: number;
  lon: number;
}

type Affine = { m: number[]; o: number[] };

/** Сначала `a`, затем `b`: цветовые преобразования складываются в одно. */
function then(a: Affine, b: Affine): Affine {
  const m: number[] = [];
  const o: number[] = [];
  for (let r = 0; r < 3; r++) {
    for (let c = 0; c < 3; c++) m.push(b.m[r * 3] * a.m[c] + b.m[r * 3 + 1] * a.m[3 + c] + b.m[r * 3 + 2] * a.m[6 + c]);
    o.push(b.m[r * 3] * a.o[0] + b.m[r * 3 + 1] * a.o[1] + b.m[r * 3 + 2] * a.o[2] + b.o[r]);
  }
  return { m, o };
}

const scaled = (k: number, shift = 0): Affine => ({ m: [k, 0, 0, 0, k, 0, 0, 0, k], o: [shift, shift, shift] });
const saturated = (s: number): Affine => ({
  m: [0.213 + 0.787 * s, 0.715 - 0.715 * s, 0.072 - 0.072 * s, 0.213 - 0.213 * s, 0.715 + 0.285 * s, 0.072 - 0.072 * s, 0.213 - 0.213 * s, 0.715 - 0.715 * s, 0.072 + 0.928 * s],
  o: [0, 0, 0],
});

// Светлая карта → тёмная гамма полотна: негатив, поворот оттенка на 180°, яркость 0.92,
// контраст 0.88, насыщенность 0.45. Цвета в долях единицы.
const DARK: Affine = [
  scaled(-1, 1),
  { m: [-0.574, 1.43, 0.144, 0.426, 0.43, 0.144, 0.426, 1.43, -0.856], o: [0, 0, 0] },
  scaled(0.92),
  scaled(0.88, 0.06),
  saturated(0.45),
].reduce(then);

/**
 * Плитки OpenStreetMap, перекрашенные в тёмную гамму один раз при загрузке.
 * Фильтр в стилях давал тот же вид, но пересчитывался на каждом кадре движения полотна.
 */
const DarkTiles = L.GridLayer.extend({
  createTile(coords: L.Coords, done: L.DoneCallback) {
    const tile = document.createElement("canvas");
    tile.width = tile.height = 256;
    const image = new Image();
    image.crossOrigin = "anonymous";
    image.onload = () => {
      const ctx = tile.getContext("2d");
      if (!ctx) return done(new Error("canvas"), tile);
      ctx.drawImage(image, 0, 0, 256, 256);
      try {
        const pixels = ctx.getImageData(0, 0, 256, 256);
        const d = pixels.data;
        const { m, o } = DARK;
        for (let i = 0; i < d.length; i += 4) {
          const r = d[i];
          const g = d[i + 1];
          const b = d[i + 2];
          // Запись в Uint8ClampedArray сама обрезает значение до 0…255.
          d[i] = m[0] * r + m[1] * g + m[2] * b + o[0] * 255;
          d[i + 1] = m[3] * r + m[4] * g + m[5] * b + o[1] * 255;
          d[i + 2] = m[6] * r + m[7] * g + m[8] * b + o[2] * 255;
        }
        ctx.putImageData(pixels, 0, 0);
      } catch {
        // Сервер не разрешил читать пиксели — плитка остаётся светлой, но карта видна.
      }
      done(undefined, tile);
    };
    image.onerror = () => done(new Error("tile"), tile);
    image.src = `https://tile.openstreetmap.org/${coords.z}/${coords.x}/${coords.y}.png`;
    return tile;
  },
}) as unknown as new (options: L.GridLayerOptions) => L.GridLayer;

/** Карта с пронумерованными отметками; при `route` точки соединены линией по порядку. */
export const MapCard = memo(({ data, selected }: NodeProps<AnyCardNode>) => {
  const holder = useRef<HTMLDivElement>(null);
  const map = useRef<L.Map | null>(null);
  const layer = useRef<L.LayerGroup | null>(null);

  useEffect(() => {
    if (!holder.current) return;
    const created = L.map(holder.current, { scrollWheelZoom: false, attributionControl: true, zoomSnap: 0.5 });
    new DarkTiles({ maxZoom: 19, attribution: "© OpenStreetMap" }).addTo(created);
    created.attributionControl.setPrefix(false);
    layer.current = L.layerGroup().addTo(created);
    map.current = created;
    // Размер карточки меняется после раскладки — карта должна перечитать свой.
    const watch = new ResizeObserver(() => created.invalidateSize());
    watch.observe(holder.current);
    return () => {
      watch.disconnect();
      created.remove();
      map.current = null;
    };
  }, []);

  useEffect(() => {
    const target = map.current;
    const group = layer.current;
    if (!target || !group) return;
    group.clearLayers();
    const spots = data.points.map((p): [number, number] => [p.lat, p.lon]);
    if (data.route && spots.length > 1) {
      L.polyline(spots, { color: "#d9b979", weight: 3, opacity: 0.85, dashArray: "1 7", lineCap: "round" }).addTo(group);
    }
    data.points.forEach((p, i) => {
      const marker = L.marker([p.lat, p.lon], {
        icon: L.divIcon({ className: "map-pin", html: `<span>${i + 1}</span>`, iconSize: [26, 26], iconAnchor: [13, 13] }),
        title: p.title,
      }).addTo(group);
      const label = document.createElement("div");
      const name = document.createElement("b");
      name.textContent = p.title;
      label.append(name);
      if (p.text) label.append(document.createElement("br"), p.text);
      marker.bindTooltip(label, { direction: "top", offset: [0, -12] });
    });
    if (spots.length === 0) target.setView([47.0105, 28.8638], 4);
    else if (spots.length === 1) target.setView(spots[0], 13);
    else target.fitBounds(L.latLngBounds(spots), { padding: [36, 36], maxZoom: 15 });
  }, [data.points, data.route]);

  return (
    <div className={`card wide map-card${selected ? " selected" : ""}`}>
      <Handle type="target" position={Position.Left} />
      {data.title && <div className="card-title">{data.title}</div>}
      <div className="map-box">
        <div ref={holder} className="map-view nodrag nowheel nopan" />
        {data.points.length > 0 && (
          <ol className="map-list nowheel">
            {data.points.map((p, i) => (
              <li
                key={i}
                title={p.text}
                onClick={() => map.current?.setView([p.lat, p.lon], Math.max(map.current.getZoom(), 13), { animate: true })}
              >
                <i>{i + 1}</i>
                <span>{p.title}</span>
              </li>
            ))}
          </ol>
        )}
      </div>
      {data.layer && <span className="card-layer">{data.layer}</span>}
      <Handle type="source" position={Position.Right} />
    </div>
  );
});

// ---------- макеты устройств ----------

export interface ScreenItem {
  kind: string;
  text: string;
}

/** Виды макетов и их размер на полотне (совпадает с раскладкой ИИ). */
export const DEVICES: [id: string, label: string, w: number, h: number][] = [
  ["phone", tk("Телефон"), 280, 590],
  ["tablet", tk("Планшет"), 580, 470],
  ["desktop", tk("Монитор"), 580, 452],
  ["browser", tk("Окно браузера"), 580, 412],
  ["server", tk("Сервер (стойка)"), 280, 300],
];

function ScreenShot({ name }: { name: string }) {
  useLang();
  const [src, setSrc] = useState<string | null>(null);
  useEffect(() => {
    let alive = true;
    void shotData(name).then(
      (url) => alive && setSrc(url),
      () => alive && setSrc(null),
    );
    return () => {
      alive = false;
    };
  }, [name]);
  return src ? <img className="screen-shot" src={src} alt="" draggable={false} /> : <div className="screen-empty">{t("Загружаю снимок…")}</div>;
}

/** Набросок интерфейса: серые плашки вместо настоящих элементов. */
function Wireframe({ items }: { items: ScreenItem[] }) {
  return (
    <div className="wire">
      {items.map((item, i) => {
        switch (item.kind) {
          case "header":
            return (
              <div key={i} className="wire-header">
                <i />
                <span>{item.text}</span>
                <i />
              </div>
            );
          case "title":
            return (
              <div key={i} className="wire-title">
                {item.text}
              </div>
            );
          case "image":
            return (
              <div key={i} className="wire-image">
                <svg viewBox="0 0 24 24" width="22" height="22" fill="none" stroke="currentColor" strokeWidth="1.4" aria-hidden>
                  <rect x="3" y="5" width="18" height="14" rx="2" />
                  <path d="M3 16l5-5 4 4 3-3 6 6" />
                  <circle cx="16" cy="9" r="1.5" />
                </svg>
                {item.text && <span>{item.text}</span>}
              </div>
            );
          case "button":
            return (
              <div key={i} className="wire-button">
                {item.text}
              </div>
            );
          case "input":
            return (
              <div key={i} className="wire-input">
                {item.text}
              </div>
            );
          case "list":
            return (
              <div key={i} className="wire-list">
                {item.text.split(/[;\n]/).filter(Boolean).slice(0, 5).map((row, j) => (
                  <div key={j}>
                    <i />
                    <span>{row.trim()}</span>
                  </div>
                ))}
              </div>
            );
          case "tabs":
            return (
              <div key={i} className="wire-tabs">
                {item.text.split(/[;,|\n]/).filter(Boolean).slice(0, 5).map((tab, j) => (
                  <span key={j} className={j === 0 ? "on" : undefined}>
                    {tab.trim()}
                  </span>
                ))}
              </div>
            );
          case "card":
            return (
              <div key={i} className="wire-card">
                {item.text}
              </div>
            );
          default:
            return (
              <div key={i} className="wire-text">
                {item.text}
              </div>
            );
        }
      })}
    </div>
  );
}

/** Макет устройства: рамка телефона, планшета, монитора, браузера или серверной стойки. */
export const DeviceCard = memo(({ data, selected }: NodeProps<AnyCardNode>) => {
  useLang();
  const device = DEVICES.some(([id]) => id === data.device) ? data.device : "phone";
  const screen = data.image ? (
    <ScreenShot name={data.image} />
  ) : data.screen.length > 0 ? (
    <Wireframe items={data.screen} />
  ) : (
    <div className="screen-empty">{t("Пустой экран")}</div>
  );
  return (
    <div className={`device device-${device}${selected ? " selected" : ""}`}>
      <Handle type="target" position={Position.Left} />
      {data.title && <div className="device-title">{data.title}</div>}
      {device === "server" ? (
        <div className="rack">
          {(data.screen.length > 0 ? data.screen : [{ kind: "text", text: t("Сервер") }]).slice(0, 10).map((unit, i) => (
            <div key={i} className="rack-unit">
              <i className="rack-led" />
              <span>{unit.text}</span>
              <b />
              <b />
              <b />
            </div>
          ))}
        </div>
      ) : (
        <div className="device-frame">
          {device === "browser" && (
            <div className="browser-bar">
              <i />
              <i />
              <i />
              <span>{data.url ? data.url.replace(/^https?:\/\//, "") : "example.com"}</span>
            </div>
          )}
          {device === "phone" && <div className="phone-island" />}
          <div className="device-screen">{screen}</div>
          {device === "phone" && <div className="phone-bar" />}
        </div>
      )}
      {device === "desktop" && (
        <>
          <div className="desktop-neck" />
          <div className="desktop-foot" />
        </>
      )}
      <Handle type="source" position={Position.Right} />
    </div>
  );
});

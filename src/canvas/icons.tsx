import { createElement, useEffect, useState, type ReactNode } from "react";

/** Значок блока схемы: рисунок 24×24 штрихом и фирменный оттенок технологии. */
interface Glyph {
  color: string;
  path: ReactNode;
}

const cylinder = (
  <>
    <ellipse cx="12" cy="6" rx="7" ry="2.8" />
    <path d="M5 6v12c0 1.5 3.1 2.8 7 2.8s7-1.3 7-2.8V6" />
    <path d="M5 12c0 1.5 3.1 2.8 7 2.8s7-1.3 7-2.8" />
  </>
);
const queue = (
  <>
    <rect x="3" y="7" width="18" height="10" rx="2" />
    <path d="M8 7v10M12 7v10M16 7v10" />
  </>
);
const box = <rect x="4" y="5" width="16" height="14" rx="2.5" />;

const GLYPHS: Record<string, Glyph> = {
  user: { color: "var(--ink-2)", path: <><circle cx="12" cy="8" r="3.5" /><path d="M5 20c.8-3.6 3.6-5.5 7-5.5s6.2 1.9 7 5.5" /></> },
  web: { color: "#6fb1f5", path: <><rect x="3" y="5" width="18" height="14" rx="2" /><path d="M3 9h18M6 7h.01M8.5 7h.01" /></> },
  mobile: { color: "#6fb1f5", path: <><rect x="7" y="3" width="10" height="18" rx="2" /><path d="M11 18h2" /></> },
  api: { color: "#d9b979", path: <><path d="M8 7l-5 5 5 5M16 7l5 5-5 5M13.5 5l-3 14" /></> },
  gateway: { color: "#d9b979", path: <><path d="M4 20V9l8-5 8 5v11" /><path d="M9 20v-6h6v6M3 20h18" /></> },
  service: { color: "#9887ef", path: <><path d="M12 3l7.8 4.500v9L12 21l-7.8-4.500v-9z" /><circle cx="12" cy="12" r="2.6" /></> },
  server: { color: "var(--ink-2)", path: <><rect x="4" y="4" width="16" height="7" rx="1.8" /><rect x="4" y="13" width="16" height="7" rx="1.8" /><path d="M7.5 7.500h.01M7.5 16.500h.01" /></> },
  function: { color: "#e7a33c", path: <><path d="M13 3L5 13.500h6L10 21l9-11h-6.500z" /></> },
  database: { color: "#6fb1f5", path: cylinder },
  postgres: { color: "#5a9bd8", path: cylinder },
  mysql: { color: "#e7a33c", path: cylinder },
  mongodb: { color: "#4fb46a", path: <><path d="M12 3c3.5 3.6 5 6.6 5 9.5 0 3.3-2 5.5-5 6.5-3-1-5-3.2-5-6.5 0-2.9 1.5-5.9 5-9.500z" /><path d="M12 9v12" /></> },
  clickhouse: { color: "#f2c230", path: <><path d="M5 5v14M9 5v14M13 5v14M17 5v14M20.5 10.500v3" /></> },
  redis: { color: "#e5574b", path: <><path d="M12 4l8 3.5-8 3.5-8-3.500z" /><path d="M4 12l8 3.5 8-3.500M4 16.500L12 20l8-3.5" /></> },
  cache: { color: "#e5574b", path: <><path d="M12 4l8 3.5-8 3.5-8-3.500z" /><path d="M4 12l8 3.5 8-3.500M4 16.500L12 20l8-3.5" /></> },
  kafka: { color: "var(--ink)", path: <><circle cx="7" cy="12" r="2.4" /><circle cx="16.5" cy="6" r="2.2" /><circle cx="16.5" cy="18" r="2.2" /><path d="M9.1 10.800l5.4-3.500M9.1 13.200l5.4 3.5" /></> },
  rabbitmq: { color: "#f4792b", path: <><path d="M5 20V5.500A1.5 1.5 0 016.5 4h1A1.5 1.5 0 019 5.500V10h3V5.500A1.5 1.5 0 0113.5 4h1A1.5 1.5 0 0116 5.500V10h2.500a1.5 1.5 0 011.5 1.500V20z" /><path d="M14 15h2" /></> },
  queue: { color: "#e7a33c", path: queue },
  flux: { color: "#5b8ff0", path: <><path d="M12 3l7 4-7 4-7-4z" /><path d="M5 12l7 4 7-4M8 17.500l4 2.5 4-2.5" /><path d="M12 11v9" /></> },
  kubernetes: { color: "#5b8ff0", path: <><path d="M12 3l7.5 3.6 1.8 8.1-5.1 6.300H7.800l-5.1-6.3 1.8-8.100z" /><circle cx="12" cy="12.5" r="2.2" /><path d="M12 6.500v3.800M6.5 15l3.5-1.500M17.5 15L14 13.5" /></> },
  docker: { color: "#4aa6ea", path: <><path d="M3 12.500h17.500c0 4-3 6.5-8 6.500S4 16.5 3 12.500z" /><path d="M6 12.500v-3h3v3M9 9.500v-3h3v6M12 9.500h3v3" /></> },
  git: { color: "#e5674b", path: <><circle cx="7" cy="6" r="2.2" /><circle cx="7" cy="18" r="2.2" /><circle cx="17" cy="9" r="2.2" /><path d="M7 8.200v7.600M17 11.200c0 3-3.5 3.3-10 4.1" /></> },
  ci: { color: "#4fb46a", path: <><path d="M20 12a8 8 0 01-13.7 5.600M4 12a8 8 0 0113.7-5.6" /><path d="M18 3v4h-4M6 21v-4h4" /></> },
  cloud: { color: "#6fb1f5", path: <><path d="M7 18.500a4 4 0 01-.600-7.950 5.5 5.5 0 0110.7-1.050A4.5 4.5 0 0117.5 18.500z" /></> },
  storage: { color: "#4fb46a", path: <><path d="M4 7l1.8 12.500h12.400L20 7" /><ellipse cx="12" cy="7" rx="8" ry="2.6" /></> },
  file: { color: "var(--ink-2)", path: <><path d="M7 3h7l4 4v14H7z" /><path d="M14 3v4h4M10 13h5M10 16.500h5" /></> },
  search: { color: "#d9b979", path: <><circle cx="11" cy="11" r="6" /><path d="M15.5 15.500L20 20" /></> },
  lock: { color: "#d9b979", path: <><rect x="5" y="11" width="14" height="9" rx="2" /><path d="M8 11V8a4 4 0 018 0v3" /></> },
  monitoring: { color: "#4fb46a", path: <><path d="M4 19V5M4 19h16" /><path d="M7.5 15l3.5-4 3 2.5 4.5-6" /></> },
  bell: { color: "#e7a33c", path: <><path d="M6 16.500V11a6 6 0 0112 0v5.500l1.5 1.500h-15z" /><path d="M10 20.500h4" /></> },
  mail: { color: "#6fb1f5", path: <><rect x="3" y="6" width="18" height="12" rx="2" /><path d="M4 8l8 5.500L20 8" /></> },
  clock: { color: "var(--ink-2)", path: <><circle cx="12" cy="12" r="8" /><path d="M12 7.500V12l3 2" /></> },
  ai: { color: "#d9b979", path: <><path d="M12 4l1.8 5.200L19 11l-5.2 1.800L12 18l-1.8-5.200L5 11l5.2-1.800z" /><path d="M18.5 16l.700 1.8 1.8.700-1.8.700-.700 1.8-.700-1.8-1.8-.700 1.8-.700z" /></> },
  payment: { color: "#4fb46a", path: <><rect x="3" y="6" width="18" height="12" rx="2" /><path d="M3 10h18M7 14.500h4" /></> },
  block: { color: "var(--ink-2)", path: box },
};

const ALIASES: Record<string, string> = {
  db: "database", sql: "database", postgresql: "postgres", pg: "postgres", mongo: "mongodb",
  rabbit: "rabbitmq", amqp: "rabbitmq", mq: "queue", nats: "queue", sqs: "queue",
  k8s: "kubernetes", helm: "kubernetes", fluxcd: "flux", gitops: "flux", argo: "flux", argocd: "flux",
  s3: "storage", minio: "storage", bucket: "storage", browser: "web", frontend: "web", site: "web",
  app: "mobile", phone: "mobile", client: "user", users: "user", auth: "lock", security: "lock",
  backend: "service", microservice: "service", worker: "service", lambda: "function",
  prometheus: "monitoring", grafana: "monitoring", metrics: "monitoring", logs: "file",
  elastic: "search", elasticsearch: "search", github: "git", gitlab: "git", cicd: "ci", pipeline: "ci",
  llm: "ai", model: "ai", cron: "clock", scheduler: "clock", email: "mail", notification: "bell",
  nginx: "gateway", proxy: "gateway", balancer: "gateway", stripe: "payment", memcached: "cache",
};

/** Свои значки, которые важнее одноимённого логотипа: это общие понятия, а не сервисы. */
const GENERIC = new Set([
  "user", "web", "mobile", "api", "gateway", "service", "server", "function", "database", "cache", "queue",
  "ci", "cloud", "storage", "file", "search", "lock", "monitoring", "bell", "mail", "clock", "ai", "payment", "block",
]);

/** Привычные названия → имена в наборе логотипов. */
const BRAND_ALIASES: Record<string, string> = {
  kafka: "apachekafka", postgres: "postgresql", pg: "postgresql", mongo: "mongodb", rabbit: "rabbitmq",
  k8s: "kubernetes", fluxcd: "flux", argocd: "argo", gha: "githubactions", actions: "githubactions",
  gcp: "googlecloud", cassandra: "apachecassandra", spark: "apachespark", airflow: "apacheairflow",
  flink: "apacheflink", pulsar: "apachepulsar", hadoop: "apachehadoop", druid: "apachedruid",
  elastic: "elasticsearch", node: "nodedotjs", nodejs: "nodedotjs", next: "nextdotjs", nextjs: "nextdotjs",
  vue: "vuedotjs", nuxt: "nuxt", golang: "go", js: "javascript", ts: "typescript", tf: "terraform",
  tg: "telegram", s3: "minio", pagerduty: "pagerduty", otel: "opentelemetry", vault: "vault",
  compose: "docker", swarm: "docker", gitlabci: "gitlab", nats: "natsdotio", istio: "istio",
};

export interface IconHit {
  /** Имя, которое записывается в карточку. */
  name: string;
  title: string;
}

interface Brand {
  title: string;
  path: string;
  hex: string;
}

type LucideNode = [string, Record<string, string>][];

interface Library {
  brands: Map<string, Brand>;
  lucide: Map<string, LucideNode>;
}

let library: Library | null = null;
let loading: Promise<Library> | null = null;

/** Наборы значков (логотипы сервисов и общие пиктограммы) подгружаются один раз, отдельно от приложения. */
function loadLibrary(): Promise<Library> {
  loading ??= Promise.all([import("simple-icons"), import("lucide")]).then(([si, lucide]) => {
    const brands = new Map<string, Brand>();
    for (const icon of Object.values(si) as unknown as { slug?: string; title: string; path: string; hex: string }[]) {
      if (icon && typeof icon === "object" && icon.slug) brands.set(icon.slug, icon as Brand);
    }
    const generic = new Map<string, LucideNode>();
    for (const [name, node] of Object.entries(lucide.icons as unknown as Record<string, LucideNode>)) {
      generic.set(name.toLowerCase(), node);
    }
    library = { brands, lucide: generic };
    return library;
  });
  return loading;
}

const norm = (name: string) => name.toLowerCase().replace(/[^a-z0-9]/g, "");

/** Тёмный фирменный цвет на тёмной карточке не виден — заменяем светлым. */
function readable(hex: string): string {
  const n = parseInt(hex, 16);
  const luma = 0.2126 * ((n >> 16) & 255) + 0.7152 * ((n >> 8) & 255) + 0.0722 * (n & 255);
  return luma < 95 ? "var(--ink)" : `#${hex}`;
}

type Found =
  | { kind: "brand"; brand: Brand }
  | { kind: "lucide"; node: LucideNode }
  | { kind: "glyph"; glyph: Glyph };

function find(name: string): Found {
  const key = norm(name);
  const own = GLYPHS[key] ?? GLYPHS[ALIASES[key] ?? ""];
  if (GENERIC.has(key) && own) return { kind: "glyph", glyph: own };
  if (library) {
    const brand = library.brands.get(BRAND_ALIASES[key] ?? key) ?? library.brands.get(`apache${key}`);
    if (brand) return { kind: "brand", brand };
  }
  if (own) return { kind: "glyph", glyph: own };
  const node = library?.lucide.get(key);
  if (node) return { kind: "lucide", node };
  return { kind: "glyph", glyph: GLYPHS.block };
}

/** Поиск значка по части названия: сначала логотипы сервисов, затем общие пиктограммы. */
export async function searchIcons(query: string, limit = 48): Promise<IconHit[]> {
  const lib = await loadLibrary();
  const q = norm(query);
  const hits: IconHit[] = [];
  const rank = (key: string) => (key === q ? 0 : key.startsWith(q) ? 1 : 2);
  const brands = [...lib.brands.entries()]
    .filter(([slug, b]) => q === "" || slug.includes(q) || norm(b.title).includes(q))
    .sort((a, b) => rank(a[0]) - rank(b[0]) || a[0].length - b[0].length);
  for (const [slug, b] of brands.slice(0, limit)) hits.push({ name: slug, title: b.title });
  if (q !== "") {
    const generic = [...lib.lucide.keys()].filter((k) => k.includes(q)).sort((a, b) => rank(a) - rank(b) || a.length - b.length);
    for (const name of generic.slice(0, Math.max(0, limit - hits.length))) hits.push({ name, title: name });
  }
  return hits;
}

/** Сколько значков доступно всего (для подписи в поиске). */
export async function iconCount(): Promise<number> {
  const lib = await loadLibrary();
  return lib.brands.size + lib.lucide.size;
}

/** Значок блока: логотип сервиса из набора, иначе общая пиктограмма. */
export function BlockIcon({ name, size = 22 }: { name: string; size?: number }) {
  const [, setReady] = useState(library !== null);
  useEffect(() => {
    if (library) return;
    let alive = true;
    void loadLibrary().then(() => alive && setReady(true));
    return () => {
      alive = false;
    };
  }, []);
  const found = find(name);
  if (found.kind === "brand") {
    return (
      <span className="block-icon" style={{ color: readable(found.brand.hex) }} aria-hidden>
        <svg viewBox="0 0 24 24" width={size - 2} height={size - 2} fill="currentColor">
          <path d={found.brand.path} />
        </svg>
      </span>
    );
  }
  return (
    <span className="block-icon" style={{ color: found.kind === "glyph" ? found.glyph.color : "var(--ink-2)" }} aria-hidden>
      <svg viewBox="0 0 24 24" width={size} height={size} fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round">
        {found.kind === "glyph" ? found.glyph.path : found.node.map(([tag, attrs], i) => createElement(tag, { ...attrs, key: i }))}
      </svg>
    </span>
  );
}

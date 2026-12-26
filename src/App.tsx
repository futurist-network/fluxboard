import { useEffect, useState } from "react";
import "./App.css";
import { BenchView } from "./bench/BenchView";
import { CanvasView } from "./canvas/CanvasView";
import { benchConfig, inTauri } from "./ipc";
import { invoke } from "@tauri-apps/api/core";
import { t, useLang } from "./i18n";

export default function App() {
  // Замер открывается сам при `FLUXBOARD_BENCH=1` (или `?bench=1` в браузере) и из шапки полотна.
  // В браузере ядра нет, поэтому там доступен только замер.
  const [view, setView] = useState<"loading" | "canvas" | "bench">(inTauri ? "loading" : "bench");

  useEffect(() => {
    if (!inTauri) return;
    benchConfig()
      .then((c) => setView(c.autorun ? "bench" : "canvas"))
      .catch(() => setView("canvas"));
  }, []);

  // Меню значка в трее говорит на языке интерфейса.
  const lang = useLang();
  useEffect(() => {
    if (inTauri) void invoke("tray_labels", { show: t("Открыть Fluxboard"), quit: t("Выход") }).catch(() => {});
  }, [lang]);

  if (view === "loading") return null;
  if (view === "bench") return <BenchView onClose={inTauri ? () => setView("canvas") : undefined} />;
  return <CanvasView onBench={() => setView("bench")} />;
}

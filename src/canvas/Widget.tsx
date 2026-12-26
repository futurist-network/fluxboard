import { memo } from "react";
import { Handle, Position, type Node, type NodeProps } from "@xyflow/react";
import type { CellValue } from "../core";
import { formatDelta, formatNumber, numberOf } from "./format";
import { t, useLang } from "../i18n";

export interface WidgetData extends Record<string, unknown> {
  title: string;
  unit: string;
  /** Значение в выбранном сценарии. */
  value: CellValue | undefined;
  /** Значение в базе — только когда выбран сценарий. */
  base: CellValue | undefined;
  formula: string | undefined;
  /** В выбранном сценарии значение узла переопределено. */
  overridden: boolean;
}

export type WidgetNode = Node<WidgetData, "widget">;

export const Widget = memo(({ id, data, selected }: NodeProps<WidgetNode>) => {
  useLang();
  const { value, base } = data;
  const now = numberOf(value);
  const was = numberOf(base);
  const delta = now !== undefined && was !== undefined && now !== was ? now - was : undefined;
  return (
    <div className={`widget${selected ? " selected" : ""}${data.overridden ? " overridden" : ""}`}>
      <Handle type="target" position={Position.Left} />
      <div className="widget-head">
        <span className="widget-title">{data.title || t("Без названия")}</span>
        <span className="widget-id" title={t("Так на узел ссылаются в формулах")}>
          @{id}
        </span>
      </div>
      {value === undefined ? (
        <div className="widget-value empty">{t("нет значения")}</div>
      ) : "error" in value ? (
        <div className="widget-error" title={value.error.message}>
          {value.error.message}
        </div>
      ) : (
        <div className="widget-value">
          {formatNumber(value.value)} {data.unit && <span>{data.unit}</span>}
        </div>
      )}
      {delta !== undefined && was !== undefined && (
        <div className={`widget-delta ${delta > 0 ? "up" : "down"}`}>
          {t("{delta} к базе ({base})", { delta: formatDelta(delta), base: formatNumber(was) })}
        </div>
      )}
      {data.formula !== undefined && <div className="widget-formula">= {data.formula}</div>}
      <Handle type="source" position={Position.Right} />
    </div>
  );
});

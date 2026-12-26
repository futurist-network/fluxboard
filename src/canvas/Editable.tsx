import { useEffect, useRef, useState } from "react";
import { t } from "../i18n";

interface Props {
  id: string;
  /** Имя свойства узла, которое правится. */
  field: string;
  value: string;
  /** Что показать, пока значение пустое. */
  fallback?: string;
  className: string;
  onPatch?: (id: string, key: string, value: unknown) => void;
}

/**
 * Текст карточки, который правится на месте: двойной щелчок — поле ввода,
 * Enter или щелчок мимо — сохранить, Shift+Enter — новая строка, Esc — отменить.
 */
export function Editable({ id, field, value, fallback, className, onPatch }: Props) {
  const [editing, setEditing] = useState(false);
  const area = useRef<HTMLTextAreaElement>(null);
  const fit = () => {
    const el = area.current;
    if (!el) return;
    el.style.height = "0";
    el.style.height = `${el.scrollHeight}px`;
  };
  useEffect(() => {
    if (!editing) return;
    area.current?.focus();
    area.current?.select();
    fit();
  }, [editing]);

  if (!editing) {
    if (!value && !fallback) return null;
    return (
      <div
        className={className}
        title={onPatch ? t("Двойной щелчок — изменить текст") : undefined}
        onDoubleClick={(e) => {
          if (!onPatch) return;
          e.stopPropagation();
          setEditing(true);
        }}
      >
        {value || fallback}
      </div>
    );
  }
  const finish = (save: boolean) => {
    const next = (area.current?.value ?? "").trim();
    setEditing(false);
    if (save && next !== value) onPatch?.(id, field, next === "" ? null : next);
  };
  return (
    <textarea
      ref={area}
      className={`${className} inline-edit nodrag nopan nowheel`}
      defaultValue={value}
      rows={1}
      aria-label={t("Текст карточки")}
      onInput={fit}
      onBlur={() => finish(true)}
      onDoubleClick={(e) => e.stopPropagation()}
      onKeyDown={(e) => {
        e.stopPropagation();
        if (e.key === "Escape") finish(false);
        else if (e.key === "Enter" && !e.shiftKey) {
          e.preventDefault();
          finish(true);
        }
      }}
    />
  );
}

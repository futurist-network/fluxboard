import { useEffect, useId, useRef, useState } from "react";
import "./Switcher.css";
import { t, useLang } from "../i18n";

export interface SwitcherItem {
  id: string;
  title: string;
  /** Короткая подпись справа: дата, число узлов и т. п. */
  hint?: string;
}

interface Props {
  /** Что переключаем: «Проект», «Сценарий»… Показывается над текущим значением. */
  label: string;
  items: SwitcherItem[];
  currentId: string | null;
  onSelect: (id: string) => void;
  /** Если задано, внизу списка появляется поле «создать». */
  onCreate?: (title: string) => void;
  createPlaceholder?: string;
  /** Если задано, у строки появляется кнопка переименования. */
  onRename?: (id: string, title: string) => void;
  /** Если задано, у строки появляется кнопка удаления (с подтверждением вторым нажатием). */
  onDelete?: (id: string) => void;
  /** Строки, которые нельзя переименовать и удалить (например, «База»). */
  fixedIds?: string[];
  disabled?: boolean;
}

/**
 * Один элемент управления на всё переключение: кнопка с текущим значением,
 * по нажатию — список с отметкой у выбранного и строкой создания нового.
 * Используется и для проектов, и для сценариев.
 */
export function Switcher({
  label,
  items,
  currentId,
  onSelect,
  onCreate,
  createPlaceholder,
  onRename,
  onDelete,
  fixedIds = [],
  disabled,
}: Props) {
  useLang();
  const [open, setOpen] = useState(false);
  const [draft, setDraft] = useState("");
  // Строка в режиме переименования и строка, ждущая подтверждения удаления.
  const [renaming, setRenaming] = useState<{ id: string; title: string } | null>(null);
  const [deleting, setDeleting] = useState<string | null>(null);
  const root = useRef<HTMLDivElement>(null);
  const listId = useId();
  const current = items.find((i) => i.id === currentId);

  useEffect(() => {
    if (!open) {
      setRenaming(null);
      setDeleting(null);
      return;
    }
    const onDown = (e: MouseEvent) => {
      if (!root.current?.contains(e.target as Node)) setOpen(false);
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setOpen(false);
    };
    document.addEventListener("mousedown", onDown);
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("mousedown", onDown);
      document.removeEventListener("keydown", onKey);
    };
  }, [open]);

  const create = () => {
    const title = draft.trim();
    if (!title || !onCreate) return;
    onCreate(title);
    setDraft("");
    setOpen(false);
  };

  return (
    <div className="switcher" ref={root}>
      <button
        type="button"
        className="switcher-button"
        disabled={disabled}
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-controls={listId}
        onClick={() => setOpen((v) => !v)}
      >
        <span className="switcher-label">{label}</span>
        <span className="switcher-current">{current?.title ?? "—"}</span>
        <span className="switcher-caret" aria-hidden>
          ▾
        </span>
      </button>
      {open && (
        <div className="switcher-popup">
          <ul id={listId} role="listbox" aria-label={label}>
            {items.map((item) => {
              const editable = !fixedIds.includes(item.id);
              if (renaming?.id === item.id) {
                return (
                  <li key={item.id}>
                    <form
                      className="switcher-create switcher-rename"
                      onSubmit={(e) => {
                        e.preventDefault();
                        const title = renaming.title.trim();
                        if (title && title !== item.title) onRename?.(item.id, title);
                        setRenaming(null);
                      }}
                    >
                      <input
                        autoFocus
                        value={renaming.title}
                        aria-label={t("Новое название")}
                        onChange={(e) => setRenaming({ id: item.id, title: e.target.value })}
                      />
                      <button type="submit" disabled={!renaming.title.trim()}>
                        {t("Сохранить")}
                      </button>
                    </form>
                  </li>
                );
              }
              return (
                <li key={item.id} role="option" aria-selected={item.id === currentId}>
                  <button
                    type="button"
                    className="switcher-item"
                    onClick={() => {
                      setOpen(false);
                      if (item.id !== currentId) onSelect(item.id);
                    }}
                  >
                    <span className="switcher-check" aria-hidden>
                      {item.id === currentId ? "✓" : ""}
                    </span>
                    <span className="switcher-title">{item.title}</span>
                    {item.hint && <span className="switcher-hint">{item.hint}</span>}
                  </button>
                  {editable && onRename && (
                    <button
                      type="button"
                      className="switcher-action"
                      title={t("Переименовать")}
                      aria-label={t("Переименовать «{name}»", { name: item.title })}
                      onClick={() => {
                        setDeleting(null);
                        setRenaming({ id: item.id, title: item.title });
                      }}
                    >
                      ✎
                    </button>
                  )}
                  {editable &&
                    onDelete &&
                    (deleting === item.id ? (
                      <button
                        type="button"
                        className="switcher-action danger"
                        onClick={() => {
                          setDeleting(null);
                          onDelete(item.id);
                        }}
                      >
                        {t("Удалить?")}
                      </button>
                    ) : (
                      <button
                        type="button"
                        className="switcher-action"
                        title={t("Удалить")}
                        aria-label={t("Удалить «{name}»", { name: item.title })}
                        onClick={() => setDeleting(item.id)}
                      >
                        ✕
                      </button>
                    ))}
                </li>
              );
            })}
            {items.length === 0 && <li className="switcher-empty">{t("Пока пусто")}</li>}
          </ul>
          {onCreate && (
            <form
              className="switcher-create"
              onSubmit={(e) => {
                e.preventDefault();
                create();
              }}
            >
              <input
                value={draft}
                placeholder={createPlaceholder ?? t("Новый…")}
                aria-label={createPlaceholder ?? t("Новый…")}
                onChange={(e) => setDraft(e.target.value)}
              />
              <button type="submit" disabled={!draft.trim()}>
                {t("Создать")}
              </button>
            </form>
          )}
        </div>
      )}
    </div>
  );
}

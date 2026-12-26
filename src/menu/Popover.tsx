import { useEffect, useRef, useState, type ReactNode } from "react";
import "./Switcher.css";

interface Props {
  /** Подпись над значением, как у переключателей («Слои»). */
  label?: string;
  title: string;
  /** Кнопка-действие (синяя) вместо кнопки-переключателя. */
  primary?: boolean;
  disabled?: boolean;
  children: (close: () => void) => ReactNode;
}

/** Кнопка шапки с выпадающим содержимым: закрывается по Escape и щелчку мимо. */
export function Popover({ label, title, primary, disabled, children }: Props) {
  const [open, setOpen] = useState(false);
  const root = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const onDown = (e: MouseEvent) => {
      if (!root.current?.contains(e.target as Node)) setOpen(false);
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setOpen(false);
    };
    // На фазе перехвата: полотно гасит всплытие щелчков, и до документа они не доходят.
    document.addEventListener("pointerdown", onDown, true);
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("pointerdown", onDown, true);
      document.removeEventListener("keydown", onKey);
    };
  }, [open]);

  return (
    <div className="switcher" ref={root}>
      <button
        type="button"
        className={primary ? "popover-primary" : "switcher-button"}
        disabled={disabled}
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={() => setOpen((v) => !v)}
      >
        {label && <span className="switcher-label">{label}</span>}
        <span className="switcher-current">{title}</span>
        <span className="switcher-caret" aria-hidden>
          ▾
        </span>
      </button>
      {open && <div className="switcher-popup popover-body">{children(() => setOpen(false))}</div>}
    </div>
  );
}

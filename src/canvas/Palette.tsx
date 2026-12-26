import { useMemo, useState } from "react";
import { t, useLang } from "../i18n";
import { CATALOG, GROUPS, type CatalogItem } from "./catalog";
import { BlockIcon } from "./icons";

/** Палитра «+ Добавить»: всё, что можно положить на полотно, по группам и с поиском. */
export function Palette({ onPick }: { onPick: (item: CatalogItem) => void }) {
  useLang();
  const [query, setQuery] = useState("");
  const found = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return CATALOG;
    return CATALOG.filter((item) =>
      [item.label, t(item.label), item.hint, t(item.hint), item.group, t(item.group), item.id].some((text) => text.toLowerCase().includes(q)),
    );
  }, [query]);
  return (
    <div className="palette">
      <input
        className="palette-search"
        autoFocus
        value={query}
        placeholder={t("Поиск: стикер, задача, kafka, телефон…")}
        aria-label={t("Поиск блока")}
        onChange={(e) => setQuery(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter" && found.length > 0) onPick(found[0]);
        }}
      />
      <div className="palette-body">
        {found.length === 0 && <div className="palette-none">{t("Ничего не нашлось")}</div>}
        {GROUPS.map((group) => {
          const items = found.filter((item) => item.group === group);
          if (items.length === 0) return null;
          return (
            <section key={group}>
              <div className="palette-group">{t(group)}</div>
              <div className="palette-grid">
                {items.map((item) => (
                  <button key={item.id} type="button" className="palette-item" title={t(item.hint)} onClick={() => onPick(item)}>
                    <i className="palette-glyph">
                      <BlockIcon name={item.glyph} size={18} />
                    </i>
                    <span>
                      <b>{t(item.label)}</b>
                      <small>{t(item.hint)}</small>
                    </span>
                  </button>
                ))}
              </div>
            </section>
          );
        })}
      </div>
    </div>
  );
}

import { useEffect, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { aiChanged, aiCheck, aiKeySet, aiModels, aiSettingsGet, aiSettingsSet, aiStatus, errorText, openUrl, type AiProvider, type AiSettings, type AiStatus } from "../core";
import { LANGS, setLang, t, tk, useLang, type Lang } from "../i18n";
import { powerProfileGet, powerSaverSet } from "../ipc";
import { ACCENTS, MAX_GLASS, setLook, useLook, type Accent, type Mode, type Tone } from "../theme";
import "./Switcher.css";
import "./settings.css";

interface Props {
  onBench: () => void;
  onError: (message: string) => void;
}

type Tab = "general" | "ai" | "system" | "keys";

const TABS: [id: Tab, label: string, icon: ReactNode][] = [
  ["general", tk("Общие"), <path key="g" d="M4 7h10M18 7h2M4 12h3M11 12h9M4 17h12M15 5v4M8 10v4M17 15v4" />],
  ["ai", tk("ИИ"), <path key="a" d="M12 4l1.8 5.2L19 11l-5.2 1.8L12 18l-1.8-5.2L5 11l5.2-1.8zM18.5 16l.7 1.8 1.8.7-1.8.7-.7 1.8-.7-1.8-1.8-.7 1.8-.7z" />],
  ["system", tk("Система"), <path key="s" d="M5 5h14v10H5zM9 19h6M12 15v4" />],
  ["keys", tk("Горячие клавиши"), <path key="k" d="M3 7h18v10H3zM7 11h.01M11 11h.01M15 11h.01M8 14h8" />],
];

const KEYS: [keys: string, what: string][] = [
  [tk("Пробел + мышь"), tk("Двигать полотно")],
  [tk("Колесо"), tk("Масштаб")],
  [tk("Shift + мышь"), tk("Выделить рамкой")],
  [tk("Двойной щелчок по этапу"), tk("Войти внутрь этапа")],
  ["Esc", tk("Выйти из этапа, закрыть окно")],
  ["Ctrl+Z · Ctrl+Shift+Z", tk("Отменить · повторить")],
  ["Ctrl+V", tk("Вставить картинку из буфера")],
  ["Ctrl+C · Ctrl+V", tk("Копировать и вставить карточки")],
  ["Ctrl+D", tk("Дублировать выделенное")],
  ["Ctrl+A", tk("Выделить всё")],
  ["Ctrl+F", tk("Найти на полотне")],
  [tk("Правая кнопка мыши"), tk("Меню действий")],
  ["Delete", tk("Удалить выделенное")],
  ["/", tk("Меню блоков в редакторе текста")],
  ["Ctrl+S", tk("Сохранить текст в редакторе")],
];

const ACCENT_NAMES: Record<Accent, string> = {
  gold: tk("Шампань"),
  blue: tk("Синий"),
  green: tk("Зелёный"),
  violet: tk("Фиолетовый"),
  coral: tk("Коралловый"),
  teal: tk("Бирюзовый"),
};

/** Модели Claude для подсказки в поле; можно вписать и другую. */
const CLAUDE_MODELS = ["claude-opus-5-6", "claude-sonnet-5-6", "claude-haiku-5-5", "claude-fable-5-2"];

/** Известные сервисы с интерфейсом «как у OpenAI»: выбор подставляет адрес. */
const SERVICES: [name: string, url: string][] = [
  ["OpenAI", "https://api.openai.com/v1"],
  ["OpenRouter", "https://openrouter.ai/api/v1"],
  ["Google Gemini", "https://generativelanguage.googleapis.com/v1beta/openai"],
  ["Groq", "https://api.groq.com/openai/v1"],
  ["DeepSeek", "https://api.deepseek.com/v1"],
  ["Mistral", "https://api.mistral.ai/v1"],
  ["Ollama", "http://localhost:11434/v1"],
  ["LM Studio", "http://localhost:1234/v1"],
];

/** Поле ключа: сам ключ после сохранения не показывается, видно только «сохранён». */
function KeyField({ saved, label, onSave }: { saved: boolean; label: string; onSave: (key: string) => void }) {
  const [draft, setDraft] = useState("");
  const [editing, setEditing] = useState(false);
  if (saved && !editing) {
    return (
      <div className="set-line">
        <span className="set-ok">{t("Ключ сохранён")}</span>
        <button type="button" className="set-button" onClick={() => setEditing(true)}>
          {t("Заменить")}
        </button>
        <button type="button" className="set-button" onClick={() => onSave("")}>
          {t("Удалить")}
        </button>
      </div>
    );
  }
  const save = () => {
    if (!draft.trim()) return;
    onSave(draft.trim());
    setDraft("");
    setEditing(false);
  };
  return (
    <div className="set-line">
      <input
        type="password"
        className="set-input"
        value={draft}
        placeholder={t("вставьте ключ")}
        aria-label={label}
        autoComplete="off"
        spellCheck={false}
        onChange={(e) => setDraft(e.target.value)}
        onKeyDown={(e) => e.key === "Enter" && save()}
      />
      <button type="button" className="set-button" disabled={!draft.trim()} onClick={save}>
        {t("Сохранить")}
      </button>
    </div>
  );
}

/** Строка настройки: название и пояснение слева, управление справа. */
function Row({ title, hint, children, stack }: { title: string; hint?: string; children: ReactNode; stack?: boolean }) {
  return (
    <div className={`set-row${stack ? " stack" : ""}`}>
      <div className="set-text">
        <b>{title}</b>
        {hint && <small>{hint}</small>}
      </div>
      <div className="set-control">{children}</div>
    </div>
  );
}

function Toggle({ checked, disabled, label, onChange }: { checked: boolean; disabled?: boolean; label: string; onChange: (v: boolean) => void }) {
  return (
    <button type="button" role="switch" className="set-toggle" aria-checked={checked} aria-label={label} disabled={disabled} onClick={() => onChange(!checked)}>
      <i />
    </button>
  );
}

function Segments<T extends string>({ value, options, label, onChange }: { value: T; options: [T, string][]; label: string; onChange: (v: T) => void }) {
  return (
    <div className="set-seg" role="radiogroup" aria-label={label}>
      {options.map(([id, name]) => (
        <button key={id} type="button" role="radio" aria-checked={value === id} onClick={() => onChange(id)}>
          {name}
        </button>
      ))}
    </div>
  );
}

/** Окно настроек: разделы слева, строки «название — управление» справа. */
export function Settings({ onBench, onError }: Props) {
  const lang = useLang();
  const { look } = useLook();
  const [open, setOpen] = useState(false);
  const [tab, setTab] = useState<Tab>("general");
  // `null` — профиль питания узнать не удалось (нет power-profiles-daemon).
  const [profile, setProfile] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [ai, setAi] = useState<AiSettings | null>(null);
  const [status, setStatus] = useState<AiStatus | null>(null);
  const [models, setModels] = useState<string[]>([]);
  // Проверка подключения: идёт, прошла (ответ ИИ) или не прошла (текст ошибки).
  const [check, setCheck] = useState<{ state: "busy" | "ok" | "fail"; text: string } | null>(null);

  const refreshStatus = () =>
    aiStatus()
      .then(setStatus)
      .catch(() => setStatus(null));

  // Чат просит открыть настройки на разделе ИИ, когда подключения нет.
  useEffect(() => {
    const onAsk = (e: Event) => {
      setTab((e as CustomEvent<Tab>).detail ?? "ai");
      setOpen(true);
    };
    window.addEventListener("fluxboard:settings", onAsk);
    return () => window.removeEventListener("fluxboard:settings", onAsk);
  }, []);

  // Профиль могли сменить и в системе, поэтому перечитываем при каждом открытии.
  useEffect(() => {
    aiSettingsGet()
      .then(setAi)
      .catch(() => setAi(null));
    powerProfileGet()
      .then((p) => setProfile(p || null))
      .catch(() => setProfile(null));
    void refreshStatus();
    setCheck(null);
  }, [open]);

  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setOpen(false);
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [open]);

  /** Сохраняет настройки ИИ; незаконченные поля держим только на экране. */
  const saveAi = (next: AiSettings) => {
    setAi(next);
    setCheck(null);
    if (next.provider === "command" && !next.command.trim()) return;
    if (next.provider === "openai" && (!next.openai_url.trim() || !next.openai_model.trim())) return;
    aiSettingsSet(next)
      .then(() => refreshStatus())
      .then(aiChanged)
      .catch((e) => onError(errorText(e)));
  };

  /** Адрес сервиса сохраняется и без модели: по нему привязан ключ и запрашивается список моделей. */
  const saveUrl = async (next: AiSettings) => {
    setAi(next);
    setModels([]);
    setCheck(null);
    if (!next.openai_url.trim()) return;
    try {
      // Пока модель не выбрана, на диске остаётся прежний провайдер — рабочее подключение не ломаем.
      const stored = await aiSettingsGet();
      await aiSettingsSet(next.openai_model.trim() ? next : { ...stored, openai_url: next.openai_url, openai_model: "" });
      await refreshStatus();
      aiChanged();
    } catch (e) {
      onError(errorText(e));
    }
  };

  const saveKey = (provider: "anthropic" | "openai", key: string) =>
    aiKeySet(provider, key)
      .then(() => refreshStatus())
      .then(() => {
        setCheck(null);
        aiChanged();
      })
      .catch((e) => onError(errorText(e)));

  const loadModels = () =>
    aiModels()
      .then((list) => {
        setModels(list);
        setCheck(list.length ? null : { state: "fail", text: t("Сервис не вернул список моделей — впишите название вручную.") });
      })
      .catch((e) => setCheck({ state: "fail", text: errorText(e) }));

  const runCheck = () => {
    setCheck({ state: "busy", text: "" });
    aiCheck()
      .then((text) => setCheck({ state: "ok", text }))
      .catch((e) => setCheck({ state: "fail", text: errorText(e) }));
  };

  const saver = profile === "power-saver";
  const toggleSaver = async (enabled: boolean) => {
    setBusy(true);
    try {
      setProfile((await powerSaverSet(enabled)) || null);
    } catch (e) {
      onError(errorText(e));
    } finally {
      setBusy(false);
    }
  };

  const body: Record<Tab, ReactNode> = {
    general: (
      <>
        <h3>{t("Общие")}</h3>
        <Row title={t("Язык")} hint={t("Язык интерфейса. ИИ отвечает на выбранном языке.")}>
          <Segments value={lang} options={LANGS as [Lang, string][]} label={t("Язык интерфейса")} onChange={setLang} />
        </Row>
        <Row title={t("Тема оформления")} hint={t("«Как в системе» следует за темой компьютера.")}>
          <Segments<Mode>
            value={look.mode}
            label={t("Тема оформления")}
            options={[
              ["dark", t("Тёмная")],
              ["light", t("Светлая")],
              ["system", t("Как в системе")],
            ]}
            onChange={(mode) => setLook({ mode })}
          />
        </Row>
        <Row title={t("Оттенок")} hint={t("Тон фона и панелей: тёплый мягче для глаз вечером.")}>
          <Segments<Tone>
            value={look.tone}
            label={t("Оттенок")}
            options={[
              ["neutral", t("Нейтральный")],
              ["warm", t("Тёплый")],
              ["cool", t("Холодный")],
            ]}
            onChange={(tone) => setLook({ tone })}
          />
        </Row>
        <Row title={t("Цвет акцента")} hint={t("Цвет кнопок, выделения и ссылок.")}>
          <div className="set-swatches" role="radiogroup" aria-label={t("Цвет акцента")}>
            {ACCENTS.map((accent) => (
              <button
                key={accent}
                type="button"
                role="radio"
                data-accent={accent}
                aria-checked={look.accent === accent}
                aria-label={t(ACCENT_NAMES[accent])}
                title={t(ACCENT_NAMES[accent])}
                onClick={() => setLook({ accent })}
              />
            ))}
          </div>
        </Row>
        <Row title={t("Прозрачность фона")} hint={t("Сквозь полотно виден рабочий стол. Карточки и панели остаются плотными.")}>
          <div className="set-range">
            <input
              type="range"
              min={0}
              max={MAX_GLASS}
              step={5}
              value={look.glass}
              aria-label={t("Прозрачность фона")}
              onChange={(e) => setLook({ glass: Number(e.target.value) })}
            />
            <output>{look.glass}%</output>
          </div>
        </Row>
      </>
    ),
    ai: (
      <>
        <h3>{t("ИИ")}</h3>
        {ai ? (
          <>
            <Row title={t("Подключение")} hint={t("Кто отвечает в чате и правит текст в редакторе. У каждого пользователя оно своё.")} stack>
              <Segments<AiProvider>
                value={ai.provider}
                label={t("Провайдер ИИ")}
                options={[
                  ["claude_code", "Claude Code"],
                  ["anthropic", t("Claude по ключу")],
                  ["openai", t("Другой ИИ")],
                  ["command", t("Своя команда")],
                ]}
                onChange={(provider) => saveAi({ ...ai, provider })}
              />
            </Row>
            {ai.provider === "claude_code" && (
              <p className={`set-note${status && !status.claude_code ? " warn" : ""}`}>
                {status && !status.claude_code
                  ? t("Программа Claude Code на этом компьютере не найдена. Установите её и войдите в свой аккаунт или выберите другое подключение.")
                  : t("Работает через программу Claude Code, установленную на этом компьютере, под вашим входом. Умеет искать в сети.")}{" "}
                <button type="button" className="set-link" onClick={() => void openUrl("https://code.claude.com/docs")}>
                  {t("Как установить")}
                </button>
              </p>
            )}
            {ai.provider === "anthropic" && (
              <>
                <p className="set-note">
                  {t("Claude напрямую по вашему ключу API. Умеет искать в сети и читать страницы. Оплата — по вашему счёту в Claude Console.")}{" "}
                  <button type="button" className="set-link" onClick={() => void openUrl("https://platform.claude.com/settings/keys")}>
                    {t("Где взять ключ")}
                  </button>
                </p>
                <Row title={t("Ключ API")} hint={t("Хранится в хранилище паролей системы, в файлы проекта не попадает.")} stack>
                  <KeyField saved={!!status?.anthropic_key} label={t("Ключ API Claude")} onSave={(key) => void saveKey("anthropic", key)} />
                </Row>
                <Row title={t("Модель")} hint={t("Opus — умнее, Sonnet — быстрее и дешевле, Haiku — самый дешёвый.")} stack>
                  <input
                    type="text"
                    className="set-input"
                    list="claude-models"
                    value={ai.anthropic_model}
                    aria-label={t("Модель Claude")}
                    spellCheck={false}
                    onChange={(e) => setAi({ ...ai, anthropic_model: e.target.value })}
                    onBlur={() => saveAi(ai)}
                  />
                  <datalist id="claude-models">
                    {CLAUDE_MODELS.map((m) => (
                      <option key={m} value={m} />
                    ))}
                  </datalist>
                </Row>
              </>
            )}
            {ai.provider === "openai" && (
              <>
                <p className="set-note">
                  {t("Любой сервис с интерфейсом «как у OpenAI», в том числе модели на вашем компьютере. Искать в сети такое подключение не умеет: ИИ отвечает по своим знаниям.")}
                </p>
                <Row title={t("Сервис")} hint={t("Выберите из списка или впишите свой адрес.")} stack>
                  <div className="set-chips">
                    {SERVICES.map(([name, url]) => (
                      <button key={name} type="button" aria-pressed={ai.openai_url === url} onClick={() => void saveUrl({ ...ai, openai_url: url, openai_model: "" })}>
                        {name}
                      </button>
                    ))}
                  </div>
                  <input
                    type="text"
                    className="set-input"
                    value={ai.openai_url}
                    placeholder="https://…/v1"
                    aria-label={t("Адрес сервиса")}
                    spellCheck={false}
                    onChange={(e) => setAi({ ...ai, openai_url: e.target.value })}
                    onBlur={() => void saveUrl(ai)}
                  />
                </Row>
                <Row title={t("Ключ API")} hint={t("У каждого сервиса свой ключ. Локальным (Ollama, LM Studio) ключ не нужен.")} stack>
                  <KeyField key={ai.openai_url} saved={!!status?.openai_key} label={t("Ключ API сервиса")} onSave={(key) => void saveKey("openai", key)} />
                </Row>
                <Row title={t("Модель")} hint={t("Название модели так, как его пишет сервис.")} stack>
                  <div className="set-line">
                    <input
                      type="text"
                      className="set-input"
                      list="service-models"
                      value={ai.openai_model}
                      placeholder={t("название модели")}
                      aria-label={t("Модель сервиса")}
                      spellCheck={false}
                      onChange={(e) => setAi({ ...ai, openai_model: e.target.value })}
                      onBlur={() => saveAi(ai)}
                    />
                    <button type="button" className="set-button" disabled={!ai.openai_url.trim()} onClick={() => void loadModels()}>
                      {t("Список моделей")}
                    </button>
                  </div>
                  <datalist id="service-models">
                    {models.map((m) => (
                      <option key={m} value={m} />
                    ))}
                  </datalist>
                  {models.length > 0 && (
                    <div className="set-chips models">
                      {models.slice(0, 40).map((m) => (
                        <button key={m} type="button" aria-pressed={ai.openai_model === m} onClick={() => saveAi({ ...ai, openai_model: m })}>
                          {m}
                        </button>
                      ))}
                    </div>
                  )}
                </Row>
              </>
            )}
            {ai.provider === "command" && (
              <Row title={t("Команда")} hint={t("Запрос придёт команде на вход, ответ ждём на выходе в виде JSON.")} stack>
                <input
                  type="text"
                  className="set-input"
                  value={ai.command}
                  placeholder={t("например: ollama run llama3")}
                  aria-label={t("Команда ИИ")}
                  onChange={(e) => setAi({ ...ai, command: e.target.value })}
                  onBlur={() => saveAi(ai)}
                />
              </Row>
            )}
            <Row title={t("Проверка")} hint={t("Короткий настоящий запрос к выбранному ИИ.")}>
              <button type="button" className="set-button" disabled={check?.state === "busy" || !status?.ready} onClick={runCheck}>
                {check?.state === "busy" ? t("Проверяю…") : t("Проверить подключение")}
              </button>
            </Row>
            {check && check.state !== "busy" && (
              <p className={`set-note ${check.state === "ok" ? "good" : "warn"}`} role="status">
                {check.state === "ok" ? t("Работает. Ответ ИИ: {text}", { text: check.text }) : check.text}
              </p>
            )}
            <Row title={t("Скриншоты сайтов")} hint={t("ИИ прикладывает снимок страницы к найденной ссылке.")}>
              <Toggle checked={ai.screenshots} label={t("Скриншоты сайтов")} onChange={(screenshots) => saveAi({ ...ai, screenshots })} />
            </Row>
          </>
        ) : (
          <p className="set-empty">{t("Настройки ИИ недоступны")}</p>
        )}
      </>
    ),
    system: (
      <>
        <h3>{t("Система")}</h3>
        <Row
          title={t("Энергосбережение")}
          hint={
            profile === null
              ? t("Профиль питания системы недоступен")
              : t("Меняет профиль питания всей системы. Полотно рисуется не чаще 30 кадров/с.")
          }
        >
          <Toggle checked={saver} disabled={busy || profile === null} label={t("Энергосбережение")} onChange={(v) => void toggleSaver(v)} />
        </Row>
        <Row title={t("Скорость полотна")} hint={t("Замер кадров в секунду на большом числе карточек.")}>
          <button
            type="button"
            className="set-button"
            onClick={() => {
              setOpen(false);
              onBench();
            }}
          >
            {t("Запустить замер")}
          </button>
        </Row>
      </>
    ),
    keys: (
      <>
        <h3>{t("Горячие клавиши")}</h3>
        <dl className="set-keys">
          {KEYS.map(([keys, what]) => (
            <div key={keys}>
              <dt>{t(what)}</dt>
              <dd>
                <kbd>{t(keys)}</kbd>
              </dd>
            </div>
          ))}
        </dl>
      </>
    ),
  };

  return (
    <div className="switcher settings">
      <button
        type="button"
        className="switcher-button"
        aria-haspopup="dialog"
        aria-label={t("Настройки")}
        title={t("Настройки")}
        aria-expanded={open}
        onClick={() => setOpen((v) => !v)}
      >
        <svg viewBox="0 0 24 24" width="17" height="17" fill="none" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" aria-hidden>
          <path d="M4 7h10M18 7h2M4 12h3M11 12h9M4 17h12M20 17h0" />
          <circle cx="16" cy="7" r="2" />
          <circle cx="9" cy="12" r="2" />
          <circle cx="18" cy="17" r="2" />
        </svg>
        {saver && <span className="settings-badge" title={t("Включено энергосбережение")} />}
      </button>
      {open &&
        // В тело страницы: шапка с размытием фона обрезала бы окно по своим границам.
        createPortal(
          <div className="set-veil" onMouseDown={(e) => e.target === e.currentTarget && setOpen(false)}>
            <div className="set-window" role="dialog" aria-modal="true" aria-label={t("Настройки")}>
              <nav className="set-nav" aria-label={t("Разделы настроек")}>
                <strong>{t("Настройки")}</strong>
                {TABS.map(([id, label, icon]) => (
                  <button key={id} type="button" aria-current={tab === id ? "page" : undefined} onClick={() => setTab(id)}>
                    <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
                      {icon}
                    </svg>
                    {t(label)}
                  </button>
                ))}
                <span className="set-version">Fluxboard</span>
              </nav>
              <section className="set-pane">
                <button type="button" className="set-close" aria-label={t("Закрыть")} title={t("Закрыть")} onClick={() => setOpen(false)}>
                  <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" aria-hidden>
                    <path d="M6 6l12 12M18 6 6 18" />
                  </svg>
                </button>
                {body[tab]}
              </section>
            </div>
          </div>,
          document.body,
        )}
    </div>
  );
}

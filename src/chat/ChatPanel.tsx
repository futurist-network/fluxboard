import { useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { aiAsk, aiCancel, aiStatus, openAiSettings, errorText, chatLoad, chatSave, clipboardImage, imageFiles, IMAGE_TYPES, isPasteKey, saveImageFile, shotData, type AiStep, type CanvasState, type ChatMessage, type SavedImage } from "../core";
import "./chat.css";
import { t, tk, useLang } from "../i18n";

interface Entry extends ChatMessage {
  /** Ход работы ИИ над этим ответом. */
  steps?: AiStep[];
  /** Сколько карточек ответ добавил на полотно. */
  added?: number;
  changed?: number;
  removed?: number;
  failed?: boolean;
  /** Фото, приложенные к сообщению (имена сохранённых файлов). */
  photos?: string[];
}

/** Самое большое число фото в одном запросе. */
const MAX_PHOTOS = 12;

/** Миниатюра сохранённой картинки. */
function Thumb({ name }: { name: string }) {
  const [src, setSrc] = useState<string | null>(null);
  useEffect(() => {
    let alive = true;
    void shotData(name).then(
      (url) => alive && setSrc(url),
      () => {},
    );
    return () => {
      alive = false;
    };
  }, [name]);
  return src ? <img src={src} alt="" draggable={false} /> : <span className="thumb-wait" />;
}

interface Props {
  /** Номер открытого проекта: у каждого проекта своя переписка. */
  project: number | null;
  /** ИИ изменил полотно. */
  onCanvas: (state: CanvasState, added: number) => void;
  /** Выделенные на полотне узлы: ИИ понимает «это» и «эту карточку». */
  selected: string[];
  /** Чем ИИ занят прямо сейчас (`null` — свободен): полотно показывает это у себя. */
  onActivity: (step: AiStep | null) => void;
  onCollapse: () => void;
  /** Свёрнутый вид: одно поле внизу полотна и тающая лента хода работы над ним. */
  compact: boolean;
  onExpand: () => void;
}

const STEP_LABEL: Record<AiStep["kind"], string> = {
  think: tk("Думаю"),
  search: tk("Ищу"),
  read: tk("Читаю"),
  shots: tk("Снимаю"),
  build: tk("Собираю"),
};

const EXAMPLES = [
  tk("Сравни три электросамоката до 500 € для города"),
  tk("Собери картину: как открыть кофейню в Кишинёве"),
  tk("Найди сервисы аренды пауэрбанков и их цены"),
];

// Переписка живёт, пока открыто приложение: по одной на проект.
const threads = new Map<number, Entry[]>();

/** Чат с ИИ: запрос → поиск в сети → карточки и этапы на полотне. */
export function ChatPanel({ project, onCanvas, onActivity, onCollapse, compact, onExpand, selected }: Props) {
  const lang = useLang();
  const [entries, setEntries] = useState<Entry[]>([]);
  const [draft, setDraft] = useState("");
  const [steps, setSteps] = useState<AiStep[]>([]);
  const [busy, setBusy] = useState(false);
  const bottom = useRef<HTMLDivElement>(null);
  const liveSteps = useRef<AiStep[]>([]);
  const [seconds, setSeconds] = useState(0);
  const [photos, setPhotos] = useState<SavedImage[]>([]);
  const [loading, setLoading] = useState(0);
  const [dragOver, setDragOver] = useState(false);
  const [attachError, setAttachError] = useState<string | null>(null);
  const picker = useRef<HTMLInputElement>(null);

  /** Прикладывает картинки к будущему запросу: из буфера, перетаскиванием или через выбор файла. */
  const attach = async (files: File[]) => {
    const room = MAX_PHOTOS - photos.length;
    if (files.length === 0 || project === null) return;
    setAttachError(files.length > room ? t("К запросу можно приложить не больше {n} фото", { n: MAX_PHOTOS }) : null);
    for (const file of files.slice(0, Math.max(room, 0))) {
      setLoading((n) => n + 1);
      try {
        const saved = await saveImageFile(file);
        setPhotos((list) => (list.length < MAX_PHOTOS ? [...list, saved] : list));
      } catch (e) {
        setAttachError(errorText(e));
      } finally {
        setLoading((n) => n - 1);
      }
    }
  };

  /** Общие обработчики поля ввода: вставка из буфера и перетаскивание файлов. */
  const dropZone = {
    onDragOver: (e: React.DragEvent) => {
      if (!e.dataTransfer.types.includes("Files")) return;
      e.preventDefault();
      e.stopPropagation();
      setDragOver(true);
    },
    onDragLeave: () => setDragOver(false),
    onDrop: (e: React.DragEvent) => {
      setDragOver(false);
      const files = imageFiles(e.dataTransfer);
      if (files.length === 0) return;
      e.preventDefault();
      e.stopPropagation();
      void attach(files);
    },
  };
  // Ctrl+V: картинку берём из буфера системы сами — встроенный браузер не всегда отдаёт её странице.
  const pastedAt = useRef(0);
  const onPasteKey = (e: React.KeyboardEvent) => {
    if (!isPasteKey(e) || project === null) return;
    pastedAt.current = Date.now();
    setLoading((n) => n + 1);
    void clipboardImage()
      .then((saved) => {
        if (!saved) return;
        if (photos.length >= MAX_PHOTOS) return setAttachError(t("К запросу можно приложить не больше {n} фото", { n: MAX_PHOTOS }));
        setPhotos((list) => (list.length < MAX_PHOTOS ? [...list, saved] : list));
      })
      .catch((err) => setAttachError(errorText(err)))
      .finally(() => setLoading((n) => n - 1));
  };
  const onPaste = (e: React.ClipboardEvent) => {
    const files = imageFiles(e.clipboardData);
    if (files.length === 0) return; // обычный текст вставляется как всегда
    e.preventDefault();
    // После Ctrl+V картинку уже забрали из буфера системы; здесь — вставка через меню.
    if (Date.now() - pastedAt.current > 800) void attach(files);
  };

  const attachButton = (
    <>
      <input
        ref={picker}
        type="file"
        accept={IMAGE_TYPES.join(",")}
        multiple
        hidden
        onChange={(e) => {
          void attach(Array.from(e.target.files ?? []));
          e.target.value = "";
        }}
      />
      <button
        type="button"
        className="attach"
        title={t("Приложить фото (или вставьте Ctrl+V, или перетащите сюда)")}
        aria-label={t("Приложить фото")}
        disabled={project === null || busy}
        onClick={() => picker.current?.click()}
      >
        <svg viewBox="0 0 24 24" width="17" height="17" fill="none" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
          <path d="M20 11.5l-7.8 7.8a5 5 0 01-7.1-7.1l8.2-8.2a3.4 3.4 0 014.8 4.8l-8.1 8.1a1.8 1.8 0 01-2.5-2.5l7.4-7.4" />
        </svg>
      </button>
    </>
  );

  const tray = (photos.length > 0 || loading > 0 || attachError) && (
    <div className="attached" aria-label={t("Приложенные фото")}>
      {photos.map((photo) => (
        <span key={photo.name} className="attached-item">
          <Thumb name={photo.name} />
          <button
            type="button"
            title={t("Убрать фото")}
            aria-label={t("Убрать фото")}
            onClick={() => setPhotos((list) => list.filter((p) => p.name !== photo.name))}
          >
            ✕
          </button>
        </span>
      ))}
      {loading > 0 && <span className="attached-item thumb-wait" />}
      {attachError && <span className="attached-error">{attachError}</span>}
    </div>
  );
  const canSend = (draft.trim() !== "" || photos.length > 0) && loading === 0 && project !== null;

  // Готово ли подключение ИИ: если нет, вместо молчаливой ошибки показываем, где его настроить.
  const [aiReady, setAiReady] = useState(true);
  useEffect(() => {
    const refresh = () =>
      aiStatus()
        .then((s) => setAiReady(s.ready))
        .catch(() => setAiReady(true));
    void refresh();
    window.addEventListener("fluxboard:ai", refresh);
    return () => window.removeEventListener("fluxboard:ai", refresh);
  }, []);
  const setup = !aiReady && (
    <button type="button" className="chat-setup" onClick={openAiSettings}>
      {t("ИИ не подключён — настроить")}
    </button>
  );

  // Секундомер запроса: видно, что работа идёт, даже когда шаг долго не меняется.
  useEffect(() => {
    if (!busy) return;
    setSeconds(0);
    const timer = setInterval(() => setSeconds((s) => s + 1), 1000);
    return () => clearInterval(timer);
  }, [busy]);

  useEffect(() => {
    onActivity(busy ? (steps[steps.length - 1] ?? { kind: "think", text: t("Разбираю запрос") }) : null);
  }, [busy, steps, onActivity, lang]);

  // Переписка проекта хранится на диске: после перезапуска она на месте.
  useEffect(() => {
    if (project === null) return setEntries([]);
    const known = threads.get(project);
    if (known) return setEntries(known);
    setEntries([]);
    let alive = true;
    void chatLoad(project).then(
      (saved) => {
        if (threads.has(project)) return;
        const loaded = (Array.isArray(saved) ? saved : []).filter(
          (e): e is Entry => !!e && typeof e === "object" && typeof (e as Entry).text === "string" && ["user", "assistant"].includes((e as Entry).role),
        );
        threads.set(project, loaded);
        if (alive) setEntries(loaded);
      },
      () => {},
    );
    return () => {
      alive = false;
    };
  }, [project]);

  useEffect(() => {
    const off = listen<AiStep>("ai-step", (event) => {
      liveSteps.current = [...liveSteps.current, event.payload];
      setSteps(liveSteps.current);
    });
    return () => {
      void off.then((stop) => stop());
    };
  }, []);

  useEffect(() => {
    bottom.current?.scrollIntoView({ block: "end" });
  }, [entries, steps, busy]);

  const push = (target: number, entry: Entry) => {
    const next = [...(threads.get(target) ?? []), entry];
    threads.set(target, next);
    void chatSave(target, next).catch(() => {});
    return next;
  };

  const send = async (text: string) => {
    const sent = photos;
    // Фото без слов — просьба разместить их на полотне.
    const question = text.trim() || (sent.length > 0 ? t("Размести эти фото на полотне там, где они уместны.") : "");
    if (!question || busy || loading > 0 || project === null) return;
    const target = project;
    const history = (threads.get(target) ?? []).map(({ role, text }) => ({ role, text }));
    setEntries(push(target, { role: "user", text: question, photos: sent.map((p) => p.name) }));
    setDraft("");
    setPhotos([]);
    setAttachError(null);
    liveSteps.current = [];
    setSteps([]);
    setBusy(true);
    try {
      const answer = await aiAsk(question, history, selected, sent);
      if (answer.state) onCanvas(answer.state, answer.added);
      const next = push(target, {
        role: "assistant",
        text: answer.reply || (answer.state ? t("Готово.") : t("Ответ пустой.")),
        steps: liveSteps.current,
        added: answer.added,
        changed: answer.changed,
        removed: answer.removed,
      });
      setEntries((shown) => (project === target ? next : shown));
    } catch (e) {
      setEntries(push(target, { role: "assistant", text: errorText(e), steps: liveSteps.current, failed: true }));
    } finally {
      setBusy(false);
      setSteps([]);
    }
  };

  if (compact) {
    const last = entries[entries.length - 1];
    const trail = busy ? steps.slice(-5) : [];
    return (
      <div className={`dock${busy ? " busy" : ""}${dragOver ? " drag" : ""}`} aria-label={t("Запрос к ИИ")} {...dropZone}>
        {(busy || (last && last.role === "assistant")) && (
          <div className="dock-trail" role="status" onClick={onExpand} title={t("Открыть переписку")}>
            {busy ? (
              <>
                {trail.map((step, i) => (
                  <p key={steps.length - trail.length + i} className={i === trail.length - 1 ? "current" : undefined}>
                    <b>{t(STEP_LABEL[step.kind])}</b> {step.text}
                  </p>
                ))}
                <p className="dock-wait">
                  <span className="chat-dots" aria-hidden>
                    <i />
                    <i />
                    <i />
                  </span>
                  {t("{step}… {n} с", { step: t(STEP_LABEL[steps[steps.length - 1]?.kind ?? "think"]), n: seconds })}
                </p>
              </>
            ) : (
              <p className={`dock-reply${last?.failed ? " failed" : ""}`}>{last?.text}</p>
            )}
          </div>
        )}
        {setup}
        {tray}
        <form
          className="dock-form"
          onSubmit={(e) => {
            e.preventDefault();
            void send(draft);
          }}
        >
          <span className={`orb${busy ? " busy" : ""}`} aria-hidden />
          <textarea
            value={draft}
            rows={1}
            placeholder={
              dragOver
                ? t("Отпустите — фото приложится к запросу")
                : selected.length > 0
                  ? t("Что сделать с выделенным ({n})?", { n: selected.length })
                  : t("Что найти и собрать на полотне?")
            }
            aria-label={t("Запрос к ИИ")}
            disabled={project === null}
            onPaste={onPaste}
            onChange={(e) => setDraft(e.target.value)}
            onKeyDown={(e) => {
              onPasteKey(e);
              if (e.key === "Enter" && !e.shiftKey) {
                e.preventDefault();
                void send(draft);
              }
            }}
          />
          {attachButton}
          {busy ? (
            <button type="button" className="dock-stop" title={t("Остановить")} aria-label={t("Остановить")} onClick={() => void aiCancel()}>
              ■
            </button>
          ) : (
            <button type="submit" className="dock-send" title={t("Отправить (Enter)")} aria-label={t("Отправить")} disabled={!canSend}>
              ↑
            </button>
          )}
          <button type="button" className="dock-expand" title={t("Открыть переписку")} aria-label={t("Открыть переписку")} onClick={onExpand}>
            <svg viewBox="0 0 24 24" width="17" height="17" fill="none" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" aria-hidden>
              <rect x="3.5" y="5" width="17" height="14" rx="3" />
              <path d="M9.5 5v14" />
            </svg>
          </button>
        </form>
      </div>
    );
  }

  return (
    <aside className="chat" aria-label={t("Чат с ИИ")}>
      <div className="chat-head">
        <strong>
          <span className={`orb${busy ? " busy" : ""}`} aria-hidden />
          {t("Ассистент")}
        </strong>
        <button type="button" className="chat-collapse" title={t("Свернуть чат")} aria-label={t("Свернуть чат")} onClick={onCollapse}>
          ‹
        </button>
      </div>
      <div className="chat-log">
        {setup}
        {entries.length === 0 && !busy && (
          <div className="chat-intro">
            <strong>{t("Что собрать на полотне?")}</strong>
            <p>{t("Напишите задачу — ИИ найдёт сайты и данные, сократит тексты и разложит картину по этапам.")}</p>
            {EXAMPLES.map((example) => (
              <button key={example} type="button" onClick={() => void send(t(example))}>
                {t(example)}
              </button>
            ))}
          </div>
        )}
        {entries.map((entry, i) => (
          <div key={i} className={`chat-msg ${entry.role}${entry.failed ? " failed" : ""}`}>
            {entry.steps && entry.steps.length > 0 && <Steps steps={entry.steps} done />}
            {entry.photos && entry.photos.length > 0 && (
              <div className="chat-photos">
                {entry.photos.map((name) => (
                  <Thumb key={name} name={name} />
                ))}
              </div>
            )}
            <div className="chat-text">{entry.text}</div>
            {(entry.added || entry.changed || entry.removed) ? (
              <div className="chat-added">
                {[
                  entry.added ? t("добавлено: {n}", { n: entry.added }) : "",
                  entry.changed ? t("изменено: {n}", { n: entry.changed }) : "",
                  entry.removed ? t("убрано: {n}", { n: entry.removed }) : "",
                ]
                  .filter(Boolean)
                  .join(" · ")}
              </div>
            ) : null}
          </div>
        ))}
        {busy && (
          <div className="chat-msg assistant live">
            <Steps steps={steps} />
            <div className="chat-wait">
              <span className="chat-dots" aria-hidden>
                <i />
                <i />
                <i />
              </span>
              {t("{step}… {n} с", { step: t(STEP_LABEL[steps[steps.length - 1]?.kind ?? "think"]), n: seconds })}
            </div>
          </div>
        )}
        <div ref={bottom} />
      </div>
      {tray}
      <form
        className={`chat-form${dragOver ? " drag" : ""}`}
        {...dropZone}
        onSubmit={(e) => {
          e.preventDefault();
          void send(draft);
        }}
      >
        <textarea
          value={draft}
          rows={3}
          placeholder={dragOver ? t("Отпустите — фото приложится к запросу") : t("Что найти и собрать?")}
          aria-label={t("Запрос к ИИ")}
          disabled={project === null}
          onPaste={onPaste}
          onChange={(e) => setDraft(e.target.value)}
          onKeyDown={(e) => {
            onPasteKey(e);
            if (e.key === "Enter" && !e.shiftKey) {
              e.preventDefault();
              void send(draft);
            }
          }}
        />
        <div className="chat-actions">
          {attachButton}
          {busy ? (
            <button type="button" className="stop" onClick={() => void aiCancel()}>
              {t("Остановить")}
            </button>
          ) : (
            <button type="submit" disabled={!canSend}>
              {t("Отправить")}
            </button>
          )}
        </div>
      </form>
    </aside>
  );
}

/** Ход работы: что ИИ искал и читал. У готового ответа список свёрнут. */
function Steps({ steps, done }: { steps: AiStep[]; done?: boolean }) {
  useLang();
  const list = (
    <ol className="chat-steps">
      {steps.map((step, i) => (
        <li key={i} className={!done && i === steps.length - 1 ? "current" : ""}>
          <span>{STEP_LABEL[step.kind] ? t(STEP_LABEL[step.kind]) : step.kind}</span> {step.text}
        </li>
      ))}
    </ol>
  );
  if (!done) return list;
  return (
    <details className="chat-trace">
      <summary>{t("Ход работы: {n}", { n: steps.length })}</summary>
      {list}
    </details>
  );
}

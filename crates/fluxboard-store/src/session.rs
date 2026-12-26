//! Сохраняемая сессия: документ в памяти и файл, которые не расходятся.

use std::path::Path;

use fluxboard_core::{Applied, Document, Op, Session};
use serde::Serialize;

use crate::error::{Result, StoreError};
use crate::ids::{IdCounters, fill_ids};
use crate::store::{
    CompactReport, EntryHeader, EntryKind, History, JournalEntry, NewEntry, ProjectId,
    ProjectInfo, Seq, SkippedSnapshot, SnapshotData, Store, StoreOptions, system_clock,
};

/// Через сколько записей сбрасывать внутреннюю историю ядра (см. [`PersistentSession`]).
const CORE_HISTORY_RESET: u32 = 256;

/// Когда писать снимки.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SnapshotPolicy {
    /// Снимок каждые N записей журнала (в той же транзакции, что и запись).
    /// `None` — по счётчику снимки не пишутся.
    pub every_ops: Option<u32>,
    /// Снимок при закрытии сессии ([`PersistentSession::close`] или `Drop`),
    /// если после последнего снимка были записи.
    pub on_close: bool,
}

impl Default for SnapshotPolicy {
    fn default() -> Self {
        Self { every_ops: Some(200), on_close: true }
    }
}

/// Настройки сохраняемой сессии.
#[derive(Debug, Clone, Default)]
pub struct SessionOptions {
    pub store: StoreOptions,
    /// Какой проект открыть. `None` (по умолчанию) — открытый последним;
    /// в файле без проектов создаётся «Новый проект».
    pub project: Option<ProjectId>,
    pub snapshots: SnapshotPolicy,
}

/// Итог применённой операции.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Committed {
    /// Номер записи журнала. `None` — операция ничего не изменила и в журнал
    /// не попала (как и в историю отмены ядра).
    pub seq: Option<Seq>,
    /// Время записи, мс.
    pub ts_ms: Option<i64>,
    /// Нормализованная операция, обратная к ней и список изменений.
    pub applied: Applied,
}

/// Что произошло при открытии файла.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OpenReport {
    /// Снимок, от которого восстановлен документ (`None` — от пустого полотна).
    pub snapshot_seq: Option<Seq>,
    /// Сколько записей журнала проиграно поверх снимка.
    pub replayed: usize,
    /// Повреждённые снимки, которые пришлось пропустить.
    pub skipped_snapshots: Vec<SkippedSnapshot>,
}

type Clock = Box<dyn FnMut() -> i64 + Send>;

/// Сессия редактирования одного проекта, каждое изменение которой сразу
/// лежит в файле.
///
/// # Проекты
///
/// Сессия работает ровно с одним проектом файла и владеет своим соединением.
/// Переключить проект — значит закрыть сессию ([`PersistentSession::close`]
/// или просто `drop`) и открыть другую на том же файле
/// ([`PersistentSession::open_project`]); открытие — миллисекунды, потому что
/// при закрытии пишется снимок. Журналы проектов не пересекаются: каждая
/// строка журнала и снимка несёт номер проекта, и все запросы сессии
/// ограничены им. Список, создание, переименование и удаление проектов —
/// через [`PersistentSession::store`] или отдельный [`Store`] на том же файле.
///
/// # Порядок действий и расхождение памяти с файлом
///
/// 1. операция применяется к документу в памяти (ядро проверяет её и отдаёт
///    нормализованный вид и обратную операцию — без этого нечего писать);
/// 2. запись журнала (и снимок, если подошёл срок) пишется одной транзакцией;
/// 3. если запись не удалась, изменение в памяти откатывается обратной
///    операцией, а вызывающий получает ошибку. Если не удался и откат,
///    сессия перечитывается из файла; если и это невозможно — помечается
///    испорченной ([`StoreError::Poisoned`]) и больше ничего не меняет.
///
/// Так документ в памяти никогда не опережает файл: всё, что видит
/// пользователь после успешного вызова, уже записано.
///
/// # Отмена и повтор
///
/// Отмена — обычная запись журнала вида `undo`, в которой лежит применённая
/// обратная операция. Журнал поэтому строго линеен: проигрывание — это
/// применение записей по порядку, без особых случаев. Стеки отмены и повтора
/// хранятся как номера записей журнала, попадают в снимки и восстанавливаются
/// при открытии файла: Ctrl+Z работает и после перезапуска.
///
/// Стеки ведёт эта сессия, а не ядро: `fluxboard_core::Session` не позволяет
/// восстановить свою историю. Внутренняя история ядра здесь не используется
/// и периодически сбрасывается, чтобы не расти.
pub struct PersistentSession {
    store: Store,
    project: ProjectId,
    session: Session,
    seq: Seq,
    history: History,
    ids: IdCounters,
    last_snapshot_seq: Seq,
    policy: SnapshotPolicy,
    report: OpenReport,
    clock: Clock,
    since_core_reset: u32,
    poisoned: bool,
    closed: bool,
}

impl std::fmt::Debug for PersistentSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PersistentSession")
            .field("project", &self.project)
            .field("seq", &self.seq)
            .field("history", &self.history)
            .field("poisoned", &self.poisoned)
            .finish_non_exhaustive()
    }
}

impl PersistentSession {
    /// Открывает файл (создаёт, если его нет) на проекте, открытом последним.
    /// В файле без проектов создаётся «Новый проект».
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        Self::open_with(path, SessionOptions::default())
    }

    /// Открывает заданный проект файла. Если проекта нет —
    /// [`StoreError::ProjectNotFound`].
    pub fn open_project(path: impl AsRef<Path>, project: ProjectId) -> Result<Self> {
        Self::open_with(path, SessionOptions { project: Some(project), ..SessionOptions::default() })
    }

    /// То же с настройками.
    pub fn open_with(path: impl AsRef<Path>, options: SessionOptions) -> Result<Self> {
        let store = Store::open_with(path, options.store.clone())?;
        Self::from_store(store, options.project, options.snapshots)
    }

    /// Сессия над базой в памяти — для тестов.
    pub fn open_in_memory(options: SessionOptions) -> Result<Self> {
        let store = Store::open_in_memory_with(options.store.clone())?;
        Self::from_store(store, options.project, options.snapshots)
    }

    /// Сессия над уже открытым хранилищем. `project == None` — проект,
    /// открытый последним, а в файле без проектов — новый «Новый проект».
    ///
    /// Проект отмечается «последним открытым» только после того, как его
    /// удалось прочитать: повреждённый проект не станет тем, с которого
    /// приложение начинает работу.
    pub fn from_store(
        store: Store,
        project: Option<ProjectId>,
        policy: SnapshotPolicy,
    ) -> Result<Self> {
        let project = match project {
            Some(project) => project,
            None => store.last_opened_or_default()?.id,
        };
        let loaded = store.load(project)?;
        let mut this = Self {
            store,
            project,
            session: Session::from_document(loaded.document)
                .map_err(|e| StoreError::Serialize(e.to_string()))?,
            seq: loaded.seq,
            history: loaded.history,
            ids: loaded.ids,
            last_snapshot_seq: loaded.snapshot_seq.unwrap_or(0),
            policy,
            report: OpenReport {
                snapshot_seq: loaded.snapshot_seq,
                replayed: loaded.replayed,
                skipped_snapshots: loaded.skipped_snapshots,
            },
            clock: Box::new(system_clock),
            since_core_reset: 0,
            poisoned: false,
            closed: false,
        };
        this.store.mark_opened(project)?;
        // Свежие снимки оказались повреждены — сразу пишем годный, чтобы
        // следующее открытие не зависело от длинного проигрывания.
        if !this.report.skipped_snapshots.is_empty() {
            this.write_snapshot()?;
        }
        Ok(this)
    }

    /// Подменяет часы (мс от эпохи Unix). Нужна тестам и «машине времени».
    pub fn set_clock(&mut self, clock: impl FnMut() -> i64 + Send + 'static) {
        self.clock = Box::new(clock);
    }

    // ----- Чтение -----

    /// Текущий документ.
    pub fn document(&self) -> &Document {
        self.session.document()
    }

    /// Номер последней записи журнала.
    pub fn seq(&self) -> Seq {
        self.seq
    }

    /// Проект, с которым работает сессия.
    pub fn project(&self) -> ProjectId {
        self.project
    }

    /// Сведения о проекте сессии: название и отметки времени.
    pub fn project_info(&self) -> Result<ProjectInfo> {
        self.store.project(self.project)
    }

    /// Хранилище — для чтения истории напрямую.
    pub fn store(&self) -> &Store {
        &self.store
    }

    /// Что произошло при открытии файла.
    pub fn open_report(&self) -> &OpenReport {
        &self.report
    }

    /// Есть ли что отменять.
    pub fn can_undo(&self) -> bool {
        !self.history.undo.is_empty()
    }

    /// Есть ли что повторять.
    pub fn can_redo(&self) -> bool {
        !self.history.redo.is_empty()
    }

    /// Запись на вершине стека отмены: её откатит следующая отмена.
    pub fn undo_top(&self) -> Option<Seq> {
        self.history.undo.last().copied()
    }

    /// Запись на вершине стека повтора.
    pub fn redo_top(&self) -> Option<Seq> {
        self.history.redo.last().copied()
    }

    /// Глубина стека отмены.
    pub fn undo_len(&self) -> usize {
        self.history.undo.len()
    }

    /// Глубина стека повтора.
    pub fn redo_len(&self) -> usize {
        self.history.redo.len()
    }

    /// Документ сразу после записи `seq` (0 — пустое полотно).
    pub fn document_at(&self, seq: Seq) -> Result<Document> {
        self.store.document_at(self.project, seq)
    }

    /// Документ, каким он был в момент `ts_ms`.
    pub fn document_at_time(&self, ts_ms: i64) -> Result<Document> {
        self.store.document_at_time(self.project, ts_ms)
    }

    /// Записи журнала по возрастанию номера (см. [`Store::entries`]).
    pub fn entries(&self, range: std::ops::RangeInclusive<Seq>, limit: usize) -> Result<Vec<JournalEntry>> {
        self.store.entries(self.project, range, limit)
    }

    /// Лента истории от новых записей к старым (см. [`Store::headers`]).
    pub fn headers(&self, before: Option<Seq>, limit: usize) -> Result<Vec<EntryHeader>> {
        self.store.headers(self.project, before, limit)
    }

    // ----- Изменение -----

    /// Проверяет, применяет и записывает операцию.
    ///
    /// `origin` — кто её прислал («ui», «ai», «voice»…); ядру это безразлично,
    /// но журнал помнит. Отклонённая ядром операция возвращает
    /// [`StoreError::Rejected`] и ничего не пишет. Операция без изменений тоже
    /// ничего не пишет: в ответе `seq == None`.
    pub fn apply(&mut self, op: Op, origin: &str) -> Result<Committed> {
        self.ensure_usable()?;
        let mut ids = self.ids;
        let op = fill_ids(op, self.session.document(), &mut ids);
        let applied = self.session.apply(op).map_err(StoreError::Rejected)?;
        if applied.changes.is_empty() {
            return Ok(Committed { seq: None, ts_ms: None, applied });
        }
        self.commit(EntryKind::Apply, origin, None, applied, ids)
    }

    /// Отменяет последнее действие. `Ok(None)` — отменять нечего.
    pub fn undo(&mut self) -> Result<Option<Committed>> {
        self.undo_as("undo")
    }

    /// Отмена с указанием, кто её запросил (например, «voice»).
    pub fn undo_as(&mut self, origin: &str) -> Result<Option<Committed>> {
        self.step_history(EntryKind::Undo, origin)
    }

    /// Повторяет последнее отменённое действие. `Ok(None)` — повторять нечего.
    pub fn redo(&mut self) -> Result<Option<Committed>> {
        self.redo_as("redo")
    }

    /// Повтор с указанием, кто его запросил.
    pub fn redo_as(&mut self, origin: &str) -> Result<Option<Committed>> {
        self.step_history(EntryKind::Redo, origin)
    }

    /// Отмена и повтор устроены одинаково: применяется столбец `inverse`
    /// записи с вершины стека, а новая запись переезжает в другой стек.
    fn step_history(&mut self, kind: EntryKind, origin: &str) -> Result<Option<Committed>> {
        self.ensure_usable()?;
        let stack = match kind {
            EntryKind::Undo => &self.history.undo,
            _ => &self.history.redo,
        };
        let Some(&target) = stack.last() else {
            return Ok(None);
        };
        let entry = self.store.entry(self.project, target)?;
        let applied = self
            .session
            .apply(entry.inverse)
            .map_err(|source| StoreError::Replay { seq: target, source })?;
        self.commit(kind, origin, Some(target), applied, self.ids).map(Some)
    }

    /// Возвращает полотно к состоянию сразу после записи `seq`, не стирая
    /// историю: откат — это новая запись журнала (пакет обратных операций),
    /// которую, как любую другую, можно отменить.
    ///
    /// Пакет содержит обратные операции всех записей после `seq`, поэтому его
    /// размер растёт с расстоянием отката, а откат через прежние откаты
    /// включает их целиком. Для далёких возвратов это дорогая запись.
    pub fn revert_to(&mut self, seq: Seq, origin: &str) -> Result<Committed> {
        self.ensure_usable()?;
        if seq < 0 || seq > self.seq {
            return Err(StoreError::SeqOutOfRange { seq, head: self.seq });
        }
        let entries = self.store.entries(self.project, seq + 1..=self.seq, usize::MAX)?;
        if entries.len() as i64 != self.seq - seq {
            let floor = entries.first().map_or(self.seq, |e| e.seq - 1);
            return Err(StoreError::HistoryPruned { seq, floor });
        }
        let ops = entries.into_iter().rev().map(|entry| entry.inverse).collect();
        self.apply(Op::Batch { ops }, origin)
    }

    /// Пишет снимок текущего состояния (если его ещё нет).
    pub fn snapshot(&mut self) -> Result<()> {
        self.ensure_usable()?;
        if self.last_snapshot_seq == self.seq {
            return Ok(());
        }
        self.write_snapshot()
    }

    fn write_snapshot(&mut self) -> Result<()> {
        self.store.write_snapshot(
            self.project,
            self.seq,
            SnapshotData { document: self.session.document(), history: &self.history },
        )?;
        self.last_snapshot_seq = self.seq;
        Ok(())
    }

    /// Сжимает журнал (см. [`Store::compact`]) и укорачивает стеки отмены
    /// до новой границы истории.
    pub fn compact(&mut self, before: Seq) -> Result<CompactReport> {
        self.ensure_usable()?;
        let report = self.store.compact(self.project, before)?;
        self.history.forget_up_to(report.floor_seq);
        Ok(report)
    }

    /// Закрывает сессию: снимок (если так велит политика) и перенос WAL
    /// в основной файл. В отличие от `Drop`, сообщает об ошибке.
    pub fn close(mut self) -> Result<()> {
        self.finish()
    }

    fn finish(&mut self) -> Result<()> {
        if self.closed {
            return Ok(());
        }
        self.closed = true;
        if self.poisoned {
            return Ok(());
        }
        if self.policy.on_close && self.seq > self.last_snapshot_seq {
            self.snapshot()?;
        }
        if self.policy.on_close {
            self.store.checkpoint()?;
        }
        Ok(())
    }

    fn ensure_usable(&self) -> Result<()> {
        if self.poisoned { Err(StoreError::Poisoned) } else { Ok(()) }
    }

    /// Записывает уже применённое в памяти изменение; при неудаче откатывает его.
    fn commit(
        &mut self,
        kind: EntryKind,
        origin: &str,
        reverts: Option<Seq>,
        applied: Applied,
        ids: IdCounters,
    ) -> Result<Committed> {
        let seq = self.seq + 1;
        let mut history = self.history.clone();
        history.record(kind, seq, self.store.options().max_undo_depth);
        let snapshot_due = self
            .policy
            .every_ops
            .is_some_and(|every| seq - self.last_snapshot_seq >= Seq::from(every.max(1)));
        let now_ms = (self.clock)();

        let written = self.store.append(
            self.project,
            self.seq,
            now_ms,
            NewEntry { kind, origin, reverts, op: &applied.op, inverse: &applied.inverse },
            ids,
            snapshot_due
                .then(|| SnapshotData { document: self.session.document(), history: &history }),
        );
        match written {
            Ok(appended) => {
                self.seq = seq;
                self.history = history;
                self.ids = ids;
                if snapshot_due {
                    self.last_snapshot_seq = seq;
                }
                self.since_core_reset += 1;
                if self.since_core_reset >= CORE_HISTORY_RESET {
                    self.reset_core_history();
                }
                Ok(Committed { seq: Some(seq), ts_ms: Some(appended.ts_ms), applied })
            }
            Err(error) => {
                // Файл не изменился — возвращаем память к нему.
                if self.session.apply(applied.inverse).is_err() {
                    self.reload();
                }
                Err(error)
            }
        }
    }

    /// Ядро копит собственную историю отмены, которая здесь не нужна.
    /// Пересоздание сессии над тем же документом её сбрасывает.
    fn reset_core_history(&mut self) {
        self.since_core_reset = 0;
        let document = std::mem::take(&mut self.session).into_document();
        match Session::from_document(document) {
            Ok(session) => self.session = session,
            // Документ, собранный операциями ядра, всегда проходит проверку;
            // если всё же нет — восстанавливаемся из файла.
            Err(_) => self.reload(),
        }
    }

    /// Крайняя мера: перечитать состояние из файла.
    fn reload(&mut self) {
        let loaded = self.store.load(self.project).ok().and_then(|loaded| {
            let session = Session::from_document(loaded.document).ok()?;
            Some((session, loaded.seq, loaded.history, loaded.ids, loaded.snapshot_seq))
        });
        match loaded {
            Some((session, seq, history, ids, snapshot_seq)) => {
                self.session = session;
                self.seq = seq;
                self.history = history;
                self.ids = ids;
                self.last_snapshot_seq = snapshot_seq.unwrap_or(0);
                self.since_core_reset = 0;
            }
            None => self.poisoned = true,
        }
    }
}

impl Drop for PersistentSession {
    fn drop(&mut self) {
        // Ошибку здесь вернуть некому: журнал уже записан, пропадёт лишь
        // снимок, и следующее открытие просто проиграет больше записей.
        let _ = self.finish();
    }
}

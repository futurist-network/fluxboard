//! Хранилище: файл SQLite со снимками документа и журналом операций.
//!
//! Хранилище не знает правил полотна: оно пишет и читает строки, а чтобы
//! восстановить документ, проигрывает журнал через [`fluxboard_core::Session`].

use std::ops::RangeInclusive;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use fluxboard_core::{Document, Op, Session};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::error::{Result, StoreError};
use crate::ids::IdCounters;
use crate::schema;

/// Номер записи журнала. Нумерация с 1; 0 — «до первой записи» (пустое полотно).
pub type Seq = i64;

/// Номер проекта в файле. Проект — одно полотно со своим журналом и снимками.
///
/// Номера не выдаются повторно: проект, созданный после удаления другого,
/// получает новый номер.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ProjectId(pub i64);

/// Название проекта, который создаётся сам в пустом файле.
pub const DEFAULT_PROJECT_TITLE: &str = "Новый проект";

/// Настройки соединения с файлом.
#[derive(Debug, Clone)]
pub struct StoreOptions {
    /// Сколько ждать, если файл занят другим соединением.
    pub busy_timeout: Duration,
    /// `true` — `synchronous = FULL`: запись переживает и отключение питания,
    /// но каждая операция ждёт диска. `false` (по умолчанию) — `NORMAL`: при
    /// падении приложения ничего не теряется, при отключении питания могут
    /// пропасть последние операции, но файл остаётся целым.
    pub synchronous_full: bool,
    /// Наибольшая глубина стека отмены.
    pub max_undo_depth: usize,
}

impl Default for StoreOptions {
    fn default() -> Self {
        Self {
            busy_timeout: Duration::from_secs(5),
            synchronous_full: false,
            max_undo_depth: 1000,
        }
    }
}

/// Вид записи журнала.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntryKind {
    /// Обычная операция.
    Apply,
    /// Отмена: в `op` лежит применённая обратная операция.
    Undo,
    /// Повтор отменённого.
    Redo,
}

impl EntryKind {
    /// Значение в столбце `kind`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Apply => "apply",
            Self::Undo => "undo",
            Self::Redo => "redo",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        match text {
            "apply" => Some(Self::Apply),
            "undo" => Some(Self::Undo),
            "redo" => Some(Self::Redo),
            _ => None,
        }
    }
}

/// Запись журнала целиком.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct JournalEntry {
    pub seq: Seq,
    /// Время записи, мс от начала эпохи Unix. По журналу не убывает.
    pub ts_ms: i64,
    pub kind: EntryKind,
    /// Кто прислал операцию: «ui», «ai», «voice», «undo», «redo»…
    pub origin: String,
    /// Для отмены и повтора — номер записи, действие которой обращено.
    pub reverts: Option<Seq>,
    /// Применённая операция в нормализованном виде (все `id` подставлены).
    pub op: Op,
    /// Обратная операция.
    pub inverse: Op,
}

/// Заголовок записи журнала — для ленты истории, без разбора операций.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EntryHeader {
    pub seq: Seq,
    pub ts_ms: i64,
    pub kind: EntryKind,
    pub origin: String,
    pub reverts: Option<Seq>,
    /// Имя операции (`add_node`, `batch`…); `None`, если запись повреждена.
    pub op_name: Option<String>,
}

/// Новая запись журнала.
#[derive(Debug, Clone, Copy)]
pub struct NewEntry<'a> {
    pub kind: EntryKind,
    pub origin: &'a str,
    pub reverts: Option<Seq>,
    pub op: &'a Op,
    pub inverse: &'a Op,
}

/// Стеки отмены и повтора: номера записей журнала, снизу вверх.
///
/// Отменить или повторить — значит применить столбец `inverse` верхней записи
/// соответствующего стека.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct History {
    pub undo: Vec<Seq>,
    pub redo: Vec<Seq>,
}

impl History {
    /// Учитывает новую запись журнала. Эта же функция работает и при живом
    /// редактировании, и при проигрывании журнала, поэтому стеки после
    /// перезапуска совпадают со стеками до него.
    pub fn record(&mut self, kind: EntryKind, seq: Seq, max_undo_depth: usize) {
        match kind {
            EntryKind::Apply => {
                self.undo.push(seq);
                self.redo.clear();
            }
            EntryKind::Undo => {
                self.undo.pop();
                self.redo.push(seq);
            }
            EntryKind::Redo => {
                self.redo.pop();
                self.undo.push(seq);
            }
        }
        if self.undo.len() > max_undo_depth {
            let excess = self.undo.len() - max_undo_depth;
            self.undo.drain(..excess);
        }
    }

    /// Забывает записи с номерами не больше `floor` (они удалены из журнала).
    pub fn forget_up_to(&mut self, floor: Seq) {
        self.undo.retain(|seq| *seq > floor);
        self.redo.retain(|seq| *seq > floor);
    }
}

/// Снимок, который пишется вместе с записью журнала или отдельно.
#[derive(Debug, Clone, Copy)]
pub struct SnapshotData<'a> {
    pub document: &'a Document,
    pub history: &'a History,
}

/// Результат добавления записи.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Appended {
    pub seq: Seq,
    pub ts_ms: i64,
}

/// Снимок, который не удалось прочитать при загрузке.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SkippedSnapshot {
    pub seq: Seq,
    pub message: String,
}

/// Восстановленное состояние проекта.
#[derive(Debug, Clone)]
pub struct Loaded {
    pub document: Document,
    /// Номер записи, после которой документ был именно таким.
    pub seq: Seq,
    /// Стеки отмены и повтора на этот момент.
    pub history: History,
    /// Текущие счётчики идентификаторов полотна (всегда на конец журнала).
    pub ids: IdCounters,
    /// Номер снимка, от которого шло проигрывание (`None` — от пустого полотна).
    pub snapshot_seq: Option<Seq>,
    /// Сколько записей журнала проиграно поверх снимка.
    pub replayed: usize,
    /// Более свежие снимки, которые оказались повреждены и были пропущены.
    pub skipped_snapshots: Vec<SkippedSnapshot>,
}

/// Сведения о проекте — строка переключателя проектов.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProjectInfo {
    pub id: ProjectId,
    /// Название: без пробелов по краям, не пустое. Повторы разрешены.
    pub title: String,
    /// Когда проект создан, мс от начала эпохи Unix.
    pub created_ms: i64,
    /// Когда проект последний раз менялся: запись в журнал или переименование.
    pub updated_ms: i64,
    /// Когда проект последний раз открывали; 0 — ещё ни разу. Значения у
    /// разных проектов не совпадают: открытый позже всегда имеет большее.
    pub last_opened_ms: i64,
    /// Номер последней записи журнала.
    pub head_seq: Seq,
    /// Записи с номерами не больше этого удалены при сжатии.
    pub floor_seq: Seq,
}

/// Сведения о снимке.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SnapshotInfo {
    pub seq: Seq,
    pub ts_ms: i64,
    /// Размер JSON документа в байтах.
    pub bytes: i64,
}

/// Итог сжатия журнала.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct CompactReport {
    /// Новая нижняя граница истории.
    pub floor_seq: Seq,
    pub removed_entries: usize,
    pub removed_snapshots: usize,
}

struct ProjectRow {
    head_seq: Seq,
    floor_seq: Seq,
    last_ts_ms: i64,
    ids: IdCounters,
}

/// Файл SQLite с проектами.
///
/// Одно значение — одно соединение. Соединений с файлом может быть несколько
/// (режим WAL): например, сессия открытого проекта и отдельное хранилище для
/// переключателя проектов.
#[derive(Debug)]
pub struct Store {
    conn: Connection,
    options: StoreOptions,
}

fn to_json<T: Serialize>(value: &T) -> Result<String> {
    serde_json::to_string(value).map_err(|e| StoreError::Serialize(e.to_string()))
}

fn corrupt(seq: Seq, error: impl std::fmt::Display) -> StoreError {
    StoreError::CorruptJournal { seq, message: error.to_string() }
}

fn parse_op(seq: Seq, column: &str, text: rusqlite::Result<String>) -> Result<Op> {
    let text = text.map_err(|e| corrupt(seq, format!("столбец {column}: {e}")))?;
    serde_json::from_str(&text).map_err(|e| corrupt(seq, format!("столбец {column}: {e}")))
}

fn parse_kind(seq: Seq, text: &str) -> Result<EntryKind> {
    EntryKind::parse(text).ok_or_else(|| corrupt(seq, format!("неизвестный вид записи «{text}»")))
}

const PROJECT_COLUMNS: &str =
    "id, title, created_ms, updated_ms, last_opened_ms, head_seq, floor_seq";

fn project_info(row: &rusqlite::Row<'_>) -> rusqlite::Result<ProjectInfo> {
    Ok(ProjectInfo {
        id: ProjectId(row.get(0)?),
        title: row.get(1)?,
        created_ms: row.get(2)?,
        updated_ms: row.get(3)?,
        last_opened_ms: row.get(4)?,
        head_seq: row.get(5)?,
        floor_seq: row.get(6)?,
    })
}

/// Приводит название к хранимому виду: без пробелов по краям, не пустое.
fn clean_title(title: &str) -> Result<&str> {
    let title = title.trim();
    if title.is_empty() { Err(StoreError::EmptyProjectTitle) } else { Ok(title) }
}

fn meta(conn: &Connection, key: &str) -> Result<Option<i64>> {
    Ok(conn
        .query_row("SELECT value FROM file_meta WHERE key = ?1", [key], |row| row.get(0))
        .optional()?)
}

fn set_meta(conn: &Connection, key: &str, value: i64) -> Result<()> {
    conn.execute(
        "INSERT INTO file_meta (key, value) VALUES (?1, ?2)
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )?;
    Ok(())
}

const META_LAST_PROJECT_ID: &str = "last_project_id";
const META_LAST_OPENED: &str = "last_opened_project";

fn insert_project(conn: &Connection, title: &str, now_ms: i64) -> Result<ProjectInfo> {
    // Номер больше всех когда-либо выданных, даже если те проекты удалены.
    let max_id: i64 = conn.query_row("SELECT COALESCE(MAX(id), 0) FROM project", [], |r| r.get(0))?;
    let id = meta(conn, META_LAST_PROJECT_ID)?.unwrap_or(0).max(max_id).saturating_add(1);
    set_meta(conn, META_LAST_PROJECT_ID, id)?;
    conn.execute(
        "INSERT INTO project (id, title, created_ms, updated_ms) VALUES (?1, ?2, ?3, ?3)",
        params![id, title, now_ms],
    )?;
    Ok(ProjectInfo {
        id: ProjectId(id),
        title: title.to_string(),
        created_ms: now_ms,
        updated_ms: now_ms,
        last_opened_ms: 0,
        head_seq: 0,
        floor_seq: 0,
    })
}

fn select_project(conn: &Connection, project: ProjectId) -> Result<Option<ProjectInfo>> {
    Ok(conn
        .query_row(
            &format!("SELECT {PROJECT_COLUMNS} FROM project WHERE id = ?1"),
            [project.0],
            project_info,
        )
        .optional()?)
}

/// Проект, открытый последним: сохранённая отметка, а если того проекта уже
/// нет — тот из оставшихся, который открывали позже других.
fn select_last_opened(conn: &Connection) -> Result<Option<ProjectInfo>> {
    if let Some(id) = meta(conn, META_LAST_OPENED)?
        && let Some(info) = select_project(conn, ProjectId(id))?
    {
        return Ok(Some(info));
    }
    Ok(conn
        .query_row(
            &format!("SELECT {PROJECT_COLUMNS} FROM project {PROJECT_ORDER} LIMIT 1"),
            [],
            project_info,
        )
        .optional()?)
}

const PROJECT_ORDER: &str = "ORDER BY last_opened_ms DESC, created_ms DESC, id DESC";

fn touch_opened(conn: &Connection, project: ProjectId, now_ms: i64) -> Result<ProjectInfo> {
    // Строго больше, чем у любого другого проекта: порядок «кто открыт позже»
    // не зависит ни от совпавших миллисекунд, ни от переведённых назад часов.
    let changed = conn.execute(
        "UPDATE project SET last_opened_ms = MAX(?2,
             (SELECT COALESCE(MAX(last_opened_ms), 0) FROM project WHERE id <> ?1) + 1,
             last_opened_ms)
         WHERE id = ?1",
        params![project.0, now_ms],
    )?;
    if changed == 0 {
        return Err(StoreError::ProjectNotFound { project: project.0 });
    }
    set_meta(conn, META_LAST_OPENED, project.0)?;
    select_project(conn, project)?.ok_or(StoreError::ProjectNotFound { project: project.0 })
}

/// Текущее время, мс от начала эпохи Unix.
pub(crate) fn system_clock() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

fn project_row(conn: &Connection, project: ProjectId) -> Result<ProjectRow> {
    conn.query_row(
        "SELECT head_seq, floor_seq, last_ts_ms, ids FROM project WHERE id = ?1",
        [project.0],
        |row| {
            let ids: String = row.get(3)?;
            Ok(ProjectRow {
                head_seq: row.get(0)?,
                floor_seq: row.get(1)?,
                last_ts_ms: row.get(2)?,
                // Нечитаемые счётчики не беда: занятые номера всё равно пропускаются.
                ids: serde_json::from_str(&ids).unwrap_or_default(),
            })
        },
    )
    .optional()?
    .ok_or(StoreError::ProjectNotFound { project: project.0 })
}

fn insert_snapshot(
    conn: &Connection,
    project: ProjectId,
    seq: Seq,
    ts_ms: i64,
    snapshot: SnapshotData<'_>,
) -> Result<()> {
    conn.prepare_cached(
        "INSERT OR REPLACE INTO snapshot (project_id, seq, ts_ms, document, history)
         VALUES (?1, ?2, ?3, ?4, ?5)",
    )?
    .execute(params![
        project.0,
        seq,
        ts_ms,
        snapshot.document.to_json(),
        to_json(snapshot.history)?
    ])?;
    Ok(())
}

/// Читает снимок: документ проверяется ядром целиком.
fn read_snapshot(
    document: rusqlite::Result<String>,
    history: rusqlite::Result<String>,
) -> std::result::Result<(Session, History), String> {
    let document = document.map_err(|e| e.to_string())?;
    let document = Document::from_json(&document).map_err(|e| e.to_string())?;
    let session = Session::from_document(document).map_err(|e| e.to_string())?;
    let history = history.map_err(|e| e.to_string())?;
    let history = serde_json::from_str(&history).map_err(|e| format!("стеки отмены: {e}"))?;
    Ok((session, history))
}

impl Store {
    /// Открывает файл (создаёт, если его нет) и доводит схему до текущей версии.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        Self::open_with(path, StoreOptions::default())
    }

    /// То же с настройками.
    pub fn open_with(path: impl AsRef<Path>, options: StoreOptions) -> Result<Self> {
        Self::setup(Connection::open(path)?, options)
    }

    /// База в памяти — для тестов.
    pub fn open_in_memory() -> Result<Self> {
        Self::open_in_memory_with(StoreOptions::default())
    }

    /// База в памяти с настройками.
    pub fn open_in_memory_with(options: StoreOptions) -> Result<Self> {
        Self::setup(Connection::open_in_memory()?, options)
    }

    fn setup(conn: Connection, options: StoreOptions) -> Result<Self> {
        conn.busy_timeout(options.busy_timeout)?;
        // WAL: читатели не мешают писателю, запись — одно дописывание в журнал
        // SQLite. Для базы в памяти режим остаётся «memory» — это не ошибка.
        let _mode: String = conn.query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0))?;
        conn.pragma_update(None, "foreign_keys", true)?;
        conn.pragma_update(
            None,
            "synchronous",
            if options.synchronous_full { "FULL" } else { "NORMAL" },
        )?;
        schema::migrate(&conn, schema::MIGRATIONS)?;
        Ok(Self { conn, options })
    }

    /// Настройки, с которыми открыт файл.
    pub fn options(&self) -> &StoreOptions {
        &self.options
    }

    /// Версия схемы в файле.
    pub fn schema_version(&self) -> Result<u32> {
        schema::user_version(&self.conn)
    }

    /// Выполняет `body` в транзакции: либо всё записано, либо ничего.
    fn transaction<T>(&self, begin: &str, body: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        self.conn.execute_batch(begin)?;
        let result = body(&self.conn).and_then(|value| {
            self.conn.execute_batch("COMMIT")?;
            Ok(value)
        });
        if result.is_err() && !self.conn.is_autocommit() {
            let _ = self.conn.execute_batch("ROLLBACK");
        }
        result
    }

    fn write<T>(&self, body: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        // IMMEDIATE: блокировка на запись берётся сразу, а не посреди транзакции.
        self.transaction("BEGIN IMMEDIATE", body)
    }

    fn read<T>(&self, body: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        // Чтение в транзакции видит один согласованный срез файла.
        self.transaction("BEGIN", body)
    }

    // ----- Проекты -----
    //
    // Решения:
    // * одинаковые названия разрешены — проект отличают по номеру, а не по
    //   названию (как «Новый проект» дважды подряд);
    // * последний проект удалить можно: файл без проектов допустим, и
    //   следующее открытие сессии «последнего проекта» создаст «Новый проект».

    /// Проекты файла: открытый последним — первый. Ни разу не открытые идут
    /// в конце, новые раньше старых.
    pub fn list_projects(&self) -> Result<Vec<ProjectInfo>> {
        let mut statement = self
            .conn
            .prepare_cached(&format!("SELECT {PROJECT_COLUMNS} FROM project {PROJECT_ORDER}"))?;
        let rows = statement.query_map([], project_info)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Сведения об одном проекте.
    pub fn project(&self, project: ProjectId) -> Result<ProjectInfo> {
        select_project(&self.conn, project)?
            .ok_or(StoreError::ProjectNotFound { project: project.0 })
    }

    /// Создаёт пустой проект. Название обрезается по краям и не может быть
    /// пустым ([`StoreError::EmptyProjectTitle`]); повторы разрешены.
    /// «Последним открытым» новый проект не становится, пока его не откроют.
    pub fn create_project(&self, title: &str) -> Result<ProjectInfo> {
        self.create_project_at(title, system_clock())
    }

    /// То же с явным временем создания.
    pub fn create_project_at(&self, title: &str, now_ms: i64) -> Result<ProjectInfo> {
        let title = clean_title(title)?;
        self.write(|conn| insert_project(conn, title, now_ms))
    }

    /// Создаёт проект-ветку: новый проект, полотно которого равно состоянию
    /// проекта `source` сразу после записи `seq` (0 — пустое полотно).
    ///
    /// Исходный проект не меняется. История в ветку не переносится: её журнал
    /// пуст, а начальное состояние лежит снимком с номером 0, от которого
    /// ветка и проигрывается. Счётчики идентификаторов наследуются, поэтому
    /// новые объекты ветки не получают номера, уже встречавшиеся в исходном
    /// проекте. Правила для названия те же, что при создании.
    pub fn branch_project(&self, source: ProjectId, seq: Seq, title: &str) -> Result<ProjectInfo> {
        self.branch_project_at(source, seq, title, system_clock())
    }

    /// То же с явным временем создания.
    pub fn branch_project_at(
        &self,
        source: ProjectId,
        seq: Seq,
        title: &str,
        now_ms: i64,
    ) -> Result<ProjectInfo> {
        let title = clean_title(title)?;
        let loaded = self.load_at(source, seq)?;
        let ids = to_json(&loaded.ids)?;
        self.write(|conn| {
            let info = insert_project(conn, title, now_ms)?;
            conn.execute("UPDATE project SET ids = ?2 WHERE id = ?1", params![info.id.0, ids])?;
            insert_snapshot(
                conn,
                info.id,
                0,
                now_ms,
                SnapshotData { document: &loaded.document, history: &History::default() },
            )?;
            Ok(info)
        })
    }

    /// Переименовывает проект. Правила для названия те же, что при создании.
    pub fn rename_project(&self, project: ProjectId, title: &str) -> Result<ProjectInfo> {
        self.rename_project_at(project, title, system_clock())
    }

    /// То же с явным временем изменения.
    pub fn rename_project_at(
        &self,
        project: ProjectId,
        title: &str,
        now_ms: i64,
    ) -> Result<ProjectInfo> {
        let title = clean_title(title)?;
        self.write(|conn| {
            // Прежнее название — не изменение: время правки остаётся прежним.
            conn.execute(
                "UPDATE project SET title = ?2, updated_ms = MAX(updated_ms, ?3)
                 WHERE id = ?1 AND title <> ?2",
                params![project.0, title, now_ms],
            )?;
            select_project(conn, project)?.ok_or(StoreError::ProjectNotFound { project: project.0 })
        })
    }

    /// Удаляет проект вместе с журналом и снимками — одной транзакцией.
    ///
    /// Удалить можно и последний проект. Если проект в это время открыт в
    /// какой-то сессии, её следующая запись вернёт
    /// [`StoreError::ProjectNotFound`]; приложению следует сначала закрыть сессию.
    pub fn delete_project(&self, project: ProjectId) -> Result<()> {
        self.write(|conn| {
            conn.execute("DELETE FROM journal WHERE project_id = ?1", [project.0])?;
            conn.execute("DELETE FROM snapshot WHERE project_id = ?1", [project.0])?;
            let removed = conn.execute("DELETE FROM project WHERE id = ?1", [project.0])?;
            if removed == 0 {
                return Err(StoreError::ProjectNotFound { project: project.0 });
            }
            conn.execute(
                "DELETE FROM file_meta WHERE key = ?1 AND value = ?2",
                params![META_LAST_OPENED, project.0],
            )?;
            Ok(())
        })
    }

    /// Проект, открытый последним, — с него приложение начинает работу.
    /// Если тот проект удалён, это открытый позже других из оставшихся;
    /// `None` — в файле нет проектов.
    pub fn last_opened_project(&self) -> Result<Option<ProjectInfo>> {
        self.read(select_last_opened)
    }

    /// Отмечает проект открытым сейчас: он становится «последним открытым»
    /// и первым в [`Store::list_projects`]. Сессия делает это сама.
    pub fn mark_opened(&self, project: ProjectId) -> Result<ProjectInfo> {
        let now_ms = system_clock();
        self.write(|conn| touch_opened(conn, project, now_ms))
    }

    /// Проект, открытый последним, а в файле без проектов — только что
    /// созданный «Новый проект» ([`DEFAULT_PROJECT_TITLE`]).
    pub fn last_opened_or_default(&self) -> Result<ProjectInfo> {
        let now_ms = system_clock();
        self.write(|conn| match select_last_opened(conn)? {
            Some(info) => Ok(info),
            None => insert_project(conn, DEFAULT_PROJECT_TITLE, now_ms),
        })
    }

    /// Номер последней записи журнала проекта.
    pub fn head_seq(&self, project: ProjectId) -> Result<Seq> {
        Ok(project_row(&self.conn, project)?.head_seq)
    }

    // ----- Запись -----

    /// Дописывает запись в журнал.
    ///
    /// Одна транзакция: номер последней записи и счётчики в `project`, строка
    /// журнала и, если передан, снимок. `expected_head` — номер последней
    /// записи, которую видел вызывающий: если в файле уже другой, возвращается
    /// [`StoreError::Conflict`] и ничего не пишется.
    pub fn append(
        &self,
        project: ProjectId,
        expected_head: Seq,
        now_ms: i64,
        entry: NewEntry<'_>,
        ids: IdCounters,
        snapshot: Option<SnapshotData<'_>>,
    ) -> Result<Appended> {
        let op = to_json(entry.op)?;
        let inverse = to_json(entry.inverse)?;
        let ids = to_json(&ids)?;
        let seq = expected_head + 1;
        self.write(|conn| {
            let ts_ms: Option<i64> = conn
                .prepare_cached(
                    "UPDATE project
                     SET head_seq = ?2, ids = ?3, last_ts_ms = MAX(last_ts_ms, ?4),
                         updated_ms = MAX(updated_ms, last_ts_ms, ?4)
                     WHERE id = ?1 AND head_seq = ?5
                     RETURNING last_ts_ms",
                )?
                .query_row(params![project.0, seq, ids, now_ms, expected_head], |row| row.get(0))
                .optional()?;
            let Some(ts_ms) = ts_ms else {
                let found = project_row(conn, project)?.head_seq;
                return Err(StoreError::Conflict { expected: expected_head, found });
            };
            conn.prepare_cached(
                "INSERT INTO journal (project_id, seq, ts_ms, kind, origin, reverts, op, inverse)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            )?
            .execute(params![
                project.0,
                seq,
                ts_ms,
                entry.kind.as_str(),
                entry.origin,
                entry.reverts,
                op,
                inverse
            ])?;
            if let Some(snapshot) = snapshot {
                insert_snapshot(conn, project, seq, ts_ms, snapshot)?;
            }
            Ok(Appended { seq, ts_ms })
        })
    }

    /// Пишет снимок текущего состояния. `seq` должен быть номером последней
    /// записи журнала: снимок прошлого так записать нельзя.
    pub fn write_snapshot(&self, project: ProjectId, seq: Seq, snapshot: SnapshotData<'_>) -> Result<()> {
        self.write(|conn| {
            let row = project_row(conn, project)?;
            if row.head_seq != seq {
                return Err(StoreError::Conflict { expected: seq, found: row.head_seq });
            }
            insert_snapshot(conn, project, seq, row.last_ts_ms, snapshot)
        })
    }

    // ----- Чтение -----

    /// Текущее состояние проекта: последний годный снимок плюс журнал после него.
    pub fn load(&self, project: ProjectId) -> Result<Loaded> {
        self.reconstruct(project, None)
    }

    /// Состояние проекта сразу после записи `seq` (0 — пустое полотно).
    pub fn load_at(&self, project: ProjectId, seq: Seq) -> Result<Loaded> {
        self.reconstruct(project, Some(seq))
    }

    /// Документ сразу после записи `seq` — «машина времени».
    pub fn document_at(&self, project: ProjectId, seq: Seq) -> Result<Document> {
        Ok(self.load_at(project, seq)?.document)
    }

    /// Номер последней записи, сделанной не позже момента `ts_ms`
    /// (0 — в тот момент полотно было ещё пустым).
    pub fn seq_at_time(&self, project: ProjectId, ts_ms: i64) -> Result<Seq> {
        self.read(|conn| {
            let row = project_row(conn, project)?;
            let seq: Option<Seq> = conn.query_row(
                "SELECT MAX(seq) FROM journal WHERE project_id = ?1 AND ts_ms <= ?2",
                params![project.0, ts_ms],
                |r| r.get(0),
            )?;
            if let Some(seq) = seq {
                return Ok(seq);
            }
            if row.floor_seq == 0 {
                return Ok(0);
            }
            // Журнал до границы сжатия удалён: момент различим, только если
            // он не раньше снимка на самой границе.
            let floor_ts: Option<i64> = conn
                .query_row(
                    "SELECT ts_ms FROM snapshot WHERE project_id = ?1 AND seq = ?2",
                    params![project.0, row.floor_seq],
                    |r| r.get(0),
                )
                .optional()?;
            match floor_ts {
                Some(floor_ts) if floor_ts <= ts_ms => Ok(row.floor_seq),
                _ => Err(StoreError::HistoryPruned { seq: 0, floor: row.floor_seq }),
            }
        })
    }

    /// Документ, каким он был в момент `ts_ms`.
    pub fn document_at_time(&self, project: ProjectId, ts_ms: i64) -> Result<Document> {
        let seq = self.seq_at_time(project, ts_ms)?;
        self.document_at(project, seq)
    }

    fn reconstruct(&self, project: ProjectId, target: Option<Seq>) -> Result<Loaded> {
        let max_undo_depth = self.options.max_undo_depth;
        self.read(|conn| {
            let row = project_row(conn, project)?;
            let target = target.unwrap_or(row.head_seq);
            if target < 0 || target > row.head_seq {
                return Err(StoreError::SeqOutOfRange { seq: target, head: row.head_seq });
            }
            if target < row.floor_seq {
                return Err(StoreError::HistoryPruned { seq: target, floor: row.floor_seq });
            }

            // Основа: самый свежий снимок не позже цели, который проходит
            // проверку. Повреждённые пропускаются — тогда журнал проигрывается
            // от более раннего снимка, просто дольше.
            let mut skipped_snapshots = Vec::new();
            let mut base = None;
            {
                let mut statement = conn.prepare_cached(
                    "SELECT seq, document, history FROM snapshot
                     WHERE project_id = ?1 AND seq <= ?2 AND seq >= ?3 ORDER BY seq DESC",
                )?;
                let mut rows = statement.query(params![project.0, target, row.floor_seq])?;
                while let Some(found) = rows.next()? {
                    let seq: Seq = found.get(0)?;
                    match read_snapshot(found.get(1), found.get(2)) {
                        Ok((session, history)) => {
                            base = Some((seq, session, history));
                            break;
                        }
                        Err(message) => skipped_snapshots.push(SkippedSnapshot { seq, message }),
                    }
                }
            }
            let snapshot_seq = base.as_ref().map(|(seq, ..)| *seq);
            let (base_seq, mut session, mut history) =
                base.unwrap_or_else(|| (0, Session::new(), History::default()));

            // Проигрывание: записи строго по порядку, без пропусков.
            let mut expected = base_seq + 1;
            {
                let mut statement = conn.prepare_cached(
                    "SELECT seq, kind, op FROM journal
                     WHERE project_id = ?1 AND seq > ?2 AND seq <= ?3 ORDER BY seq",
                )?;
                let mut rows = statement.query(params![project.0, base_seq, target])?;
                while let Some(found) = rows.next()? {
                    let seq: Seq = found.get(0)?;
                    if seq != expected {
                        return Err(StoreError::JournalGap { expected, found: Some(seq) });
                    }
                    let kind: String = found.get(1)?;
                    let kind = parse_kind(seq, &kind)?;
                    let op = parse_op(seq, "op", found.get(2))?;
                    session.apply(op).map_err(|source| StoreError::Replay { seq, source })?;
                    history.record(kind, seq, max_undo_depth);
                    expected += 1;
                }
            }
            if expected != target + 1 {
                return Err(StoreError::JournalGap { expected, found: None });
            }
            history.forget_up_to(row.floor_seq);

            Ok(Loaded {
                document: session.into_document(),
                seq: target,
                history,
                ids: row.ids,
                snapshot_seq,
                replayed: (target - base_seq) as usize,
                skipped_snapshots,
            })
        })
    }

    /// Одна запись журнала.
    pub fn entry(&self, project: ProjectId, seq: Seq) -> Result<JournalEntry> {
        let mut entries = self.entries(project, seq..=seq, 1)?;
        match entries.pop() {
            Some(entry) => Ok(entry),
            None => {
                let row = project_row(&self.conn, project)?;
                Err(if seq <= 0 || seq > row.head_seq {
                    StoreError::SeqOutOfRange { seq, head: row.head_seq }
                } else if seq <= row.floor_seq {
                    StoreError::HistoryPruned { seq, floor: row.floor_seq }
                } else {
                    StoreError::JournalGap { expected: seq, found: None }
                })
            }
        }
    }

    /// Записи журнала с номерами из `range` по возрастанию, не больше `limit`.
    /// Следующая страница — `last.seq + 1..=…`.
    pub fn entries(
        &self,
        project: ProjectId,
        range: RangeInclusive<Seq>,
        limit: usize,
    ) -> Result<Vec<JournalEntry>> {
        let mut statement = self.conn.prepare_cached(
            "SELECT seq, ts_ms, kind, origin, reverts, op, inverse FROM journal
             WHERE project_id = ?1 AND seq >= ?2 AND seq <= ?3 ORDER BY seq LIMIT ?4",
        )?;
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        let mut rows = statement.query(params![project.0, range.start(), range.end(), limit])?;
        let mut entries = Vec::new();
        while let Some(row) = rows.next()? {
            let seq: Seq = row.get(0)?;
            let kind: String = row.get(2)?;
            entries.push(JournalEntry {
                seq,
                ts_ms: row.get(1)?,
                kind: parse_kind(seq, &kind)?,
                origin: row.get(3)?,
                reverts: row.get(4)?,
                op: parse_op(seq, "op", row.get(5))?,
                inverse: parse_op(seq, "inverse", row.get(6))?,
            });
        }
        Ok(entries)
    }

    /// Заголовки записей для ленты истории: от новых к старым, не больше
    /// `limit`, начиная с записей старше `before` (`None` — с самой свежей).
    /// Операции не разбираются, поэтому повреждённая запись ленту не ломает.
    pub fn headers(
        &self,
        project: ProjectId,
        before: Option<Seq>,
        limit: usize,
    ) -> Result<Vec<EntryHeader>> {
        let mut statement = self.conn.prepare_cached(
            "SELECT seq, ts_ms, kind, origin, reverts,
                    CASE WHEN json_valid(op) THEN json_extract(op, '$.op') END
             FROM journal
             WHERE project_id = ?1 AND seq < ?2 ORDER BY seq DESC LIMIT ?3",
        )?;
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        let mut rows = statement.query(params![project.0, before.unwrap_or(Seq::MAX), limit])?;
        let mut headers = Vec::new();
        while let Some(row) = rows.next()? {
            let seq: Seq = row.get(0)?;
            let kind: String = row.get(2)?;
            headers.push(EntryHeader {
                seq,
                ts_ms: row.get(1)?,
                kind: parse_kind(seq, &kind)?,
                origin: row.get(3)?,
                reverts: row.get(4)?,
                // Имя — строка; всё остальное считается повреждением.
                op_name: row.get::<_, Option<String>>(5).unwrap_or(None),
            });
        }
        Ok(headers)
    }

    /// Снимки проекта по возрастанию номера.
    pub fn snapshots(&self, project: ProjectId) -> Result<Vec<SnapshotInfo>> {
        let mut statement = self.conn.prepare(
            "SELECT seq, ts_ms, LENGTH(CAST(document AS BLOB)) FROM snapshot
             WHERE project_id = ?1 ORDER BY seq",
        )?;
        let rows = statement.query_map([project.0], |row| {
            Ok(SnapshotInfo { seq: row.get(0)?, ts_ms: row.get(1)?, bytes: row.get(2)? })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    // ----- Сжатие -----

    /// Удаляет историю старше последнего годного снимка с номером не больше
    /// `before`: записи журнала до него включительно и более ранние снимки.
    /// Сам снимок остаётся и становится началом истории. Если годного снимка
    /// нет, ничего не удаляется.
    ///
    /// После сжатия состояния до новой границы недоступны «машине времени»,
    /// а отмена не заходит за границу.
    pub fn compact(&self, project: ProjectId, before: Seq) -> Result<CompactReport> {
        self.write(|conn| {
            let row = project_row(conn, project)?;
            let before = before.min(row.head_seq);
            let mut floor = None;
            {
                let mut statement = conn.prepare(
                    "SELECT seq, document, history FROM snapshot
                     WHERE project_id = ?1 AND seq <= ?2 AND seq > ?3 ORDER BY seq DESC",
                )?;
                let mut rows = statement.query(params![project.0, before, row.floor_seq])?;
                while let Some(found) = rows.next()? {
                    if read_snapshot(found.get(1), found.get(2)).is_ok() {
                        floor = Some(found.get::<_, Seq>(0)?);
                        break;
                    }
                }
            }
            let Some(floor) = floor else {
                return Ok(CompactReport {
                    floor_seq: row.floor_seq,
                    removed_entries: 0,
                    removed_snapshots: 0,
                });
            };
            let removed_entries = conn.execute(
                "DELETE FROM journal WHERE project_id = ?1 AND seq <= ?2",
                params![project.0, floor],
            )?;
            let removed_snapshots = conn.execute(
                "DELETE FROM snapshot WHERE project_id = ?1 AND seq < ?2",
                params![project.0, floor],
            )?;
            conn.execute(
                "UPDATE project SET floor_seq = ?2 WHERE id = ?1",
                params![project.0, floor],
            )?;
            Ok(CompactReport { floor_seq: floor, removed_entries, removed_snapshots })
        })
    }

    /// Переносит накопленное из WAL в основной файл (перед закрытием).
    pub fn checkpoint(&self) -> Result<()> {
        self.conn
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
            .optional()?;
        Ok(())
    }
}

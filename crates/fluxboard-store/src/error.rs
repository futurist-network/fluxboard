//! Ошибки хранилища.

use std::fmt;

use fluxboard_core::OpError;

use crate::Seq;

/// Ошибка хранилища или сохраняемой сессии. Ни одна из них не приводит к панике.
#[derive(Debug)]
pub enum StoreError {
    /// Ошибка SQLite: файл занят, диск переполнен, файл не является базой и т. п.
    Sqlite(rusqlite::Error),
    /// Файл создан более новой версией приложения.
    SchemaTooNew { found: u32, supported: u32 },
    /// Файл — база SQLite, но не файл Fluxboard.
    NotACanvasFile { application_id: i64 },
    /// Проекта с таким номером в файле нет (не было или уже удалён).
    ProjectNotFound { project: i64 },
    /// Название проекта пусто или состоит из одних пробелов.
    EmptyProjectTitle,
    /// Операция отклонена ядром. Ни документ, ни файл не изменились.
    Rejected(OpError),
    /// Запись журнала не читается (повреждён или обрезан JSON, неизвестный вид записи).
    CorruptJournal { seq: Seq, message: String },
    /// В журнале нет записи с ожидаемым номером.
    JournalGap { expected: Seq, found: Option<Seq> },
    /// Запись журнала прочитана, но ядро отказалось её применить.
    Replay { seq: Seq, source: OpError },
    /// Номера записи с таким значением нет: допустимы `0..=head`.
    SeqOutOfRange { seq: Seq, head: Seq },
    /// Запрошено состояние из истории, удалённой при сжатии журнала.
    HistoryPruned { seq: Seq, floor: Seq },
    /// Журнал изменил кто-то другой: в файле уже не та последняя запись.
    Conflict { expected: Seq, found: Seq },
    /// Не удалось превратить операцию в JSON.
    Serialize(String),
    /// Память и файл разошлись, и восстановить сессию из файла не удалось.
    /// Сессию нужно открыть заново.
    Poisoned,
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Sqlite(e) => write!(f, "ошибка базы данных: {e}"),
            Self::SchemaTooNew { found, supported } => write!(
                f,
                "файл создан более новой версией приложения (схема {found}, поддерживается до {supported})"
            ),
            Self::NotACanvasFile { application_id } => write!(
                f,
                "это не файл Fluxboard (метка приложения {application_id:#x})"
            ),
            Self::ProjectNotFound { project } => write!(f, "проект №{project} не найден"),
            Self::EmptyProjectTitle => write!(f, "название проекта не может быть пустым"),
            Self::Rejected(e) => write!(f, "операция отклонена: {e}"),
            Self::CorruptJournal { seq, message } => {
                write!(f, "запись журнала №{seq} повреждена: {message}")
            }
            Self::JournalGap { expected, found: Some(found) } => write!(
                f,
                "в журнале нет записи №{expected} (следующая — №{found}): история удалена или файл повреждён"
            ),
            Self::JournalGap { expected, found: None } => write!(
                f,
                "в журнале нет записи №{expected}: история удалена или файл повреждён"
            ),
            Self::Replay { seq, source } => {
                write!(f, "запись журнала №{seq} не удалось применить: {source}")
            }
            Self::SeqOutOfRange { seq, head } => {
                write!(f, "записи №{seq} нет: в журнале номера от 0 до {head}")
            }
            Self::HistoryPruned { seq, floor } => write!(
                f,
                "состояние на запись №{seq} недоступно: история до №{floor} удалена при сжатии"
            ),
            Self::Conflict { expected, found } => write!(
                f,
                "журнал изменён другой программой: ожидалась последняя запись №{expected}, в файле №{found}"
            ),
            Self::Serialize(message) => write!(f, "не удалось записать операцию: {message}"),
            Self::Poisoned => write!(
                f,
                "сессия повреждена после сбоя сохранения: откройте проект заново"
            ),
        }
    }
}

impl std::error::Error for StoreError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Sqlite(e) => Some(e),
            Self::Rejected(e) | Self::Replay { source: e, .. } => Some(e),
            _ => None,
        }
    }
}

impl From<rusqlite::Error> for StoreError {
    fn from(e: rusqlite::Error) -> Self {
        Self::Sqlite(e)
    }
}

/// Результат операций хранилища.
pub type Result<T> = std::result::Result<T, StoreError>;

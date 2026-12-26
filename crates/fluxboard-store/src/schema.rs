//! Схема базы и миграции.
//!
//! Версия схемы хранится в `PRAGMA user_version`. Миграция №N переводит базу
//! с версии N-1 на N; каждая выполняется в своей транзакции вместе с записью
//! новой версии, поэтому прерванная миграция не оставляет базу «между версиями».

use rusqlite::Connection;

use crate::error::{Result, StoreError};

/// Метка файла (`PRAGMA application_id`): «JCNV».
pub const APPLICATION_ID: i64 = 0x4A43_4E56;

/// Миграции по порядку. Новые добавляются только в конец.
pub const MIGRATIONS: &[&str] = &[
    // Версия 1.
    r#"
    CREATE TABLE canvas (
        id          INTEGER PRIMARY KEY,
        name        TEXT    NOT NULL DEFAULT '',
        created_ms  INTEGER NOT NULL,
        -- Номер последней записи журнала; 0 — журнал пуст.
        head_seq    INTEGER NOT NULL DEFAULT 0 CHECK (head_seq >= 0),
        -- Время последней записи: время в журнале не убывает.
        last_ts_ms  INTEGER NOT NULL DEFAULT 0,
        -- Записи с номерами <= floor_seq удалены при сжатии.
        floor_seq   INTEGER NOT NULL DEFAULT 0 CHECK (floor_seq >= 0),
        -- Счётчики выдачи идентификаторов (JSON).
        ids         TEXT    NOT NULL DEFAULT '{}'
    ) STRICT;

    CREATE TABLE journal (
        canvas_id   INTEGER NOT NULL REFERENCES canvas(id) ON DELETE CASCADE,
        seq         INTEGER NOT NULL CHECK (seq > 0),
        ts_ms       INTEGER NOT NULL,
        kind        TEXT    NOT NULL CHECK (kind IN ('apply', 'undo', 'redo')),
        origin      TEXT    NOT NULL,
        -- Для undo/redo: номер записи, действие которой обращено.
        reverts     INTEGER,
        -- Применённая операция в нормализованном виде и обратная к ней (JSON).
        op          TEXT    NOT NULL,
        inverse     TEXT    NOT NULL,
        PRIMARY KEY (canvas_id, seq)
    ) STRICT;
    CREATE INDEX journal_by_time ON journal (canvas_id, ts_ms, seq);

    CREATE TABLE snapshot (
        canvas_id   INTEGER NOT NULL REFERENCES canvas(id) ON DELETE CASCADE,
        -- Снимок — состояние сразу после записи журнала с этим номером.
        seq         INTEGER NOT NULL CHECK (seq >= 0),
        ts_ms       INTEGER NOT NULL,
        document    TEXT    NOT NULL,
        -- Стеки отмены и повтора на этот момент: {"undo":[seq…],"redo":[seq…]}.
        history     TEXT    NOT NULL,
        PRIMARY KEY (canvas_id, seq)
    ) STRICT;
    "#,
    // Версия 2: несколько проектов в файле. «Полотно» в схеме становится
    // «проектом»; ссылки из journal и snapshot SQLite переписывает сам.
    r#"
    ALTER TABLE canvas RENAME TO project;
    ALTER TABLE project RENAME COLUMN name TO title;
    -- Последнее изменение: запись в журнал или переименование.
    ALTER TABLE project ADD COLUMN updated_ms INTEGER NOT NULL DEFAULT 0;
    -- Последнее открытие; 0 — проект ещё не открывали.
    ALTER TABLE project ADD COLUMN last_opened_ms INTEGER NOT NULL DEFAULT 0;
    UPDATE project SET
        updated_ms = MAX(created_ms, last_ts_ms),
        last_opened_ms = MAX(created_ms, last_ts_ms),
        title = CASE WHEN TRIM(title) = '' THEN 'Новый проект' ELSE TRIM(title) END;
    ALTER TABLE journal RENAME COLUMN canvas_id TO project_id;
    ALTER TABLE snapshot RENAME COLUMN canvas_id TO project_id;

    -- Числовые сведения о файле целиком:
    --   last_project_id     — наибольший выданный номер проекта (номера не повторяются);
    --   last_opened_project — проект, открытый последним.
    CREATE TABLE file_meta (
        key    TEXT    PRIMARY KEY,
        value  INTEGER NOT NULL
    ) STRICT, WITHOUT ROWID;
    INSERT INTO file_meta (key, value)
        SELECT 'last_project_id', COALESCE(MAX(id), 0) FROM project;
    "#,
];

/// Версия схемы, с которой умеет работать эта сборка.
pub const SCHEMA_VERSION: u32 = MIGRATIONS.len() as u32;

/// Читает версию схемы из файла.
pub fn user_version(conn: &Connection) -> Result<u32> {
    let version: i64 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
    Ok(u32::try_from(version).unwrap_or(u32::MAX))
}

/// Доводит схему до последней версии списком `migrations`.
///
/// Файл с версией новее известной не трогается: возвращается
/// [`StoreError::SchemaTooNew`].
pub fn migrate(conn: &Connection, migrations: &[&str]) -> Result<()> {
    let supported = migrations.len() as u32;
    let found = user_version(conn)?;
    if found > supported {
        return Err(StoreError::SchemaTooNew { found, supported });
    }
    let application_id: i64 = conn.pragma_query_value(None, "application_id", |row| row.get(0))?;
    if application_id != 0 && application_id != APPLICATION_ID {
        return Err(StoreError::NotACanvasFile { application_id });
    }
    for (index, sql) in migrations.iter().enumerate().skip(found as usize) {
        let script = format!(
            "BEGIN IMMEDIATE;\n{sql}\nPRAGMA application_id = {APPLICATION_ID};\nPRAGMA user_version = {};\nCOMMIT;",
            index + 1
        );
        if let Err(error) = conn.execute_batch(&script) {
            if !conn.is_autocommit() {
                let _ = conn.execute_batch("ROLLBACK");
            }
            return Err(error.into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const V1: &str = "CREATE TABLE a (x INTEGER);";
    const V2: &str = "ALTER TABLE a ADD COLUMN y INTEGER NOT NULL DEFAULT 7; INSERT INTO a (x) VALUES (1);";

    #[test]
    fn migrations_run_step_by_step_and_only_once() {
        let conn = Connection::open_in_memory().unwrap();
        migrate(&conn, &[V1]).unwrap();
        assert_eq!(user_version(&conn).unwrap(), 1);
        conn.execute("INSERT INTO a (x) VALUES (5)", []).unwrap();

        // Старый файл открыт новой сборкой: выполняется только недостающий шаг.
        migrate(&conn, &[V1, V2]).unwrap();
        assert_eq!(user_version(&conn).unwrap(), 2);
        let rows: Vec<(i64, i64)> = conn
            .prepare("SELECT x, y FROM a ORDER BY x")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(rows, vec![(1, 7), (5, 7)]);

        // Повторный запуск ничего не делает.
        migrate(&conn, &[V1, V2]).unwrap();
        assert_eq!(user_version(&conn).unwrap(), 2);
        let count: i64 = conn.query_row("SELECT COUNT(*) FROM a", [], |r| r.get(0)).unwrap();
        assert_eq!(count, 2);
    }

    #[test]
    fn failed_migration_leaves_previous_version_intact() {
        let conn = Connection::open_in_memory().unwrap();
        migrate(&conn, &[V1]).unwrap();
        let broken = "CREATE TABLE b (x INTEGER); INSERT INTO missing VALUES (1);";
        assert!(matches!(migrate(&conn, &[V1, broken]), Err(StoreError::Sqlite(_))));
        assert_eq!(user_version(&conn).unwrap(), 1);
        assert!(conn.is_autocommit());
        // Таблица из неудавшейся миграции откатилась вместе с ней.
        let tables: i64 = conn
            .query_row("SELECT COUNT(*) FROM sqlite_master WHERE name = 'b'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(tables, 0);
    }

    #[test]
    fn newer_schema_is_refused() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("PRAGMA user_version = 9").unwrap();
        match migrate(&conn, &[V1]) {
            Err(StoreError::SchemaTooNew { found: 9, supported: 1 }) => {}
            other => panic!("ожидалась SchemaTooNew, получено {other:?}"),
        }
    }
}

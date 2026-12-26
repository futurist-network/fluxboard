//! Повреждённый файл: любая поломка — значение ошибки, а не паника.

mod common;

use common::{TempDb, assert_power_bank, build_power_bank, op, options};
use fluxboard_store::{PersistentSession, SCHEMA_VERSION, Store, StoreError};
use serde_json::json;

/// Модель пауэрбанков в файле; возвращает JSON документа.
/// `every_ops` / `on_close` задают, какие снимки останутся в файле.
fn power_bank_file(db: &TempDb, every_ops: Option<u32>, on_close: bool) -> String {
    let mut s = PersistentSession::open_with(db.path(), options(every_ops, on_close)).unwrap();
    build_power_bank(&mut s);
    s.document().to_json()
}

fn exec(db: &TempDb, sql: &str) {
    let changed = db.raw().execute(sql, []).unwrap();
    assert!(changed > 0, "запрос ничего не изменил: {sql}");
}

#[test]
fn truncated_journal_json_is_reported_with_its_seq() {
    let db = TempDb::new("truncated-op");
    power_bank_file(&db, None, false);
    // Запись №3 (ответ ИИ) обрезана посередине, как при сбое записи.
    exec(&db, "UPDATE journal SET op = substr(op, 1, length(op) / 2) WHERE seq = 3");

    let error = PersistentSession::open(db.path()).unwrap_err();
    match &error {
        StoreError::CorruptJournal { seq: 3, message } => assert!(message.contains("op"), "{message}"),
        other => panic!("ожидалась CorruptJournal, получено {other:?}"),
    }
    assert!(error.to_string().contains("№3"));

    // Хранилище при этом открывается: лента истории и целые части читаются.
    let store = Store::open(db.path()).unwrap();
    let project = store.last_opened_project().unwrap().unwrap().id;
    let headers = store.headers(project, None, 10).unwrap();
    assert_eq!(headers.len(), 5);
    assert_eq!(headers[2].seq, 3);
    assert_eq!(headers[2].op_name, None, "повреждённая запись — без имени операции");
    assert_eq!(headers[4].op_name.as_deref(), Some("add_node"));
    assert_eq!(store.document_at(project, 2).unwrap().nodes().len(), 2);
    assert!(matches!(store.document_at(project, 3), Err(StoreError::CorruptJournal { seq: 3, .. })));
    assert!(matches!(store.entries(project, 1..=5, 10), Err(StoreError::CorruptJournal { seq: 3, .. })));
    assert_eq!(store.entries(project, 1..=2, 10).unwrap().len(), 2);
}

#[test]
fn garbage_and_foreign_json_in_the_journal() {
    for (garbage, name) in [
        ("", "пусто"),
        ("not json", "не JSON"),
        ("{\"op\": \"fly_to_moon\"}", "неизвестная операция"),
        ("[1, 2, 3]", "не объект"),
        ("{\"op\": \"add_node\"}", "нет обязательных полей"),
    ] {
        let db = TempDb::new("garbage-op");
        power_bank_file(&db, None, false);
        db.raw().execute("UPDATE journal SET op = ?1 WHERE seq = 2", [garbage]).unwrap();
        let error = PersistentSession::open(db.path()).unwrap_err();
        assert!(matches!(error, StoreError::CorruptJournal { seq: 2, .. }), "{name}: {error:?}");
    }
}

#[test]
fn readable_but_inapplicable_entry_is_a_replay_error() {
    let db = TempDb::new("replay");
    power_bank_file(&db, None, false);
    // Корректная по форме операция, которую ядро применить не может.
    exec(&db, r#"UPDATE journal SET op = '{"op":"remove_node","id":"ghost"}' WHERE seq = 4"#);
    let error = PersistentSession::open(db.path()).unwrap_err();
    assert!(matches!(error, StoreError::Replay { seq: 4, .. }), "{error:?}");
    assert!(error.to_string().contains("ghost"));
}

#[test]
fn missing_journal_rows_are_a_gap() {
    let db = TempDb::new("gap");
    power_bank_file(&db, None, false);
    exec(&db, "DELETE FROM journal WHERE seq = 2");
    let error = PersistentSession::open(db.path()).unwrap_err();
    assert!(matches!(error, StoreError::JournalGap { expected: 2, found: Some(3) }), "{error:?}");

    // Обрезан хвост журнала, а номер последней записи остался прежним.
    let db = TempDb::new("gap-tail");
    power_bank_file(&db, None, false);
    exec(&db, "DELETE FROM journal WHERE seq >= 4");
    let error = PersistentSession::open(db.path()).unwrap_err();
    assert!(matches!(error, StoreError::JournalGap { expected: 4, found: None }), "{error:?}");
}

#[test]
fn snapshot_hides_old_corruption_but_time_machine_reports_it() {
    let db = TempDb::new("old-corruption");
    // Снимок при закрытии стоит на записи №5.
    let expected = power_bank_file(&db, None, true);
    exec(&db, "UPDATE journal SET op = '{' WHERE seq = 2");

    let s = PersistentSession::open(db.path()).unwrap();
    assert_eq!(s.document().to_json(), expected);
    assert_eq!(s.open_report().snapshot_seq, Some(5));
    assert!(matches!(s.document_at(3), Err(StoreError::CorruptJournal { seq: 2, .. })));
    assert_eq!(s.document_at(1).unwrap().nodes().len(), 1);
    assert_eq!(s.document_at(5).unwrap().to_json(), expected);
}

#[test]
fn corrupt_inverse_fails_undo_without_damaging_the_session() {
    let db = TempDb::new("corrupt-inverse");
    let expected = power_bank_file(&db, None, true);
    exec(&db, "UPDATE journal SET inverse = substr(inverse, 1, 7) WHERE seq = 5");

    let mut s = PersistentSession::open(db.path()).unwrap();
    let error = s.undo().unwrap_err();
    assert!(matches!(error, StoreError::CorruptJournal { seq: 5, .. }), "{error:?}");
    // Ничего не изменилось и не записано; сессией можно пользоваться дальше.
    assert_eq!(s.document().to_json(), expected);
    assert_eq!((s.seq(), s.undo_len()), (5, 5));
    s.apply(op(json!({"op": "set_prop", "id": "price", "key": "value", "value": 25})), "ui").unwrap();
    s.undo().unwrap().unwrap();
    assert_eq!(s.document().to_json(), expected);
    // Откат назад через ту же запись — та же ошибка.
    assert!(matches!(s.revert_to(0, "ui"), Err(StoreError::CorruptJournal { seq: 5, .. })));
    assert_eq!(s.document().to_json(), expected);
}

#[test]
fn snapshot_failing_document_validation_is_skipped_and_replaced() {
    // Каждая порча оставляет в столбце корректный JSON или хотя бы текст,
    // но `Document::from_json` его не принимает.
    let damages = [
        // Узла нет, а связи и группа на него ссылаются: нарушен инвариант.
        "UPDATE snapshot SET document = json_remove(document, '$.nodes.stations') WHERE seq = 5",
        // Формат документа из будущего.
        "UPDATE snapshot SET document = json_set(document, '$.version', 999) WHERE seq = 5",
        // Обрезанный JSON.
        "UPDATE snapshot SET document = substr(document, 1, length(document) / 2) WHERE seq = 5",
        // Лишнее поле (ядро читает документ строго).
        "UPDATE snapshot SET document = json_set(document, '$.extra', 1) WHERE seq = 5",
        // Документ цел, но не читаются стеки отмены.
        "UPDATE snapshot SET history = '{\"undo\": \"нет\"}' WHERE seq = 5",
    ];
    for damage in damages {
        let db = TempDb::new("bad-snapshot");
        // Снимки на записях №2, №4 и (при закрытии) №5.
        let expected = power_bank_file(&db, Some(2), true);
        exec(&db, damage);

        let mut s = PersistentSession::open(db.path()).unwrap();
        // Документ восстановлен от предыдущего снимка и журнала.
        assert_eq!(s.document().to_json(), expected, "{damage}");
        assert_power_bank(s.document());
        let report = s.open_report().clone();
        assert_eq!((report.snapshot_seq, report.replayed), (Some(4), 1), "{damage}");
        assert_eq!(report.skipped_snapshots.len(), 1);
        assert_eq!(report.skipped_snapshots[0].seq, 5);
        assert!(!report.skipped_snapshots[0].message.is_empty());
        assert_eq!((s.undo_len(), s.redo_len()), (5, 0));
        s.undo().unwrap().unwrap();
        drop(s);

        // Испорченный снимок заменён годным: второе открытие чистое.
        let s = PersistentSession::open(db.path()).unwrap();
        assert!(s.open_report().skipped_snapshots.is_empty(), "{damage}");
        assert_eq!(s.document_at(5).unwrap().to_json(), expected);
        assert_eq!((s.undo_len(), s.redo_len()), (4, 1));
    }
}

#[test]
fn all_snapshots_corrupt_falls_back_to_full_replay() {
    let db = TempDb::new("all-snapshots");
    let expected = power_bank_file(&db, Some(1), true);
    exec(&db, "UPDATE snapshot SET document = 'мусор'");
    let s = PersistentSession::open(db.path()).unwrap();
    assert_eq!(s.document().to_json(), expected);
    assert_eq!((s.open_report().snapshot_seq, s.open_report().replayed), (None, 5));
    assert_eq!(s.open_report().skipped_snapshots.len(), 5);
}

#[test]
fn corrupt_snapshot_after_compaction_is_an_error_not_a_wrong_document() {
    let db = TempDb::new("compacted");
    {
        let mut s = PersistentSession::open_with(db.path(), options(None, true)).unwrap();
        build_power_bank(&mut s);
        s.snapshot().unwrap();
        let report = s.compact(5).unwrap();
        assert_eq!((report.floor_seq, report.removed_entries), (5, 5));
        s.apply(op(json!({"op": "set_prop", "id": "price", "key": "value", "value": 25})), "ui").unwrap();
    }
    // Единственная опора истории (снимок на границе сжатия) испорчена:
    // восстановить документ не из чего.
    exec(&db, "UPDATE snapshot SET document = '{}' WHERE seq = 5");
    exec(&db, "DELETE FROM snapshot WHERE seq > 5");
    let error = PersistentSession::open(db.path()).unwrap_err();
    assert!(matches!(error, StoreError::JournalGap { expected: 1, found: Some(6) }), "{error:?}");
}

#[test]
fn file_from_a_newer_app_is_refused_and_left_untouched() {
    let db = TempDb::new("newer-schema");
    let expected = power_bank_file(&db, None, true);
    db.raw().execute_batch("PRAGMA user_version = 99").unwrap();

    for error in [
        PersistentSession::open(db.path()).unwrap_err(),
        Store::open(db.path()).unwrap_err(),
    ] {
        match error {
            StoreError::SchemaTooNew { found: 99, supported } => assert_eq!(supported, SCHEMA_VERSION),
            other => panic!("ожидалась SchemaTooNew, получено {other:?}"),
        }
    }
    assert!(
        PersistentSession::open(db.path()).unwrap_err().to_string().contains("более новой версией")
    );

    // Файл не тронут: после «возврата» версии всё на месте.
    db.raw().execute_batch(&format!("PRAGMA user_version = {SCHEMA_VERSION}")).unwrap();
    let s = PersistentSession::open(db.path()).unwrap();
    assert_eq!(s.document().to_json(), expected);
}

#[test]
fn foreign_files_are_refused() {
    // База SQLite другого приложения.
    let db = TempDb::new("foreign-db");
    db.raw()
        .execute_batch("PRAGMA application_id = 12345; CREATE TABLE notes (x TEXT);")
        .unwrap();
    let error = PersistentSession::open(db.path()).unwrap_err();
    assert!(matches!(error, StoreError::NotACanvasFile { application_id: 12345 }), "{error:?}");
    let tables: i64 = db
        .raw()
        .query_row("SELECT COUNT(*) FROM sqlite_master", [], |row| row.get(0))
        .unwrap();
    assert_eq!(tables, 1, "в чужом файле ничего не создано");

    // Вообще не база.
    let db = TempDb::new("not-a-db");
    std::fs::write(db.path(), "это не SQLite, а просто текстовый файл ".repeat(100)).unwrap();
    let error = PersistentSession::open(db.path()).unwrap_err();
    assert!(matches!(error, StoreError::Sqlite(_)), "{error:?}");

    // Обрезанный файл базы.
    let db = TempDb::new("truncated-db");
    power_bank_file(&db, None, true);
    let bytes = std::fs::read(db.path()).unwrap();
    std::fs::write(db.path(), &bytes[..bytes.len() / 2]).unwrap();
    match PersistentSession::open(db.path()) {
        // Что именно заметит SQLite, зависит от того, какие страницы пропали.
        Err(StoreError::Sqlite(_) | StoreError::JournalGap { .. } | StoreError::CorruptJournal { .. }) => {}
        Err(other) => panic!("неожиданная ошибка {other:?}"),
        Ok(s) => panic!("обрезанный файл открылся: seq {}", s.seq()),
    }
}

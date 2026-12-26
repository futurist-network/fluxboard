//! Несколько проектов в одном файле: список, создание, переименование,
//! удаление, «последний открытый» и независимость журналов.

mod common;

use common::{Rng, TempDb, assert_power_bank, build_power_bank, op, options, random_op};
use fluxboard_store::{
    DEFAULT_PROJECT_TITLE, PersistentSession, ProjectId, SCHEMA_VERSION, SessionOptions, Store,
    StoreError, schema,
};
use serde_json::json;

fn note(s: &mut PersistentSession, text: &str) {
    s.apply(
        op(json!({"op": "add_node", "type": "note",
                  "position": {"x": 1, "y": 2}, "size": {"w": 3, "h": 4},
                  "props": {"text": text}})),
        "ui",
    )
    .unwrap();
}

fn titles(store: &Store) -> Vec<String> {
    store.list_projects().unwrap().into_iter().map(|p| p.title).collect()
}

fn count(db: &TempDb, table: &str, project: ProjectId) -> i64 {
    db.raw()
        .query_row(
            &format!("SELECT COUNT(*) FROM {table} WHERE project_id = ?1"),
            [project.0],
            |row| row.get(0),
        )
        .unwrap()
}

#[test]
fn empty_file_gets_a_default_project_and_reopens_it() {
    let db = TempDb::new("default-project");
    let id = {
        let mut s = PersistentSession::open(db.path()).unwrap();
        let info = s.project_info().unwrap();
        assert_eq!(info.title, DEFAULT_PROJECT_TITLE);
        assert_eq!(info.title, "Новый проект");
        assert!(info.last_opened_ms > 0);
        assert!(s.document().is_empty());
        note(&mut s, "первая");
        s.project()
    };
    // Повторное открытие не плодит проекты и возвращает тот же.
    let s = PersistentSession::open(db.path()).unwrap();
    assert_eq!(s.project(), id);
    assert_eq!(s.document().nodes().len(), 1);
    assert_eq!(s.store().list_projects().unwrap().len(), 1);
    assert_eq!(s.store().schema_version().unwrap(), SCHEMA_VERSION);
}

#[test]
fn create_rename_and_title_rules() {
    let store = Store::open_in_memory().unwrap();
    assert!(store.list_projects().unwrap().is_empty());
    assert!(store.last_opened_project().unwrap().is_none());

    let a = store.create_project_at("  Пауэрбанки  ", 100).unwrap();
    assert_eq!((a.title.as_str(), a.created_ms, a.updated_ms, a.last_opened_ms), ("Пауэрбанки", 100, 100, 0));
    assert_eq!((a.head_seq, a.floor_seq), (0, 0));

    // Пустое название и название из пробелов отклоняются, ничего не создавая.
    for bad in ["", "   ", "\t\n", "\u{a0}\u{2003}"] {
        let error = store.create_project(bad).unwrap_err();
        assert!(matches!(error, StoreError::EmptyProjectTitle), "{bad:?}: {error:?}");
        assert!(matches!(store.rename_project(a.id, bad), Err(StoreError::EmptyProjectTitle)));
    }
    assert_eq!(error_text(StoreError::EmptyProjectTitle), "название проекта не может быть пустым");
    assert_eq!(store.list_projects().unwrap().len(), 1);

    // Одинаковые названия разрешены: проекты различаются номерами.
    let b = store.create_project_at("Пауэрбанки", 200).unwrap();
    assert_ne!(a.id, b.id);
    assert_eq!(titles(&store), ["Пауэрбанки", "Пауэрбанки"]);

    // Переименование: название обрезается, время изменения растёт, создания — нет.
    let renamed = store.rename_project_at(b.id, " Кофейня ", 300).unwrap();
    assert_eq!((renamed.title.as_str(), renamed.created_ms, renamed.updated_ms), ("Кофейня", 200, 300));
    assert_eq!(store.project(b.id).unwrap(), renamed);
    // То же название ещё раз — не изменение.
    assert_eq!(store.rename_project_at(b.id, "Кофейня", 900).unwrap().updated_ms, 300);
    // Переименовать в название другого проекта тоже можно.
    store.rename_project(a.id, "Кофейня").unwrap();
    assert_eq!(titles(&store), ["Кофейня", "Кофейня"]);

    // Несуществующий проект — ошибка, а не паника и не тихое создание.
    let ghost = ProjectId(777);
    for error in [
        store.rename_project(ghost, "x").unwrap_err(),
        store.delete_project(ghost).unwrap_err(),
        store.project(ghost).unwrap_err(),
        store.mark_opened(ghost).unwrap_err(),
        store.load(ghost).unwrap_err(),
    ] {
        assert!(matches!(error, StoreError::ProjectNotFound { project: 777 }), "{error:?}");
        assert_eq!(error.to_string(), "проект №777 не найден");
    }
    assert_eq!(store.list_projects().unwrap().len(), 2);
}

fn error_text(error: StoreError) -> String {
    error.to_string()
}

#[test]
fn opening_a_missing_project_fails_and_creates_nothing() {
    let db = TempDb::new("missing-project");
    let error = PersistentSession::open_project(db.path(), ProjectId(5)).unwrap_err();
    assert!(matches!(error, StoreError::ProjectNotFound { project: 5 }), "{error:?}");
    let store = Store::open(db.path()).unwrap();
    assert!(store.list_projects().unwrap().is_empty());
    assert!(store.last_opened_project().unwrap().is_none());
}

#[test]
fn list_is_ordered_by_last_opened_and_the_choice_survives_restart() {
    let db = TempDb::new("last-opened");
    let (a, b, c) = {
        let store = Store::open(db.path()).unwrap();
        let a = store.create_project_at("А", 10).unwrap().id;
        let b = store.create_project_at("Б", 20).unwrap().id;
        let c = store.create_project_at("В", 30).unwrap().id;
        // Ни один не открывали: новые раньше старых.
        assert_eq!(titles(&store), ["В", "Б", "А"]);
        (a, b, c)
    };

    // Открытия идут подряд, быстрее миллисекунды, — порядок всё равно строгий.
    drop(PersistentSession::open_project(db.path(), b).unwrap());
    drop(PersistentSession::open_project(db.path(), a).unwrap());
    drop(PersistentSession::open_project(db.path(), b).unwrap());
    {
        let store = Store::open(db.path()).unwrap();
        assert_eq!(titles(&store), ["Б", "А", "В"]);
        let list = store.list_projects().unwrap();
        assert!(list[0].last_opened_ms > list[1].last_opened_ms);
        assert_eq!(list[2].last_opened_ms, 0);
        assert_eq!(store.last_opened_project().unwrap().unwrap().id, b);
    }

    // «Продолжить с того же места»: без номера открывается последний.
    let s = PersistentSession::open(db.path()).unwrap();
    assert_eq!(s.project(), b);
    drop(s);
    drop(PersistentSession::open_project(db.path(), c).unwrap());
    let s = PersistentSession::open(db.path()).unwrap();
    assert_eq!(s.project(), c);
    assert_eq!(titles(s.store()), ["В", "Б", "А"]);

    // Последний открытый удалён — открывается тот, что был открыт перед ним.
    let store = Store::open(db.path()).unwrap();
    drop(s);
    store.delete_project(c).unwrap();
    assert_eq!(store.last_opened_project().unwrap().unwrap().id, b);
    let s = PersistentSession::open(db.path()).unwrap();
    assert_eq!(s.project(), b);
    assert_eq!(s.store().list_projects().unwrap().len(), 2);
}

#[test]
fn updated_time_follows_the_journal() {
    let db = TempDb::new("updated");
    let store = Store::open(db.path()).unwrap();
    let id = store.create_project_at("Проект", 1_000).unwrap().id;
    let mut s = PersistentSession::open_project(db.path(), id).unwrap();
    s.set_clock(|| 5_000);
    note(&mut s, "а");
    let info = s.project_info().unwrap();
    assert_eq!((info.created_ms, info.updated_ms, info.head_seq), (1_000, 5_000, 1));
    // Отклонённая операция и операция без изменений проект не «обновляют».
    s.set_clock(|| 9_000);
    assert!(s.apply(op(json!({"op": "remove_node", "id": "ghost"})), "ui").is_err());
    s.apply(op(json!({"op": "set_layer", "id": "n1", "layer": null})), "ui").unwrap();
    assert_eq!(s.project_info().unwrap().updated_ms, 5_000);
    // Отмена — тоже изменение.
    s.undo().unwrap().unwrap();
    assert_eq!(s.project_info().unwrap().updated_ms, 9_000);
}

#[test]
fn interleaved_projects_never_mix_and_deleting_one_leaves_the_other() {
    let db = TempDb::new("two-projects");
    let store = Store::open(db.path()).unwrap();
    let a = store.create_project("Пауэрбанки").unwrap().id;
    let b = store.create_project("Черновик").unwrap().id;

    // Переключение туда-обратно: сессия закрывается, на том же файле
    // открывается другая. Каждый раз состояние сверяется с тем, что было
    // в памяти перед закрытием.
    let mut rng = Rng::new(2024);
    let mut expected = [String::new(), String::new()];
    let mut seqs = [0, 0];
    let mut built = false;
    for round in 0..12 {
        let which = round % 2;
        let id = [a, b][which];
        // Чередуем аккуратное закрытие и «падение» без снимка.
        let mut s =
            PersistentSession::open_with(db.path(), SessionOptions { project: Some(id), ..options(Some(7), round % 3 != 0) })
                .unwrap();
        if round > 1 {
            assert_eq!(s.document().to_json(), expected[which], "проект {id:?}, круг {round}");
            assert_eq!(s.seq(), seqs[which]);
        } else {
            assert!(s.document().is_empty());
        }
        if which == 0 && !built {
            build_power_bank(&mut s);
            built = true;
        }
        for _ in 0..25 {
            match rng.below(10) {
                0 => drop(s.undo().unwrap()),
                1 => drop(s.redo().unwrap()),
                _ => {
                    let random = random_op(&mut rng, s.document(), 0);
                    match s.apply(random, "ai") {
                        Ok(_) | Err(StoreError::Rejected(_)) => {}
                        Err(other) => panic!("неожиданная ошибка {other:?}"),
                    }
                }
            }
        }
        expected[which] = s.document().to_json();
        seqs[which] = s.seq();
    }
    assert_ne!(expected[0], expected[1]);

    // Две сессии на одном файле одновременно (два соединения): записи
    // вперемешку, у каждого проекта своя нумерация журнала.
    {
        let mut sa = PersistentSession::open_project(db.path(), a).unwrap();
        let mut sb = PersistentSession::open_project(db.path(), b).unwrap();
        for i in 0..10 {
            note(&mut sa, &format!("а{i}"));
            note(&mut sb, &format!("б{i}"));
            sb.undo().unwrap().unwrap();
        }
        assert_eq!(sa.seq(), seqs[0] + 10);
        assert_eq!(sb.seq(), seqs[1] + 20);
        expected = [sa.document().to_json(), sb.document().to_json()];
        seqs = [sa.seq(), sb.seq()];
        // Журнал читается только свой.
        let tail = sa.entries(seqs[0] - 9..=i64::MAX, 100).unwrap();
        assert_eq!(tail.len(), 10);
        assert!(tail.iter().all(|e| e.origin == "ui"));
        assert_eq!(sb.headers(None, 2).unwrap()[0].origin, "undo");
    }
    for (index, id) in [a, b].into_iter().enumerate() {
        let s = PersistentSession::open_project(db.path(), id).unwrap();
        assert_eq!(s.document().to_json(), expected[index]);
        assert_eq!(s.seq(), seqs[index]);
        assert_eq!(count(&db, "journal", id), seqs[index]);
        // «Машина времени» тоже не заглядывает в чужой журнал.
        assert_eq!(s.document_at(seqs[index]).unwrap().to_json(), expected[index]);
        assert!(s.document_at(0).unwrap().is_empty());
    }

    // Удаление одного проекта: его журнал и снимки исчезают, второй цел.
    assert!(count(&db, "snapshot", b) > 0);
    store.delete_project(b).unwrap();
    assert_eq!(count(&db, "journal", b), 0);
    assert_eq!(count(&db, "snapshot", b), 0);
    assert_eq!(count(&db, "journal", a), seqs[0]);
    assert_eq!(titles(&store), ["Пауэрбанки"]);
    assert!(matches!(
        PersistentSession::open_project(db.path(), b),
        Err(StoreError::ProjectNotFound { .. })
    ));
    let mut s = PersistentSession::open(db.path()).unwrap();
    assert_eq!(s.project(), a);
    assert_eq!(s.document().to_json(), expected[0]);
    // История первого проекта работает как прежде.
    let undo_len = s.undo_len();
    assert!(undo_len > 0);
    while s.undo().unwrap().is_some() {}
    while s.redo().unwrap().is_some() {}
    assert_eq!(s.document().to_json(), expected[0]);
}

#[test]
fn last_project_can_be_deleted_and_ids_are_not_reused() {
    let db = TempDb::new("delete-last");
    let first = {
        let mut s = PersistentSession::open(db.path()).unwrap();
        build_power_bank(&mut s);
        s.project()
    };
    let store = Store::open(db.path()).unwrap();
    store.delete_project(first).unwrap();
    assert!(store.list_projects().unwrap().is_empty());
    assert!(store.last_opened_project().unwrap().is_none());
    assert_eq!(count(&db, "journal", first), 0);
    assert_eq!(count(&db, "snapshot", first), 0);

    // Следующее открытие создаёт «Новый проект» — пустой и с новым номером,
    // хотя прежний номер в таблице уже свободен.
    let s = PersistentSession::open(db.path()).unwrap();
    assert_ne!(s.project(), first);
    assert!(s.project() > first);
    assert_eq!(s.project_info().unwrap().title, DEFAULT_PROJECT_TITLE);
    assert!(s.document().is_empty());
    assert_eq!(s.seq(), 0);
    assert!(!s.can_undo() && !s.can_redo());
}

#[test]
fn deleting_a_project_under_an_open_session_is_an_error_not_a_panic() {
    let db = TempDb::new("delete-open");
    let mut s = PersistentSession::open(db.path()).unwrap();
    note(&mut s, "а");
    let before = s.document().to_json();
    Store::open(db.path()).unwrap().delete_project(s.project()).unwrap();

    let error = s
        .apply(op(json!({"op": "set_prop", "id": "n1", "key": "k", "value": 1})), "ui")
        .unwrap_err();
    assert!(matches!(error, StoreError::ProjectNotFound { .. }), "{error:?}");
    // Память вернулась к последнему записанному состоянию.
    assert_eq!(s.document().to_json(), before);
    assert!(matches!(s.undo(), Err(StoreError::ProjectNotFound { .. })));
    assert!(s.close().is_err());
}

#[test]
fn file_of_the_previous_schema_is_migrated_with_its_content() {
    let db = TempDb::new("migrate-v1");
    // Журнал для старого файла берём из настоящей сессии.
    let (entries, expected) = {
        let mut s = PersistentSession::open_in_memory(options(None, false)).unwrap();
        build_power_bank(&mut s);
        s.undo().unwrap().unwrap();
        (s.entries(1..=100, 100).unwrap(), s.document().to_json())
    };
    {
        // Файл версии 1: одно безымянное «полотно» №1 с журналом и без снимков.
        let conn = db.raw();
        schema::migrate(&conn, &schema::MIGRATIONS[..1]).unwrap();
        conn.execute(
            "INSERT INTO canvas (id, created_ms, head_seq, last_ts_ms) VALUES (1, 111, ?1, 222)",
            [entries.len() as i64],
        )
        .unwrap();
        for e in &entries {
            conn.execute(
                "INSERT INTO journal (canvas_id, seq, ts_ms, kind, origin, reverts, op, inverse)
                 VALUES (1, ?1, 222, ?2, ?3, ?4, ?5, ?6)",
                rusqlite::params![
                    e.seq,
                    e.kind.as_str(),
                    e.origin,
                    e.reverts,
                    serde_json::to_string(&e.op).unwrap(),
                    serde_json::to_string(&e.inverse).unwrap()
                ],
            )
            .unwrap();
        }
        assert_eq!(schema::user_version(&conn).unwrap(), 1);
    }

    let mut s = PersistentSession::open(db.path()).unwrap();
    assert_eq!(s.store().schema_version().unwrap(), SCHEMA_VERSION);
    assert_eq!(s.project(), ProjectId(1));
    assert_eq!(s.document().to_json(), expected);
    assert_eq!((s.undo_len(), s.redo_len()), (4, 1));
    let info = s.project_info().unwrap();
    assert_eq!((info.title.as_str(), info.created_ms, info.updated_ms), ("Новый проект", 111, 222));
    s.redo().unwrap().unwrap();
    assert_power_bank(s.document());
    // Номера проектов продолжаются после перенесённого.
    assert_eq!(s.store().create_project("Второй").unwrap().id, ProjectId(2));
}

#[test]
fn branch_copies_a_past_state_and_leaves_the_source_untouched() {
    let db = TempDb::new("branch");
    let (source, at_two, at_head) = {
        let mut s = PersistentSession::open_with(db.path(), options(None, true)).unwrap();
        note(&mut s, "первая");
        note(&mut s, "вторая");
        let at_two = s.document().to_json();
        note(&mut s, "третья");
        (s.project(), at_two, s.document().to_json())
    };

    let store = Store::open(db.path()).unwrap();
    let branch = store.branch_project(source, 2, "  Ветка  ").unwrap();
    assert_ne!(branch.id, source);
    assert_eq!(branch.title, "Ветка");
    assert_eq!((branch.head_seq, branch.floor_seq), (0, 0));
    assert_eq!(count(&db, "journal", branch.id), 0);
    assert_eq!(count(&db, "snapshot", branch.id), 1);
    // Ветка не становится «последним открытым», пока её не откроют.
    assert_eq!(store.last_opened_project().unwrap().unwrap().id, source);

    // Ошибки ничего не создают.
    assert!(matches!(store.branch_project(source, 2, "  "), Err(StoreError::EmptyProjectTitle)));
    assert!(matches!(
        store.branch_project(source, 9, "Мимо"),
        Err(StoreError::SeqOutOfRange { seq: 9, head: 3 })
    ));
    assert!(matches!(
        store.branch_project(ProjectId(999), 0, "Мимо"),
        Err(StoreError::ProjectNotFound { project: 999 })
    ));
    assert_eq!(titles(&store).len(), 2);
    drop(store);

    // Ветка открывается в состоянии записи 2 и живёт своей жизнью.
    {
        let mut b = PersistentSession::open_project(db.path(), branch.id).unwrap();
        assert_eq!(b.document().to_json(), at_two);
        assert_eq!(b.seq(), 0);
        assert!(!b.can_undo());
        note(&mut b, "в ветке");
        assert_eq!(b.document().nodes().len(), 3);
        // Номера узлов не пересекаются с теми, что уже выдавались в исходном проекте.
        let ids: Vec<&str> = b.document().nodes().keys().map(|id| id.as_str()).collect();
        assert_eq!(ids, ["n1", "n2", "n4"]);
        // Отмена возвращает к точке ветвления, а не к пустому полотну.
        b.undo().unwrap().unwrap();
        assert_eq!(b.document().to_json(), at_two);
        assert_eq!(b.document_at(0).unwrap().to_json(), at_two);
        b.redo().unwrap().unwrap();
    }
    // После закрытия и повторного открытия — то же самое.
    let b = PersistentSession::open_project(db.path(), branch.id).unwrap();
    assert_eq!(b.document().nodes().len(), 3);
    assert_eq!(b.document_at(0).unwrap().to_json(), at_two);
    drop(b);

    // Исходный проект не изменился.
    let s = PersistentSession::open_project(db.path(), source).unwrap();
    assert_eq!(s.document().to_json(), at_head);
    assert_eq!(s.seq(), 3);
    assert_eq!(count(&db, "journal", source), 3);

    // Ветка от пустого полотна — пустой проект.
    let empty = s.store().branch_project(source, 0, "С нуля").unwrap();
    assert!(s.store().document_at(empty.id, 0).unwrap().is_empty());
}

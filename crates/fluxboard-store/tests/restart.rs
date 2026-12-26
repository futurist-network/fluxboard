//! «После перезапуска полотно то же самое».

mod common;

use common::{TempDb, assert_power_bank, build_power_bank, op, options};
use fluxboard_core::{Document, Op};
use fluxboard_store::{EntryKind, PersistentSession, SessionOptions, StoreError};
use serde_json::json;

fn add_note(s: &mut PersistentSession, origin: &str) -> String {
    let done = s
        .apply(
            op(json!({"op": "add_node", "type": "note",
                      "position": {"x": 1, "y": 2}, "size": {"w": 3, "h": 4}})),
            origin,
        )
        .unwrap();
    match done.applied.op {
        Op::AddNode { id: Some(id), .. } => id.0,
        other => panic!("неожиданная операция {other:?}"),
    }
}

#[test]
fn power_bank_model_survives_restart_byte_for_byte() {
    // Три способа закончить работу: аккуратно, аккуратно без снимка, «упасть».
    for (every_ops, on_close) in [(Some(200), true), (None, true), (None, false), (Some(2), false)] {
        let db = TempDb::new("power-bank");
        let before = {
            let mut s = PersistentSession::open_with(db.path(), options(every_ops, on_close)).unwrap();
            build_power_bank(&mut s);
            assert_power_bank(s.document());
            let json = s.document().to_json();
            if on_close {
                s.close().unwrap();
            }
            json
            // Здесь всё, что было в памяти, уничтожено.
        };

        let s = PersistentSession::open(db.path()).unwrap();
        assert_eq!(s.document().to_json(), before, "политика {every_ops:?}/{on_close}");
        assert_power_bank(s.document());
        assert_eq!(s.seq(), 5);
        // Снимок при закрытии — значит, проигрывать журнал не пришлось.
        if on_close {
            assert_eq!(s.open_report().snapshot_seq, Some(5));
            assert_eq!(s.open_report().replayed, 0);
        }
        if every_ops.is_none() && !on_close {
            assert_eq!(s.open_report().snapshot_seq, None);
            assert_eq!(s.open_report().replayed, 5);
        }

        // Журнал помнит, кто что сделал.
        let origins: Vec<String> = s.entries(1..=5, 100).unwrap().into_iter().map(|e| e.origin).collect();
        assert_eq!(origins, ["ui", "ui", "ai", "voice", "voice"]);
    }
}

#[test]
fn restart_after_interleaved_undo_redo_is_exact() {
    let db = TempDb::new("undo-redo");
    let (before, undo_len, redo_len) = {
        let mut s = PersistentSession::open_with(db.path(), options(Some(3), false)).unwrap();
        build_power_bank(&mut s);
        let full = s.document().to_json();

        // Отменяем сценарий и ответ ИИ, возвращаем ответ ИИ, правим цену,
        // отменяем правку и снова её повторяем.
        s.undo().unwrap().unwrap();
        s.undo().unwrap().unwrap();
        s.undo().unwrap().unwrap();
        assert_eq!(s.document().nodes().len(), 2);
        s.redo().unwrap().unwrap();
        assert_eq!(s.document().nodes().len(), 5);
        s.redo().unwrap().unwrap();
        s.redo().unwrap().unwrap();
        assert!(s.redo().unwrap().is_none());
        assert_eq!(s.document().to_json(), full);

        s.undo().unwrap().unwrap();
        s.apply(op(json!({"op": "set_prop", "id": "price", "key": "value", "value": 25})), "ui").unwrap();
        assert!(!s.can_redo(), "новая операция очищает стек повтора");
        s.undo().unwrap().unwrap();
        s.redo().unwrap().unwrap();
        s.undo().unwrap().unwrap();
        (s.document().to_json(), s.undo_len(), s.redo_len())
    };
    assert_eq!((undo_len, redo_len), (4, 1));

    let mut s = PersistentSession::open(db.path()).unwrap();
    assert_eq!(s.document().to_json(), before);
    // Стеки отмены и повтора пережили перезапуск.
    assert_eq!((s.undo_len(), s.redo_len()), (undo_len, redo_len));

    // Ctrl+Y после перезапуска возвращает правку цены…
    s.redo().unwrap().unwrap();
    let price = s.document().node(&"price".into()).unwrap().props["value"].clone();
    assert_eq!(price, json!(25));
    // …а Ctrl+Z до упора — пустое полотно.
    while s.undo().unwrap().is_some() {}
    assert_eq!(s.document(), &Document::new());
    assert_eq!(s.redo_len(), 5);
    drop(s);

    // И это состояние тоже переживает перезапуск, вместе с возможностью всё вернуть.
    let mut s = PersistentSession::open(db.path()).unwrap();
    assert!(s.document().is_empty());
    while s.redo().unwrap().is_some() {}
    assert_eq!(s.document().node(&"price".into()).unwrap().props["value"], json!(25));
    // Сценарий остался (до правки цены отменено было только его переопределение).
    let x10 = fluxboard_core::ScenarioId::from("x10");
    assert_eq!(s.document().scenarios()["x10"].name, "10 станций");
    assert_eq!(s.document().effective_prop(Some(&x10), &"stations".into(), "value"), Some(&json!(5)));
}

#[test]
fn undo_is_journaled_as_its_own_entry() {
    let mut s = PersistentSession::open_in_memory(SessionOptions::default()).unwrap();
    let id = add_note(&mut s, "ai");
    let undone = s.undo_as("voice").unwrap().unwrap();
    assert_eq!(undone.seq, Some(2));
    let redone = s.redo().unwrap().unwrap();
    assert_eq!(redone.seq, Some(3));

    let entries = s.entries(1..=10, 10).unwrap();
    let summary: Vec<_> = entries
        .iter()
        .map(|e| (e.seq, e.kind, e.origin.as_str(), e.reverts, e.op.name()))
        .collect();
    assert_eq!(
        summary,
        [
            (1, EntryKind::Apply, "ai", None, "add_node"),
            (2, EntryKind::Undo, "voice", Some(1), "remove_node"),
            (3, EntryKind::Redo, "redo", Some(2), "restore_node"),
        ]
    );
    assert!(s.document().node(&id.as_str().into()).is_some());
    // Время в журнале не убывает.
    assert!(entries.windows(2).all(|w| w[0].ts_ms <= w[1].ts_ms));
}

#[test]
fn generated_ids_are_not_reused_after_restart() {
    let db = TempDb::new("ids");
    {
        let mut s = PersistentSession::open_with(db.path(), options(None, false)).unwrap();
        assert_eq!(add_note(&mut s, "ui"), "n1");
        assert_eq!(add_note(&mut s, "ui"), "n2");
        assert_eq!(add_note(&mut s, "ui"), "n3");
        s.apply(op(json!({"op": "remove_node", "id": "n3"})), "ui").unwrap();
        // Отклонённая операция счётчик не расходует.
        let rejected = s.apply(
            op(json!({"op": "batch", "ops": [
                {"op": "add_node", "type": "note", "position": {"x": 0, "y": 0}, "size": {"w": 1, "h": 1}},
                {"op": "remove_node", "id": "ghost"}
            ]})),
            "ai",
        );
        assert!(matches!(rejected, Err(StoreError::Rejected(_))));
    }
    let mut s = PersistentSession::open(db.path()).unwrap();
    // Без сохранённых счётчиков новый узел получил бы освободившийся «n3»,
    // и отмена удаления столкнулась бы с ним.
    assert_eq!(add_note(&mut s, "ui"), "n4");
    // Занятые вручную номера пропускаются.
    s.apply(
        op(json!({"op": "add_node", "id": "n5", "type": "note",
                  "position": {"x": 0, "y": 0}, "size": {"w": 1, "h": 1}})),
        "ui",
    )
    .unwrap();
    assert_eq!(add_note(&mut s, "ui"), "n6");
    // Внутри пакета явный номер, стоящий позже, тоже не выдаётся.
    let batch = s
        .apply(
            op(json!({"op": "batch", "ops": [
                {"op": "add_node", "type": "note", "position": {"x": 0, "y": 0}, "size": {"w": 1, "h": 1}},
                {"op": "add_node", "id": "n7", "type": "note", "position": {"x": 0, "y": 0}, "size": {"w": 1, "h": 1}},
                {"op": "add_edge", "from": {"node": "n7", "port": "out"}, "to": {"node": "n1", "port": "in"}}
            ]})),
            "ai",
        )
        .unwrap();
    let Op::Batch { ops } = &batch.applied.op else { panic!() };
    assert!(matches!(&ops[0], Op::AddNode { id: Some(id), .. } if id.as_str() == "n8"));
    assert!(matches!(&ops[2], Op::AddEdge { id: Some(id), .. } if id.as_str() == "e1"));
}

#[test]
fn no_op_and_rejected_ops_are_not_journaled() {
    let mut s = PersistentSession::open_in_memory(SessionOptions::default()).unwrap();
    add_note(&mut s, "ui");
    // Ничего не меняющая операция.
    let same = s.apply(op(json!({"op": "set_layer", "id": "n1", "layer": null})), "ui").unwrap();
    assert_eq!(same.seq, None);
    assert!(same.applied.changes.is_empty());
    // Отклонённая операция.
    let error = s.apply(op(json!({"op": "remove_node", "id": "ghost"})), "ai").unwrap_err();
    assert!(matches!(error, StoreError::Rejected(_)));
    assert!(error.to_string().contains("ghost"));
    assert_eq!(s.seq(), 1);
    assert_eq!(s.undo_len(), 1);
    assert_eq!(s.store().head_seq(s.project()).unwrap(), 1);
    assert_eq!(s.entries(1..=100, 100).unwrap().len(), 1);
}

#[test]
fn undo_depth_limit_is_the_same_before_and_after_restart() {
    let db = TempDb::new("depth");
    let mut opts = options(Some(4), false);
    opts.store.max_undo_depth = 3;
    let mut s = PersistentSession::open_with(db.path(), opts.clone()).unwrap();
    for _ in 0..7 {
        add_note(&mut s, "ui");
    }
    assert_eq!(s.undo_len(), 3);
    s.undo().unwrap().unwrap();
    s.undo().unwrap().unwrap();
    let before = (s.document().to_json(), s.undo_len(), s.redo_len());
    assert_eq!((before.1, before.2), (1, 2));
    drop(s);

    let mut s = PersistentSession::open_with(db.path(), opts).unwrap();
    assert_eq!((s.document().to_json(), s.undo_len(), s.redo_len()), before);
    s.undo().unwrap().unwrap();
    assert!(s.undo().unwrap().is_none(), "глубже предела отмены нет");
    assert_eq!(s.document().nodes().len(), 4);
}

#[test]
fn long_session_resets_core_history_without_changing_anything() {
    // Больше 256 записей: внутренняя история ядра сбрасывается по дороге.
    let db = TempDb::new("long");
    let mut s = PersistentSession::open_with(db.path(), options(None, false)).unwrap();
    for i in 0..600 {
        if i % 3 == 0 {
            add_note(&mut s, "ui");
        } else {
            s.apply(op(json!({"op": "set_prop", "id": "n1", "key": "k", "value": i})), "ui").unwrap();
        }
    }
    for _ in 0..300 {
        s.undo().unwrap().unwrap();
    }
    let before = s.document().to_json();
    drop(s);
    let mut s = PersistentSession::open(db.path()).unwrap();
    assert_eq!(s.document().to_json(), before);
    assert_eq!((s.undo_len(), s.redo_len()), (300, 300));
    while s.undo().unwrap().is_some() {}
    assert!(s.document().is_empty());
}

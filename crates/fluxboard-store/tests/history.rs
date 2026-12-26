//! Лента истории, «машина времени», откат, сжатие и чужая запись в журнал.

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use common::{TempDb, assert_power_bank, build_power_bank, op, options};
use fluxboard_store::{EntryKind, PersistentSession, StoreError};
use serde_json::json;

/// Часы, которые на каждый вызов уходят вперёд на 10 мс, начиная с 1010.
fn ticking(s: &mut PersistentSession) {
    let now = Arc::new(AtomicI64::new(1_000));
    s.set_clock(move || now.fetch_add(10, Ordering::Relaxed) + 10);
}

fn set_price(s: &mut PersistentSession, value: i64) {
    s.apply(op(json!({"op": "set_prop", "id": "price", "key": "value", "value": value})), "ui").unwrap();
}

#[test]
fn time_machine_by_seq_and_by_time() {
    for every_ops in [None, Some(2)] {
        let db = TempDb::new("time-machine");
        let mut s = PersistentSession::open_with(db.path(), options(every_ops, true)).unwrap();
        ticking(&mut s);
        let mut states = vec![s.document().to_json()];
        build_power_bank(&mut s);
        // Заново, по одной записи, собрать состояния нельзя — берём их из журнала отмен.
        for _ in 0..5 {
            s.undo().unwrap().unwrap();
        }
        for _ in 0..5 {
            s.redo().unwrap().unwrap();
            states.push(s.document().to_json());
        }
        // Записи: 1–5 сборка (время 1010…1050), 6–10 отмены, 11–15 повторы.
        assert_eq!(s.seq(), 15);
        drop(s);

        let s = PersistentSession::open(db.path()).unwrap();
        for seq in 0..=5 {
            assert_eq!(s.document_at(seq).unwrap().to_json(), states[seq as usize], "seq {seq}");
            // Отмена записи seq+1 — это запись 10-seq; повтор записи seq — 10+seq.
            assert_eq!(s.document_at(10 - seq).unwrap().to_json(), states[seq as usize]);
            assert_eq!(s.document_at(10 + seq).unwrap().to_json(), states[seq as usize]);
        }
        assert_power_bank(&s.document_at(5).unwrap());

        // По времени: момент между записями относится к более ранней.
        assert!(s.document_at_time(0).unwrap().is_empty());
        assert!(s.document_at_time(1_009).unwrap().is_empty());
        assert_eq!(s.document_at_time(1_010).unwrap().to_json(), states[1]);
        assert_eq!(s.document_at_time(1_035).unwrap().to_json(), states[3]);
        assert_eq!(s.document_at_time(1_050).unwrap().to_json(), states[5]);
        assert_eq!(s.document_at_time(i64::MAX).unwrap().to_json(), states[5]);

        // За пределами журнала — ошибка с понятными границами.
        for bad in [-1, 16, i64::MAX] {
            let error = s.document_at(bad).unwrap_err();
            assert!(matches!(error, StoreError::SeqOutOfRange { head: 15, .. }), "{error:?}");
        }
    }
}

#[test]
fn headers_are_paged_from_newest_to_oldest() {
    let mut s = PersistentSession::open_in_memory(options(None, false)).unwrap();
    build_power_bank(&mut s);
    s.undo_as("voice").unwrap().unwrap();

    let page = s.headers(None, 4).unwrap();
    let seen: Vec<_> = page
        .iter()
        .map(|h| (h.seq, h.kind, h.origin.as_str(), h.reverts, h.op_name.as_deref().unwrap()))
        .collect();
    assert_eq!(
        seen,
        [
            (6, EntryKind::Undo, "voice", Some(5), "clear_override"),
            (5, EntryKind::Apply, "voice", None, "set_override"),
            (4, EntryKind::Apply, "voice", None, "add_scenario"),
            (3, EntryKind::Apply, "ai", None, "batch"),
        ]
    );
    let rest = s.headers(Some(page[3].seq), 4).unwrap();
    assert_eq!(rest.iter().map(|h| h.seq).collect::<Vec<_>>(), [2, 1]);
    assert!(s.headers(Some(1), 4).unwrap().is_empty());

    // Постранично вперёд — целые записи.
    let first = s.entries(1..=i64::MAX, 4).unwrap();
    assert_eq!(first.len(), 4);
    let next = s.entries(first[3].seq + 1..=i64::MAX, 4).unwrap();
    assert_eq!(next.iter().map(|e| e.seq).collect::<Vec<_>>(), [5, 6]);
}

#[test]
fn revert_to_is_a_new_undoable_entry() {
    let db = TempDb::new("revert");
    let mut s = PersistentSession::open_with(db.path(), options(None, false)).unwrap();
    build_power_bank(&mut s);
    let full = s.document().to_json();
    let at_two = s.document_at(2).unwrap().to_json();

    let reverted = s.revert_to(2, "ui").unwrap();
    assert_eq!(reverted.seq, Some(6));
    assert_eq!(s.document().to_json(), at_two);
    // История не стёрта: прежние записи на месте, откат — ещё одна.
    assert_eq!(s.entries(1..=10, 10).unwrap().len(), 6);
    assert_eq!(s.document_at(5).unwrap().to_json(), full);
    drop(s);

    let mut s = PersistentSession::open(db.path()).unwrap();
    assert_eq!(s.document().to_json(), at_two);
    // Откат отменяется одним Ctrl+Z.
    s.undo().unwrap().unwrap();
    assert_eq!(s.document().to_json(), full);
    assert_power_bank(s.document());

    // Откат «в никуда» ничего не пишет.
    let seq = s.seq();
    assert_eq!(s.revert_to(seq, "ui").unwrap().seq, None);
    assert!(matches!(s.revert_to(seq + 1, "ui"), Err(StoreError::SeqOutOfRange { .. })));
    assert!(matches!(s.revert_to(-1, "ui"), Err(StoreError::SeqOutOfRange { .. })));
    assert_eq!(s.seq(), seq);
}

#[test]
fn compaction_prunes_history_but_not_the_document() {
    let db = TempDb::new("compact");
    let mut s = PersistentSession::open_with(db.path(), options(Some(3), false)).unwrap();
    ticking(&mut s);
    build_power_bank(&mut s);
    for value in 21..=24 {
        set_price(&mut s, value);
    }
    // 9 записей, снимки на №3, №6 и №9.
    let project = s.project();
    assert_eq!(s.store().snapshots(project).unwrap().iter().map(|i| i.seq).collect::<Vec<_>>(), [3, 6, 9]);
    let at_seven = s.document_at(7).unwrap().to_json();
    let current = s.document().to_json();

    // Граница сжатия встаёт на последний снимок не позже запрошенной записи.
    let report = s.compact(7).unwrap();
    assert_eq!((report.floor_seq, report.removed_entries, report.removed_snapshots), (6, 6, 1));
    assert_eq!(s.document().to_json(), current);
    assert_eq!(s.undo_len(), 3, "отмена не заходит за границу истории");
    assert_eq!(s.document_at(7).unwrap().to_json(), at_seven);
    assert!(s.document_at(6).is_ok());
    let pruned = s.document_at(5).unwrap_err();
    assert!(matches!(pruned, StoreError::HistoryPruned { seq: 5, floor: 6 }), "{pruned:?}");
    assert!(matches!(s.revert_to(2, "ui"), Err(StoreError::HistoryPruned { .. })));
    assert!(matches!(s.store().entry(project, 4), Err(StoreError::HistoryPruned { seq: 4, floor: 6 })));
    // Время до границы уже неразличимо, на границе и после — различимо.
    assert!(matches!(s.document_at_time(1_020), Err(StoreError::HistoryPruned { .. })));
    assert!(s.document_at_time(1_060).is_ok());
    assert_eq!(s.document_at_time(1_070).unwrap().to_json(), at_seven);
    // Повторное сжатие с той же границей ничего не делает.
    assert_eq!(s.compact(7).unwrap().removed_entries, 0);
    drop(s);

    let mut s = PersistentSession::open(db.path()).unwrap();
    assert_eq!(s.document().to_json(), current);
    assert_eq!(s.undo_len(), 3);
    while s.undo().unwrap().is_some() {}
    assert_eq!(s.document().node(&"price".into()).unwrap().props["value"], json!(21));
    while s.redo().unwrap().is_some() {}
    assert_eq!(s.document().to_json(), current);
}

#[test]
fn second_writer_on_the_same_project_gets_a_conflict() {
    let db = TempDb::new("conflict");
    let mut first = PersistentSession::open_with(db.path(), options(None, false)).unwrap();
    build_power_bank(&mut first);
    let mut second = PersistentSession::open_with(db.path(), options(None, false)).unwrap();
    assert_eq!(second.project(), first.project());
    let stale = second.document().to_json();

    set_price(&mut first, 30);
    // Вторая сессия не знает о записи первой: её запись отклоняется целиком,
    // а память возвращается к тому, что она видела.
    let error = second
        .apply(op(json!({"op": "set_prop", "id": "price", "key": "value", "value": 40})), "ui")
        .unwrap_err();
    assert!(matches!(error, StoreError::Conflict { expected: 5, found: 6 }), "{error:?}");
    assert_eq!(second.document().to_json(), stale);
    assert!(matches!(second.undo(), Err(StoreError::Conflict { .. })));
    assert_eq!(second.document().to_json(), stale);
    drop(second);

    let s = PersistentSession::open(db.path()).unwrap();
    assert_eq!(s.document().to_json(), first.document().to_json());
    assert_eq!(s.seq(), 6);
}

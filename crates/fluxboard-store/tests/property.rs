//! Случайные сценарии: длинные последовательности допустимых и недопустимых
//! операций, отмен, повторов, снимков и «перезапусков» (сессия уничтожается и
//! открывается из файла заново).
//!
//! Проверяется:
//! * после каждого перезапуска документ из файла побайтно равен документу в
//!   памяти, а стеки отмены и повтора — той же глубины;
//! * отмена и повтор приводят ровно к тому состоянию, которое было записано;
//! * `document_at(seq)` для каждого `seq` равен состоянию, которое было
//!   в памяти после этой записи, `document_at_time` — тоже;
//! * отклонённая операция ничего не пишет в файл.
//!
//! Объём ограничен: два десятка зёрен по несколько сотен шагов, откатов
//! (`revert_to`) — не больше двух на прогон, потому что пакет отката содержит
//! обратные операции всех записей после цели и повторные откаты растут быстро.

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use common::{ORIGINS, Rng, TempDb, random_op};
use fluxboard_store::{EntryKind, PersistentSession, ProjectId, Seq, SessionOptions, SnapshotPolicy, StoreError};

const SEEDS: u64 = 20;
const STEPS: usize = 260;
const MAX_REVERTS: usize = 2;

/// То, что тест помнит независимо от хранилища.
struct Model {
    /// `states[seq]` — JSON документа сразу после записи `seq`.
    states: Vec<String>,
    /// `times[seq]` — время записи `seq` (для `seq = 0` — 0).
    times: Vec<i64>,
    /// Стеки отмены и повтора: номера записей.
    undo: Vec<Seq>,
    redo: Vec<Seq>,
    max_undo_depth: usize,
}

impl Model {
    fn head(&self) -> Seq {
        self.states.len() as Seq - 1
    }

    fn record(&mut self, kind: EntryKind, seq: Seq, ts_ms: i64, state: String) {
        assert_eq!(seq, self.head() + 1, "номера записей идут подряд");
        assert!(ts_ms >= *self.times.last().unwrap(), "время в журнале не убывает");
        self.states.push(state);
        self.times.push(ts_ms);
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
        if self.undo.len() > self.max_undo_depth {
            let excess = self.undo.len() - self.max_undo_depth;
            self.undo.drain(..excess);
        }
    }
}

/// Строки файла, которые не должны меняться от отклонённой операции.
fn fingerprint(raw: &rusqlite::Connection, project: ProjectId) -> (i64, i64, i64, String, i64) {
    raw.query_row(
        "SELECT (SELECT COUNT(*) FROM journal WHERE project_id = ?1),
                (SELECT COUNT(*) FROM snapshot WHERE project_id = ?1),
                head_seq, ids, updated_ms
         FROM project WHERE id = ?1",
        [project.0],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)),
    )
    .unwrap()
}

fn random_policy(rng: &mut Rng) -> SnapshotPolicy {
    SnapshotPolicy {
        every_ops: [None, Some(1), Some(3), Some(17), Some(200)][rng.below(5)],
        on_close: rng.chance(50),
    }
}

fn open(db: &TempDb, rng: &mut Rng, max_undo_depth: usize, clock: &Arc<AtomicI64>) -> PersistentSession {
    let mut options = SessionOptions { snapshots: random_policy(rng), ..SessionOptions::default() };
    options.store.max_undo_depth = max_undo_depth;
    let mut s = PersistentSession::open_with(db.path(), options).unwrap();
    // Часы идут вперёд неравномерно; иногда несколько записей в одну миллисекунду.
    let clock = Arc::clone(clock);
    let mut step = Rng::new(clock.load(Ordering::Relaxed) as u64 + 1);
    s.set_clock(move || clock.fetch_add(step.below(4) as i64, Ordering::Relaxed));
    s
}

fn assert_matches_model(s: &PersistentSession, model: &Model, context: &str) {
    assert_eq!(s.seq(), model.head(), "{context}: номер последней записи");
    assert_eq!(
        s.document().to_json(),
        model.states[model.head() as usize],
        "{context}: документ"
    );
    assert_eq!(s.undo_len(), model.undo.len(), "{context}: глубина отмены");
    assert_eq!(s.redo_len(), model.redo.len(), "{context}: глубина повтора");
    assert_eq!(s.can_undo(), !model.undo.is_empty(), "{context}");
    assert_eq!(s.can_redo(), !model.redo.is_empty(), "{context}");
}

fn run(seed: u64) {
    let mut rng = Rng::new(seed);
    let db = TempDb::new(&format!("property-{seed}"));
    let raw_holder = TempDbRaw::default();
    let clock = Arc::new(AtomicI64::new(1_000));
    // Часть прогонов — с маленькой глубиной отмены, чтобы предел срабатывал.
    let max_undo_depth = if seed.is_multiple_of(3) { 6 } else { 1000 };

    let mut s = open(&db, &mut rng, max_undo_depth, &clock);
    let project = s.project();
    let raw = raw_holder.get(&db);
    let mut model = Model {
        states: vec![s.document().to_json()],
        times: vec![0],
        undo: Vec::new(),
        redo: Vec::new(),
        max_undo_depth,
    };
    let (mut applied, mut rejected, mut restarts, mut reverts) = (0, 0, 0, 0);

    for step in 0..STEPS {
        let context = format!("зерно {seed}, шаг {step}");
        match rng.below(100) {
            // Операция: допустимая или нет.
            0..=57 => {
                let op = random_op(&mut rng, s.document(), 0);
                let before = fingerprint(raw, project);
                match s.apply(op, rng.pick(ORIGINS)) {
                    Ok(done) => match done.seq {
                        Some(seq) => {
                            applied += 1;
                            model.record(EntryKind::Apply, seq, done.ts_ms.unwrap(), s.document().to_json());
                        }
                        None => {
                            assert!(done.applied.changes.is_empty(), "{context}");
                            assert_eq!(fingerprint(raw, project), before, "{context}: пустая операция записана");
                        }
                    },
                    Err(StoreError::Rejected(_)) => {
                        rejected += 1;
                        assert_eq!(fingerprint(raw, project), before, "{context}: отклонённая операция записана");
                    }
                    Err(other) => panic!("{context}: {other:?}"),
                }
            }
            // Отмена.
            58..=72 => {
                let target = model.undo.last().copied();
                match (s.undo().unwrap_or_else(|e| panic!("{context}: {e:?}")), target) {
                    (Some(done), Some(target)) => {
                        let state = s.document().to_json();
                        // Отмена записи возвращает состояние, бывшее перед ней.
                        assert_eq!(state, model.states[target as usize - 1], "{context}: отмена №{target}");
                        model.record(EntryKind::Undo, done.seq.unwrap(), done.ts_ms.unwrap(), state);
                    }
                    (None, None) => {}
                    (got, want) => panic!("{context}: отмена {:?}, ожидалась цель {want:?}", got.map(|d| d.seq)),
                }
            }
            // Повтор.
            73..=83 => {
                let target = model.redo.last().copied();
                match (s.redo().unwrap_or_else(|e| panic!("{context}: {e:?}")), target) {
                    (Some(done), Some(target)) => {
                        let state = s.document().to_json();
                        // Повтор обращает отмену: состояние, бывшее перед ней.
                        assert_eq!(state, model.states[target as usize - 1], "{context}: повтор №{target}");
                        model.record(EntryKind::Redo, done.seq.unwrap(), done.ts_ms.unwrap(), state);
                    }
                    (None, None) => {}
                    (got, want) => panic!("{context}: повтор {:?}, ожидалась цель {want:?}", got.map(|d| d.seq)),
                }
            }
            // Снимок в случайном месте.
            84..=88 => s.snapshot().unwrap(),
            // Откат к случайной записи — обычная запись журнала.
            89 => {
                if reverts < MAX_REVERTS && model.head() > 0 {
                    reverts += 1;
                    let target = rng.below(model.head() as usize + 1) as Seq;
                    let done = s.revert_to(target, "ui").unwrap_or_else(|e| panic!("{context}: {e:?}"));
                    assert_eq!(s.document().to_json(), model.states[target as usize], "{context}: откат к №{target}");
                    if let Some(seq) = done.seq {
                        model.record(EntryKind::Apply, seq, done.ts_ms.unwrap(), s.document().to_json());
                    }
                }
            }
            // Перезапуск: аккуратный или «падение».
            _ => {
                restarts += 1;
                if rng.chance(50) {
                    s.close().unwrap();
                } else {
                    drop(s);
                }
                s = open(&db, &mut rng, max_undo_depth, &clock);
                assert_eq!(s.project(), project, "{context}: открыт тот же проект");
                assert!(s.open_report().skipped_snapshots.is_empty(), "{context}");
                assert_matches_model(&s, &model, &context);
                // Выборочно — прошлое.
                for _ in 0..3 {
                    let seq = rng.below(model.head() as usize + 1);
                    assert_eq!(
                        s.document_at(seq as Seq).unwrap().to_json(),
                        model.states[seq],
                        "{context}: document_at({seq})"
                    );
                }
            }
        }
        assert_matches_model(&s, &model, &context);
    }

    // Итог: перезапуск и вся история целиком.
    drop(s);
    let s = open(&db, &mut rng, max_undo_depth, &clock);
    assert_matches_model(&s, &model, &format!("зерно {seed}, конец"));
    for (seq, state) in model.states.iter().enumerate() {
        assert_eq!(&s.document_at(seq as Seq).unwrap().to_json(), state, "зерно {seed}: document_at({seq})");
    }
    // По времени: момент записи относится к последней записи с этим временем.
    for seq in (1..model.states.len()).step_by(7) {
        let ts_ms = model.times[seq];
        let last = model.times.iter().rposition(|t| *t <= ts_ms).unwrap();
        assert_eq!(
            s.document_at_time(ts_ms).unwrap().to_json(),
            model.states[last],
            "зерно {seed}: document_at_time({ts_ms})"
        );
    }
    assert_eq!(s.document_at_time(model.times.get(1).copied().unwrap_or(1) - 1).unwrap().to_json(), model.states[0]);
    // Журнал в файле — ровно то, что видела модель.
    let entries = s.entries(1..=Seq::MAX, usize::MAX).unwrap();
    assert_eq!(entries.len() as Seq, model.head());
    assert!(entries.iter().enumerate().all(|(i, e)| e.seq == i as Seq + 1 && e.ts_ms == model.times[i + 1]));

    // Прогон не выродился: было и применённое, и отклонённое, и перезапуски.
    assert!(applied > 20 && rejected > 5 && restarts > 2, "зерно {seed}: {applied}/{rejected}/{restarts}");
}

/// Постороннее соединение для проверки «ничего не записано»; живёт весь прогон.
#[derive(Default)]
struct TempDbRaw(std::cell::OnceCell<rusqlite::Connection>);

impl TempDbRaw {
    fn get(&self, db: &TempDb) -> &rusqlite::Connection {
        self.0.get_or_init(|| db.raw())
    }
}

#[test]
fn random_sessions_survive_restarts_exactly() {
    for seed in 0..SEEDS {
        run(seed);
    }
}

#[test]
fn random_sessions_with_snapshot_on_every_entry() {
    // Тот же прогон, но снимок после каждой записи и при каждом закрытии:
    // состояние всегда берётся из снимка, а не из проигрывания журнала.
    for seed in 100..103 {
        let mut rng = Rng::new(seed);
        let db = TempDb::new(&format!("property-snap-{seed}"));
        let options = || SessionOptions {
            snapshots: SnapshotPolicy { every_ops: Some(1), on_close: true },
            ..SessionOptions::default()
        };
        let mut s = PersistentSession::open_with(db.path(), options()).unwrap();
        let mut states = vec![s.document().to_json()];
        for step in 0..200 {
            let before = s.seq();
            match rng.below(10) {
                0 | 1 => drop(s.undo().unwrap()),
                2 => drop(s.redo().unwrap()),
                3 => {
                    let expected = (s.document().to_json(), s.undo_len(), s.redo_len(), s.seq());
                    drop(s);
                    s = PersistentSession::open_with(db.path(), options()).unwrap();
                    assert_eq!((s.document().to_json(), s.undo_len(), s.redo_len(), s.seq()), expected);
                    assert_eq!(s.open_report().replayed, 0, "зерно {seed}, шаг {step}");
                }
                _ => {
                    let op = random_op(&mut rng, s.document(), 0);
                    match s.apply(op, "ui") {
                        Ok(_) | Err(StoreError::Rejected(_)) => {}
                        Err(other) => panic!("зерно {seed}, шаг {step}: {other:?}"),
                    }
                }
            }
            if s.seq() > before {
                states.push(s.document().to_json());
            }
        }
        for (seq, state) in states.iter().enumerate() {
            assert_eq!(&s.document_at(seq as Seq).unwrap().to_json(), state, "зерно {seed}: document_at({seq})");
        }
    }
}

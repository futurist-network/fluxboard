//! «Любую цепочку операций можно откатить до пустого полотна».
//!
//! Длинные случайные цепочки допустимых и недопустимых операций. Генератор
//! случайных чисел — простой xorshift с фиксированным зерном: прогон повторяем.

use std::collections::BTreeMap;

use fluxboard_core::{
    Document, EdgeId, Endpoint, GroupId, NodeId, Op, Position, ScenarioId, Session, Size,
};
use serde_json::{Value, json};

struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: usize) -> usize {
        ((self.next() >> 33) % n as u64) as usize
    }

    fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }

    fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
        items[self.below(items.len())]
    }
}

const KEYS: &[&str] = &["value", "title", "k", "meta", ""];
const PORTS: &[&str] = &["in", "out", "a", "b", ""];
const LAYERS: &[&str] = &["финансы", "задачи", "источники"];
const NAMES: &[&str] = &["5 станций", "10 станций", "оптимист", "пессимист", "план", ""];

/// Существующий идентификатор либо (изредка) несуществующий.
fn pick_id<K: Ord + Clone + From<String>, V>(rng: &mut Rng, map: &BTreeMap<K, V>) -> K {
    if map.is_empty() || rng.chance(6) {
        return K::from(format!("ghost{}", rng.below(3)));
    }
    map.keys().nth(rng.below(map.len())).cloned().unwrap_or_else(|| K::from(String::new()))
}

fn coordinate(rng: &mut Rng) -> f64 {
    match rng.below(40) {
        0 => f64::NAN,
        1 => f64::INFINITY,
        2 => -1.0,
        _ => rng.below(2000) as f64 / 8.0,
    }
}

fn value(rng: &mut Rng, depth: u32) -> Value {
    match rng.below(if depth < 2 { 8 } else { 6 }) {
        0 => Value::Null,
        1 => json!(rng.below(100)),
        2 => json!(rng.below(1000) as f64 / 7.0),
        3 => json!(rng.chance(50)),
        4 => json!(format!("текст {}", rng.below(10))),
        5 => json!(-(rng.below(50) as i64)),
        6 => Value::Array((0..rng.below(3)).map(|_| value(rng, depth + 1)).collect()),
        _ => Value::Object(
            (0..rng.below(3)).map(|i| (format!("f{i}"), value(rng, depth + 1))).collect(),
        ),
    }
}

fn optional<T>(rng: &mut Rng, percent: usize, make: impl FnOnce(&mut Rng) -> T) -> Option<T> {
    if rng.chance(percent) { Some(make(rng)) } else { None }
}

fn endpoint(rng: &mut Rng, doc: &Document) -> Endpoint {
    let node = pick_id(rng, doc.nodes());
    // Изредка — пустой порт (последний элемент списка).
    let limit = if rng.chance(97) { 4 } else { 5 };
    Endpoint { node, port: rng.pick(&PORTS[..limit]).to_string() }
}

fn key(rng: &mut Rng) -> String {
    // Изредка — пустой ключ (последний элемент списка).
    let limit = if rng.chance(97) { 4 } else { 5 };
    rng.pick(&KEYS[..limit]).to_string()
}

fn random_op(rng: &mut Rng, doc: &Document, depth: u32) -> Op {
    match rng.below(if depth < 2 { 23 } else { 21 }) {
        0..=3 => Op::AddNode {
            id: optional(rng, 25, |r| NodeId::new(format!("x{}", r.below(12)))),
            kind: if rng.chance(97) { rng.pick(&["note", "param", "table", "chart"]).to_string() } else { String::new() },
            position: Position { x: coordinate(rng), y: coordinate(rng) },
            size: Size { w: coordinate(rng), h: coordinate(rng) },
            props: (0..rng.below(3)).map(|_| (key(rng), value(rng, 0))).collect(),
            formulas: (0..rng.below(2)).map(|_| (rng.pick(&PORTS[..4]).to_string(), "a + b".to_string())).collect(),
            layer: optional(rng, 30, |r| r.pick(LAYERS).to_string()),
            parent: optional(rng, 25, |r| pick_id(r, doc.nodes())),
        },
        4 => Op::RemoveNode { id: pick_id(rng, doc.nodes()) },
        5 => Op::MoveNode { id: pick_id(rng, doc.nodes()), position: Position { x: coordinate(rng), y: coordinate(rng) } },
        6 => Op::ResizeNode { id: pick_id(rng, doc.nodes()), size: Size { w: coordinate(rng), h: coordinate(rng) } },
        7 | 8 => Op::SetProp { id: pick_id(rng, doc.nodes()), key: key(rng), value: optional(rng, 85, |r| value(r, 0)) },
        9 => Op::SetFormula {
            id: pick_id(rng, doc.nodes()),
            port: rng.pick(PORTS).to_string(),
            expr: optional(rng, 70, |r| format!("x * {}", r.below(5))),
        },
        10..=12 => Op::AddEdge {
            id: optional(rng, 15, |r| EdgeId::new(format!("link{}", r.below(8)))),
            from: endpoint(rng, doc),
            to: endpoint(rng, doc),
        },
        13 => Op::RemoveEdge { id: pick_id(rng, doc.edges()) },
        14 => Op::Group {
            id: optional(rng, 15, |r| GroupId::new(format!("grp{}", r.below(4)))),
            ids: (0..rng.below(4)).map(|_| pick_id(rng, doc.nodes())).collect(),
            title: format!("Группа {}", rng.below(9)),
        },
        15 => Op::Ungroup { id: pick_id(rng, doc.groups()) },
        16 => Op::SetLayer { id: pick_id(rng, doc.nodes()), layer: optional(rng, 60, |r| r.pick(LAYERS).to_string()) },
        17 => Op::SetParent { id: pick_id(rng, doc.nodes()), parent: optional(rng, 65, |r| pick_id(r, doc.nodes())) },
        18 => {
            if rng.chance(60) {
                Op::AddScenario {
                    id: optional(rng, 20, |r| ScenarioId::new(format!("sc{}", r.below(4)))),
                    name: rng.pick(NAMES).to_string(),
                    overrides: (0..rng.below(3))
                        .map(|_| (pick_id(rng, doc.nodes()), (0..rng.below(3)).map(|_| (key(rng), value(rng, 0))).collect()))
                        .collect(),
                }
            } else {
                Op::RemoveScenario { id: pick_id(rng, doc.scenarios()) }
            }
        }
        19 => Op::SetOverride {
            scenario: pick_id(rng, doc.scenarios()),
            id: pick_id(rng, doc.nodes()),
            key: key(rng),
            value: optional(rng, 90, |r| value(r, 0)),
        },
        20 => Op::ClearOverride { scenario: pick_id(rng, doc.scenarios()), id: pick_id(rng, doc.nodes()), key: key(rng) },
        // Пакет собирается по текущему документу, поэтому его поздние операции
        // нередко оказываются недопустимыми — это и проверяет атомарность.
        _ => Op::Batch { ops: (0..rng.below(6)).map(|_| random_op(rng, doc, depth + 1)).collect() },
    }
}

/// Операция без NaN и бесконечностей переживает JSON без потерь.
fn check_op_json(op: &Op) {
    let debug = format!("{op:?}");
    if debug.contains("NaN") || debug.contains("inf") {
        return;
    }
    let text = serde_json::to_string(op).unwrap();
    let back: Op = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{e}: {text}"));
    assert_eq!(serde_json::to_string(&back).unwrap(), text);
}

#[derive(Default)]
struct Stats {
    ok: BTreeMap<&'static str, usize>,
    failed: BTreeMap<&'static str, usize>,
    no_op: usize,
}

impl Stats {
    fn assert_covered(&self) {
        let all = [
            "add_node", "remove_node", "move_node", "resize_node", "set_prop", "set_formula",
            "add_edge", "remove_edge", "group", "ungroup", "set_layer", "set_parent",
            "add_scenario", "remove_scenario", "set_override", "clear_override", "batch",
        ];
        for name in all {
            assert!(self.ok.get(name).copied().unwrap_or(0) > 0, "операция {name} ни разу не прошла");
            assert!(self.failed.get(name).copied().unwrap_or(0) > 0, "операция {name} ни разу не была отклонена");
        }
        assert!(self.no_op > 0);
    }
}

/// Применяет случайную операцию и проверяет общие свойства одного шага.
/// Возвращает `true`, если операция попала в историю.
fn step(rng: &mut Rng, s: &mut Session, stats: &mut Stats) -> bool {
    let op = random_op(rng, s.document(), 0);
    check_op_json(&op);
    let name = op.name();
    let before = s.document().clone();
    let history = (s.undo_len(), s.redo_len());
    match s.apply(op) {
        Err(error) => {
            *stats.failed.entry(name).or_default() += 1;
            assert!(!error.to_string().is_empty());
            assert_eq!(s.document(), &before, "отклонённая операция изменила документ: {error}");
            assert_eq!((s.undo_len(), s.redo_len()), history);
            false
        }
        Ok(applied) => {
            if let Err(e) = s.document().validate() {
                panic!("после {:?} нарушен инвариант: {e}", applied.op);
            }
            check_op_json(&applied.op);
            check_op_json(&applied.inverse);
            if applied.changes.is_empty() {
                stats.no_op += 1;
                assert_eq!(s.document(), &before, "изменений нет, а документ другой");
                assert_eq!((s.undo_len(), s.redo_len()), history);
                false
            } else {
                *stats.ok.entry(name).or_default() += 1;
                assert_ne!(s.document(), &before, "изменения заявлены, а документ прежний");
                assert_eq!((s.undo_len(), s.redo_len()), (history.0 + 1, 0));
                true
            }
        }
    }
}

#[test]
fn any_chain_can_be_undone_to_empty_canvas_and_redone() {
    let mut stats = Stats::default();
    let mut largest = 0;
    for seed in 1..=12 {
        let mut rng = Rng::new(seed);
        let mut s = Session::new();
        // states[i] — документ после i записанных операций.
        let mut states = vec![s.document().clone()];
        for _ in 0..1500 {
            if step(&mut rng, &mut s, &mut stats) {
                states.push(s.document().clone());
            }
        }
        largest = largest.max(s.document().nodes().len());
        let last = states.len() - 1;
        assert_eq!(s.undo_len(), last);
        let final_json = s.document().to_json();

        // Сохранение итогового документа без потерь.
        let loaded = Document::from_json(&final_json).unwrap();
        assert_eq!(&loaded, s.document());
        assert_eq!(loaded.to_json(), final_json);

        // Откат шаг за шагом до пустого полотна.
        for i in (0..last).rev() {
            let undone = s.undo().unwrap().expect("должно быть что отменять");
            assert!(!undone.changes.is_empty());
            assert_eq!(s.document(), &states[i], "зерно {seed}: откат к шагу {i} неточен");
        }
        assert!(s.undo().unwrap().is_none());
        assert_eq!(s.document(), &Document::new(), "зерно {seed}: полотно не пусто");
        assert!(s.document().is_empty());
        assert_eq!(s.redo_len(), last);

        // Повтор шаг за шагом до итогового состояния.
        for (i, state) in states.iter().enumerate().skip(1) {
            s.redo().unwrap().expect("должно быть что повторять");
            assert_eq!(s.document(), state, "зерно {seed}: повтор шага {i} неточен");
        }
        assert!(s.redo().unwrap().is_none());
        assert_eq!(s.document().to_json(), final_json, "зерно {seed}: итог после повтора другой");

        // И ещё раз назад: обратные операции, полученные при повторе, тоже точны.
        while s.undo().unwrap().is_some() {}
        assert_eq!(s.document(), &Document::new());
    }
    stats.assert_covered();
    assert!(largest >= 10, "документы слишком малы для содержательной проверки: {largest}");
}

#[test]
fn interleaved_undo_redo_matches_linear_history_model() {
    let mut stats = Stats::default();
    for seed in 100..108 {
        let mut rng = Rng::new(seed);
        let mut s = Session::new();
        // Модель истории: список состояний и указатель на текущее.
        let mut states = vec![s.document().clone()];
        let mut cursor = 0usize;
        for _ in 0..2500 {
            match rng.below(100) {
                0..=13 => {
                    let undone = s.undo().unwrap();
                    assert_eq!(undone.is_some(), cursor > 0);
                    cursor = cursor.saturating_sub(1);
                }
                14..=24 => {
                    let redone = s.redo().unwrap();
                    assert_eq!(redone.is_some(), cursor + 1 < states.len());
                    if redone.is_some() {
                        cursor += 1;
                    }
                }
                _ => {
                    if step(&mut rng, &mut s, &mut stats) {
                        states.truncate(cursor + 1);
                        states.push(s.document().clone());
                        cursor += 1;
                    }
                }
            }
            assert_eq!(s.document(), &states[cursor], "зерно {seed}");
            assert_eq!(s.undo_len(), cursor);
            assert_eq!(s.redo_len(), states.len() - 1 - cursor);
        }
        while s.undo().unwrap().is_some() {}
        assert_eq!(s.document(), &Document::new(), "зерно {seed}: полотно не пусто");
    }
}

/// Обратная операция из `Applied`, применённая как обычная операция
/// (так её применит интерфейс или ИИ), точно возвращает документ.
#[test]
fn inverse_applied_as_plain_op_restores_document() {
    let mut rng = Rng::new(777);
    let mut s = Session::new();
    for _ in 0..3000 {
        let before = s.document().clone();
        let op = random_op(&mut rng, s.document(), 0);
        if let Ok(applied) = s.apply(op)
            && rng.chance(40)
        {
            let after = s.document().clone();
            // Обратная операция идёт через JSON, как по каналу связи.
            let inverse: Op = serde_json::from_str(&serde_json::to_string(&applied.inverse).unwrap()).unwrap();
            let back = s.apply(inverse).unwrap();
            assert_eq!(s.document(), &before);
            // Обратная к обратной снова даёт результат исходной операции.
            s.apply(back.inverse).unwrap();
            assert_eq!(s.document(), &after);
        }
    }
    while s.undo().unwrap().is_some() {}
    assert_eq!(s.document(), &Document::new());
}

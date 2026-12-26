//! Общее для тестов: временные файлы, генератор случайных чисел и операций.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use fluxboard_core::{Document, EdgeId, Endpoint, GroupId, NodeId, Op, Position, ScenarioId, Size};
use fluxboard_store::{PersistentSession, SessionOptions, SnapshotPolicy};
use serde_json::{Value, json};

/// Временный файл базы; удаляется вместе со спутниками WAL при выходе из области.
pub struct TempDb(PathBuf);

impl TempDb {
    pub fn new(name: &str) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let file = format!(
            "fluxboard-store-test-{}-{name}-{}-{nanos}.sqlite",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        );
        Self(std::env::temp_dir().join(file))
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    /// Второе, «постороннее» соединение с тем же файлом.
    pub fn raw(&self) -> rusqlite::Connection {
        rusqlite::Connection::open(&self.0).unwrap()
    }
}

impl Drop for TempDb {
    fn drop(&mut self) {
        for suffix in ["", "-wal", "-shm", "-journal"] {
            let mut name = self.0.clone().into_os_string();
            name.push(suffix);
            let _ = std::fs::remove_file(PathBuf::from(name));
        }
    }
}

/// Настройки с заданной политикой снимков.
pub fn options(every_ops: Option<u32>, on_close: bool) -> SessionOptions {
    SessionOptions { snapshots: SnapshotPolicy { every_ops, on_close }, ..SessionOptions::default() }
}

pub fn op(value: Value) -> Op {
    serde_json::from_value(value).unwrap()
}

/// Модель аренды пауэрбанков отдельными операциями от разных источников:
/// 5 станций × 4 аренды × 20 MDL × 30 дней, узел с формулой и сценарий «10 станций».
pub fn build_power_bank(s: &mut PersistentSession) {
    let param = |id: &str, title: &str, value: i64, y: i64| {
        json!({"op": "add_node", "id": id, "type": "param",
               "position": {"x": 0, "y": y}, "size": {"w": 220, "h": 80},
               "props": {"name": id, "title": title, "value": value}, "layer": "финансы"})
    };
    s.apply(op(param("stations", "Станций", 5, 0)), "ui").unwrap();
    s.apply(op(param("rentals", "Аренд в день на станцию", 4, 100)), "ui").unwrap();
    // Так приходит ответ ИИ: один пакет.
    let answer = json!({"op": "batch", "ops": [
        param("price", "Цена аренды, MDL", 20, 200),
        param("days", "Дней в месяце", 30, 300),
        {"op": "set_prop", "id": "price", "key": "currency", "value": "MDL"},
        {"op": "add_node", "id": "revenue", "type": "metric",
         "position": {"x": 400.5, "y": 150.25}, "size": {"w": 260, "h": 120},
         "props": {"title": "Выручка в месяц", "currency": "MDL", "precision": 0.1}, "layer": "финансы"},
        {"op": "set_formula", "id": "revenue", "port": "value", "expr": "stations * rentals * price * days"},
        {"op": "add_edge", "from": {"node": "stations", "port": "value"}, "to": {"node": "revenue", "port": "stations"}},
        {"op": "add_edge", "from": {"node": "rentals", "port": "value"}, "to": {"node": "revenue", "port": "rentals"}},
        {"op": "add_edge", "from": {"node": "price", "port": "value"}, "to": {"node": "revenue", "port": "price"}},
        {"op": "add_edge", "from": {"node": "days", "port": "value"}, "to": {"node": "revenue", "port": "days"}},
        {"op": "group", "ids": ["stations", "rentals", "price", "days", "revenue"], "title": "Аренда пауэрбанков"}
    ]});
    s.apply(op(answer), "ai").unwrap();
    s.apply(op(json!({"op": "add_scenario", "id": "x10", "name": "10 станций"})), "voice").unwrap();
    s.apply(
        op(json!({"op": "set_override", "scenario": "x10", "id": "stations", "key": "value", "value": 10})),
        "voice",
    )
    .unwrap();
}

/// Сверяет модель пауэрбанков по существу, а не только по байтам.
pub fn assert_power_bank(doc: &Document) {
    let value = |scenario: Option<&ScenarioId>, id: &str| {
        doc.effective_prop(scenario, &NodeId::from(id), "value").and_then(Value::as_i64).unwrap()
    };
    let x10 = ScenarioId::from("x10");
    assert_eq!(value(None, "stations"), 5);
    assert_eq!(value(None, "rentals"), 4);
    assert_eq!(value(None, "price"), 20);
    assert_eq!(value(None, "days"), 30);
    assert_eq!(value(Some(&x10), "stations"), 10);
    assert_eq!(doc.scenarios()["x10"].name, "10 станций");
    assert_eq!(
        doc.node(&NodeId::from("revenue")).unwrap().formulas["value"],
        "stations * rentals * price * days"
    );
    assert_eq!(doc.edges().len(), 4);
    assert_eq!(doc.groups().len(), 1);
}

// ----- Случайные операции (тот же генератор, что в тестах ядра) -----

pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    pub fn below(&mut self, n: usize) -> usize {
        ((self.next() >> 33) % n as u64) as usize
    }

    pub fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }

    pub fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
        items[self.below(items.len())]
    }
}

const KEYS: &[&str] = &["value", "title", "k", "meta", ""];
const PORTS: &[&str] = &["in", "out", "a", "b", ""];
const LAYERS: &[&str] = &["финансы", "задачи", "источники"];
const NAMES: &[&str] = &["5 станций", "10 станций", "оптимист", "пессимист", "план", ""];
pub const ORIGINS: &[&str] = &["ui", "ai", "voice"];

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
    match rng.below(if depth < 2 { 9 } else { 7 }) {
        0 => Value::Null,
        1 => json!(rng.below(100)),
        2 => json!(rng.below(1000) as f64 / 7.0),
        3 => json!(rng.chance(50)),
        4 => json!(format!("текст \"{}\"\n", rng.below(10))),
        5 => json!(-(rng.below(50) as i64)),
        // Числа, на которых ломается неаккуратная запись: большие целые и «длинные» дроби.
        6 => edge_number(rng),
        7 => Value::Array((0..rng.below(3)).map(|_| value(rng, depth + 1)).collect()),
        _ => Value::Object(
            (0..rng.below(3)).map(|i| (format!("f{i}"), value(rng, depth + 1))).collect(),
        ),
    }
}

fn edge_number(rng: &mut Rng) -> Value {
    match rng.below(6) {
        0 => json!(u64::MAX),
        1 => json!(i64::MIN),
        2 => json!(0.1 + 0.2),
        3 => json!(1e300),
        4 => json!(5e-324),
        _ => json!(1.0),
    }
}

fn optional<T>(rng: &mut Rng, percent: usize, make: impl FnOnce(&mut Rng) -> T) -> Option<T> {
    if rng.chance(percent) { Some(make(rng)) } else { None }
}

fn endpoint(rng: &mut Rng, doc: &Document) -> Endpoint {
    let node = pick_id(rng, doc.nodes());
    let limit = if rng.chance(97) { 4 } else { 5 };
    Endpoint { node, port: rng.pick(&PORTS[..limit]).to_string() }
}

fn key(rng: &mut Rng) -> String {
    let limit = if rng.chance(97) { 4 } else { 5 };
    rng.pick(&KEYS[..limit]).to_string()
}

/// Случайная операция: чаще допустимая, но нередко и нет.
pub fn random_op(rng: &mut Rng, doc: &Document, depth: u32) -> Op {
    match rng.below(if depth < 2 { 23 } else { 21 }) {
        0..=3 => Op::AddNode {
            id: optional(rng, 25, |r| NodeId::new(format!("x{}", r.below(12)))),
            kind: if rng.chance(97) {
                rng.pick(&["note", "param", "table", "chart"]).to_string()
            } else {
                String::new()
            },
            position: Position { x: coordinate(rng), y: coordinate(rng) },
            size: Size { w: coordinate(rng), h: coordinate(rng) },
            props: (0..rng.below(3)).map(|_| (key(rng), value(rng, 0))).collect(),
            formulas: (0..rng.below(2))
                .map(|_| (rng.pick(&PORTS[..4]).to_string(), "a + b".to_string()))
                .collect(),
            layer: optional(rng, 30, |r| r.pick(LAYERS).to_string()),
            parent: optional(rng, 25, |r| pick_id(r, doc.nodes())),
        },
        4 => Op::RemoveNode { id: pick_id(rng, doc.nodes()) },
        5 => Op::MoveNode {
            id: pick_id(rng, doc.nodes()),
            position: Position { x: coordinate(rng), y: coordinate(rng) },
        },
        6 => Op::ResizeNode {
            id: pick_id(rng, doc.nodes()),
            size: Size { w: coordinate(rng), h: coordinate(rng) },
        },
        7 | 8 => Op::SetProp {
            id: pick_id(rng, doc.nodes()),
            key: key(rng),
            value: optional(rng, 85, |r| value(r, 0)),
        },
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
        16 => Op::SetLayer {
            id: pick_id(rng, doc.nodes()),
            layer: optional(rng, 60, |r| r.pick(LAYERS).to_string()),
        },
        17 => Op::SetParent {
            id: pick_id(rng, doc.nodes()),
            parent: optional(rng, 65, |r| pick_id(r, doc.nodes())),
        },
        18 => {
            if rng.chance(60) {
                Op::AddScenario {
                    id: optional(rng, 20, |r| ScenarioId::new(format!("sc{}", r.below(4)))),
                    name: rng.pick(NAMES).to_string(),
                    overrides: (0..rng.below(3))
                        .map(|_| {
                            (
                                pick_id(rng, doc.nodes()),
                                (0..rng.below(3)).map(|_| (key(rng), value(rng, 0))).collect(),
                            )
                        })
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
        20 => Op::ClearOverride {
            scenario: pick_id(rng, doc.scenarios()),
            id: pick_id(rng, doc.nodes()),
            key: key(rng),
        },
        _ => Op::Batch { ops: (0..rng.below(6)).map(|_| random_op(rng, doc, depth + 1)).collect() },
    }
}

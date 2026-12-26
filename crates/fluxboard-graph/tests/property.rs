//! Случайные цепочки операций через `Session`.
//!
//! После КАЖДОГО шага (операция, пакет, отмена, повтор) граф, обновлённый
//! частично, сверяется с `Graph::new` и с наивным эталоном во всех сценариях
//! (это делает `Model::sync` → `check_update`), а здесь добавлены проверки
//! «лишнего не считали» по виду операции, порядка пересчёта, `diff` и
//! «отстающего» графа, которому изменения отдают склеенными пачками.
//!
//! Генератор детерминирован: зерно и номер шага печатаются при падении вместе
//! с полным списком операций в JSON, прогон можно повторить.
//!
//! Модели намеренно маленькие (до 12 узлов, 4 порта, 3 сценария): эталон
//! рекурсивный и квадратичный, а мелкий набор имён даёт частые совпадения —
//! циклы, ссылки на удалённое, формулы поверх свойств и входов.

mod common;

use std::collections::{BTreeMap, BTreeSet};

use common::{Model, Rng, add_node, assert_same, nid, sid};
use fluxboard_core::{Change, Document, Endpoint, Op, Position};
use fluxboard_expr::Ref;
use fluxboard_graph::{Cell, CellKind, CellValue, Graph, Scope, Update, ValueError};
use serde_json::{Map, Value, json};

/// Узлы. Среди них — имя с дефисом (в формуле пишется в скобках), кириллица
/// и узел `self`, который из чужих формул недостижим.
const NODES: &[&str] = &[
    "a", "b", "c", "d", "e", "f", "g", "h", "k", "x-1", "узел", "self",
];
const PORTS: &[&str] = &["value", "in", "out", "rate"];
const SCENARIOS: &[&str] = &["s0", "s1", "s2"];

const SEEDS: u64 = 48;
const STEPS: usize = 250;

/// Что успел сделать прогон — чтобы генератор не выродился незаметно.
#[derive(Debug, Default)]
struct Stats {
    applied: usize,
    rejected: usize,
    noop: usize,
    undone: usize,
    redone: usize,
    batches: usize,
    max_nodes: usize,
    max_scenarios: usize,
    structure_rebuilds: usize,
    /// Шаги, после которых в модели был хотя бы один цикл и т. д.
    with_cycle: usize,
    with_parse: usize,
    with_eval: usize,
    with_unknown_ref: usize,
    with_upstream: usize,
    with_non_numeric: usize,
    with_input: usize,
    numbers: usize,
}

/// При падении печатает зерно, шаг и все операции прогона.
struct Trace {
    seed: u64,
    steps: Vec<String>,
}

impl Drop for Trace {
    fn drop(&mut self) {
        if std::thread::panicking() {
            eprintln!(
                "--- зерно {}, упал шаг {} (с нуля); операции:",
                self.seed,
                self.steps.len().saturating_sub(1)
            );
            for (i, step) in self.steps.iter().enumerate() {
                eprintln!("{i:4}: {step}");
            }
        }
    }
}

fn existing(doc: &Document) -> Vec<&str> {
    doc.nodes().keys().map(|id| id.as_str()).collect()
}

/// Чаще существующий узел, иногда — любой из набора (может не существовать).
fn some_node<'a>(rng: &mut Rng, doc: &'a Document) -> &'a str {
    let nodes = existing(doc);
    if !nodes.is_empty() && rng.chance(90) {
        nodes[rng.below(nodes.len())]
    } else {
        rng.pick(NODES)
    }
}

fn number(rng: &mut Rng) -> Value {
    match rng.below(14) {
        0 => json!(0),
        1 => json!(-0.0),
        2 => json!(1e308),
        3 => json!(2.5),
        4 => json!(-3),
        _ => json!(rng.below(20) as i64),
    }
}

fn value(rng: &mut Rng) -> Value {
    if rng.chance(82) {
        return number(rng);
    }
    match rng.below(5) {
        0 => json!("5"),
        1 => json!(true),
        2 => json!([1, 2]),
        3 => json!({"k": 1}),
        _ => json!("текст"),
    }
}

fn reference(rng: &mut Rng, doc: &Document) -> String {
    match rng.below(12) {
        0 => "@self".to_owned(),
        1 | 2 => format!("@self.{}", rng.pick(PORTS)),
        3 => "@missing".to_owned(),
        4 => Ref::port(some_node(rng, doc), "nope").to_string(),
        5..=7 => Ref::node(some_node(rng, doc)).to_string(),
        _ => Ref::port(some_node(rng, doc), rng.pick(PORTS)).to_string(),
    }
}

fn expr(rng: &mut Rng, doc: &Document, depth: usize) -> String {
    if depth == 0 || rng.chance(35) {
        return if rng.chance(75) {
            reference(rng, doc)
        } else {
            rng.pick(&["0", "1", "3", "0.5", "100"]).to_owned()
        };
    }
    let sub = |rng: &mut Rng| expr(rng, doc, depth - 1);
    match rng.below(11) {
        0..=4 => {
            let (l, r) = (sub(rng), sub(rng));
            format!("{l} {} {r}", rng.pick(&["+", "-", "*", "/"]))
        }
        5 => format!("-{}", sub(rng)),
        6 => format!("({})", sub(rng)),
        7 => {
            let (l, r) = (sub(rng), sub(rng));
            format!("{}({l}, {r})", rng.pick(&["sum", "min", "max", "MAX"]))
        }
        8 => format!("round({}, {})", sub(rng), rng.below(3)),
        // Неизвестная функция и неверное число аргументов — ошибки вычисления.
        9 => format!("{}({})", rng.pick(&["abs", "foo", "sum"]), sub(rng)),
        _ => {
            let (l, r) = (sub(rng), sub(rng));
            format!("abs({l}, {r})")
        }
    }
}

fn formula(rng: &mut Rng, doc: &Document) -> String {
    if rng.chance(7) {
        // Не разбирается.
        return rng
            .pick(&["@a +", "((1)", "@a-b", "1 2", "abs(", "@", "@a..b", "* 2"])
            .to_owned();
    }
    expr(rng, doc, 2)
}

fn object(rng: &mut Rng, count: usize, mut item: impl FnMut(&mut Rng) -> Value) -> Value {
    let mut map = Map::new();
    for _ in 0..count {
        let port = rng.pick(PORTS);
        map.insert(port.to_owned(), item(rng));
    }
    Value::Object(map)
}

fn gen_op(rng: &mut Rng, doc: &Document, allow_batch: bool) -> Op {
    let node = some_node(rng, doc).to_owned();
    let port = rng.pick(PORTS).to_owned();
    let scenarios: Vec<&str> = doc.scenarios().keys().map(|id| id.as_str()).collect();
    let scenario = if !scenarios.is_empty() && rng.chance(92) {
        scenarios[rng.below(scenarios.len())]
    } else {
        rng.pick(SCENARIOS)
    };
    // Пока узлов мало — в основном добавляем.
    let roll = if doc.nodes().len() < 4 && rng.chance(50) {
        0
    } else {
        rng.below(100)
    };
    match roll {
        0..=8 => {
            let absent: Vec<&str> = NODES
                .iter()
                .copied()
                .filter(|id| doc.node(&nid(id)).is_none())
                .collect();
            // Изредка — существующий идентификатор: операция будет отклонена.
            let id = if absent.is_empty() || rng.chance(5) {
                rng.pick(NODES)
            } else {
                absent[rng.below(absent.len())]
            };
            let props = rng.below(4);
            let props = object(rng, props, value);
            let formulas = rng.below(3);
            let formulas = object(rng, formulas, |rng| json!(formula(rng, doc)));
            add_node(id, props, formulas)
        }
        9..=13 => Op::RemoveNode { id: nid(&node) },
        14..=31 => Op::SetProp {
            id: nid(&node),
            key: port,
            // Изредка удаляем свойство.
            value: (!rng.chance(8)).then(|| value(rng)),
        },
        32..=51 => Op::SetFormula {
            id: nid(&node),
            port,
            expr: (!rng.chance(15)).then(|| formula(rng, doc)),
        },
        52..=61 => Op::AddEdge {
            id: None,
            from: Endpoint::new(node.as_str(), port.as_str()),
            to: Endpoint::new(some_node(rng, doc), rng.pick(PORTS)),
        },
        62..=66 => {
            let edges: Vec<_> = doc.edges().keys().cloned().collect();
            let id = if edges.is_empty() {
                fluxboard_core::EdgeId::new("нет")
            } else {
                edges[rng.below(edges.len())].clone()
            };
            Op::RemoveEdge { id }
        }
        67..=70 => {
            let id = rng.pick(SCENARIOS);
            let overrides = if rng.chance(50) && !doc.nodes().is_empty() {
                json!({ node: { port: value(rng) } })
            } else {
                json!({})
            };
            Op::AddScenario {
                id: Some(sid(id)),
                name: format!("Сценарий {id}"),
                overrides: serde_json::from_value(overrides).expect("overrides"),
            }
        }
        71..=72 => Op::RemoveScenario { id: sid(scenario) },
        73..=85 => Op::SetOverride {
            scenario: sid(scenario),
            id: nid(&node),
            key: port,
            value: Some(value(rng)),
        },
        86..=89 => {
            // Предпочитаем существующее переопределение.
            let present: Vec<(String, String)> = doc
                .scenario(&sid(scenario))
                .into_iter()
                .flat_map(|s| &s.overrides)
                .flat_map(|(id, props)| props.keys().map(|k| (id.as_str().to_owned(), k.clone())))
                .collect();
            let (id, key) = if present.is_empty() || rng.chance(15) {
                (node, port)
            } else {
                present[rng.below(present.len())].clone()
            };
            Op::ClearOverride {
                scenario: sid(scenario),
                id: nid(&id),
                key,
            }
        }
        90..=92 => Op::MoveNode {
            id: nid(&node),
            position: Position {
                x: rng.below(500) as f64,
                y: rng.below(500) as f64,
            },
        },
        _ if allow_batch => {
            // Операции пакета придуманы по документу ДО пакета, поэтому
            // иногда противоречат друг другу — тогда пакет отклоняется целиком.
            let count = 2 + rng.below(4);
            Op::Batch {
                ops: (0..count).map(|_| gen_op(rng, doc, false)).collect(),
            }
        }
        _ => Op::SetProp {
            id: nid(&node),
            key: port,
            value: Some(number(rng)),
        },
    }
}

fn overridden(doc: &Document, scope: &Scope, node: &str, key: &str) -> bool {
    scope
        .scenario_id()
        .and_then(|id| doc.scenario(id))
        .and_then(|s| s.overrides.get(&nid(node)))
        .is_some_and(|props| props.contains_key(key))
}

/// Проверки «лишнего не считали», которые следуют из вида операции.
fn check_minimal(doc: &Document, op: &Op, changes: &[Change], update: &Update) {
    if changes.is_empty() {
        assert!(update.is_empty(), "пустой список изменений: {update:?}");
        assert!(!update.structure_rebuilt);
    }
    let touched: BTreeSet<&Scope> = update
        .changed
        .iter()
        .map(|c| &c.scope)
        .chain(update.recomputed.iter().map(|(s, _)| s))
        .collect();
    match op {
        Op::SetOverride { scenario, .. } | Op::ClearOverride { scenario, .. } => {
            let only = Scope::Scenario(scenario.clone());
            assert!(
                touched.iter().all(|s| **s == only),
                "переопределение в {only} затронуло другие сценарии: {touched:?}"
            );
            assert!(!update.structure_rebuilt);
            assert!(update.scopes_added.is_empty() && update.scopes_removed.is_empty());
        }
        Op::SetProp { id, key, .. } => {
            assert!(!update.structure_rebuilt, "set_prop не меняет зависимости");
            for scope in &touched {
                assert!(
                    !overridden(doc, scope, id.as_str(), key),
                    "set_prop {id}.{key} затронул {scope}, где свойство переопределено"
                );
            }
        }
        Op::MoveNode { .. } => {
            assert!(update.is_empty(), "move_node: {update:?}");
            assert!(!update.structure_rebuilt);
        }
        Op::AddScenario { id: Some(id), .. } => {
            let only = Scope::Scenario(id.clone());
            assert_eq!(update.scopes_added, vec![only.clone()]);
            assert!(touched.iter().all(|s| **s == only));
            assert!(!update.structure_rebuilt);
        }
        Op::RemoveScenario { id } => {
            assert_eq!(update.scopes_removed, vec![Scope::Scenario(id.clone())]);
            assert!(update.changed.is_empty() && update.recomputed.is_empty());
            assert!(!update.structure_rebuilt);
        }
        _ => {}
    }
    // Формулы и связи у сценариев общие: значение вычисляемой ячейки в
    // сценарии без единого изменившегося свойства измениться не может.
    // (Проверка «каждая вычисленная ячейка имела изменившуюся зависимость»
    // уже есть в `check_update`.)
    if !update.structure_rebuilt {
        for (scope, _) in &update.recomputed {
            assert!(
                update.scopes_added.contains(scope)
                    || update.changed.iter().any(|c| &c.scope == scope),
                "в {scope} считали, хотя там ничего не менялось"
            );
        }
    }
}

/// Порядок пересчёта, обратные зависимости, виды ячеек, список ошибок.
fn check_structure(doc: &Document, graph: &Graph) {
    let order = graph.order();
    let position: BTreeMap<&Cell, usize> = order.iter().enumerate().map(|(i, c)| (*c, i)).collect();
    assert_eq!(position.len(), order.len(), "повтор в порядке пересчёта");

    let mut computed: BTreeSet<Cell> = BTreeSet::new();
    let mut inputs: BTreeSet<Cell> = BTreeSet::new();
    let mut formulas: BTreeSet<Cell> = BTreeSet::new();
    for (id, node) in doc.nodes() {
        for port in node.formulas.keys() {
            formulas.insert(Cell::new(id.clone(), port.as_str()));
        }
    }
    for edge in doc.edges().values() {
        inputs.insert(Cell::from(&edge.to));
    }
    computed.extend(formulas.iter().cloned());
    computed.extend(inputs.iter().cloned());
    assert_eq!(
        order.iter().copied().cloned().collect::<BTreeSet<_>>(),
        computed,
        "в порядке пересчёта — ровно формулы и входы"
    );

    for (i, cell) in order.iter().enumerate() {
        for dep in graph.dependencies(cell) {
            assert!(
                graph.dependents(dep).contains(cell),
                "{cell} читает {dep}, но не числится его читателем"
            );
            if graph.cycle(cell).is_none()
                && let Some(&j) = position.get(dep)
            {
                assert!(j < i, "{dep} должна считаться раньше {cell}");
            }
        }
        if let Some(members) = graph.cycle(cell) {
            assert!(members.contains(cell));
            assert!(members.is_sorted());
        }
    }

    for scope in graph.scopes() {
        let values = graph.values(scope).expect("сценарий есть");
        let mut errors = Vec::new();
        for (cell, value) in values {
            let kind = graph.kind(scope, cell).expect("у ячейки есть вид");
            let expected = if formulas.contains(cell) {
                CellKind::Formula
            } else if inputs.contains(cell) {
                CellKind::Input
            } else {
                CellKind::Prop
            };
            assert_eq!(kind, expected, "{scope} {cell}");
            match value {
                Err(ValueError::Upstream { cell: root, error }) => {
                    assert_ne!(kind, CellKind::Prop);
                    assert!(
                        !matches!(**error, ValueError::Upstream { .. }),
                        "первопричина не бывает Upstream"
                    );
                    // Первопричина — настоящая ошибка названной ячейки.
                    assert_eq!(values.get(root), Some(&Err((**error).clone())));
                }
                Err(ValueError::NonNumeric { .. }) => assert_eq!(kind, CellKind::Prop),
                Err(ValueError::Cycle { cells }) => {
                    assert_eq!(graph.cycle(cell), Some(&cells[..]));
                }
                Err(_) => assert_ne!(kind, CellKind::Prop),
                Ok(x) => assert!(x.is_finite(), "{scope} {cell} = {x}"),
            }
            if let (Err(e), true) = (value, kind != CellKind::Prop) {
                errors.push((cell, e));
            }
        }
        assert_eq!(graph.errors(scope), errors, "errors({scope})");
    }
}

/// Строка сравнения сценариев: ячейка, оба значения, разница.
type DiffRow = (Cell, Option<CellValue>, Option<CellValue>, Option<f64>);

fn check_diff(graph: &Graph, a: &Scope, b: &Scope) {
    let (left, right) = (graph.values(a).unwrap(), graph.values(b).unwrap());
    let cells: BTreeSet<&Cell> = left.keys().chain(right.keys()).collect();
    let mut expected: Vec<DiffRow> = Vec::new();
    for cell in cells {
        let (x, y) = (left.get(cell), right.get(cell));
        if x != y {
            let delta = match (x, y) {
                (Some(Ok(x)), Some(Ok(y))) => Some(y - x),
                _ => None,
            };
            expected.push((cell.clone(), x.cloned(), y.cloned(), delta));
        }
    }
    let actual: Vec<_> = graph
        .diff(a, b)
        .expect("оба сценария есть")
        .into_iter()
        .map(|d| (d.cell, d.a, d.b, d.delta))
        .collect();
    assert_eq!(actual, expected, "diff({a}, {b})");
    if a == b {
        assert!(actual.is_empty());
    }
}

fn observe(graph: &Graph, doc: &Document, stats: &mut Stats) {
    stats.max_nodes = stats.max_nodes.max(doc.nodes().len());
    stats.max_scenarios = stats.max_scenarios.max(doc.scenarios().len());
    let mut seen = [false; 7];
    for scope in graph.scopes() {
        for (cell, value) in graph.values(scope).unwrap() {
            let kind = graph.kind(scope, cell);
            seen[6] |= kind == Some(CellKind::Input);
            match value {
                Ok(_) if kind != Some(CellKind::Prop) => stats.numbers += 1,
                Ok(_) => {}
                Err(ValueError::Cycle { .. }) => seen[0] = true,
                Err(ValueError::Parse(_)) => seen[1] = true,
                Err(ValueError::Eval(_)) => seen[2] = true,
                Err(ValueError::UnknownRef { .. }) => seen[3] = true,
                Err(ValueError::Upstream { .. }) => seen[4] = true,
                Err(ValueError::NonNumeric { .. }) => seen[5] = true,
            }
        }
    }
    stats.with_cycle += usize::from(seen[0]);
    stats.with_parse += usize::from(seen[1]);
    stats.with_eval += usize::from(seen[2]);
    stats.with_unknown_ref += usize::from(seen[3]);
    stats.with_upstream += usize::from(seen[4]);
    stats.with_non_numeric += usize::from(seen[5]);
    stats.with_input += usize::from(seen[6]);
}

fn run(seed: u64, steps: usize, stats: &mut Stats) {
    let mut rng = Rng::new(seed);
    let mut model = Model::new();
    let mut trace = Trace {
        seed,
        steps: Vec::new(),
    };
    // «Отстающий» граф получает изменения склеенными пачками раз в несколько
    // шагов (а иногда — `rebuild` вовсе без списка) и обязан сойтись с ведущим.
    let mut lagging = model.graph.clone();
    let mut pending: Vec<Change> = Vec::new();

    for _ in 0..steps {
        let roll = rng.below(100);
        let (applied, op) = if roll < 12 && model.session.can_undo() {
            trace.steps.push("undo".to_owned());
            stats.undone += 1;
            (
                model
                    .session
                    .undo()
                    .expect("undo")
                    .expect("есть что отменять"),
                None,
            )
        } else if roll < 45 && model.session.can_redo() {
            trace.steps.push("redo".to_owned());
            stats.redone += 1;
            (
                model
                    .session
                    .redo()
                    .expect("redo")
                    .expect("есть что повторять"),
                None,
            )
        } else {
            let op = gen_op(&mut rng, model.doc(), true);
            trace.steps.push(serde_json::to_string(&op).expect("json"));
            match model.session.apply(op.clone()) {
                Ok(applied) => {
                    stats.applied += 1;
                    stats.noop += usize::from(applied.changes.is_empty());
                    stats.batches += usize::from(matches!(op, Op::Batch { .. }));
                    (applied, Some(op))
                }
                Err(_) => {
                    // Отклонённая операция документ не меняет — и граф тоже.
                    stats.rejected += 1;
                    if let Some(last) = trace.steps.last_mut() {
                        last.push_str("  // отклонена");
                    }
                    assert_same(
                        "после отклонённой операции",
                        &model.graph.snapshot(),
                        &Graph::new(model.doc()).snapshot(),
                    );
                    continue;
                }
            }
        };

        // Главная проверка: частичный пересчёт = полный = эталон, список
        // изменений точен, вычислялось только нужное.
        let update = model.sync(&applied);
        stats.structure_rebuilds += usize::from(update.structure_rebuilt);
        // У отмены и повтора тоже есть операция — та, что реально применена.
        let effective = op.as_ref().unwrap_or(&applied.op);
        check_minimal(model.doc(), effective, &applied.changes, &update);
        check_structure(model.doc(), &model.graph);

        let scopes: Vec<Scope> = model.graph.scopes().cloned().collect();
        let a = &scopes[rng.below(scopes.len())];
        let b = &scopes[rng.below(scopes.len())];
        check_diff(&model.graph, a, b);

        pending.extend(applied.changes.iter().cloned());
        if rng.chance(30) {
            if rng.chance(15) {
                lagging.rebuild(model.doc());
            } else {
                // Порядок изменений в склеенном списке не важен.
                if rng.chance(50) {
                    pending.reverse();
                }
                lagging.update(model.doc(), &pending);
            }
            pending.clear();
            assert_same(
                "отстающий граф догнал ведущий",
                &lagging.snapshot(),
                &model.graph.snapshot(),
            );
            check_structure(model.doc(), &lagging);
        }
        observe(&model.graph, model.doc(), stats);
    }

    // Откатываем всё: должен получиться пустой документ и пустой граф.
    while model.session.can_undo() {
        trace.steps.push("undo".to_owned());
        model.undo();
    }
    assert!(model.doc().nodes().is_empty());
    assert!(model.graph.values(&Scope::Base).unwrap().is_empty());
}

#[test]
fn random_ops_keep_incremental_graph_equal_to_full_and_to_oracle() {
    let mut stats = Stats::default();
    for seed in 1..=SEEDS {
        run(seed, STEPS, &mut stats);
    }
    eprintln!("{stats:#?}");

    // Генератор действительно добирается до интересного.
    let total = SEEDS as usize * STEPS;
    assert!(stats.applied > total / 2, "{stats:?}");
    assert!(stats.rejected > 0 && stats.noop > 0, "{stats:?}");
    assert!(
        stats.undone > total / 20 && stats.redone > total / 50,
        "{stats:?}"
    );
    assert!(stats.batches > 0, "{stats:?}");
    assert!(
        stats.max_nodes >= 8 && stats.max_scenarios >= 2,
        "{stats:?}"
    );
    assert!(stats.structure_rebuilds > total / 10, "{stats:?}");
    for (what, count) in [
        ("цикл", stats.with_cycle),
        ("ошибка разбора", stats.with_parse),
        ("ошибка вычисления", stats.with_eval),
        ("неизвестная ссылка", stats.with_unknown_ref),
        ("ошибка зависимости", stats.with_upstream),
        ("нечисло", stats.with_non_numeric),
        ("вход по связи", stats.with_input),
    ] {
        assert!(
            count > total / 50,
            "редко встречается: {what} ({count} шагов)"
        );
    }
    assert!(stats.numbers > total, "мало вычисленных чисел: {stats:?}");
}

/// Те же проверки на большом числе коротких прогонов: первые шаги после
/// пустого документа — самые богатые на добавления и удаления.
#[test]
fn many_short_runs() {
    let mut stats = Stats::default();
    for seed in 1000..1300 {
        run(seed, 25, &mut stats);
    }
    assert!(stats.applied > 3000, "{stats:?}");
}

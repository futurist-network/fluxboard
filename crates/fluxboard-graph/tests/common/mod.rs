//! Общее для тестов: сборка модели через `Session` и наивный эталон.
//!
//! Эталон написан независимо от `Graph`: рекурсивный расчёт с мемоизацией,
//! циклы — через достижимость «в лоб». Он медленный, зато в нём нечему
//! сломаться так же, как в частичном пересчёте.
#![allow(dead_code)]

use std::collections::{BTreeMap, BTreeSet};

use fluxboard_core::{
    Applied, Document, EdgeId, Endpoint, NodeId, Op, OpError, Position, ScenarioId, Session, Size,
};
use fluxboard_expr::{EvalError, Expr, ParseError};
use fluxboard_graph::{Cell, CellValue, Graph, Scope, Snapshot, Update, ValueError};
use serde_json::Value;

pub fn nid(id: &str) -> NodeId {
    NodeId::new(id)
}

pub fn sid(id: &str) -> ScenarioId {
    ScenarioId::new(id)
}

pub fn cell(node: &str, port: &str) -> Cell {
    Cell::new(node, port)
}

pub fn scenario(id: &str) -> Scope {
    Scope::scenario(id)
}

/// `add_node` с заданными свойствами и формулами (JSON-объекты).
pub fn add_node(id: &str, props: Value, formulas: Value) -> Op {
    Op::AddNode {
        id: Some(nid(id)),
        kind: "widget".into(),
        position: Position { x: 0.0, y: 0.0 },
        size: Size { w: 100.0, h: 50.0 },
        props: serde_json::from_value(props).expect("props"),
        formulas: serde_json::from_value(formulas).expect("formulas"),
        layer: None,
        parent: None,
    }
}

pub fn set_prop(id: &str, key: &str, value: Value) -> Op {
    Op::SetProp {
        id: nid(id),
        key: key.into(),
        value: Some(value),
    }
}

pub fn set_formula(id: &str, port: &str, expr: &str) -> Op {
    Op::SetFormula {
        id: nid(id),
        port: port.into(),
        expr: Some(expr.into()),
    }
}

pub fn clear_formula(id: &str, port: &str) -> Op {
    Op::SetFormula {
        id: nid(id),
        port: port.into(),
        expr: None,
    }
}

pub fn add_edge(id: &str, from: (&str, &str), to: (&str, &str)) -> Op {
    Op::AddEdge {
        id: Some(EdgeId::new(id)),
        from: Endpoint::new(from.0, from.1),
        to: Endpoint::new(to.0, to.1),
    }
}

pub fn add_scenario(id: &str, name: &str) -> Op {
    Op::AddScenario {
        id: Some(sid(id)),
        name: name.into(),
        overrides: BTreeMap::new(),
    }
}

pub fn set_override(scenario: &str, id: &str, key: &str, value: Value) -> Op {
    Op::SetOverride {
        scenario: sid(scenario),
        id: nid(id),
        key: key.into(),
        value: Some(value),
    }
}

/// Документ и граф, которые ведутся вместе. После каждого шага граф
/// сверяется с полным пересчётом и с наивным эталоном.
pub struct Model {
    pub session: Session,
    pub graph: Graph,
}

impl Default for Model {
    fn default() -> Self {
        Self::new()
    }
}

impl Model {
    pub fn new() -> Self {
        let session = Session::new();
        let graph = Graph::new(session.document());
        Self { session, graph }
    }

    pub fn doc(&self) -> &Document {
        self.session.document()
    }

    /// Применяет операцию (она обязана быть допустимой) и обновляет граф.
    pub fn apply(&mut self, op: Op) -> Update {
        let applied = self.session.apply(op).expect("операция допустима");
        self.sync(&applied)
    }

    pub fn try_apply(&mut self, op: Op) -> Result<Update, OpError> {
        let applied = self.session.apply(op)?;
        Ok(self.sync(&applied))
    }

    pub fn undo(&mut self) -> Update {
        let applied = self
            .session
            .undo()
            .expect("undo")
            .expect("есть что отменять");
        self.sync(&applied)
    }

    pub fn redo(&mut self) -> Update {
        let applied = self
            .session
            .redo()
            .expect("redo")
            .expect("есть что повторять");
        self.sync(&applied)
    }

    pub fn sync(&mut self, applied: &Applied) -> Update {
        let before = self.graph.snapshot();
        let update = self.graph.update(self.session.document(), &applied.changes);
        check_update(self.doc(), &self.graph, &before, &update);
        update
    }

    pub fn base(&self, node: &str, port: &str) -> Option<CellValue> {
        self.graph.value(&Scope::Base, &nid(node), port).cloned()
    }

    pub fn at(&self, scenario_id: &str, node: &str, port: &str) -> Option<CellValue> {
        self.graph
            .value(&scenario(scenario_id), &nid(node), port)
            .cloned()
    }
}

/// Побитное равенство снимков (`0.0` и `-0.0` различаются).
pub fn assert_same(what: &str, actual: &Snapshot, expected: &Snapshot) {
    assert_eq!(actual, expected, "{what}");
    for (scope, values) in actual {
        for (cell, value) in values {
            if let (Ok(a), Some(Ok(b))) = (value, expected[scope].get(cell)) {
                assert_eq!(a.to_bits(), b.to_bits(), "{what}: {scope} {cell}");
            }
        }
    }
}

/// Все проверки одного шага частичного пересчёта.
pub fn check_update(doc: &Document, graph: &Graph, before: &Snapshot, update: &Update) {
    let after = graph.snapshot();
    assert_same(
        "частичный пересчёт = полный",
        &after,
        &Graph::new(doc).snapshot(),
    );
    assert_same("полный пересчёт = наивный эталон", &after, &oracle(doc));

    // `changed` — ровно разница снимков «до» и «после».
    let mut expected: Vec<(Scope, Cell, Option<CellValue>, Option<CellValue>)> = Vec::new();
    for (scope, now) in &after {
        let empty = BTreeMap::new();
        let was = before.get(scope).unwrap_or(&empty);
        let cells: BTreeSet<&Cell> = was.keys().chain(now.keys()).collect();
        for c in cells {
            let (old, new) = (was.get(c), now.get(c));
            let same = match (old, new) {
                (Some(Ok(a)), Some(Ok(b))) => a.to_bits() == b.to_bits(),
                (a, b) => a == b,
            };
            if !same {
                expected.push((scope.clone(), c.clone(), old.cloned(), new.cloned()));
            }
        }
    }
    let actual: Vec<_> = update
        .changed
        .iter()
        .map(|c| {
            (
                c.scope.clone(),
                c.cell.clone(),
                c.old.clone(),
                c.new.clone(),
            )
        })
        .collect();
    assert_eq!(actual, expected, "список изменившихся значений");

    let added: Vec<Scope> = after
        .keys()
        .filter(|s| !before.contains_key(*s))
        .cloned()
        .collect();
    let removed: Vec<Scope> = before
        .keys()
        .filter(|s| !after.contains_key(*s))
        .cloned()
        .collect();
    assert_eq!(update.scopes_added, added);
    assert_eq!(update.scopes_removed, removed);

    // `recomputed`: без повторов, только формулы и входы, и каждое изменившееся
    // вычисляемое значение там есть.
    let recomputed: BTreeSet<&(Scope, Cell)> = update.recomputed.iter().collect();
    assert_eq!(
        recomputed.len(),
        update.recomputed.len(),
        "ячейка вычислена дважды"
    );
    for (scope, c) in &update.recomputed {
        assert!(
            matches!(
                graph.kind(scope, c),
                Some(fluxboard_graph::CellKind::Formula | fluxboard_graph::CellKind::Input)
            ),
            "в recomputed попала не формула и не вход: {scope} {c}"
        );
    }
    for change in &update.changed {
        if change.new.is_some()
            && graph.kind(&change.scope, &change.cell) != Some(fluxboard_graph::CellKind::Prop)
        {
            assert!(
                recomputed.contains(&(change.scope.clone(), change.cell.clone())),
                "{} {} изменилась, но не вычислялась",
                change.scope,
                change.cell
            );
        }
    }

    // Минимальность: если зависимости не менялись, то вычисляется только то,
    // у чего изменилась хотя бы одна прямая зависимость в том же сценарии.
    if !update.structure_rebuilt {
        for (scope, c) in &update.recomputed {
            if update.scopes_added.contains(scope) {
                continue;
            }
            assert!(
                graph
                    .dependencies(c)
                    .iter()
                    .any(|dep| update.change(scope, dep).is_some()),
                "{scope} {c} вычислена зря: ни одна зависимость не изменилась"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// Наивный эталон
// ---------------------------------------------------------------------------

struct Naive<'a> {
    doc: &'a Document,
    formulas: BTreeMap<Cell, Result<Expr, ParseError>>,
    inputs: BTreeMap<Cell, Vec<Cell>>,
}

fn target(owner: &NodeId, reference: &fluxboard_expr::Ref) -> Cell {
    let node = if reference.node == "self" {
        owner.as_str()
    } else {
        reference.node.as_str()
    };
    Cell::new(node, reference.port.as_deref().unwrap_or("value"))
}

impl Naive<'_> {
    fn computed(&self, c: &Cell) -> bool {
        self.formulas.contains_key(c) || self.inputs.contains_key(c)
    }

    fn deps(&self, c: &Cell) -> Vec<Cell> {
        if let Some(parsed) = self.formulas.get(c) {
            let set: BTreeSet<Cell> = parsed
                .iter()
                .flat_map(|e| e.refs())
                .map(|r| target(&c.node, &r))
                .collect();
            set.into_iter().collect()
        } else {
            self.inputs.get(c).cloned().unwrap_or_default()
        }
    }

    /// Вычисляемые ячейки, достижимые из `c` хотя бы за один шаг.
    fn reach(&self, c: &Cell) -> BTreeSet<Cell> {
        let mut seen = BTreeSet::new();
        let mut stack = self.deps(c);
        while let Some(next) = stack.pop() {
            if self.computed(&next) && seen.insert(next.clone()) {
                stack.extend(self.deps(&next));
            }
        }
        seen
    }

    fn value(
        &self,
        scope: &Scope,
        c: &Cell,
        memo: &mut BTreeMap<Cell, Option<CellValue>>,
    ) -> Option<CellValue> {
        if let Some(known) = memo.get(c) {
            return known.clone();
        }
        let result = self.compute(scope, c, memo);
        memo.insert(c.clone(), result.clone());
        result
    }

    fn compute(
        &self,
        scope: &Scope,
        c: &Cell,
        memo: &mut BTreeMap<Cell, Option<CellValue>>,
    ) -> Option<CellValue> {
        if !self.computed(c) {
            let prop = self
                .doc
                .effective_prop(scope.scenario_id(), &c.node, &c.port)?;
            return Some(match prop {
                Value::Number(n) => Ok(n.as_f64().expect("число")),
                Value::Null => Err(ValueError::NonNumeric { found: "null" }),
                Value::Bool(_) => Err(ValueError::NonNumeric { found: "bool" }),
                Value::String(_) => Err(ValueError::NonNumeric { found: "string" }),
                Value::Array(_) => Err(ValueError::NonNumeric { found: "array" }),
                Value::Object(_) => Err(ValueError::NonNumeric { found: "object" }),
            });
        }
        let reach = self.reach(c);
        if reach.contains(c) {
            let cells: Vec<Cell> = reach
                .into_iter()
                .filter(|other| self.reach(other).contains(c))
                .collect();
            return Some(Err(ValueError::Cycle {
                cells: cells.into(),
            }));
        }
        if let Some(Err(e)) = self.formulas.get(c) {
            return Some(Err(ValueError::Parse(e.clone())));
        }
        let mut numbers: Vec<(Cell, f64)> = Vec::new();
        for dep in self.deps(c) {
            match self.value(scope, &dep, memo) {
                None => return Some(Err(ValueError::UnknownRef { cell: dep })),
                Some(Err(ValueError::Upstream { cell, error })) => {
                    return Some(Err(ValueError::Upstream { cell, error }));
                }
                Some(Err(error)) => {
                    return Some(Err(ValueError::Upstream {
                        cell: dep,
                        error: Box::new(error),
                    }));
                }
                Some(Ok(x)) => numbers.push((dep, x)),
            }
        }
        Some(match self.formulas.get(c) {
            Some(Ok(expr)) => expr
                .eval(|r| {
                    let wanted = target(&c.node, r);
                    numbers.iter().find(|(d, _)| *d == wanted).map(|(_, x)| *x)
                })
                .map_err(ValueError::Eval),
            _ => {
                let sum = numbers
                    .iter()
                    .map(|(_, x)| *x)
                    .reduce(|a, b| a + b)
                    .expect("у входа есть источник");
                if sum.is_finite() {
                    Ok(sum)
                } else {
                    Err(ValueError::Eval(EvalError::NonFinite))
                }
            }
        })
    }
}

/// Значения всех ячеек во всех сценариях, посчитанные «в лоб».
pub fn oracle(doc: &Document) -> Snapshot {
    let mut naive = Naive {
        doc,
        formulas: BTreeMap::new(),
        inputs: BTreeMap::new(),
    };
    for (id, node) in doc.nodes() {
        for (port, src) in &node.formulas {
            naive.formulas.insert(
                Cell::new(id.clone(), port.as_str()),
                fluxboard_expr::parse(src),
            );
        }
    }
    for edge in doc.edges().values() {
        naive
            .inputs
            .entry(Cell::new(edge.to.node.clone(), edge.to.port.as_str()))
            .or_default()
            .push(Cell::new(edge.from.node.clone(), edge.from.port.as_str()));
    }
    for sources in naive.inputs.values_mut() {
        sources.sort();
    }

    let scopes =
        std::iter::once(Scope::Base).chain(doc.scenarios().keys().cloned().map(Scope::Scenario));
    let mut out = Snapshot::new();
    for scope in scopes {
        let mut cells: BTreeSet<Cell> = naive
            .formulas
            .keys()
            .chain(naive.inputs.keys())
            .cloned()
            .collect();
        for id in doc.nodes().keys() {
            let props = doc
                .effective_props(scope.scenario_id(), id)
                .expect("узел есть");
            cells.extend(props.keys().map(|key| Cell::new(id.clone(), *key)));
        }
        let mut memo = BTreeMap::new();
        let values = cells
            .into_iter()
            .map(|c| {
                let value = naive
                    .value(&scope, &c, &mut memo)
                    .expect("ячейка существует");
                (c, value)
            })
            .collect();
        out.insert(scope, values);
    }
    out
}

/// Простой xorshift с фиксированным зерном: прогон повторяем.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    pub fn next(&mut self) -> u64 {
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

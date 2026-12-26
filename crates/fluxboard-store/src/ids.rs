//! Выдача идентификаторов новым объектам.
//!
//! Ядро умеет выдавать `n1`, `e1`… само, но его счётчики живут в памяти сессии
//! и после перезапуска начались бы с нуля: удалённый когда-то `n2` достался бы
//! новому узлу, и в журнале один номер означал бы два разных объекта. Поэтому
//! счётчики хранятся в файле, а идентификаторы подставляются в операцию ещё до
//! ядра — оно получает операцию уже с готовыми `id`.
//!
//! Правило то же, что в ядре: `n<счётчик>`, занятые значения пропускаются.

use std::collections::BTreeSet;

use fluxboard_core::{Document, EdgeId, GroupId, NodeId, Op, ScenarioId};
use serde::{Deserialize, Serialize};

/// Счётчики выданных идентификаторов. Только растут.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct IdCounters {
    pub node: u64,
    pub edge: u64,
    pub group: u64,
    pub scenario: u64,
}

/// Идентификаторы, явно названные в самой операции: их выдавать нельзя,
/// даже если объект появится только позже в том же пакете.
#[derive(Default)]
struct Explicit {
    nodes: BTreeSet<String>,
    edges: BTreeSet<String>,
    groups: BTreeSet<String>,
    scenarios: BTreeSet<String>,
}

fn collect(op: &Op, out: &mut Explicit) {
    match op {
        Op::AddNode { id: Some(id), .. } => {
            out.nodes.insert(id.0.clone());
        }
        Op::RestoreNode { node, edges, .. } => {
            out.nodes.insert(node.id.0.clone());
            out.edges.extend(edges.iter().map(|e| e.id.0.clone()));
        }
        Op::AddEdge { id: Some(id), .. } => {
            out.edges.insert(id.0.clone());
        }
        Op::Group { id: Some(id), .. } => {
            out.groups.insert(id.0.clone());
        }
        Op::AddScenario { id: Some(id), .. } => {
            out.scenarios.insert(id.0.clone());
        }
        Op::Batch { ops } => ops.iter().for_each(|op| collect(op, out)),
        _ => {}
    }
}

fn next(counter: &mut u64, prefix: &str, taken: impl Fn(&str) -> bool) -> String {
    loop {
        *counter = counter.saturating_add(1);
        let candidate = format!("{prefix}{counter}");
        if !taken(&candidate) || *counter == u64::MAX {
            return candidate;
        }
    }
}

fn fill(op: &mut Op, doc: &Document, explicit: &Explicit, ids: &mut IdCounters) {
    match op {
        Op::AddNode { id: id @ None, .. } => {
            *id = Some(NodeId(next(&mut ids.node, "n", |c| {
                doc.nodes().contains_key(c) || explicit.nodes.contains(c)
            })));
        }
        Op::AddEdge { id: id @ None, .. } => {
            *id = Some(EdgeId(next(&mut ids.edge, "e", |c| {
                doc.edges().contains_key(c) || explicit.edges.contains(c)
            })));
        }
        Op::Group { id: id @ None, .. } => {
            *id = Some(GroupId(next(&mut ids.group, "g", |c| {
                doc.groups().contains_key(c) || explicit.groups.contains(c)
            })));
        }
        Op::AddScenario { id: id @ None, .. } => {
            *id = Some(ScenarioId(next(&mut ids.scenario, "s", |c| {
                doc.scenarios().contains_key(c) || explicit.scenarios.contains(c)
            })));
        }
        Op::Batch { ops } => ops.iter_mut().for_each(|op| fill(op, doc, explicit, ids)),
        _ => {}
    }
}

/// Подставляет идентификаторы во все места операции, где они не заданы.
/// Счётчики в `ids` продвигаются; вызывающий сохраняет их, только если
/// операция действительно применена.
pub fn fill_ids(mut op: Op, doc: &Document, ids: &mut IdCounters) -> Op {
    let mut explicit = Explicit::default();
    collect(&op, &mut explicit);
    fill(&mut op, doc, &explicit, ids);
    op
}

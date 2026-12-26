//! Операции над документом — единственная точка входа для изменений.
//!
//! Каждая операция проверяется, применяется и возвращает обратную себе.
//! Модуль не различает, кто прислал операцию: человек через интерфейс или
//! ИИ-модель. Ответ ИИ приходит одной операцией [`Op::Batch`], которая
//! применяется целиком или не применяется вовсе.
//!
//! # Принятые решения
//!
//! * **Удаление узла с потомками запрещено** ([`OpError::HasChildren`]).
//!   Сначала нужно удалить или открепить потомков (`set_parent` с `null`) —
//!   обычно в том же `batch`. Так обратная операция остаётся точной и ничего
//!   не удаляется неявно.
//! * **Идентификаторы** — строки. Если `id` не передан, сессия выдаёт
//!   `n1`, `e1`, `g1`, `s1`… (счётчик живёт в сессии, занятые значения
//!   пропускаются). В [`Applied::op`] идентификатор уже подставлен, поэтому
//!   повтор (redo) воссоздаёт тот же объект.
//! * **«Нет значения» — это `null` или отсутствие поля.** `set_prop`,
//!   `set_formula` и `set_override` с `null` удаляют запись; `null` как
//!   значение свойства верхнего уровня не хранится. Удаление того, чего и так
//!   нет, — не ошибка, а пустое изменение.
//! * **Пустые изменения не попадают в историю.** Если операция ничего не
//!   поменяла ([`Applied::changes`] пуст), стеки отмены и повтора не трогаются.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::document::{
    Document, DocumentError, Edge, EdgeId, Endpoint, Group, GroupId, Node, NodeId, Overrides,
    Position, Props, Scenario, ScenarioId, Size, Value,
};

/// Операция над документом.
///
/// В JSON это объект с полем `op` в `snake_case`, например
/// `{"op":"set_prop","id":"n1","key":"value","value":10}`.
/// Неизвестные поля отклоняются, чтобы опечатка не превратилась в молчаливое
/// удаление значения.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Op {
    /// Добавить узел. Обратная — `remove_node`.
    AddNode {
        /// Если не задан, выдаётся сессией.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<NodeId>,
        #[serde(rename = "type")]
        kind: String,
        position: Position,
        size: Size,
        #[serde(default)]
        props: Props,
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        formulas: BTreeMap<String, String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        layer: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parent: Option<NodeId>,
    },
    /// Удалить узел вместе с его связями, членством в группах и
    /// переопределениями в сценариях. Узел с потомками удалить нельзя.
    /// Обратная — `restore_node`.
    RemoveNode { id: NodeId },
    /// Вернуть удалённый узел со всем, что было удалено вместе с ним.
    /// Порождается как обратная к `remove_node`, но может быть прислана и явно.
    RestoreNode {
        node: Node,
        #[serde(default)]
        edges: Vec<Edge>,
        #[serde(default)]
        groups: Vec<GroupId>,
        /// Сценарий → (ключ → значение) для этого узла.
        #[serde(default)]
        overrides: BTreeMap<ScenarioId, Props>,
    },
    /// Переместить узел. Обратная — `move_node` со старым положением.
    MoveNode { id: NodeId, position: Position },
    /// Изменить размер узла. Обратная — `resize_node` со старым размером.
    ResizeNode { id: NodeId, size: Size },
    /// Задать базовое значение свойства; `null` или отсутствие `value` удаляет ключ.
    SetProp {
        id: NodeId,
        key: String,
        #[serde(default)]
        value: Option<Value>,
    },
    /// Задать формулу выходного порта; `null` или отсутствие `expr` удаляет её.
    SetFormula {
        id: NodeId,
        port: String,
        #[serde(default)]
        expr: Option<String>,
    },
    /// Добавить связь. Отклоняется, если узлов нет, такая связь уже есть
    /// или появится цикл. Обратная — `remove_edge`.
    AddEdge {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<EdgeId>,
        from: Endpoint,
        to: Endpoint,
    },
    /// Удалить связь. Обратная — `add_edge` с тем же `id`.
    RemoveEdge { id: EdgeId },
    /// Объединить узлы в группу («пространство»). Обратная — `ungroup`.
    Group {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<GroupId>,
        ids: Vec<NodeId>,
        title: String,
    },
    /// Расформировать группу (узлы остаются). Обратная — `group`.
    Ungroup { id: GroupId },
    /// Задать слой-фильтр узла; `null` снимает метку.
    SetLayer {
        id: NodeId,
        #[serde(default)]
        layer: Option<String>,
    },
    /// Задать родителя узла; `null` открепляет. Циклы отклоняются.
    SetParent {
        id: NodeId,
        #[serde(default)]
        parent: Option<NodeId>,
    },
    /// Добавить сценарий. Имена сценариев уникальны. Обратная — `remove_scenario`.
    AddScenario {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<ScenarioId>,
        name: String,
        /// Начальные переопределения (нужны, чтобы точно вернуть удалённый сценарий).
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        overrides: Overrides,
    },
    /// Удалить сценарий со всеми его переопределениями. Обратная — `add_scenario`.
    RemoveScenario { id: ScenarioId },
    /// Переопределить свойство узла в сценарии; `null` равносилен `clear_override`.
    SetOverride {
        scenario: ScenarioId,
        id: NodeId,
        key: String,
        #[serde(default)]
        value: Option<Value>,
    },
    /// Убрать переопределение: свойство снова берётся из базы.
    ClearOverride {
        scenario: ScenarioId,
        id: NodeId,
        key: String,
    },
    /// Несколько операций как одна: либо применяются все, либо ни одной.
    /// Обратная — `batch` обратных операций в обратном порядке.
    Batch { ops: Vec<Op> },
}

impl Op {
    /// Имя операции — значение поля `op` в JSON.
    pub fn name(&self) -> &'static str {
        match self {
            Op::AddNode { .. } => "add_node",
            Op::RemoveNode { .. } => "remove_node",
            Op::RestoreNode { .. } => "restore_node",
            Op::MoveNode { .. } => "move_node",
            Op::ResizeNode { .. } => "resize_node",
            Op::SetProp { .. } => "set_prop",
            Op::SetFormula { .. } => "set_formula",
            Op::AddEdge { .. } => "add_edge",
            Op::RemoveEdge { .. } => "remove_edge",
            Op::Group { .. } => "group",
            Op::Ungroup { .. } => "ungroup",
            Op::SetLayer { .. } => "set_layer",
            Op::SetParent { .. } => "set_parent",
            Op::AddScenario { .. } => "add_scenario",
            Op::RemoveScenario { .. } => "remove_scenario",
            Op::SetOverride { .. } => "set_override",
            Op::ClearOverride { .. } => "clear_override",
            Op::Batch { .. } => "batch",
        }
    }
}

/// Что именно изменилось в документе. В JSON: `{"kind":"node_added","id":"n1"}`.
///
/// Изменения идут в порядке применения и не схлопываются: после `batch`
/// один и тот же объект может встретиться несколько раз.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "id", rename_all = "snake_case")]
pub enum Change {
    NodeAdded(NodeId),
    NodeRemoved(NodeId),
    NodeChanged(NodeId),
    EdgeAdded(EdgeId),
    EdgeRemoved(EdgeId),
    GroupAdded(GroupId),
    GroupRemoved(GroupId),
    GroupChanged(GroupId),
    ScenarioAdded(ScenarioId),
    ScenarioRemoved(ScenarioId),
    ScenarioChanged(ScenarioId),
}

/// Результат успешного применения операции.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Applied {
    /// Применённая операция в нормализованном виде: выданные `id` подставлены.
    pub op: Op,
    /// Обратная операция: применённая сразу следом, возвращает документ
    /// в прежнее состояние.
    pub inverse: Op,
    /// Список изменений для интерфейса. Пуст, если операция ничего не поменяла.
    pub changes: Vec<Change>,
}

/// Причина, по которой операция отклонена. Документ при ошибке не меняется.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "code", rename_all = "snake_case")]
pub enum OpError {
    NodeNotFound { id: NodeId },
    NodeExists { id: NodeId },
    EdgeNotFound { id: EdgeId },
    EdgeExists { id: EdgeId },
    GroupNotFound { id: GroupId },
    GroupExists { id: GroupId },
    ScenarioNotFound { id: ScenarioId },
    ScenarioExists { id: ScenarioId },
    /// Сценарий с таким именем уже есть.
    ScenarioNameTaken { name: String },
    /// Связь между этими же портами уже существует.
    DuplicateEdge { existing: EdgeId },
    /// Связь замкнула бы цикл в графе (в том числе петля узла на себя).
    EdgeCycle { from: NodeId, to: NodeId },
    /// Назначение родителя замкнуло бы цепочку вложенности.
    ParentCycle { id: NodeId, parent: NodeId },
    /// У узла есть потомки: сначала их нужно удалить или открепить.
    HasChildren { id: NodeId, children: Vec<NodeId> },
    /// Обязательная строка пуста (`id`, `type`, `key`, `port`, `name`).
    EmptyField { field: &'static str },
    /// Число не конечно (NaN, бесконечность) либо размер отрицателен.
    InvalidNumber { field: &'static str },
    /// В `restore_node` передана связь, не касающаяся восстанавливаемого узла.
    EdgeNotIncident { edge: EdgeId, node: NodeId },
    /// Ошибка внутри `batch`: номер операции (с нуля) и её причина.
    Batch { index: usize, source: Box<OpError> },
    /// Нарушение внутреннего инварианта — ошибка в ядре, а не во входных данных.
    Internal { message: String },
}

impl fmt::Display for OpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NodeNotFound { id } => write!(f, "узел «{id}» не найден"),
            Self::NodeExists { id } => write!(f, "узел «{id}» уже существует"),
            Self::EdgeNotFound { id } => write!(f, "связь «{id}» не найдена"),
            Self::EdgeExists { id } => write!(f, "связь «{id}» уже существует"),
            Self::GroupNotFound { id } => write!(f, "группа «{id}» не найдена"),
            Self::GroupExists { id } => write!(f, "группа «{id}» уже существует"),
            Self::ScenarioNotFound { id } => write!(f, "сценарий «{id}» не найден"),
            Self::ScenarioExists { id } => write!(f, "сценарий «{id}» уже существует"),
            Self::ScenarioNameTaken { name } => {
                write!(f, "сценарий с именем «{name}» уже есть")
            }
            Self::DuplicateEdge { existing } => {
                write!(f, "такая связь уже есть: «{existing}»")
            }
            Self::EdgeCycle { from, to } => {
                write!(f, "связь «{from}» → «{to}» замкнула бы цикл")
            }
            Self::ParentCycle { id, parent } => write!(
                f,
                "узел «{id}» нельзя вложить в «{parent}»: получится цикл вложенности"
            ),
            Self::HasChildren { id, children } => write!(
                f,
                "у узла «{id}» есть вложенные узлы ({}): сначала удалите или открепите их",
                children
                    .iter()
                    .map(NodeId::as_str)
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Self::EmptyField { field } => write!(f, "поле «{field}» не может быть пустым"),
            Self::InvalidNumber { field } => write!(
                f,
                "поле «{field}» должно быть конечным числом (размер — неотрицательным)"
            ),
            Self::EdgeNotIncident { edge, node } => {
                write!(f, "связь «{edge}» не касается узла «{node}»")
            }
            Self::Batch { index, source } => {
                write!(f, "операция №{} в пакете отклонена: {source}", index + 1)
            }
            Self::Internal { message } => write!(f, "внутренняя ошибка ядра: {message}"),
        }
    }
}

impl std::error::Error for OpError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Batch { source, .. } => Some(source.as_ref()),
            _ => None,
        }
    }
}

/// Выдача идентификаторов. Счётчики живут в сессии, а не в документе,
/// поэтому откат всех операций возвращает документ ровно к пустому.
#[derive(Debug, Clone, Default)]
struct IdGen {
    node: u64,
    edge: u64,
    group: u64,
    scenario: u64,
}

fn next_id(counter: &mut u64, prefix: &str, taken: impl Fn(&str) -> bool) -> String {
    loop {
        *counter += 1;
        let candidate = format!("{prefix}{counter}");
        if !taken(&candidate) {
            return candidate;
        }
    }
}

fn non_empty(value: &str, field: &'static str) -> Result<(), OpError> {
    if value.is_empty() {
        Err(OpError::EmptyField { field })
    } else {
        Ok(())
    }
}

fn check_position(p: Position) -> Result<(), OpError> {
    if p.x.is_finite() && p.y.is_finite() {
        Ok(())
    } else {
        Err(OpError::InvalidNumber { field: "position" })
    }
}

fn check_size(s: Size) -> Result<(), OpError> {
    if s.w.is_finite() && s.h.is_finite() && s.w >= 0.0 && s.h >= 0.0 {
        Ok(())
    } else {
        Err(OpError::InvalidNumber { field: "size" })
    }
}

/// Проверяет содержимое узла, не зависящее от остального документа,
/// и убирает `null` из свойств.
fn check_node_body(
    kind: &str,
    position: Position,
    size: Size,
    props: &mut Props,
    formulas: &BTreeMap<String, String>,
) -> Result<(), OpError> {
    non_empty(kind, "type")?;
    check_position(position)?;
    check_size(size)?;
    props.retain(|_, v| !v.is_null());
    if props.keys().any(String::is_empty) {
        return Err(OpError::EmptyField { field: "key" });
    }
    if formulas.keys().any(String::is_empty) {
        return Err(OpError::EmptyField { field: "port" });
    }
    Ok(())
}

/// Проверяет, что связь `from → to` можно добавить в документ.
fn check_edge(doc: &Document, from: &Endpoint, to: &Endpoint) -> Result<(), OpError> {
    for end in [from, to] {
        if !doc.nodes.contains_key(&end.node) {
            return Err(OpError::NodeNotFound {
                id: end.node.clone(),
            });
        }
        non_empty(&end.port, "port")?;
    }
    if let Some(existing) = doc.edges.values().find(|e| &e.from == from && &e.to == to) {
        return Err(OpError::DuplicateEdge {
            existing: existing.id.clone(),
        });
    }
    if doc.would_create_edge_cycle(&from.node, &to.node) {
        return Err(OpError::EdgeCycle {
            from: from.node.clone(),
            to: to.node.clone(),
        });
    }
    Ok(())
}

fn node_mut<'a>(doc: &'a mut Document, id: &NodeId) -> Result<&'a mut Node, OpError> {
    doc.nodes
        .get_mut(id)
        .ok_or_else(|| OpError::NodeNotFound { id: id.clone() })
}

fn require_node(doc: &Document, id: &NodeId) -> Result<(), OpError> {
    if doc.nodes.contains_key(id) {
        Ok(())
    } else {
        Err(OpError::NodeNotFound { id: id.clone() })
    }
}

/// Убирает переопределение и не оставляет после себя пустого словаря.
fn take_override(scenario: &mut Scenario, node: &NodeId, key: &str) -> Option<Value> {
    let props = scenario.overrides.get_mut(node)?;
    let old = props.remove(key);
    if props.is_empty() {
        scenario.overrides.remove(node);
    }
    old
}

/// Общая часть `set_override` и `clear_override`. Возвращает обратную операцию.
fn write_override(
    doc: &mut Document,
    scenario: &ScenarioId,
    id: &NodeId,
    key: &str,
    value: Option<Value>,
    changes: &mut Vec<Change>,
) -> Result<Op, OpError> {
    non_empty(key, "key")?;
    require_node(doc, id)?;
    let target = doc
        .scenarios
        .get_mut(scenario)
        .ok_or_else(|| OpError::ScenarioNotFound {
            id: scenario.clone(),
        })?;
    let old = match &value {
        Some(v) => target
            .overrides
            .entry(id.clone())
            .or_default()
            .insert(key.to_owned(), v.clone()),
        None => take_override(target, id, key),
    };
    if old != value {
        changes.push(Change::ScenarioChanged(scenario.clone()));
    }
    Ok(match old {
        Some(old) => Op::SetOverride {
            scenario: scenario.clone(),
            id: id.clone(),
            key: key.to_owned(),
            value: Some(old),
        },
        None => Op::ClearOverride {
            scenario: scenario.clone(),
            id: id.clone(),
            key: key.to_owned(),
        },
    })
}

/// Применяет операцию. Возвращает пару (нормализованная операция, обратная).
///
/// Каждая ветка сначала всё проверяет и только потом меняет документ,
/// поэтому при ошибке документ остаётся прежним.
fn apply_op(
    doc: &mut Document,
    op: Op,
    ids: &mut IdGen,
    changes: &mut Vec<Change>,
) -> Result<(Op, Op), OpError> {
    match op {
        Op::AddNode {
            id,
            kind,
            position,
            size,
            mut props,
            formulas,
            layer,
            parent,
        } => {
            check_node_body(&kind, position, size, &mut props, &formulas)?;
            if let Some(parent) = &parent {
                require_node(doc, parent)?;
            }
            let id = match id {
                Some(id) => {
                    non_empty(&id.0, "id")?;
                    if doc.nodes.contains_key(&id) {
                        return Err(OpError::NodeExists { id });
                    }
                    id
                }
                None => NodeId(next_id(&mut ids.node, "n", |c| doc.nodes.contains_key(c))),
            };
            let node = Node {
                id: id.clone(),
                kind,
                position,
                size,
                props,
                formulas,
                layer,
                parent,
            };
            let applied = Op::AddNode {
                id: Some(id.clone()),
                kind: node.kind.clone(),
                position,
                size,
                props: node.props.clone(),
                formulas: node.formulas.clone(),
                layer: node.layer.clone(),
                parent: node.parent.clone(),
            };
            doc.nodes.insert(id.clone(), node);
            changes.push(Change::NodeAdded(id.clone()));
            Ok((applied, Op::RemoveNode { id }))
        }

        Op::RemoveNode { id } => {
            require_node(doc, &id)?;
            let children = doc.children(&id);
            if !children.is_empty() {
                return Err(OpError::HasChildren { id, children });
            }
            let Some(node) = doc.nodes.remove(&id) else {
                return Err(OpError::NodeNotFound { id });
            };
            changes.push(Change::NodeRemoved(id.clone()));

            let edge_ids: Vec<EdgeId> = doc
                .edges
                .values()
                .filter(|e| e.from.node == id || e.to.node == id)
                .map(|e| e.id.clone())
                .collect();
            let mut edges = Vec::with_capacity(edge_ids.len());
            for edge_id in edge_ids {
                if let Some(edge) = doc.edges.remove(&edge_id) {
                    changes.push(Change::EdgeRemoved(edge_id));
                    edges.push(edge);
                }
            }

            let mut groups = Vec::new();
            for group in doc.groups.values_mut() {
                if group.members.remove(&id) {
                    changes.push(Change::GroupChanged(group.id.clone()));
                    groups.push(group.id.clone());
                }
            }

            let mut overrides = BTreeMap::new();
            for scenario in doc.scenarios.values_mut() {
                if let Some(props) = scenario.overrides.remove(&id) {
                    changes.push(Change::ScenarioChanged(scenario.id.clone()));
                    overrides.insert(scenario.id.clone(), props);
                }
            }

            Ok((
                Op::RemoveNode { id },
                Op::RestoreNode {
                    node,
                    edges,
                    groups,
                    overrides,
                },
            ))
        }

        Op::RestoreNode {
            mut node,
            edges,
            groups,
            mut overrides,
        } => {
            let id = node.id.clone();
            non_empty(&id.0, "id")?;
            check_node_body(
                &node.kind,
                node.position,
                node.size,
                &mut node.props,
                &node.formulas,
            )?;
            if doc.nodes.contains_key(&id) {
                return Err(OpError::NodeExists { id });
            }
            if let Some(parent) = &node.parent {
                // Родитель, равный самому узлу, сюда тоже попадает: узла ещё нет.
                require_node(doc, parent)?;
            }
            let groups: BTreeSet<GroupId> = groups.into_iter().collect();
            if let Some(missing) = groups.iter().find(|g| !doc.groups.contains_key(*g)) {
                return Err(OpError::GroupNotFound {
                    id: missing.clone(),
                });
            }
            for (scenario, props) in &mut overrides {
                if !doc.scenarios.contains_key(scenario) {
                    return Err(OpError::ScenarioNotFound {
                        id: scenario.clone(),
                    });
                }
                props.retain(|_, v| !v.is_null());
                if props.keys().any(String::is_empty) {
                    return Err(OpError::EmptyField { field: "key" });
                }
            }
            overrides.retain(|_, props| !props.is_empty());
            let mut seen: BTreeSet<&EdgeId> = BTreeSet::new();
            for edge in &edges {
                non_empty(&edge.id.0, "id")?;
                if doc.edges.contains_key(&edge.id) || !seen.insert(&edge.id) {
                    return Err(OpError::EdgeExists {
                        id: edge.id.clone(),
                    });
                }
                if edge.from.node != id && edge.to.node != id {
                    return Err(OpError::EdgeNotIncident {
                        edge: edge.id.clone(),
                        node: id,
                    });
                }
            }

            // Связи проверяются по одной уже на документе с узлом: так ловятся
            // и дубликаты, и циклы через восстанавливаемый узел.
            doc.nodes.insert(id.clone(), node.clone());
            for (index, edge) in edges.iter().enumerate() {
                if let Err(error) = check_edge(doc, &edge.from, &edge.to) {
                    for added in &edges[..index] {
                        doc.edges.remove(&added.id);
                    }
                    doc.nodes.remove(&id);
                    return Err(error);
                }
                doc.edges.insert(edge.id.clone(), edge.clone());
            }

            changes.push(Change::NodeAdded(id.clone()));
            changes.extend(edges.iter().map(|e| Change::EdgeAdded(e.id.clone())));
            for group_id in &groups {
                if let Some(group) = doc.groups.get_mut(group_id) {
                    group.members.insert(id.clone());
                    changes.push(Change::GroupChanged(group_id.clone()));
                }
            }
            for (scenario_id, props) in &overrides {
                if let Some(scenario) = doc.scenarios.get_mut(scenario_id) {
                    scenario.overrides.insert(id.clone(), props.clone());
                    changes.push(Change::ScenarioChanged(scenario_id.clone()));
                }
            }

            Ok((
                Op::RestoreNode {
                    node,
                    edges,
                    groups: groups.into_iter().collect(),
                    overrides,
                },
                Op::RemoveNode { id },
            ))
        }

        Op::MoveNode { id, position } => {
            check_position(position)?;
            let node = node_mut(doc, &id)?;
            let old = std::mem::replace(&mut node.position, position);
            if old != position {
                changes.push(Change::NodeChanged(id.clone()));
            }
            Ok((
                Op::MoveNode {
                    id: id.clone(),
                    position,
                },
                Op::MoveNode { id, position: old },
            ))
        }

        Op::ResizeNode { id, size } => {
            check_size(size)?;
            let node = node_mut(doc, &id)?;
            let old = std::mem::replace(&mut node.size, size);
            if old != size {
                changes.push(Change::NodeChanged(id.clone()));
            }
            Ok((
                Op::ResizeNode {
                    id: id.clone(),
                    size,
                },
                Op::ResizeNode { id, size: old },
            ))
        }

        Op::SetProp { id, key, value } => {
            non_empty(&key, "key")?;
            let value = value.filter(|v| !v.is_null());
            let node = node_mut(doc, &id)?;
            let old = match &value {
                Some(v) => node.props.insert(key.clone(), v.clone()),
                None => node.props.remove(&key),
            };
            if old != value {
                changes.push(Change::NodeChanged(id.clone()));
            }
            Ok((
                Op::SetProp {
                    id: id.clone(),
                    key: key.clone(),
                    value,
                },
                Op::SetProp {
                    id,
                    key,
                    value: old,
                },
            ))
        }

        Op::SetFormula { id, port, expr } => {
            non_empty(&port, "port")?;
            let node = node_mut(doc, &id)?;
            let old = match &expr {
                Some(e) => node.formulas.insert(port.clone(), e.clone()),
                None => node.formulas.remove(&port),
            };
            if old != expr {
                changes.push(Change::NodeChanged(id.clone()));
            }
            Ok((
                Op::SetFormula {
                    id: id.clone(),
                    port: port.clone(),
                    expr,
                },
                Op::SetFormula {
                    id,
                    port,
                    expr: old,
                },
            ))
        }

        Op::AddEdge { id, from, to } => {
            check_edge(doc, &from, &to)?;
            let id = match id {
                Some(id) => {
                    non_empty(&id.0, "id")?;
                    if doc.edges.contains_key(&id) {
                        return Err(OpError::EdgeExists { id });
                    }
                    id
                }
                None => EdgeId(next_id(&mut ids.edge, "e", |c| doc.edges.contains_key(c))),
            };
            doc.edges.insert(
                id.clone(),
                Edge {
                    id: id.clone(),
                    from: from.clone(),
                    to: to.clone(),
                },
            );
            changes.push(Change::EdgeAdded(id.clone()));
            Ok((
                Op::AddEdge {
                    id: Some(id.clone()),
                    from,
                    to,
                },
                Op::RemoveEdge { id },
            ))
        }

        Op::RemoveEdge { id } => {
            let Some(edge) = doc.edges.remove(&id) else {
                return Err(OpError::EdgeNotFound { id });
            };
            changes.push(Change::EdgeRemoved(id.clone()));
            Ok((
                Op::RemoveEdge { id },
                Op::AddEdge {
                    id: Some(edge.id),
                    from: edge.from,
                    to: edge.to,
                },
            ))
        }

        Op::Group { id, ids: members, title } => {
            for member in &members {
                require_node(doc, member)?;
            }
            let id = match id {
                Some(id) => {
                    non_empty(&id.0, "id")?;
                    if doc.groups.contains_key(&id) {
                        return Err(OpError::GroupExists { id });
                    }
                    id
                }
                None => GroupId(next_id(&mut ids.group, "g", |c| doc.groups.contains_key(c))),
            };
            let members: BTreeSet<NodeId> = members.into_iter().collect();
            let applied = Op::Group {
                id: Some(id.clone()),
                ids: members.iter().cloned().collect(),
                title: title.clone(),
            };
            doc.groups.insert(
                id.clone(),
                Group {
                    id: id.clone(),
                    title,
                    members,
                },
            );
            changes.push(Change::GroupAdded(id.clone()));
            Ok((applied, Op::Ungroup { id }))
        }

        Op::Ungroup { id } => {
            let Some(group) = doc.groups.remove(&id) else {
                return Err(OpError::GroupNotFound { id });
            };
            changes.push(Change::GroupRemoved(id.clone()));
            Ok((
                Op::Ungroup { id },
                Op::Group {
                    id: Some(group.id),
                    ids: group.members.into_iter().collect(),
                    title: group.title,
                },
            ))
        }

        Op::SetLayer { id, layer } => {
            let node = node_mut(doc, &id)?;
            let old = std::mem::replace(&mut node.layer, layer.clone());
            if old != layer {
                changes.push(Change::NodeChanged(id.clone()));
            }
            Ok((
                Op::SetLayer {
                    id: id.clone(),
                    layer,
                },
                Op::SetLayer { id, layer: old },
            ))
        }

        Op::SetParent { id, parent } => {
            require_node(doc, &id)?;
            if let Some(parent) = &parent {
                require_node(doc, parent)?;
                if doc.would_create_parent_cycle(&id, parent) {
                    return Err(OpError::ParentCycle {
                        id,
                        parent: parent.clone(),
                    });
                }
            }
            let node = node_mut(doc, &id)?;
            let old = std::mem::replace(&mut node.parent, parent.clone());
            if old != parent {
                changes.push(Change::NodeChanged(id.clone()));
            }
            Ok((
                Op::SetParent {
                    id: id.clone(),
                    parent,
                },
                Op::SetParent { id, parent: old },
            ))
        }

        Op::AddScenario {
            id,
            name,
            mut overrides,
        } => {
            non_empty(&name, "name")?;
            if doc.scenarios.values().any(|s| s.name == name) {
                return Err(OpError::ScenarioNameTaken { name });
            }
            for (node, props) in &mut overrides {
                require_node(doc, node)?;
                props.retain(|_, v| !v.is_null());
                if props.keys().any(String::is_empty) {
                    return Err(OpError::EmptyField { field: "key" });
                }
            }
            overrides.retain(|_, props| !props.is_empty());
            let id = match id {
                Some(id) => {
                    non_empty(&id.0, "id")?;
                    if doc.scenarios.contains_key(&id) {
                        return Err(OpError::ScenarioExists { id });
                    }
                    id
                }
                None => ScenarioId(next_id(&mut ids.scenario, "s", |c| {
                    doc.scenarios.contains_key(c)
                })),
            };
            let applied = Op::AddScenario {
                id: Some(id.clone()),
                name: name.clone(),
                overrides: overrides.clone(),
            };
            doc.scenarios.insert(
                id.clone(),
                Scenario {
                    id: id.clone(),
                    name,
                    overrides,
                },
            );
            changes.push(Change::ScenarioAdded(id.clone()));
            Ok((applied, Op::RemoveScenario { id }))
        }

        Op::RemoveScenario { id } => {
            let Some(scenario) = doc.scenarios.remove(&id) else {
                return Err(OpError::ScenarioNotFound { id });
            };
            changes.push(Change::ScenarioRemoved(id.clone()));
            Ok((
                Op::RemoveScenario { id },
                Op::AddScenario {
                    id: Some(scenario.id),
                    name: scenario.name,
                    overrides: scenario.overrides,
                },
            ))
        }

        Op::SetOverride {
            scenario,
            id,
            key,
            value,
        } => {
            let value = value.filter(|v| !v.is_null());
            let inverse = write_override(doc, &scenario, &id, &key, value.clone(), changes)?;
            Ok((
                Op::SetOverride {
                    scenario,
                    id,
                    key,
                    value,
                },
                inverse,
            ))
        }

        Op::ClearOverride { scenario, id, key } => {
            let inverse = write_override(doc, &scenario, &id, &key, None, changes)?;
            Ok((Op::ClearOverride { scenario, id, key }, inverse))
        }

        Op::Batch { ops } => {
            let mark = changes.len();
            let mut applied = Vec::with_capacity(ops.len());
            let mut inverses = Vec::with_capacity(ops.len());
            for (index, op) in ops.into_iter().enumerate() {
                match apply_op(doc, op, ids, changes) {
                    Ok((done, inverse)) => {
                        applied.push(done);
                        inverses.push(inverse);
                    }
                    Err(error) => {
                        // Откат уже применённой части пакета обратными операциями.
                        changes.truncate(mark);
                        let mut scratch = Vec::new();
                        for inverse in inverses.into_iter().rev() {
                            apply_op(doc, inverse, ids, &mut scratch).map_err(|e| {
                                OpError::Internal {
                                    message: format!("не удалось откатить пакет: {e}"),
                                }
                            })?;
                        }
                        return Err(OpError::Batch {
                            index,
                            source: Box::new(error),
                        });
                    }
                }
            }
            inverses.reverse();
            Ok((Op::Batch { ops: applied }, Op::Batch { ops: inverses }))
        }
    }
}

/// Запись истории: операция и обратная к ней.
#[derive(Debug, Clone)]
struct Entry {
    forward: Op,
    inverse: Op,
}

/// Сессия редактирования: документ и стеки отмены и повтора.
///
/// Единственный способ изменить документ — [`Session::apply`],
/// [`Session::undo`] и [`Session::redo`].
#[derive(Debug, Clone, Default)]
pub struct Session {
    doc: Document,
    undo: Vec<Entry>,
    redo: Vec<Entry>,
    ids: IdGen,
}

impl Session {
    /// Сессия с пустым полотном.
    pub fn new() -> Self {
        Self::default()
    }

    /// Сессия поверх готового документа. Документ проверяется; история пуста.
    pub fn from_document(doc: Document) -> Result<Self, DocumentError> {
        doc.validate()?;
        Ok(Self {
            doc,
            ..Self::default()
        })
    }

    /// Текущий документ.
    pub fn document(&self) -> &Document {
        &self.doc
    }

    /// Забирает документ, завершая сессию.
    pub fn into_document(self) -> Document {
        self.doc
    }

    /// Проверяет и применяет операцию.
    ///
    /// При ошибке документ и история остаются прежними. Успешная операция,
    /// которая что-то изменила, попадает в стек отмены и очищает стек повтора.
    pub fn apply(&mut self, op: Op) -> Result<Applied, OpError> {
        let mut changes = Vec::new();
        let (op, inverse) = apply_op(&mut self.doc, op, &mut self.ids, &mut changes)?;
        if !changes.is_empty() {
            self.undo.push(Entry {
                forward: op.clone(),
                inverse: inverse.clone(),
            });
            self.redo.clear();
        }
        Ok(Applied {
            op,
            inverse,
            changes,
        })
    }

    /// Отменяет последнюю операцию. `Ok(None)` — отменять нечего.
    ///
    /// В [`Applied::op`] лежит применённая обратная операция.
    pub fn undo(&mut self) -> Result<Option<Applied>, OpError> {
        let Some(entry) = self.undo.pop() else {
            return Ok(None);
        };
        let mut changes = Vec::new();
        match apply_op(
            &mut self.doc,
            entry.inverse.clone(),
            &mut self.ids,
            &mut changes,
        ) {
            Ok((op, _)) => {
                let inverse = entry.forward.clone();
                self.redo.push(entry);
                Ok(Some(Applied {
                    op,
                    inverse,
                    changes,
                }))
            }
            Err(error) => {
                self.undo.push(entry);
                Err(error)
            }
        }
    }

    /// Повторяет последнюю отменённую операцию. `Ok(None)` — повторять нечего.
    pub fn redo(&mut self) -> Result<Option<Applied>, OpError> {
        let Some(entry) = self.redo.pop() else {
            return Ok(None);
        };
        let mut changes = Vec::new();
        match apply_op(
            &mut self.doc,
            entry.forward.clone(),
            &mut self.ids,
            &mut changes,
        ) {
            Ok((op, inverse)) => {
                self.undo.push(Entry {
                    forward: op.clone(),
                    inverse: inverse.clone(),
                });
                Ok(Some(Applied {
                    op,
                    inverse,
                    changes,
                }))
            }
            Err(error) => {
                self.redo.push(entry);
                Err(error)
            }
        }
    }

    /// Есть ли что отменять.
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    /// Есть ли что повторять.
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Глубина стека отмены.
    pub fn undo_len(&self) -> usize {
        self.undo.len()
    }

    /// Глубина стека повтора.
    pub fn redo_len(&self) -> usize {
        self.redo.len()
    }
}

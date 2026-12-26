//! Модель документа полотна.
//!
//! Документ ничего не знает об отрисовке: это узлы (виджеты), связи между
//! портами, группы («пространства») и сценарии. Менять документ можно только
//! через модуль [`crate::ops`], поэтому поля документа закрыты, а наружу
//! отдаются ссылки для чтения.
//!
//! Сериализация детерминирована: все словари — `BTreeMap`, а [`Document::to_json`]
//! дополнительно сортирует ключи вложенных JSON-значений. Цепочка
//! «сохранить → прочитать → сохранить» даёт побайтно одинаковый результат.

use std::borrow::Borrow;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Serialize};

pub use serde_json::Value;

/// Текущая версия формата документа.
pub const FORMAT_VERSION: u32 = 1;

macro_rules! id_type {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub String);

        impl $name {
            /// Создаёт идентификатор из строки.
            pub fn new(value: impl Into<String>) -> Self {
                Self(value.into())
            }

            /// Строковое представление идентификатора.
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl From<&str> for $name {
            fn from(value: &str) -> Self {
                Self(value.to_owned())
            }
        }

        impl From<String> for $name {
            fn from(value: String) -> Self {
                Self(value)
            }
        }

        impl Borrow<str> for $name {
            fn borrow(&self) -> &str {
                &self.0
            }
        }
    };
}

id_type!(
    /// Идентификатор узла.
    NodeId
);
id_type!(
    /// Идентификатор связи.
    EdgeId
);
id_type!(
    /// Идентификатор группы («пространства»).
    GroupId
);
id_type!(
    /// Идентификатор сценария.
    ScenarioId
);

/// Положение узла на полотне.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Position {
    pub x: f64,
    pub y: f64,
}

/// Размер узла.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Size {
    pub w: f64,
    pub h: f64,
}

/// Свойства узла: ключ → JSON-значение. Значение `null` на верхнем уровне
/// не хранится: «нет значения» — это отсутствие ключа.
pub type Props = BTreeMap<String, Value>;

/// Переопределения сценария: узел → (ключ свойства → значение).
pub type Overrides = BTreeMap<NodeId, Props>;

/// Узел полотна (виджет).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Node {
    pub id: NodeId,
    /// Тип виджета: `"note"`, `"param"`, `"table"`, `"chart"` и т. д.
    #[serde(rename = "type")]
    pub kind: String,
    pub position: Position,
    pub size: Size,
    /// Базовые значения свойств (неявный базовый сценарий).
    #[serde(default)]
    pub props: Props,
    /// Формулы: выходной порт → текст выражения.
    #[serde(default)]
    pub formulas: BTreeMap<String, String>,
    /// Слой-фильтр, например «финансы».
    #[serde(default)]
    pub layer: Option<String>,
    /// Родительский узел: узел может быть полотном внутри полотна.
    #[serde(default)]
    pub parent: Option<NodeId>,
}

/// Конец связи: узел и его порт.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Endpoint {
    pub node: NodeId,
    pub port: String,
}

impl Endpoint {
    /// Создаёт конец связи.
    pub fn new(node: impl Into<NodeId>, port: impl Into<String>) -> Self {
        Self {
            node: node.into(),
            port: port.into(),
        }
    }
}

/// Связь от выходного порта одного узла к входному порту другого.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edge {
    pub id: EdgeId,
    pub from: Endpoint,
    pub to: Endpoint,
}

/// Группа узлов («пространство»). Может быть пустой.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Group {
    pub id: GroupId,
    pub title: String,
    #[serde(default)]
    pub members: BTreeSet<NodeId>,
}

/// Именованный сценарий: набор переопределённых свойств поверх того же графа.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scenario {
    pub id: ScenarioId,
    pub name: String,
    /// Переопределения. Пустых вложенных словарей и `null` здесь не бывает.
    #[serde(default)]
    pub overrides: Overrides,
}

/// Ошибка чтения или проверки документа.
#[derive(Debug)]
pub enum DocumentError {
    /// Текст не является корректным JSON документа.
    Json(serde_json::Error),
    /// Документ записан в неподдерживаемой версии формата.
    UnsupportedVersion { found: u32, supported: u32 },
    /// Нарушен инвариант документа (описание — в строке).
    Invariant(String),
}

impl fmt::Display for DocumentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Json(e) => write!(f, "документ не читается как JSON: {e}"),
            Self::UnsupportedVersion { found, supported } => write!(
                f,
                "версия формата {found} не поддерживается (ожидается {supported})"
            ),
            Self::Invariant(what) => write!(f, "документ повреждён: {what}"),
        }
    }
}

impl std::error::Error for DocumentError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Json(e) => Some(e),
            _ => None,
        }
    }
}

impl From<serde_json::Error> for DocumentError {
    fn from(e: serde_json::Error) -> Self {
        Self::Json(e)
    }
}

/// Документ полотна.
///
/// Базовый сценарий неявный — это сами `props` узлов. Именованные сценарии
/// хранят только отличия от базы.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Document {
    pub(crate) version: u32,
    #[serde(default)]
    pub(crate) nodes: BTreeMap<NodeId, Node>,
    #[serde(default)]
    pub(crate) edges: BTreeMap<EdgeId, Edge>,
    #[serde(default)]
    pub(crate) groups: BTreeMap<GroupId, Group>,
    #[serde(default)]
    pub(crate) scenarios: BTreeMap<ScenarioId, Scenario>,
}

impl Default for Document {
    fn default() -> Self {
        Self::new()
    }
}

impl Document {
    /// Пустое полотно.
    pub fn new() -> Self {
        Self {
            version: FORMAT_VERSION,
            nodes: BTreeMap::new(),
            edges: BTreeMap::new(),
            groups: BTreeMap::new(),
            scenarios: BTreeMap::new(),
        }
    }

    /// Версия формата документа.
    pub fn version(&self) -> u32 {
        self.version
    }

    /// Нет ни узлов, ни связей, ни групп, ни сценариев.
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
            && self.edges.is_empty()
            && self.groups.is_empty()
            && self.scenarios.is_empty()
    }

    /// Все узлы.
    pub fn nodes(&self) -> &BTreeMap<NodeId, Node> {
        &self.nodes
    }

    /// Узел по идентификатору.
    pub fn node(&self, id: &NodeId) -> Option<&Node> {
        self.nodes.get(id)
    }

    /// Все связи.
    pub fn edges(&self) -> &BTreeMap<EdgeId, Edge> {
        &self.edges
    }

    /// Связь по идентификатору.
    pub fn edge(&self, id: &EdgeId) -> Option<&Edge> {
        self.edges.get(id)
    }

    /// Все группы.
    pub fn groups(&self) -> &BTreeMap<GroupId, Group> {
        &self.groups
    }

    /// Группа по идентификатору.
    pub fn group(&self, id: &GroupId) -> Option<&Group> {
        self.groups.get(id)
    }

    /// Все именованные сценарии.
    pub fn scenarios(&self) -> &BTreeMap<ScenarioId, Scenario> {
        &self.scenarios
    }

    /// Сценарий по идентификатору.
    pub fn scenario(&self, id: &ScenarioId) -> Option<&Scenario> {
        self.scenarios.get(id)
    }

    /// Прямые потомки узла (узлы, у которых `parent` равен `id`).
    pub fn children(&self, id: &NodeId) -> Vec<NodeId> {
        self.nodes
            .values()
            .filter(|n| n.parent.as_ref() == Some(id))
            .map(|n| n.id.clone())
            .collect()
    }

    /// Значение свойства узла в сценарии.
    ///
    /// `scenario = None` — базовый сценарий. Если в сценарии нет
    /// переопределения (или такого сценария нет вовсе), берётся базовое
    /// значение из `props` узла. `None` — свойства нет нигде либо нет узла.
    pub fn effective_prop(
        &self,
        scenario: Option<&ScenarioId>,
        node: &NodeId,
        key: &str,
    ) -> Option<&Value> {
        let base = self.nodes.get(node)?;
        scenario
            .and_then(|id| self.scenarios.get(id))
            .and_then(|s| s.overrides.get(node))
            .and_then(|props| props.get(key))
            .or_else(|| base.props.get(key))
    }

    /// Все свойства узла в сценарии: база, поверх которой наложены
    /// переопределения. `None`, если узла нет.
    pub fn effective_props(
        &self,
        scenario: Option<&ScenarioId>,
        node: &NodeId,
    ) -> Option<BTreeMap<&str, &Value>> {
        let base = self.nodes.get(node)?;
        let mut out: BTreeMap<&str, &Value> =
            base.props.iter().map(|(k, v)| (k.as_str(), v)).collect();
        if let Some(over) = scenario
            .and_then(|id| self.scenarios.get(id))
            .and_then(|s| s.overrides.get(node))
        {
            out.extend(over.iter().map(|(k, v)| (k.as_str(), v)));
        }
        Some(out)
    }

    /// Появится ли цикл в графе связей, если добавить связь `from → to`
    /// (на уровне узлов). Петля `from == to` тоже считается циклом.
    pub fn would_create_edge_cycle(&self, from: &NodeId, to: &NodeId) -> bool {
        if from == to {
            return true;
        }
        let mut adjacency: BTreeMap<&NodeId, Vec<&NodeId>> = BTreeMap::new();
        for e in self.edges.values() {
            adjacency.entry(&e.from.node).or_default().push(&e.to.node);
        }
        // Цикл появится, если из `to` уже можно дойти до `from`.
        let mut seen: BTreeSet<&NodeId> = BTreeSet::new();
        let mut stack = vec![to];
        while let Some(current) = stack.pop() {
            if current == from {
                return true;
            }
            if !seen.insert(current) {
                continue;
            }
            if let Some(next) = adjacency.get(current) {
                stack.extend(next.iter().copied());
            }
        }
        false
    }

    /// Появится ли цикл в цепочке родителей, если узлу `node` назначить
    /// родителя `parent`.
    pub fn would_create_parent_cycle(&self, node: &NodeId, parent: &NodeId) -> bool {
        let mut current = Some(parent);
        // Ограничение шагов защищает от зацикливания на повреждённых данных.
        for _ in 0..=self.nodes.len() {
            match current {
                None => return false,
                Some(id) if id == node => return true,
                Some(id) => current = self.nodes.get(id).and_then(|n| n.parent.as_ref()),
            }
        }
        true
    }

    /// Сериализует документ в JSON с детерминированным порядком ключей.
    pub fn to_json(&self) -> String {
        // Сериализация документа не может завершиться ошибкой: ключи словарей —
        // строки, а нечисловые значения координат отсекаются проверками.
        // На всякий случай нечитаемое значение превращается в `null`, а не в панику.
        let value = serde_json::to_value(self).unwrap_or(Value::Null);
        let mut text = serde_json::to_string_pretty(&canonicalize(value)).unwrap_or_default();
        text.push('\n');
        text
    }

    /// Читает документ из JSON и проверяет все инварианты.
    pub fn from_json(text: &str) -> Result<Self, DocumentError> {
        let doc: Document = serde_json::from_str(text)?;
        doc.validate()?;
        Ok(doc)
    }

    /// Проверяет инварианты документа: ссылки, отсутствие циклов,
    /// корректность чисел и т. д. Операции из [`crate::ops`] сохраняют их сами;
    /// проверка нужна для документов, пришедших извне.
    pub fn validate(&self) -> Result<(), DocumentError> {
        let bad = |what: String| Err(DocumentError::Invariant(what));

        if self.version != FORMAT_VERSION {
            return Err(DocumentError::UnsupportedVersion {
                found: self.version,
                supported: FORMAT_VERSION,
            });
        }

        for (id, node) in &self.nodes {
            if id != &node.id {
                return bad(format!("узел записан под ключом «{id}», но его id «{}»", node.id));
            }
            if id.0.is_empty() {
                return bad("у узла пустой id".into());
            }
            if node.kind.is_empty() {
                return bad(format!("у узла «{id}» пустой тип"));
            }
            let Position { x, y } = node.position;
            let Size { w, h } = node.size;
            if ![x, y, w, h].iter().all(|v| v.is_finite()) || w < 0.0 || h < 0.0 {
                return bad(format!("у узла «{id}» некорректные координаты или размер"));
            }
            if node.props.iter().any(|(k, v)| k.is_empty() || v.is_null()) {
                return bad(format!("у узла «{id}» свойство с пустым ключом или null"));
            }
            if node.formulas.keys().any(String::is_empty) {
                return bad(format!("у узла «{id}» формула с пустым портом"));
            }
            if let Some(parent) = &node.parent {
                if !self.nodes.contains_key(parent) {
                    return bad(format!("родитель «{parent}» узла «{id}» не существует"));
                }
                if self.would_create_parent_cycle(id, parent) {
                    return bad(format!("цикл в цепочке родителей узла «{id}»"));
                }
            }
        }

        let mut pairs: BTreeSet<(&Endpoint, &Endpoint)> = BTreeSet::new();
        for (id, edge) in &self.edges {
            if id != &edge.id || id.0.is_empty() {
                return bad(format!("связь под ключом «{id}» имеет другой или пустой id"));
            }
            for end in [&edge.from, &edge.to] {
                if !self.nodes.contains_key(&end.node) {
                    return bad(format!("связь «{id}» ссылается на несуществующий узел «{}»", end.node));
                }
                if end.port.is_empty() {
                    return bad(format!("у связи «{id}» пустой порт"));
                }
            }
            if !pairs.insert((&edge.from, &edge.to)) {
                return bad(format!("связь «{id}» дублирует другую связь"));
            }
        }
        if self.has_edge_cycle() {
            return bad("в графе связей есть цикл".into());
        }

        for (id, group) in &self.groups {
            if id != &group.id || id.0.is_empty() {
                return bad(format!("группа под ключом «{id}» имеет другой или пустой id"));
            }
            if let Some(missing) = group.members.iter().find(|m| !self.nodes.contains_key(*m)) {
                return bad(format!("группа «{id}» ссылается на несуществующий узел «{missing}»"));
            }
        }

        let mut names: BTreeSet<&str> = BTreeSet::new();
        for (id, scenario) in &self.scenarios {
            if id != &scenario.id || id.0.is_empty() {
                return bad(format!("сценарий под ключом «{id}» имеет другой или пустой id"));
            }
            if scenario.name.is_empty() || !names.insert(&scenario.name) {
                return bad(format!("у сценария «{id}» пустое или повторяющееся имя"));
            }
            for (node, props) in &scenario.overrides {
                if !self.nodes.contains_key(node) {
                    return bad(format!("сценарий «{id}» переопределяет несуществующий узел «{node}»"));
                }
                if props.is_empty() || props.iter().any(|(k, v)| k.is_empty() || v.is_null()) {
                    return bad(format!(
                        "сценарий «{id}»: пустой набор, пустой ключ или null в переопределениях узла «{node}»"
                    ));
                }
            }
        }

        Ok(())
    }

    /// Есть ли цикл в графе связей (алгоритм Кана на уровне узлов).
    fn has_edge_cycle(&self) -> bool {
        let mut indegree: BTreeMap<&NodeId, usize> = BTreeMap::new();
        let mut adjacency: BTreeMap<&NodeId, Vec<&NodeId>> = BTreeMap::new();
        for e in self.edges.values() {
            indegree.entry(&e.from.node).or_insert(0);
            *indegree.entry(&e.to.node).or_insert(0) += 1;
            adjacency.entry(&e.from.node).or_default().push(&e.to.node);
        }
        let mut ready: Vec<&NodeId> = indegree
            .iter()
            .filter(|(_, d)| **d == 0)
            .map(|(n, _)| *n)
            .collect();
        let mut visited = 0usize;
        while let Some(node) = ready.pop() {
            visited += 1;
            for next in adjacency.get(node).into_iter().flatten() {
                if let Some(d) = indegree.get_mut(next) {
                    *d -= 1;
                    if *d == 0 {
                        ready.push(next);
                    }
                }
            }
        }
        visited != indegree.len()
    }
}

/// Рекурсивно сортирует ключи объектов, чтобы вывод не зависел от того,
/// включена ли где-то в сборке опция `preserve_order` у `serde_json`.
fn canonicalize(value: Value) -> Value {
    match value {
        Value::Array(items) => Value::Array(items.into_iter().map(canonicalize).collect()),
        Value::Object(map) => {
            let mut entries: Vec<(String, Value)> = map.into_iter().collect();
            entries.sort_by(|a, b| a.0.cmp(&b.0));
            Value::Object(
                entries
                    .into_iter()
                    .map(|(k, v)| (k, canonicalize(v)))
                    .collect(),
            )
        }
        other => other,
    }
}

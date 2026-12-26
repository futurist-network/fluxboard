//! Адреса значений и ошибки вычисления.

use std::fmt;
use std::sync::Arc;

use fluxboard_core::{Endpoint, NodeId, ScenarioId, Value};
use fluxboard_expr::{EvalError, ParseError, Ref};
use serde::ser::SerializeMap;
use serde::{Serialize, Serializer};

/// Порт, на который указывает ссылка без порта: `@узел` ≡ `@узел.value`.
pub const DEFAULT_PORT: &str = "value";

/// Имя узла в ссылке, означающее «тот узел, где записана формула»: `@self.in`.
pub const SELF_NODE: &str = "self";

/// Сценарий, в котором считается значение.
///
/// Порядок: сначала база, затем сценарии по идентификатору. В JSON база — `null`,
/// сценарий — строка с его идентификатором.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Scope {
    /// Базовый сценарий: свойства узлов как есть.
    Base,
    /// Именованный сценарий: его переопределения поверх базы.
    Scenario(ScenarioId),
}

impl Scope {
    /// Именованный сценарий.
    pub fn scenario(id: impl Into<ScenarioId>) -> Self {
        Self::Scenario(id.into())
    }

    /// Идентификатор сценария; `None` — база. В таком виде сценарий принимают
    /// методы [`fluxboard_core::Document`].
    pub fn scenario_id(&self) -> Option<&ScenarioId> {
        match self {
            Self::Base => None,
            Self::Scenario(id) => Some(id),
        }
    }
}

impl From<ScenarioId> for Scope {
    fn from(id: ScenarioId) -> Self {
        Self::Scenario(id)
    }
}

impl From<Option<ScenarioId>> for Scope {
    fn from(id: Option<ScenarioId>) -> Self {
        id.map_or(Self::Base, Self::Scenario)
    }
}

impl fmt::Display for Scope {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Base => f.write_str("база"),
            Self::Scenario(id) => write!(f, "сценарий «{id}»"),
        }
    }
}

impl Serialize for Scope {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.scenario_id().serialize(serializer)
    }
}

/// Ячейка графа: узел и его порт (он же ключ свойства).
///
/// Порядок — по узлу, затем по порту.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub struct Cell {
    pub node: NodeId,
    pub port: String,
}

impl Cell {
    /// Ячейка `узел.порт`.
    pub fn new(node: impl Into<NodeId>, port: impl Into<String>) -> Self {
        Self {
            node: node.into(),
            port: port.into(),
        }
    }

    /// Ячейка порта по умолчанию: `узел.value`.
    pub fn of(node: impl Into<NodeId>) -> Self {
        Self::new(node, DEFAULT_PORT)
    }

    /// Ячейка, на которую указывает ссылка из формулы узла `owner`:
    /// `self` заменяется на `owner`, отсутствующий порт — на [`DEFAULT_PORT`].
    pub fn resolve(owner: &NodeId, reference: &Ref) -> Self {
        let node = if reference.node == SELF_NODE {
            owner.clone()
        } else {
            NodeId::new(reference.node.as_str())
        };
        Self {
            node,
            port: reference
                .port
                .clone()
                .unwrap_or_else(|| DEFAULT_PORT.to_owned()),
        }
    }
}

impl From<&Endpoint> for Cell {
    fn from(end: &Endpoint) -> Self {
        Self::new(end.node.clone(), end.port.clone())
    }
}

impl fmt::Display for Cell {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Та же запись, что в формулах: `@узел.порт`, при необходимости в скобках.
        Ref::port(self.node.as_str(), self.port.as_str()).fmt(f)
    }
}

/// Откуда берётся значение ячейки.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CellKind {
    /// Формула узла на этом порту.
    Formula,
    /// Входной порт: значение приходит по связи (сумма, если связей несколько).
    Input,
    /// Свойство узла (с учётом переопределений сценария).
    Prop,
}

/// Значение ячейки: число либо причина, по которой его нет.
pub type CellValue = Result<f64, ValueError>;

/// Почему у ячейки нет числа.
#[derive(Debug, Clone, PartialEq)]
pub enum ValueError {
    /// Формула не разбирается.
    Parse(ParseError),
    /// Формула разобрана, но не вычисляется (деление на ноль, неизвестная
    /// функция, переполнение и т. п.).
    Eval(EvalError),
    /// Формула или связь читает ячейку, которой нет: нет такого узла либо
    /// у узла нет ни формулы, ни входа, ни свойства с этим именем.
    UnknownRef {
        /// Ячейка, которую не удалось найти.
        cell: Cell,
    },
    /// Ячейка входит в цикл зависимостей.
    Cycle {
        /// Все ячейки цикла (компонента сильной связности), по возрастанию.
        /// Список общий для всех ячеек цикла: у цикла из N ячеек N ошибок,
        /// и копия списка в каждой стоила бы N² памяти.
        cells: Arc<[Cell]>,
    },
    /// Свойство есть, но это не число.
    NonNumeric {
        /// Что лежит в свойстве: `"string"`, `"bool"`, `"array"`, `"object"`,
        /// `"null"` или `"number"` (число, не представимое в `f64`).
        found: &'static str,
    },
    /// Ошибка пришла от зависимости. `cell` и `error` — первопричина
    /// (`error` никогда не бывает `Upstream`).
    Upstream {
        /// Ячейка, в которой ошибка возникла.
        cell: Cell,
        /// Исходная ошибка этой ячейки.
        error: Box<ValueError>,
    },
}

impl ValueError {
    /// Ошибка для того, кто читает ячейку `cell` с ошибкой `self`:
    /// первопричина сохраняется, цепочка не наращивается.
    pub(crate) fn upstream(&self, cell: &Cell) -> Self {
        match self {
            Self::Upstream { .. } => self.clone(),
            root => Self::Upstream {
                cell: cell.clone(),
                error: Box::new(root.clone()),
            },
        }
    }

    /// Короткий код ошибки — он же поле `code` в JSON.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Parse(_) => "parse",
            Self::Eval(_) => "eval",
            Self::UnknownRef { .. } => "unknown_ref",
            Self::Cycle { .. } => "cycle",
            Self::NonNumeric { .. } => "non_numeric",
            Self::Upstream { .. } => "upstream",
        }
    }

    /// Первопричина: для `Upstream` — исходная ошибка, иначе сама ошибка.
    pub fn root(&self) -> &ValueError {
        match self {
            Self::Upstream { error, .. } => error,
            other => other,
        }
    }
}

impl fmt::Display for ValueError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Parse(e) => write!(f, "ошибка в формуле: {e}"),
            Self::Eval(e) => write!(f, "формула не вычисляется: {e}"),
            Self::UnknownRef { cell } => write!(f, "нет значения для ссылки `{cell}`"),
            Self::Cycle { cells } => {
                f.write_str("циклическая зависимость: ")?;
                for (i, cell) in cells.iter().enumerate() {
                    if i > 0 {
                        f.write_str(", ")?;
                    }
                    write!(f, "`{cell}`")?;
                }
                Ok(())
            }
            Self::NonNumeric { found } => write!(f, "значение не является числом ({found})"),
            Self::Upstream { cell, error } => write!(f, "ошибка в `{cell}`: {error}"),
        }
    }
}

impl std::error::Error for ValueError {}

/// В JSON ошибка — объект с полями `code` и `message` (текст для человека) и
/// уточнениями: `pos` для разбора, `cell`/`cells` для ссылок и циклов,
/// `found` для нечисла, `cell` + `cause` (вложенная ошибка) для `upstream`.
impl Serialize for ValueError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("code", self.code())?;
        map.serialize_entry("message", &self.to_string())?;
        match self {
            Self::Parse(e) => map.serialize_entry("pos", &e.pos)?,
            Self::Eval(_) => {}
            Self::UnknownRef { cell } => map.serialize_entry("cell", cell)?,
            Self::Cycle { cells } => map.serialize_entry("cells", &cells[..])?,
            Self::NonNumeric { found } => map.serialize_entry("found", found)?,
            Self::Upstream { cell, error } => {
                map.serialize_entry("cell", cell)?;
                map.serialize_entry("cause", error)?;
            }
        }
        map.end()
    }
}

/// Число из JSON-значения свойства. Числом считается только JSON-число.
pub(crate) fn prop_value(value: &Value) -> CellValue {
    let found = match value {
        Value::Number(n) => match n.as_f64() {
            Some(x) if x.is_finite() => return Ok(x),
            _ => "number",
        },
        Value::Null => "null",
        Value::Bool(_) => "bool",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    };
    Err(ValueError::NonNumeric { found })
}

/// Точное равенство значений: числа сравниваются побитно, чтобы `0.0` и `-0.0`
/// считались разными и частичный пересчёт давал ровно то же, что полный.
pub(crate) fn same_value(a: &CellValue, b: &CellValue) -> bool {
    match (a, b) {
        (Ok(x), Ok(y)) => x.to_bits() == y.to_bits(),
        (Err(x), Err(y)) => x == y,
        _ => false,
    }
}

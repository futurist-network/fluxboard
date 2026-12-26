//! Граф зависимостей, порядок пересчёта и кэш значений по сценариям.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use fluxboard_core::{Change, Document, NodeId, ScenarioId};
use fluxboard_expr::{EvalError, Expr, ParseError};
use serde::Serialize;

use crate::value::{Cell, CellKind, CellValue, Scope, ValueError, prop_value, same_value};

/// Значения всех ячеек во всех сценариях.
pub type Snapshot = BTreeMap<Scope, BTreeMap<Cell, CellValue>>;

/// Изменение одного значения после [`Graph::update`].
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ValueChange {
    pub scope: Scope,
    pub cell: Cell,
    /// Прежнее значение; `None` — ячейки не было.
    pub old: Option<CellValue>,
    /// Новое значение; `None` — ячейки больше нет.
    pub new: Option<CellValue>,
}

/// Итог [`Graph::update`]: что изменилось и что пришлось вычислить.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct Update {
    /// Значения, которые действительно стали другими (включая появившиеся и
    /// исчезнувшие ячейки), по порядку «сценарий, узел, порт». Каждая пара
    /// «сценарий, ячейка» встречается не больше одного раза. Ячейки нового
    /// сценария перечислены все (с `old = None`); ячейки удалённого сценария
    /// не перечисляются — см. [`Update::scopes_removed`].
    pub changed: Vec<ValueChange>,
    /// Вычисленные заново формулы и входы, в порядке вычисления. Чтение
    /// свойств сюда не входит. Каждая пара встречается не больше одного раза.
    pub recomputed: Vec<(Scope, Cell)>,
    /// Сценарии, появившиеся в графе.
    pub scopes_added: Vec<Scope>,
    /// Сценарии, удалённые из графа вместе со всеми значениями.
    pub scopes_removed: Vec<Scope>,
    /// Менялись ли зависимости (формулы, связи): порядок пересчёта и циклы
    /// строились заново.
    pub structure_rebuilt: bool,
}

impl Update {
    /// Ничего не изменилось и ничего не вычислялось.
    pub fn is_empty(&self) -> bool {
        self.changed.is_empty()
            && self.recomputed.is_empty()
            && self.scopes_added.is_empty()
            && self.scopes_removed.is_empty()
    }

    /// Вычислялась ли ячейка в сценарии. Линейный поиск по
    /// [`Update::recomputed`]: для проверки многих ячеек соберите множество.
    pub fn was_recomputed(&self, scope: &Scope, cell: &Cell) -> bool {
        self.recomputed.iter().any(|(s, c)| s == scope && c == cell)
    }

    /// Изменение значения ячейки в сценарии, если оно было. Двоичный поиск:
    /// [`Update::changed`] упорядочен по паре «сценарий, ячейка».
    pub fn change(&self, scope: &Scope, cell: &Cell) -> Option<&ValueChange> {
        self.changed
            .binary_search_by(|c| (&c.scope, &c.cell).cmp(&(scope, cell)))
            .ok()
            .map(|i| &self.changed[i])
    }
}

/// Различие одной ячейки между двумя сценариями.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Diff {
    pub cell: Cell,
    /// Значение в первом сценарии; `None` — ячейки там нет.
    pub a: Option<CellValue>,
    /// Значение во втором сценарии; `None` — ячейки там нет.
    pub b: Option<CellValue>,
    /// `b - a`, если оба значения — числа.
    pub delta: Option<f64>,
}

/// Разобранная формула.
#[derive(Debug, Clone)]
struct Formula {
    src: String,
    parsed: Result<Expr, ParseError>,
    /// Ячейки, которые читает формула: без повторов, по возрастанию.
    deps: Vec<Cell>,
}

impl Formula {
    fn new(owner: &NodeId, src: &str) -> Self {
        let parsed = fluxboard_expr::parse(src);
        let deps: BTreeSet<Cell> = parsed
            .as_ref()
            .map(|expr| {
                expr.refs()
                    .iter()
                    .map(|r| Cell::resolve(owner, r))
                    .collect()
            })
            .unwrap_or_default();
        Self {
            src: src.to_owned(),
            parsed,
            deps: deps.into_iter().collect(),
        }
    }
}

/// Всё, что не зависит от сценария: определения вычисляемых ячеек,
/// обратные зависимости, порядок пересчёта и циклы.
#[derive(Debug, Clone, Default)]
struct Topology {
    /// Формулы по ячейкам.
    formulas: BTreeMap<Cell, Formula>,
    /// Входы: ячейка-приёмник → источники связей, по возрастанию.
    inputs: BTreeMap<Cell, Vec<Cell>>,
    /// Ячейка → вычисляемые ячейки, которые её читают. Ключом может быть и
    /// несуществующая ячейка: когда она появится, читатели пересчитаются.
    dependents: BTreeMap<Cell, Vec<Cell>>,
    /// Номер вычисляемой ячейки в порядке пересчёта: зависимости раньше
    /// зависимых (внутри цикла порядок произвольный).
    rank: BTreeMap<Cell, usize>,
    /// Ячейки, входящие в циклы, и состав их циклов.
    cycles: BTreeMap<Cell, Arc<[Cell]>>,
}

impl Topology {
    /// Вычисляемая ячейка — формула или вход (а не свойство).
    fn is_computed(&self, cell: &Cell) -> bool {
        self.formulas.contains_key(cell) || self.inputs.contains_key(cell)
    }

    /// Что читает вычисляемая ячейка. Формула важнее входа.
    fn deps(&self, cell: &Cell) -> &[Cell] {
        if let Some(formula) = self.formulas.get(cell) {
            &formula.deps
        } else {
            self.inputs.get(cell).map_or(&[], Vec::as_slice)
        }
    }

    /// Заново строит обратные зависимости, порядок пересчёта и циклы
    /// (алгоритм Тарьяна без рекурсии: длинные цепочки не переполняют стек).
    /// Возвращает прежние циклы. Цикл, состав которого не изменился, остаётся
    /// тем же `Arc`: сравнение «старый цикл — новый цикл» и сравнение ошибок
    /// `Cycle` тогда стоит одно сравнение указателей, а не длину цикла на
    /// каждую его ячейку.
    fn rebuild(&mut self) -> BTreeMap<Cell, Arc<[Cell]>> {
        let cells: Vec<&Cell> = self
            .formulas
            .keys()
            .chain(self.inputs.keys())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let index: BTreeMap<&Cell, usize> =
            cells.iter().enumerate().map(|(i, c)| (*c, i)).collect();

        let mut dependents: BTreeMap<Cell, Vec<Cell>> = BTreeMap::new();
        let mut adjacency: Vec<Vec<usize>> = Vec::with_capacity(cells.len());
        for cell in &cells {
            let deps = self.deps(cell);
            for dep in deps {
                dependents
                    .entry(dep.clone())
                    .or_default()
                    .push((*cell).clone());
            }
            adjacency.push(deps.iter().filter_map(|d| index.get(d).copied()).collect());
        }

        const UNSEEN: usize = usize::MAX;
        let n = cells.len();
        let mut order = vec![UNSEEN; n];
        let mut low = vec![0usize; n];
        let mut on_stack = vec![false; n];
        let mut stack: Vec<usize> = Vec::new();
        let mut calls: Vec<(usize, usize)> = Vec::new();
        let mut counter = 0usize;
        let mut rank: BTreeMap<Cell, usize> = BTreeMap::new();
        let mut cycles: BTreeMap<Cell, Arc<[Cell]>> = BTreeMap::new();

        for root in 0..n {
            if order[root] != UNSEEN {
                continue;
            }
            calls.push((root, 0));
            while let Some(&(v, next)) = calls.last() {
                if next == 0 {
                    order[v] = counter;
                    low[v] = counter;
                    counter += 1;
                    stack.push(v);
                    on_stack[v] = true;
                }
                if let Some(&w) = adjacency[v].get(next) {
                    if let Some(top) = calls.last_mut() {
                        top.1 += 1;
                    }
                    if order[w] == UNSEEN {
                        calls.push((w, 0));
                    } else if on_stack[w] {
                        low[v] = low[v].min(order[w]);
                    }
                    continue;
                }
                // Все зависимости `v` обойдены.
                calls.pop();
                if let Some(&(parent, _)) = calls.last() {
                    low[parent] = low[parent].min(low[v]);
                }
                if low[v] != order[v] {
                    continue;
                }
                // `v` — корень компоненты: снимаем её со стека. Компоненты
                // выходят в порядке «зависимости раньше зависимых».
                let mut members: Vec<usize> = Vec::new();
                while let Some(w) = stack.pop() {
                    on_stack[w] = false;
                    members.push(w);
                    if w == v {
                        break;
                    }
                }
                let cyclic = members.len() > 1 || adjacency[v].contains(&v);
                if cyclic {
                    let mut group: Vec<Cell> = members.iter().map(|&m| cells[m].clone()).collect();
                    group.sort();
                    let group: Arc<[Cell]> = match self.cycles.get(&group[0]) {
                        Some(old) if **old == *group => Arc::clone(old),
                        _ => group.into(),
                    };
                    for &m in &members {
                        cycles.insert(cells[m].clone(), Arc::clone(&group));
                    }
                }
                for &m in &members {
                    rank.insert(cells[m].clone(), rank.len());
                }
            }
        }

        self.dependents = dependents;
        self.rank = rank;
        std::mem::replace(&mut self.cycles, cycles)
    }

    /// Вычисляет формулу или вход по уже посчитанным значениям сценария.
    fn eval(&self, cell: &Cell, values: &BTreeMap<Cell, CellValue>) -> CellValue {
        if let Some(cells) = self.cycles.get(cell) {
            return Err(ValueError::Cycle {
                cells: Arc::clone(cells),
            });
        }
        let read = |dep: &Cell| -> CellValue {
            match values.get(dep) {
                None => Err(ValueError::UnknownRef { cell: dep.clone() }),
                Some(Ok(x)) => Ok(*x),
                Some(Err(e)) => Err(e.upstream(dep)),
            }
        };
        if let Some(formula) = self.formulas.get(cell) {
            let expr = formula
                .parsed
                .as_ref()
                .map_err(|e| ValueError::Parse(e.clone()))?;
            // В формулах нет ленивых ветвей: читаются все ссылки, поэтому
            // плохую зависимость можно найти до вычисления.
            for dep in &formula.deps {
                read(dep)?;
            }
            expr.eval(|r| {
                values
                    .get(&Cell::resolve(&cell.node, r))
                    .and_then(|v| v.as_ref().ok().copied())
            })
            .map_err(ValueError::Eval)
        } else {
            let mut sources = self.inputs.get(cell).into_iter().flatten();
            let Some(first) = sources.next() else {
                return Err(ValueError::UnknownRef { cell: cell.clone() });
            };
            let mut sum = read(first)?;
            for source in sources {
                sum += read(source)?;
            }
            if sum.is_finite() {
                Ok(sum)
            } else {
                Err(ValueError::Eval(EvalError::NonFinite))
            }
        }
    }
}

/// Кэш одного сценария.
#[derive(Debug, Clone, Default)]
struct ScopeState {
    values: BTreeMap<Cell, CellValue>,
    /// Узлы, у которых в сценарии были переопределения при последней сверке.
    overridden: BTreeSet<NodeId>,
}

/// Ячейки одного узла в словаре, упорядоченном по ячейкам.
fn node_cells<'a, 'n, V>(
    map: &'a BTreeMap<Cell, V>,
    node: &'n NodeId,
) -> impl Iterator<Item = (&'a Cell, &'a V)> + use<'a, 'n, V> {
    map.range(Cell::new(node.clone(), "")..)
        .take_while(move |(cell, _)| &cell.node == node)
}

/// Ставит в очередь читателей ячейки. `after` — номер самой ячейки, если она
/// вычисляемая: читатели с меньшим номером бывают только внутри цикла, а их
/// значение (ошибка цикла) от соседей не зависит, поэтому назад не возвращаемся.
fn enqueue_dependents<'t>(
    topo: &'t Topology,
    queue: &mut BTreeSet<(usize, &'t Cell)>,
    cell: &Cell,
    after: Option<usize>,
) {
    for dependent in topo.dependents.get(cell).into_iter().flatten() {
        if let Some((dependent, &rank)) = topo.rank.get_key_value(dependent)
            && after.is_none_or(|r| rank > r)
        {
            queue.insert((rank, dependent));
        }
    }
}

/// Реактивный граф документа. Семантика описана в документации крейта.
#[derive(Debug, Clone)]
pub struct Graph {
    topo: Topology,
    scopes: BTreeMap<Scope, ScopeState>,
}

impl Graph {
    /// Строит граф и считает все значения с нуля. Это эталон: состояние после
    /// любой цепочки [`Graph::update`] равно `Graph::new` от того же документа.
    pub fn new(doc: &Document) -> Self {
        let mut graph = Self {
            topo: Topology::default(),
            scopes: BTreeMap::from([(Scope::Base, ScopeState::default())]),
        };
        let nodes: BTreeSet<NodeId> = doc.nodes().keys().cloned().collect();
        graph.sync(doc, &nodes, true, &BTreeSet::new());
        graph
    }

    /// Учитывает изменения документа и пересчитывает только зависящие от них
    /// значения в затронутых сценариях.
    ///
    /// `doc` — документ **после** изменений, `changes` — [`fluxboard_core::Applied::changes`]
    /// от `apply`, `undo` или `redo`. Несколько списков подряд можно склеить в
    /// один: важен не порядок, а то, что названы все затронутые узлы, связи
    /// и сценарии. Если список потерян — есть [`Graph::rebuild`].
    pub fn update(&mut self, doc: &Document, changes: &[Change]) -> Update {
        let mut nodes: BTreeSet<NodeId> = BTreeSet::new();
        let mut scenarios: BTreeSet<ScenarioId> = BTreeSet::new();
        let mut edges = false;
        for change in changes {
            match change {
                Change::NodeAdded(id) | Change::NodeRemoved(id) | Change::NodeChanged(id) => {
                    nodes.insert(id.clone());
                }
                Change::EdgeAdded(_) | Change::EdgeRemoved(_) => edges = true,
                Change::ScenarioAdded(id)
                | Change::ScenarioRemoved(id)
                | Change::ScenarioChanged(id) => {
                    scenarios.insert(id.clone());
                }
                // Группы на значения не влияют.
                Change::GroupAdded(_) | Change::GroupRemoved(_) | Change::GroupChanged(_) => {}
            }
        }
        self.sync(doc, &nodes, edges, &scenarios)
    }

    /// Полностью перестраивает граф по документу, не опираясь на список
    /// изменений. Возвращает разницу с прежним состоянием; в
    /// [`Update::recomputed`] — все формулы и входы.
    pub fn rebuild(&mut self, doc: &Document) -> Update {
        let fresh = Self::new(doc);
        let mut update = Update {
            structure_rebuilt: true,
            ..Update::default()
        };
        let empty = BTreeMap::new();
        for (scope, state) in &fresh.scopes {
            let old = match self.scopes.get(scope) {
                Some(old) => &old.values,
                None => {
                    update.scopes_added.push(scope.clone());
                    &empty
                }
            };
            let cells: BTreeSet<&Cell> = old.keys().chain(state.values.keys()).collect();
            for cell in cells {
                let (before, after) = (old.get(cell), state.values.get(cell));
                if let (Some(a), Some(b)) = (before, after)
                    && same_value(a, b)
                {
                    continue;
                }
                update.changed.push(ValueChange {
                    scope: scope.clone(),
                    cell: cell.clone(),
                    old: before.cloned(),
                    new: after.cloned(),
                });
            }
            let mut computed: Vec<(usize, &Cell)> =
                fresh.topo.rank.iter().map(|(c, r)| (*r, c)).collect();
            computed.sort();
            update.recomputed.extend(
                computed
                    .into_iter()
                    .map(|(_, c)| (scope.clone(), c.clone())),
            );
        }
        update.scopes_removed = self
            .scopes
            .keys()
            .filter(|s| !fresh.scopes.contains_key(*s))
            .cloned()
            .collect();
        *self = fresh;
        update
    }

    /// Общий путь полного и частичного пересчёта.
    ///
    /// `nodes` — узлы, которые могли измениться (появиться, исчезнуть, сменить
    /// свойства или формулы); `edges` — менялись ли связи; `scenarios` —
    /// сценарии, у которых могли измениться переопределения.
    fn sync(
        &mut self,
        doc: &Document,
        nodes: &BTreeSet<NodeId>,
        edges: bool,
        scenarios: &BTreeSet<ScenarioId>,
    ) -> Update {
        let mut update = Update::default();
        let topo = &mut self.topo;

        // 1. Формулы затронутых узлов: сверяем текст с кэшем. Разбираются
        //    только новые и изменённые.
        let mut redefined: BTreeSet<Cell> = BTreeSet::new();
        for node in nodes {
            let current = doc.node(node).map(|n| &n.formulas);
            let stale: Vec<Cell> = node_cells(&topo.formulas, node)
                .filter(|(cell, formula)| {
                    current.and_then(|f| f.get(&cell.port)) != Some(&formula.src)
                })
                .map(|(cell, _)| cell.clone())
                .collect();
            for cell in stale {
                topo.formulas.remove(&cell);
                redefined.insert(cell);
            }
            for (port, src) in current.into_iter().flatten() {
                let cell = Cell::new(node.clone(), port.as_str());
                if !topo.formulas.contains_key(&cell) {
                    topo.formulas.insert(cell.clone(), Formula::new(node, src));
                    redefined.insert(cell);
                }
            }
        }

        // 2. Входы по связям: собираем заново и сравниваем со старыми.
        if edges {
            let mut inputs: BTreeMap<Cell, Vec<Cell>> = BTreeMap::new();
            for edge in doc.edges().values() {
                inputs
                    .entry(Cell::from(&edge.to))
                    .or_default()
                    .push(Cell::from(&edge.from));
            }
            for sources in inputs.values_mut() {
                sources.sort();
            }
            for cell in topo.inputs.keys().chain(inputs.keys()) {
                // Под формулой вход всё равно не виден.
                if topo.inputs.get(cell) != inputs.get(cell) && !topo.formulas.contains_key(cell) {
                    redefined.insert(cell.clone());
                }
            }
            topo.inputs = inputs;
        }

        // 3. Зависимости изменились — заново строим порядок и циклы. Ячейки,
        //    у которых сменился состав цикла, тоже надо пересчитать.
        let mut seeds: BTreeSet<Cell> = BTreeSet::new();
        if !redefined.is_empty() {
            update.structure_rebuilt = true;
            let old_cycles = topo.rebuild();
            for cell in old_cycles.keys().chain(topo.cycles.keys()) {
                if old_cycles.get(cell) != topo.cycles.get(cell) && topo.is_computed(cell) {
                    seeds.insert(cell.clone());
                }
            }
            seeds.extend(redefined.iter().filter(|c| topo.is_computed(c)).cloned());
        }

        // Узлы, у которых надо сверить свойства во всех сценариях: названные
        // в изменениях и те, где сменился источник значения ячейки (например,
        // формулу убрали — и из-под неё показалось свойство).
        let mut refresh: BTreeSet<NodeId> = nodes.clone();
        refresh.extend(redefined.iter().map(|c| c.node.clone()));

        // 4. Состав сценариев.
        let gone: Vec<Scope> = self
            .scopes
            .keys()
            .filter(|s| s.scenario_id().is_some_and(|id| doc.scenario(id).is_none()))
            .cloned()
            .collect();
        for scope in gone {
            self.scopes.remove(&scope);
            update.scopes_removed.push(scope);
        }
        for id in doc.scenarios().keys() {
            let scope = Scope::Scenario(id.clone());
            if !self.scopes.contains_key(&scope) {
                self.scopes.insert(scope.clone(), ScopeState::default());
                update.scopes_added.push(scope);
            }
        }

        // 5. Пересчёт по сценариям.
        let topo = &self.topo;
        for (scope, state) in &mut self.scopes {
            let fresh = update.scopes_added.contains(scope);
            let mut scope_nodes = if fresh {
                doc.nodes().keys().cloned().collect()
            } else {
                refresh.clone()
            };
            if let Scope::Scenario(id) = scope
                && (fresh || scenarios.contains(id))
            {
                let now: BTreeSet<NodeId> = doc
                    .scenario(id)
                    .map(|s| s.overrides.keys().cloned().collect())
                    .unwrap_or_default();
                scope_nodes.extend(state.overridden.iter().cloned());
                scope_nodes.extend(now.iter().cloned());
                state.overridden = now;
            }
            if fresh {
                let all: BTreeSet<Cell> = topo.rank.keys().cloned().collect();
                propagate(topo, doc, scope, state, &scope_nodes, &all, &mut update);
            } else if !scope_nodes.is_empty() || !seeds.is_empty() {
                propagate(topo, doc, scope, state, &scope_nodes, &seeds, &mut update);
            }
        }

        update
            .changed
            .sort_by(|a, b| (&a.scope, &a.cell).cmp(&(&b.scope, &b.cell)));
        update
    }

    /// Значение ячейки `узел.порт` в сценарии. `None` — такой ячейки
    /// (или сценария) нет.
    pub fn value(&self, scope: &Scope, node: &NodeId, port: &str) -> Option<&CellValue> {
        self.cell_value(scope, &Cell::new(node.clone(), port))
    }

    /// Значение узла по умолчанию — то, что читает ссылка `@узел`.
    pub fn node_value(&self, scope: &Scope, node: &NodeId) -> Option<&CellValue> {
        self.cell_value(scope, &Cell::of(node.clone()))
    }

    /// Значение ячейки в сценарии.
    pub fn cell_value(&self, scope: &Scope, cell: &Cell) -> Option<&CellValue> {
        self.scopes.get(scope)?.values.get(cell)
    }

    /// Все значения сценария. `None` — сценария нет.
    pub fn values(&self, scope: &Scope) -> Option<&BTreeMap<Cell, CellValue>> {
        self.scopes.get(scope).map(|s| &s.values)
    }

    /// Значения всех ячеек узла в сценарии: порт → значение.
    pub fn node_values(&self, scope: &Scope, node: &NodeId) -> BTreeMap<&str, &CellValue> {
        self.scopes
            .get(scope)
            .into_iter()
            .flat_map(|s| node_cells(&s.values, node))
            .map(|(cell, value)| (cell.port.as_str(), value))
            .collect()
    }

    /// Сценарии графа: база и все сценарии документа.
    pub fn scopes(&self) -> impl Iterator<Item = &Scope> {
        self.scopes.keys()
    }

    /// Копия всех значений — для сравнения состояний и для тестов.
    pub fn snapshot(&self) -> Snapshot {
        self.scopes
            .iter()
            .map(|(scope, state)| (scope.clone(), state.values.clone()))
            .collect()
    }

    /// Откуда берётся значение ячейки в сценарии. `None` — ячейки нет.
    pub fn kind(&self, scope: &Scope, cell: &Cell) -> Option<CellKind> {
        let values = &self.scopes.get(scope)?.values;
        if self.topo.formulas.contains_key(cell) {
            Some(CellKind::Formula)
        } else if self.topo.inputs.contains_key(cell) {
            Some(CellKind::Input)
        } else if values.contains_key(cell) {
            Some(CellKind::Prop)
        } else {
            None
        }
    }

    /// Ошибки модели в сценарии: формулы и входы без числа. Нечисловые
    /// свойства сами по себе сюда не попадают — только через тех, кто их читает.
    pub fn errors(&self, scope: &Scope) -> Vec<(&Cell, &ValueError)> {
        let Some(state) = self.scopes.get(scope) else {
            return Vec::new();
        };
        state
            .values
            .iter()
            .filter(|(cell, _)| self.topo.is_computed(cell))
            .filter_map(|(cell, value)| value.as_ref().err().map(|e| (cell, e)))
            .collect()
    }

    /// Сравнение двух сценариев: ячейки, значения которых различаются
    /// (включая «число против ошибки» и «есть против нет»), по возрастанию.
    /// `delta = b - a`, когда оба значения — числа. `None` — какого-то из
    /// сценариев нет.
    pub fn diff(&self, a: &Scope, b: &Scope) -> Option<Vec<Diff>> {
        let left = &self.scopes.get(a)?.values;
        let right = &self.scopes.get(b)?.values;
        let cells: BTreeSet<&Cell> = left.keys().chain(right.keys()).collect();
        let mut out = Vec::new();
        for cell in cells {
            let (x, y) = (left.get(cell), right.get(cell));
            if x == y {
                continue;
            }
            let delta = match (x, y) {
                (Some(Ok(x)), Some(Ok(y))) => Some(y - x),
                _ => None,
            };
            out.push(Diff {
                cell: cell.clone(),
                a: x.cloned(),
                b: y.cloned(),
                delta,
            });
        }
        Some(out)
    }

    /// Ячейки, которые читает формула или вход (пусто для свойств).
    pub fn dependencies(&self, cell: &Cell) -> &[Cell] {
        self.topo.deps(cell)
    }

    /// Формулы и входы, которые читают ячейку напрямую.
    pub fn dependents(&self, cell: &Cell) -> &[Cell] {
        self.topo.dependents.get(cell).map_or(&[], Vec::as_slice)
    }

    /// Порядок пересчёта формул и входов: зависимости раньше зависимых.
    /// Ячейки циклов тоже в списке (их взаимный порядок произволен).
    pub fn order(&self) -> Vec<&Cell> {
        let mut cells: Vec<(usize, &Cell)> = self.topo.rank.iter().map(|(c, r)| (*r, c)).collect();
        cells.sort();
        cells.into_iter().map(|(_, c)| c).collect()
    }

    /// Состав цикла, в который входит ячейка; `None` — ячейка не в цикле.
    pub fn cycle(&self, cell: &Cell) -> Option<&[Cell]> {
        self.topo.cycles.get(cell).map(|c| &c[..])
    }
}

/// Пересчёт одного сценария: сверяет свойства узлов `nodes` с кэшем, затем
/// вычисляет ячейки `seeds` и всё, что транзитивно зависит от изменившегося,
/// в порядке зависимостей. Значение не изменилось — дальше не идём.
fn propagate(
    topo: &Topology,
    doc: &Document,
    scope: &Scope,
    state: &mut ScopeState,
    nodes: &BTreeSet<NodeId>,
    seeds: &BTreeSet<Cell>,
    update: &mut Update,
) {
    // Очередь по номеру в порядке пересчёта: ячейка вычисляется после всех
    // своих изменившихся зависимостей и ровно один раз.
    let mut queue: BTreeSet<(usize, &Cell)> = BTreeSet::new();
    let mut record = |cell: &Cell, old: Option<CellValue>, new: Option<CellValue>| {
        update.changed.push(ValueChange {
            scope: scope.clone(),
            cell: cell.clone(),
            old,
            new,
        });
    };

    for node in nodes {
        let desired: BTreeMap<Cell, CellValue> = doc
            .effective_props(scope.scenario_id(), node)
            .into_iter()
            .flatten()
            .map(|(key, value)| (Cell::new(node.clone(), key), prop_value(value)))
            .filter(|(cell, _)| !topo.is_computed(cell))
            .collect();
        let stale: Vec<Cell> = node_cells(&state.values, node)
            .map(|(cell, _)| cell)
            .filter(|cell| !topo.is_computed(cell) && !desired.contains_key(*cell))
            .cloned()
            .collect();
        for cell in stale {
            let old = state.values.remove(&cell);
            record(&cell, old, None);
            enqueue_dependents(topo, &mut queue, &cell, None);
        }
        for (cell, new) in desired {
            // Ячейка могла раньше быть формулой или входом — тогда в кэше
            // лежит её прежнее вычисленное значение, сравниваем с ним же.
            if state
                .values
                .get(&cell)
                .is_some_and(|old| same_value(old, &new))
            {
                continue;
            }
            let old = state.values.insert(cell.clone(), new.clone());
            record(&cell, old, Some(new));
            enqueue_dependents(topo, &mut queue, &cell, None);
        }
    }

    for seed in seeds {
        if let Some((cell, &rank)) = topo.rank.get_key_value(seed) {
            queue.insert((rank, cell));
        }
    }

    while let Some((rank, cell)) = queue.pop_first() {
        let new = topo.eval(cell, &state.values);
        update.recomputed.push((scope.clone(), cell.clone()));
        if state
            .values
            .get(cell)
            .is_some_and(|old| same_value(old, &new))
        {
            continue;
        }
        let old = state.values.insert(cell.clone(), new.clone());
        record(cell, old, Some(new));
        enqueue_dependents(topo, &mut queue, cell, Some(rank));
    }
}

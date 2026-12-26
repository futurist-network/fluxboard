//! Семантика графа на конкретных моделях. Каждый шаг через `Model` заодно
//! сверяется с полным пересчётом и наивным эталоном (см. `common`).

mod common;

use std::sync::Arc;

use common::*;
use fluxboard_core::{EdgeId, Op, Position};
use fluxboard_expr::{EvalError, ParseErrorKind};
use fluxboard_graph::{Cell, CellKind, Graph, Scope, ValueError};
use serde_json::json;

/// Пример из плана: 5 станций × 4 проката × 20 × 30 дней = 12 000.
fn stations() -> Model {
    let mut m = Model::new();
    m.apply(add_node("stations", json!({"value": 5}), json!({})));
    m.apply(add_node("rentals", json!({"value": 4}), json!({})));
    m.apply(add_node("price", json!({"value": 20}), json!({})));
    m.apply(add_node("days", json!({"value": 30}), json!({})));
    m.apply(add_node(
        "revenue",
        json!({"title": "Выручка"}),
        json!({"value": "@stations * @rentals * @price * @days"}),
    ));
    m.apply(add_node("costs", json!({"value": 7000}), json!({})));
    m.apply(add_node(
        "profit",
        json!({}),
        json!({"value": "@revenue - @costs"}),
    ));
    m.apply(add_node(
        "memo",
        json!({"text": "заметка", "value": 1}),
        json!({}),
    ));
    m
}

fn stations_with_scenario() -> Model {
    let mut m = stations();
    m.apply(add_scenario("ten", "10 станций"));
    m.apply(set_override("ten", "stations", "value", json!(10)));
    m
}

fn recomputed(update: &fluxboard_graph::Update) -> Vec<(Scope, Cell)> {
    let mut list = update.recomputed.clone();
    list.sort();
    list
}

#[test]
fn formula_with_references_gives_a_number() {
    let m = stations();
    assert_eq!(m.base("revenue", "value"), Some(Ok(12_000.0)));
    assert_eq!(m.base("profit", "value"), Some(Ok(5_000.0)));
    assert_eq!(
        m.graph.node_value(&Scope::Base, &nid("revenue")),
        Some(&Ok(12_000.0))
    );
    assert_eq!(
        m.graph.kind(&Scope::Base, &cell("revenue", "value")),
        Some(CellKind::Formula)
    );
    assert_eq!(
        m.graph.kind(&Scope::Base, &cell("price", "value")),
        Some(CellKind::Prop)
    );
    assert_eq!(m.graph.kind(&Scope::Base, &cell("price", "nope")), None);
    assert!(m.graph.errors(&Scope::Base).is_empty());
}

#[test]
fn scenario_has_its_own_values_and_base_is_untouched() {
    let mut m = stations();
    m.apply(add_scenario("ten", "10 станций"));
    assert_eq!(m.at("ten", "revenue", "value"), Some(Ok(12_000.0)));

    let update = m.apply(set_override("ten", "stations", "value", json!(10)));
    assert_eq!(m.at("ten", "revenue", "value"), Some(Ok(24_000.0)));
    assert_eq!(m.at("ten", "profit", "value"), Some(Ok(17_000.0)));
    assert_eq!(m.base("revenue", "value"), Some(Ok(12_000.0)));
    assert_eq!(m.base("stations", "value"), Some(Ok(5.0)));

    // Пересчитан только сценарий: база не вычислялась вовсе.
    let ten = scenario("ten");
    assert_eq!(
        recomputed(&update),
        vec![
            (ten.clone(), cell("profit", "value")),
            (ten.clone(), cell("revenue", "value"))
        ]
    );
    assert!(update.changed.iter().all(|c| c.scope == ten));
    assert_eq!(update.changed.len(), 3);
    assert!(!update.structure_rebuilt);
}

#[test]
fn changing_price_recomputes_revenue_in_both_scenarios() {
    let mut m = stations_with_scenario();
    let update = m.apply(set_prop("price", "value", json!(25)));
    assert_eq!(m.base("revenue", "value"), Some(Ok(15_000.0)));
    assert_eq!(m.at("ten", "revenue", "value"), Some(Ok(30_000.0)));
    let ten = scenario("ten");
    assert_eq!(
        recomputed(&update),
        vec![
            (Scope::Base, cell("profit", "value")),
            (Scope::Base, cell("revenue", "value")),
            (ten.clone(), cell("profit", "value")),
            (ten.clone(), cell("revenue", "value")),
        ]
    );
    // Порядок вычисления: выручка раньше прибыли.
    assert_eq!(
        update.recomputed[0],
        (Scope::Base, cell("revenue", "value"))
    );
    assert_eq!(update.recomputed[1], (Scope::Base, cell("profit", "value")));
    let change = update
        .change(&ten, &cell("revenue", "value"))
        .expect("изменение");
    assert_eq!(change.old, Some(Ok(24_000.0)));
    assert_eq!(change.new, Some(Ok(30_000.0)));
}

#[test]
fn base_change_of_overridden_prop_does_not_touch_the_scenario() {
    let mut m = stations_with_scenario();
    let update = m.apply(set_prop("stations", "value", json!(6)));
    assert_eq!(m.base("revenue", "value"), Some(Ok(14_400.0)));
    assert_eq!(m.at("ten", "revenue", "value"), Some(Ok(24_000.0)));
    assert!(
        update
            .recomputed
            .iter()
            .all(|(scope, _)| *scope == Scope::Base)
    );
    assert!(update.changed.iter().all(|c| c.scope == Scope::Base));
    assert_eq!(update.recomputed.len(), 2);

    // Сняли переопределение — сценарий вернулся к базе, база не считалась.
    let update = m.apply(Op::ClearOverride {
        scenario: sid("ten"),
        id: nid("stations"),
        key: "value".into(),
    });
    assert_eq!(m.at("ten", "revenue", "value"), Some(Ok(14_400.0)));
    assert!(
        update
            .recomputed
            .iter()
            .all(|(scope, _)| *scope == scenario("ten"))
    );
}

#[test]
fn unrelated_changes_recompute_nothing() {
    let mut m = stations_with_scenario();

    // Свойство, на которое никто не ссылается: значение меняется, формулы стоят.
    let update = m.apply(set_prop("memo", "value", json!(2)));
    assert!(update.recomputed.is_empty());
    assert_eq!(update.changed.len(), 2, "memo.value в базе и в сценарии");

    let update = m.apply(set_prop("memo", "text", json!("другая заметка")));
    assert!(update.is_empty(), "нечисло осталось нечислом");

    // Геометрия, слой, группа, вложенность, новый несвязанный узел.
    let update = m.apply(Op::MoveNode {
        id: nid("price"),
        position: Position { x: 10.0, y: 20.0 },
    });
    assert!(update.is_empty());
    let update = m.apply(Op::SetLayer {
        id: nid("revenue"),
        layer: Some("финансы".into()),
    });
    assert!(update.is_empty());
    let update = m.apply(Op::Group {
        id: None,
        ids: vec![nid("price"), nid("revenue")],
        title: "Доходы".into(),
    });
    assert!(update.is_empty());
    let update = m.apply(Op::SetParent {
        id: nid("price"),
        parent: Some(nid("revenue")),
    });
    assert!(update.is_empty());
    let update = m.apply(add_node("other", json!({"value": 1}), json!({})));
    assert!(update.recomputed.is_empty());

    // То же значение ещё раз — пустое изменение.
    let update = m.apply(set_prop("price", "value", json!(20)));
    assert!(update.is_empty());
    // Переопределение, равное базе, ничего не меняет в значениях.
    let update = m.apply(set_override("ten", "price", "value", json!(20)));
    assert!(update.is_empty());
}

#[test]
fn diff_reports_stations_revenue_and_everything_downstream() {
    let m = stations_with_scenario();
    let diff = m
        .graph
        .diff(&Scope::Base, &scenario("ten"))
        .expect("оба сценария есть");
    let rows: Vec<(String, f64, f64, f64)> = diff
        .iter()
        .map(|d| {
            (
                d.cell.to_string(),
                d.a.clone().unwrap().unwrap(),
                d.b.clone().unwrap().unwrap(),
                d.delta.unwrap(),
            )
        })
        .collect();
    assert_eq!(
        rows,
        vec![
            ("@profit.value".to_string(), 5_000.0, 17_000.0, 12_000.0),
            ("@revenue.value".to_string(), 12_000.0, 24_000.0, 12_000.0),
            ("@stations.value".to_string(), 5.0, 10.0, 5.0),
        ]
    );
    // В обратную сторону — те же ячейки с обратным знаком.
    let back = m.graph.diff(&scenario("ten"), &Scope::Base).unwrap();
    assert_eq!(back.len(), 3);
    assert!(back.iter().all(|d| d.delta.unwrap() < 0.0));
    assert_eq!(m.graph.diff(&Scope::Base, &Scope::Base), Some(vec![]));
    assert_eq!(m.graph.diff(&Scope::Base, &scenario("нет такого")), None);
}

#[test]
fn diff_shows_cells_that_exist_or_fail_in_one_scenario_only() {
    let mut m = stations_with_scenario();
    // Ключ есть только в сценарии; в базе формула на него падает.
    m.apply(add_node(
        "tax",
        json!({}),
        json!({"value": "@revenue * @self.rate"}),
    ));
    m.apply(set_override("ten", "tax", "rate", json!(0.5)));
    assert_eq!(
        m.base("tax", "value"),
        Some(Err(ValueError::UnknownRef {
            cell: cell("tax", "rate")
        }))
    );
    assert_eq!(m.at("ten", "tax", "value"), Some(Ok(12_000.0)));
    assert_eq!(m.base("tax", "rate"), None);

    let diff = m.graph.diff(&Scope::Base, &scenario("ten")).unwrap();
    let rate = diff.iter().find(|d| d.cell == cell("tax", "rate")).unwrap();
    assert_eq!(
        (rate.a.clone(), rate.b.clone(), rate.delta),
        (None, Some(Ok(0.5)), None)
    );
    let tax = diff
        .iter()
        .find(|d| d.cell == cell("tax", "value"))
        .unwrap();
    assert!(matches!(tax.a, Some(Err(ValueError::UnknownRef { .. }))));
    assert_eq!((tax.b.clone(), tax.delta), (Some(Ok(12_000.0)), None));
}

#[test]
fn chain_recomputes_in_dependency_order() {
    let mut m = Model::new();
    m.apply(add_node("a", json!({"value": 1}), json!({})));
    // Узлы добавлены «задом наперёд», чтобы порядок не совпал с алфавитным.
    m.apply(add_node("d", json!({}), json!({"value": "@c + 1"})));
    m.apply(add_node("c", json!({}), json!({"value": "@b + 1"})));
    m.apply(add_node("b", json!({}), json!({"value": "@a + 1"})));
    assert_eq!(m.base("d", "value"), Some(Ok(4.0)));
    assert_eq!(
        m.graph.order(),
        vec![
            &cell("b", "value"),
            &cell("c", "value"),
            &cell("d", "value")
        ]
    );

    let update = m.apply(set_prop("a", "value", json!(10)));
    assert_eq!(m.base("d", "value"), Some(Ok(13.0)));
    assert_eq!(
        update.recomputed,
        vec![
            (Scope::Base, cell("b", "value")),
            (Scope::Base, cell("c", "value")),
            (Scope::Base, cell("d", "value")),
        ]
    );
    assert_eq!(
        m.graph.dependencies(&cell("c", "value")),
        &[cell("b", "value")]
    );
    assert_eq!(
        m.graph.dependents(&cell("a", "value")),
        &[cell("b", "value")]
    );

    // Правка середины цепочки не трогает то, что выше по течению.
    let update = m.apply(set_formula("c", "value", "@b * 2"));
    assert_eq!(m.base("d", "value"), Some(Ok(23.0)));
    assert_eq!(
        update.recomputed,
        vec![
            (Scope::Base, cell("c", "value")),
            (Scope::Base, cell("d", "value"))
        ]
    );
}

#[test]
fn diamond_recomputes_the_join_once_and_stops_when_nothing_changed() {
    let mut m = Model::new();
    m.apply(add_node("a", json!({"value": 14}), json!({})));
    m.apply(add_node("left", json!({}), json!({"value": "@a * 2"})));
    m.apply(add_node(
        "right",
        json!({}),
        json!({"value": "round(@a / 10)"}),
    ));
    m.apply(add_node(
        "join",
        json!({}),
        json!({"value": "@left + @right"}),
    ));
    m.apply(add_node(
        "tail",
        json!({}),
        json!({"value": "@right * 100"}),
    ));
    assert_eq!(m.base("join", "value"), Some(Ok(29.0)));

    // right остаётся 1 → tail не вычисляется; join вычисляется ровно один раз.
    let update = m.apply(set_prop("a", "value", json!(13)));
    assert_eq!(m.base("join", "value"), Some(Ok(27.0)));
    assert_eq!(
        recomputed(&update),
        vec![
            (Scope::Base, cell("join", "value")),
            (Scope::Base, cell("left", "value")),
            (Scope::Base, cell("right", "value")),
        ]
    );
    assert!(
        update
            .change(&Scope::Base, &cell("right", "value"))
            .is_none()
    );
    assert_eq!(
        update.recomputed.last(),
        Some(&(Scope::Base, cell("join", "value")))
    );
}

#[test]
fn self_reference_is_a_cycle_not_a_hang() {
    let mut m = Model::new();
    m.apply(add_node(
        "ok",
        json!({"value": 2}),
        json!({"double": "@self * 2"}),
    ));
    m.apply(add_node("a", json!({}), json!({"value": "@a + 1"})));
    m.apply(add_node("b", json!({}), json!({"x": "@self.x * 2"})));
    m.apply(add_node(
        "c",
        json!({}),
        json!({"value": "@a + @ok.double"}),
    ));

    let cycle_a = ValueError::Cycle {
        cells: vec![cell("a", "value")].into(),
    };
    assert_eq!(m.base("a", "value"), Some(Err(cycle_a.clone())));
    assert_eq!(
        m.base("b", "x"),
        Some(Err(ValueError::Cycle {
            cells: vec![cell("b", "x")].into()
        }))
    );
    // Зависимый узел показывает первопричину, остальное считается.
    assert_eq!(
        m.base("c", "value"),
        Some(Err(ValueError::Upstream {
            cell: cell("a", "value"),
            error: Box::new(cycle_a),
        }))
    );
    assert_eq!(m.base("ok", "double"), Some(Ok(4.0)));
    assert_eq!(
        m.graph.cycle(&cell("a", "value")),
        Some(&[cell("a", "value")][..])
    );
    assert_eq!(m.graph.cycle(&cell("c", "value")), None);
    assert_eq!(m.graph.errors(&Scope::Base).len(), 3);
}

#[test]
fn two_node_cycle_appears_and_is_fixed_by_an_edit() {
    let mut m = Model::new();
    m.apply(add_node("seed", json!({"value": 3}), json!({})));
    m.apply(add_node("a", json!({}), json!({"value": "@seed + 1"})));
    m.apply(add_node("b", json!({}), json!({"value": "@a * 2"})));
    m.apply(add_node("after", json!({}), json!({"value": "@b + 100"})));
    m.apply(add_node("aside", json!({}), json!({"value": "@seed * 10"})));
    m.apply(add_scenario("s", "другой"));
    m.apply(set_override("s", "seed", "value", json!(5)));
    assert_eq!(m.base("after", "value"), Some(Ok(108.0)));

    // Замыкаем цикл a ↔ b.
    let update = m.apply(set_formula("a", "value", "@b + 1"));
    let cycle = ValueError::Cycle {
        cells: vec![cell("a", "value"), cell("b", "value")].into(),
    };
    for scope in [Scope::Base, scenario("s")] {
        assert_eq!(
            m.graph.value(&scope, &nid("a"), "value"),
            Some(&Err(cycle.clone()))
        );
        assert_eq!(
            m.graph.value(&scope, &nid("b"), "value"),
            Some(&Err(cycle.clone()))
        );
        assert_eq!(
            m.graph.value(&scope, &nid("after"), "value"),
            Some(&Err(ValueError::Upstream {
                cell: cell("b", "value"),
                error: Box::new(cycle.clone()),
            }))
        );
    }
    assert_eq!(m.base("aside", "value"), Some(Ok(30.0)));
    assert_eq!(m.at("s", "aside", "value"), Some(Ok(50.0)));
    assert!(!update.was_recomputed(&Scope::Base, &cell("aside", "value")));
    assert!(update.structure_rebuilt);

    // Пока цикл на месте, изменение параметра считает только то, что вне цикла.
    let update = m.apply(set_prop("seed", "value", json!(4)));
    assert_eq!(
        update.recomputed,
        vec![(Scope::Base, cell("aside", "value"))]
    );

    // Чиним правкой другой формулы: всё снова считается, в каждом сценарии своё.
    let update = m.apply(set_formula("b", "value", "@seed * 2"));
    assert_eq!(m.base("a", "value"), Some(Ok(9.0)));
    assert_eq!(m.base("after", "value"), Some(Ok(108.0)));
    assert_eq!(m.at("s", "after", "value"), Some(Ok(110.0)));
    assert!(m.graph.errors(&Scope::Base).is_empty());
    assert!(!update.was_recomputed(&Scope::Base, &cell("aside", "value")));

    // Отмена возвращает цикл, повтор — снова чинит.
    m.undo();
    assert_eq!(m.base("b", "value"), Some(Err(cycle)));
    m.redo();
    assert_eq!(m.base("after", "value"), Some(Ok(108.0)));
}

#[test]
fn cycle_through_an_edge_and_a_formula() {
    let mut m = Model::new();
    m.apply(add_node("a", json!({}), json!({"out": "@b.result + 1"})));
    m.apply(add_node("b", json!({}), json!({"result": "@self.in * 2"})));
    m.apply(add_edge("e1", ("a", "out"), ("b", "in")));
    let cells = vec![cell("a", "out"), cell("b", "in"), cell("b", "result")];
    for c in &cells {
        assert_eq!(
            m.graph.cell_value(&Scope::Base, c),
            Some(&Err(ValueError::Cycle {
                cells: cells.clone().into()
            }))
        );
    }
    m.apply(Op::RemoveEdge {
        id: EdgeId::new("e1"),
    });
    assert_eq!(
        m.base("b", "result"),
        Some(Err(ValueError::UnknownRef {
            cell: cell("b", "in")
        }))
    );
    m.apply(set_prop("b", "in", json!(5)));
    assert_eq!(m.base("a", "out"), Some(Ok(11.0)));
}

#[test]
fn errors_propagate_with_the_root_cause() {
    let mut m = Model::new();
    m.apply(add_node(
        "zero",
        json!({"value": 0, "label": "ноль"}),
        json!({}),
    ));
    m.apply(add_node("bad", json!({}), json!({"value": "1 / @zero"})));
    m.apply(add_node("mid", json!({}), json!({"value": "@bad + 1"})));
    m.apply(add_node("end", json!({}), json!({"value": "@mid * 2"})));
    m.apply(add_node("broken", json!({}), json!({"value": "1 +"})));
    m.apply(add_node(
        "reads_broken",
        json!({}),
        json!({"value": "@broken"}),
    ));
    m.apply(add_node(
        "text",
        json!({}),
        json!({"value": "@zero.label + 1"}),
    ));
    m.apply(add_node("func", json!({}), json!({"value": "nope(1)"})));

    let division = ValueError::Eval(EvalError::DivisionByZero);
    assert_eq!(m.base("bad", "value"), Some(Err(division.clone())));
    // Через два звена первопричина та же — узел `bad`, а не `mid`.
    let upstream = ValueError::Upstream {
        cell: cell("bad", "value"),
        error: Box::new(division.clone()),
    };
    assert_eq!(m.base("mid", "value"), Some(Err(upstream.clone())));
    assert_eq!(m.base("end", "value"), Some(Err(upstream.clone())));
    assert_eq!(upstream.root(), &division);
    assert_eq!(upstream.code(), "upstream");

    match m.base("broken", "value") {
        Some(Err(ValueError::Parse(e))) => assert_eq!(e.kind, ParseErrorKind::UnexpectedEnd),
        other => panic!("ожидалась ошибка разбора, получено {other:?}"),
    }
    assert!(matches!(
        m.base("reads_broken", "value"),
        Some(Err(ValueError::Upstream { cell: c, error })) if c == cell("broken", "value")
            && matches!(*error, ValueError::Parse(_))
    ));

    // Нечисловое свойство: ошибка на свойстве, у читателя — ссылка на него.
    assert_eq!(
        m.base("zero", "label"),
        Some(Err(ValueError::NonNumeric { found: "string" }))
    );
    assert_eq!(
        m.base("text", "value"),
        Some(Err(ValueError::Upstream {
            cell: cell("zero", "label"),
            error: Box::new(ValueError::NonNumeric { found: "string" }),
        }))
    );
    assert_eq!(
        m.base("func", "value"),
        Some(Err(ValueError::Eval(EvalError::UnknownFunction(
            "nope".into()
        ))))
    );
    // В списке ошибок — формулы, но не само текстовое свойство.
    let errors = m.graph.errors(&Scope::Base);
    assert_eq!(errors.len(), 7);
    assert!(errors.iter().all(|(c, _)| **c != cell("zero", "label")));

    // Починка первопричины лечит всю цепочку и не трогает чужие ошибки.
    let update = m.apply(set_prop("zero", "value", json!(4)));
    assert_eq!(m.base("end", "value"), Some(Ok(2.5)));
    assert!(!update.was_recomputed(&Scope::Base, &cell("reads_broken", "value")));
    assert!(!update.was_recomputed(&Scope::Base, &cell("text", "value")));
    m.apply(set_prop("zero", "label", json!(7)));
    assert_eq!(m.base("text", "value"), Some(Ok(8.0)));
}

#[test]
fn non_numeric_props_are_never_coerced() {
    let mut m = Model::new();
    m.apply(add_node(
        "p",
        json!({"s": "5", "t": true, "arr": [1], "obj": {"a": 1}, "int": 7, "neg": -2.5}),
        json!({}),
    ));
    let found = |m: &Model, key: &str| match m.base("p", key) {
        Some(Err(ValueError::NonNumeric { found })) => found,
        other => panic!("{key}: {other:?}"),
    };
    assert_eq!(found(&m, "s"), "string");
    assert_eq!(found(&m, "t"), "bool");
    assert_eq!(found(&m, "arr"), "array");
    assert_eq!(found(&m, "obj"), "object");
    assert_eq!(m.base("p", "int"), Some(Ok(7.0)));
    assert_eq!(m.base("p", "neg"), Some(Ok(-2.5)));
    assert!(m.graph.errors(&Scope::Base).is_empty());
}

#[test]
fn removing_a_referenced_node_breaks_and_undo_restores() {
    let mut m = stations_with_scenario();
    let update = m.apply(Op::RemoveNode { id: nid("price") });
    let missing = ValueError::UnknownRef {
        cell: cell("price", "value"),
    };
    assert_eq!(m.base("revenue", "value"), Some(Err(missing.clone())));
    assert_eq!(
        m.at("ten", "profit", "value"),
        Some(Err(ValueError::Upstream {
            cell: cell("revenue", "value"),
            error: Box::new(missing),
        }))
    );
    assert_eq!(m.base("price", "value"), None);
    let gone = update
        .change(&Scope::Base, &cell("price", "value"))
        .unwrap();
    assert_eq!((gone.old.clone(), gone.new.clone()), (Some(Ok(20.0)), None));

    m.undo();
    assert_eq!(m.base("revenue", "value"), Some(Ok(12_000.0)));
    assert_eq!(m.at("ten", "revenue", "value"), Some(Ok(24_000.0)));

    // Удаление узла с формулой убирает и его ячейки.
    m.apply(Op::RemoveNode { id: nid("profit") });
    assert_eq!(m.base("profit", "value"), None);
    assert!(m.graph.order().iter().all(|c| c.node != nid("profit")));

    // Удаление узла с переопределением в сценарии.
    m.apply(Op::RemoveNode {
        id: nid("stations"),
    });
    assert!(matches!(
        m.at("ten", "revenue", "value"),
        Some(Err(ValueError::UnknownRef { .. }))
    ));
    m.undo();
    assert_eq!(m.at("ten", "revenue", "value"), Some(Ok(24_000.0)));
}

#[test]
fn reference_to_a_node_added_later_heals() {
    let mut m = Model::new();
    m.apply(add_node(
        "sum",
        json!({}),
        json!({"value": "@x + @{y-1}.{порт 1}"}),
    ));
    assert_eq!(
        m.base("sum", "value"),
        Some(Err(ValueError::UnknownRef {
            cell: cell("x", "value")
        }))
    );
    m.apply(add_node("x", json!({"value": 1}), json!({})));
    assert_eq!(
        m.base("sum", "value"),
        Some(Err(ValueError::UnknownRef {
            cell: cell("y-1", "порт 1")
        }))
    );
    let update = m.apply(add_node("y-1", json!({"порт 1": 41}), json!({})));
    assert_eq!(m.base("sum", "value"), Some(Ok(42.0)));
    assert_eq!(update.recomputed, vec![(Scope::Base, cell("sum", "value"))]);
}

#[test]
fn edges_feed_inputs_readable_through_self() {
    let mut m = Model::new();
    m.apply(add_node("a", json!({"out": 3}), json!({})));
    m.apply(add_node("a2", json!({}), json!({"out": "@a.out * 10"})));
    m.apply(add_node(
        "b",
        json!({"in": 100}),
        json!({"value": "@self.in * 2"}),
    ));
    m.apply(add_node(
        "watcher",
        json!({}),
        json!({"value": "@b.in + 1"}),
    ));
    // Пока связи нет, вход — обычное свойство («значение по умолчанию»).
    assert_eq!(m.base("b", "value"), Some(Ok(200.0)));
    assert_eq!(
        m.graph.kind(&Scope::Base, &cell("b", "in")),
        Some(CellKind::Prop)
    );

    let update = m.apply(add_edge("e1", ("a", "out"), ("b", "in")));
    assert_eq!(m.base("b", "in"), Some(Ok(3.0)));
    assert_eq!(m.base("b", "value"), Some(Ok(6.0)));
    assert_eq!(m.base("watcher", "value"), Some(Ok(4.0)));
    assert_eq!(
        m.graph.kind(&Scope::Base, &cell("b", "in")),
        Some(CellKind::Input)
    );
    assert_eq!(m.graph.dependencies(&cell("b", "in")), &[cell("a", "out")]);
    assert!(update.structure_rebuilt);
    assert!(!update.was_recomputed(&Scope::Base, &cell("a2", "out")));

    // Изменение источника идёт по связи дальше.
    let update = m.apply(set_prop("a", "out", json!(4)));
    assert_eq!(m.base("b", "value"), Some(Ok(8.0)));
    assert!(update.was_recomputed(&Scope::Base, &cell("b", "in")));

    // Вторая связь в тот же порт — значения складываются.
    m.apply(add_edge("e2", ("a2", "out"), ("b", "in")));
    assert_eq!(m.base("b", "in"), Some(Ok(44.0)));
    assert_eq!(m.base("b", "value"), Some(Ok(88.0)));

    // Сценарий меняет источник — вход в сценарии свой.
    m.apply(add_scenario("s", "другой"));
    m.apply(set_override("s", "a", "out", json!(1)));
    assert_eq!(m.at("s", "b", "in"), Some(Ok(11.0)));
    assert_eq!(m.base("b", "in"), Some(Ok(44.0)));

    // Убрали связи — снова видно свойство.
    m.apply(Op::RemoveEdge {
        id: EdgeId::new("e1"),
    });
    assert_eq!(m.base("b", "in"), Some(Ok(40.0)));
    m.apply(Op::RemoveEdge {
        id: EdgeId::new("e2"),
    });
    assert_eq!(m.base("b", "in"), Some(Ok(100.0)));
    assert_eq!(m.base("b", "value"), Some(Ok(200.0)));
}

#[test]
fn edge_errors_and_formula_priority() {
    let mut m = Model::new();
    m.apply(add_node("a", json!({"label": "текст"}), json!({})));
    m.apply(add_node("b", json!({}), json!({"value": "@self.in + 1"})));
    // Источник связи не существует как ячейка.
    m.apply(add_edge("e1", ("a", "out"), ("b", "in")));
    assert_eq!(
        m.base("b", "in"),
        Some(Err(ValueError::UnknownRef {
            cell: cell("a", "out")
        }))
    );
    assert_eq!(
        m.base("b", "value"),
        Some(Err(ValueError::Upstream {
            cell: cell("b", "in"),
            error: Box::new(ValueError::UnknownRef {
                cell: cell("a", "out")
            }),
        }))
    );
    // Источник — нечисло.
    m.apply(add_edge("e2", ("a", "label"), ("b", "in2")));
    assert_eq!(
        m.base("b", "in2"),
        Some(Err(ValueError::Upstream {
            cell: cell("a", "label"),
            error: Box::new(ValueError::NonNumeric { found: "string" }),
        }))
    );
    // Формула на входном порту важнее связи, связь — важнее свойства.
    m.apply(set_prop("b", "in", json!(1)));
    assert!(m.base("b", "in").unwrap().is_err());
    m.apply(set_formula("b", "in", "40 + 1"));
    assert_eq!(m.base("b", "in"), Some(Ok(41.0)));
    assert_eq!(m.base("b", "value"), Some(Ok(42.0)));
    assert_eq!(
        m.graph.kind(&Scope::Base, &cell("b", "in")),
        Some(CellKind::Formula)
    );
    m.apply(clear_formula("b", "in"));
    assert_eq!(
        m.graph.kind(&Scope::Base, &cell("b", "in")),
        Some(CellKind::Input)
    );
    m.apply(Op::RemoveEdge {
        id: EdgeId::new("e1"),
    });
    assert_eq!(m.base("b", "value"), Some(Ok(2.0)));
}

#[test]
fn default_port_and_formula_over_prop() {
    let mut m = Model::new();
    m.apply(add_node("a", json!({"value": 5, "extra": 1}), json!({})));
    m.apply(add_node(
        "r",
        json!({}),
        json!({"short": "@a", "long": "@a.value", "braces": "@{a}.{value}"}),
    ));
    assert_eq!(m.base("r", "short"), Some(Ok(5.0)));
    assert_eq!(m.base("r", "long"), Some(Ok(5.0)));
    assert_eq!(m.base("r", "braces"), Some(Ok(5.0)));
    assert_eq!(
        m.graph.dependencies(&cell("r", "short")),
        &[cell("a", "value")]
    );

    // Формула на порту `value` заслоняет одноимённое свойство…
    m.apply(set_formula("a", "value", "@self.extra + 100"));
    assert_eq!(m.base("a", "value"), Some(Ok(101.0)));
    assert_eq!(m.base("r", "short"), Some(Ok(101.0)));
    // …и переопределение сценария для этого ключа тоже.
    m.apply(add_scenario("s", "сценарий"));
    m.apply(set_override("s", "a", "value", json!(9)));
    assert_eq!(m.at("s", "a", "value"), Some(Ok(101.0)));
    m.apply(set_override("s", "a", "extra", json!(2)));
    assert_eq!(m.at("s", "r", "short"), Some(Ok(102.0)));
    // Формулу убрали — показались свойство и переопределение.
    let update = m.apply(clear_formula("a", "value"));
    assert_eq!(m.base("r", "short"), Some(Ok(5.0)));
    assert_eq!(m.at("s", "r", "short"), Some(Ok(9.0)));
    assert!(update.structure_rebuilt);
}

#[test]
fn scenarios_come_and_go() {
    let mut m = stations();
    let update = m.apply(Op::AddScenario {
        id: Some(sid("ten")),
        name: "10 станций".into(),
        overrides: serde_json::from_value(json!({"stations": {"value": 10}})).unwrap(),
    });
    assert_eq!(update.scopes_added, vec![scenario("ten")]);
    assert_eq!(m.at("ten", "revenue", "value"), Some(Ok(24_000.0)));
    // Новый сценарий считается целиком, база не трогается.
    assert_eq!(update.recomputed.len(), 2);
    assert!(
        update
            .recomputed
            .iter()
            .all(|(scope, _)| *scope == scenario("ten"))
    );
    assert_eq!(
        m.graph.scopes().cloned().collect::<Vec<_>>(),
        vec![Scope::Base, scenario("ten")]
    );

    let update = m.apply(Op::RemoveScenario { id: sid("ten") });
    assert_eq!(update.scopes_removed, vec![scenario("ten")]);
    assert!(update.changed.is_empty() && update.recomputed.is_empty());
    assert_eq!(m.graph.values(&scenario("ten")), None);
    assert_eq!(m.at("ten", "revenue", "value"), None);

    m.undo();
    assert_eq!(m.at("ten", "revenue", "value"), Some(Ok(24_000.0)));

    // Два сценария независимы друг от друга.
    m.apply(add_scenario("cheap", "дёшево"));
    let update = m.apply(set_override("cheap", "price", "value", json!(10)));
    assert_eq!(m.at("cheap", "revenue", "value"), Some(Ok(6_000.0)));
    assert_eq!(m.at("ten", "revenue", "value"), Some(Ok(24_000.0)));
    assert!(
        update
            .recomputed
            .iter()
            .all(|(scope, _)| *scope == scenario("cheap"))
    );
    let diff = m.graph.diff(&scenario("ten"), &scenario("cheap")).unwrap();
    let revenue = diff
        .iter()
        .find(|d| d.cell == cell("revenue", "value"))
        .unwrap();
    assert_eq!(revenue.delta, Some(-18_000.0));
}

#[test]
fn batch_is_one_update() {
    let mut m = stations_with_scenario();
    let update = m.apply(Op::Batch {
        ops: vec![
            set_prop("price", "value", json!(1)),
            set_prop("price", "value", json!(40)),
            add_node("vat", json!({}), json!({"value": "@revenue * 0.2"})),
            add_scenario("tmp", "временный"),
            Op::RemoveScenario { id: sid("tmp") },
        ],
    });
    assert_eq!(m.base("vat", "value"), Some(Ok(4_800.0)));
    assert_eq!(m.at("ten", "vat", "value"), Some(Ok(9_600.0)));
    assert!(update.scopes_added.is_empty() && update.scopes_removed.is_empty());
    // revenue, profit, vat — по разу в каждом из двух сценариев.
    assert_eq!(update.recomputed.len(), 6);
    m.undo();
    assert_eq!(m.base("vat", "value"), None);
    assert_eq!(m.base("revenue", "value"), Some(Ok(12_000.0)));
}

#[test]
fn rebuild_matches_new_and_reports_the_difference() {
    let mut m = stations_with_scenario();
    let mut stale = m.graph.clone();
    // Меняем документ «мимо» графа.
    m.apply(set_prop("price", "value", json!(40)));
    m.apply(add_scenario("x", "ещё один"));
    m.apply(Op::RemoveScenario { id: sid("ten") });

    let update = stale.rebuild(m.doc());
    assert_eq!(stale.snapshot(), Graph::new(m.doc()).snapshot());
    assert_eq!(update.scopes_added, vec![scenario("x")]);
    assert_eq!(update.scopes_removed, vec![scenario("ten")]);
    let revenue = update
        .change(&Scope::Base, &cell("revenue", "value"))
        .unwrap();
    assert_eq!(
        (revenue.old.clone(), revenue.new.clone()),
        (Some(Ok(12_000.0)), Some(Ok(24_000.0)))
    );
    assert!(
        update
            .change(&Scope::Base, &cell("stations", "value"))
            .is_none()
    );

    // Пустой список изменений — пустой пересчёт.
    assert!(stale.update(m.doc(), &[]).is_empty());
}

#[test]
fn long_chain_does_not_overflow_the_stack() {
    // Здесь без `Model`: наивный эталон рекурсивен и квадратичен.
    let mut session = fluxboard_core::Session::new();
    session
        .apply(add_node("n0", json!({"value": 1}), json!({})))
        .unwrap();
    let count = 20_000;
    for i in (1..=count).rev() {
        let formula = format!("@n{} + 1", i - 1);
        session
            .apply(add_node(
                &format!("n{i}"),
                json!({}),
                json!({"value": formula}),
            ))
            .unwrap();
    }
    let mut graph = Graph::new(session.document());
    let last = nid(&format!("n{count}"));
    assert_eq!(
        graph.node_value(&Scope::Base, &last),
        Some(&Ok(count as f64 + 1.0))
    );

    let applied = session.apply(set_prop("n0", "value", json!(10))).unwrap();
    let update = graph.update(session.document(), &applied.changes);
    assert_eq!(update.recomputed.len(), count);
    assert_eq!(
        graph.node_value(&Scope::Base, &last),
        Some(&Ok(count as f64 + 10.0))
    );

    // Замкнули всю цепочку в один большой цикл.
    let applied = session
        .apply(set_formula("n1", "value", &format!("@n{count} + 1")))
        .unwrap();
    graph.update(session.document(), &applied.changes);
    assert_eq!(graph.cycle(&Cell::of("n1")).map(<[Cell]>::len), Some(count));
    // Сверка с полным пересчётом. Обычное `==` снимков сравнило бы список
    // цикла по одному разу на каждую его ячейку (20 000² сравнений), поэтому
    // ошибки цикла сверяем по длине и краям списка.
    let fresh = Graph::new(session.document());
    let (ours, theirs) = (
        graph.values(&Scope::Base).unwrap(),
        fresh.values(&Scope::Base).unwrap(),
    );
    assert_eq!(ours.len(), theirs.len());
    for ((cell_a, a), (cell_b, b)) in ours.iter().zip(theirs) {
        assert_eq!(cell_a, cell_b);
        match (a, b) {
            (Err(ValueError::Cycle { cells: a }), Err(ValueError::Cycle { cells: b })) => {
                assert_eq!(
                    (a.len(), a.first(), a.last()),
                    (b.len(), b.first(), b.last())
                );
            }
            _ => assert_eq!(a, b, "{cell_a}"),
        }
    }
}

/// Регрессия на квадратичную память и время: список ячеек цикла один на весь
/// цикл и переживает правки, не меняющие его состав, — тогда «тот же ли это
/// цикл» решается сравнением указателей, а не списков.
#[test]
fn cycle_list_is_shared_by_its_cells_and_survives_unrelated_edits() {
    fn cycle_of(graph: &Graph, node: &str) -> Arc<[Cell]> {
        match graph.node_value(&Scope::Base, &nid(node)) {
            Some(Err(ValueError::Cycle { cells })) => Arc::clone(cells),
            other => panic!("{node}: ожидался цикл, а там {other:?}"),
        }
    }

    let mut session = fluxboard_core::Session::new();
    session
        .apply(add_node("k", json!({"value": 1}), json!({})))
        .unwrap();
    let count = 3_000;
    for i in 0..count {
        let formula = format!("@n{} + @k", (i + count - 1) % count);
        session
            .apply(add_node(
                &format!("n{i}"),
                json!({}),
                json!({"value": formula}),
            ))
            .unwrap();
    }
    let mut graph = Graph::new(session.document());
    let shared = cycle_of(&graph, "n0");
    assert_eq!(shared.len(), count);
    assert!(Arc::ptr_eq(&shared, &cycle_of(&graph, "n1500")));

    // Правка формулы в стороне от цикла перестраивает порядок пересчёта, но
    // цикл остаётся тем же объектом и его ячейки не вычисляются.
    let applied = session
        .apply(add_node("z", json!({}), json!({"value": "@k * 2"})))
        .unwrap();
    let update = graph.update(session.document(), &applied.changes);
    assert!(update.structure_rebuilt);
    assert_eq!(update.recomputed, vec![(Scope::Base, Cell::of("z"))]);
    assert!(Arc::ptr_eq(&shared, &cycle_of(&graph, "n0")));
    assert!(Arc::ptr_eq(&shared, &cycle_of(&graph, "n2999")));

    // Свойство, которое читают все ячейки цикла: каждая вычисляется заново,
    // ошибка у каждой прежняя, изменились только `k` и `z`.
    let applied = session.apply(set_prop("k", "value", json!(5))).unwrap();
    let update = graph.update(session.document(), &applied.changes);
    assert_eq!(update.recomputed.len(), count + 1);
    let changed: Vec<&Cell> = update.changed.iter().map(|c| &c.cell).collect();
    assert_eq!(changed, vec![&Cell::of("k"), &Cell::of("z")]);
    assert!(Arc::ptr_eq(&shared, &cycle_of(&graph, "n7")));

    // Правка формулы внутри цикла, не меняющая его состав.
    let applied = session
        .apply(set_formula("n5", "value", "@n4 * @k"))
        .unwrap();
    let update = graph.update(session.document(), &applied.changes);
    assert_eq!(update.recomputed, vec![(Scope::Base, Cell::of("n5"))]);
    assert!(update.changed.is_empty());
    assert!(Arc::ptr_eq(&shared, &cycle_of(&graph, "n5")));

    // Цикл разорван: все его ячейки получают числа.
    let applied = session.apply(set_formula("n0", "value", "@k")).unwrap();
    let update = graph.update(session.document(), &applied.changes);
    assert_eq!(update.changed.len(), count);
    assert_eq!(graph.cycle(&Cell::of("n1")), None);
    assert_eq!(graph.node_value(&Scope::Base, &nid("n0")), Some(&Ok(5.0)));
    // n4 = 25, n5 = n4 * k = 125, дальше по +5 на узел.
    assert_eq!(
        graph.node_value(&Scope::Base, &nid("n2999")),
        Some(&Ok(15_095.0))
    );
    assert_eq!(graph.errors(&Scope::Base), vec![]);
}

#[test]
fn errors_serialize_for_the_ui() {
    let mut m = Model::new();
    m.apply(add_node("a", json!({}), json!({"value": "@a"})));
    m.apply(add_node(
        "b",
        json!({}),
        json!({"value": "@a + @c", "p": "2 *"}),
    ));
    let json_of = |m: &Model, node: &str, port: &str| {
        serde_json::to_value(m.base(node, port).unwrap().unwrap_err()).unwrap()
    };
    let upstream = json_of(&m, "b", "value");
    assert_eq!(upstream["code"], "upstream");
    assert_eq!(upstream["cell"], json!({"node": "a", "port": "value"}));
    assert_eq!(upstream["cause"]["code"], "cycle");
    assert_eq!(
        upstream["cause"]["cells"],
        json!([{"node": "a", "port": "value"}])
    );
    assert!(upstream["message"].as_str().unwrap().contains("@a.value"));
    let parse = json_of(&m, "b", "p");
    assert_eq!(parse["code"], "parse");
    assert_eq!(parse["pos"], 3);

    assert_eq!(serde_json::to_value(Scope::Base).unwrap(), json!(null));
    assert_eq!(serde_json::to_value(scenario("s1")).unwrap(), json!("s1"));
    let update = m.apply(add_node("c", json!({"value": 1}), json!({})));
    let text = serde_json::to_string(&update).unwrap();
    assert!(text.contains("\"changed\""));
}

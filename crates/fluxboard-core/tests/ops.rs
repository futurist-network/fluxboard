//! Поведение отдельных операций: обратимость, отказы, атомарность пакета.

use fluxboard_core::{Change, Document, EdgeId, NodeId, Op, OpError, ScenarioId, Session};
use serde_json::{Value, json};

fn op(value: Value) -> Op {
    serde_json::from_value(value).expect("операция должна разбираться")
}

fn apply(s: &mut Session, value: Value) -> Result<fluxboard_core::Applied, OpError> {
    s.apply(op(value))
}

fn add_node(s: &mut Session, id: &str) {
    apply(s, json!({"op": "add_node", "id": id, "type": "note", "position": {"x": 0, "y": 0}, "size": {"w": 10, "h": 10}})).unwrap();
}

fn add_edge(s: &mut Session, from: &str, to: &str) -> Result<fluxboard_core::Applied, OpError> {
    apply(s, json!({"op": "add_edge", "from": {"node": from, "port": "out"}, "to": {"node": to, "port": "in"}}))
}

fn n(id: &str) -> NodeId {
    NodeId::from(id)
}

/// Применяет операцию, затем отменяет и повторяет её, проверяя точность.
fn check_reversible(s: &mut Session, value: Value) {
    let before = s.document().clone();
    let applied = apply(s, value).unwrap();
    assert!(!applied.changes.is_empty(), "операция должна что-то менять");
    let after = s.document().clone();
    s.document().validate().unwrap();
    s.undo().unwrap().unwrap();
    assert_eq!(s.document(), &before, "отмена возвращает прежний документ");
    s.redo().unwrap().unwrap();
    assert_eq!(s.document(), &after, "повтор воспроизводит результат");
}

#[test]
fn ids_are_generated_and_reported() {
    let mut s = Session::new();
    let applied = apply(&mut s, json!({"op": "add_node", "type": "note", "position": {"x": 1, "y": 2}, "size": {"w": 3, "h": 4}})).unwrap();
    assert_eq!(applied.changes, vec![Change::NodeAdded(n("n1"))]);
    assert_eq!(applied.inverse, Op::RemoveNode { id: n("n1") });
    assert!(matches!(&applied.op, Op::AddNode { id: Some(id), .. } if id == &n("n1")));

    // Занятый идентификатор пропускается.
    add_node(&mut s, "n2");
    let applied = apply(&mut s, json!({"op": "add_node", "type": "note", "position": {"x": 0, "y": 0}, "size": {"w": 1, "h": 1}})).unwrap();
    assert_eq!(applied.changes, vec![Change::NodeAdded(n("n3"))]);

    // После отмены и нового добавления старый id не переиспользуется.
    s.undo().unwrap();
    let applied = apply(&mut s, json!({"op": "add_node", "type": "note", "position": {"x": 0, "y": 0}, "size": {"w": 1, "h": 1}})).unwrap();
    assert_eq!(applied.changes, vec![Change::NodeAdded(n("n4"))]);

    assert_eq!(add_edge(&mut s, "n1", "n2").unwrap().changes, vec![Change::EdgeAdded(EdgeId::from("e1"))]);
    let g = apply(&mut s, json!({"op": "group", "ids": ["n1"], "title": "g"})).unwrap();
    assert_eq!(g.inverse, op(json!({"op": "ungroup", "id": "g1"})));
    let sc = apply(&mut s, json!({"op": "add_scenario", "name": "s"})).unwrap();
    assert_eq!(sc.inverse, op(json!({"op": "remove_scenario", "id": "s1"})));
}

#[test]
fn redo_recreates_the_same_generated_id() {
    let mut s = Session::new();
    apply(&mut s, json!({"op": "add_node", "type": "note", "position": {"x": 0, "y": 0}, "size": {"w": 1, "h": 1}})).unwrap();
    apply(&mut s, json!({"op": "set_prop", "id": "n1", "key": "text", "value": "привет"})).unwrap();
    let after = s.document().clone();
    s.undo().unwrap();
    s.undo().unwrap();
    assert_eq!(s.document(), &Document::new());
    s.redo().unwrap();
    s.redo().unwrap();
    assert_eq!(s.document(), &after);
    assert!(s.redo().unwrap().is_none());
}

#[test]
fn every_simple_op_is_reversible() {
    let mut s = Session::new();
    add_node(&mut s, "a");
    add_node(&mut s, "b");
    check_reversible(&mut s, json!({"op": "move_node", "id": "a", "position": {"x": 5.5, "y": -3}}));
    check_reversible(&mut s, json!({"op": "resize_node", "id": "a", "size": {"w": 50, "h": 0}}));
    check_reversible(&mut s, json!({"op": "set_prop", "id": "a", "key": "k", "value": {"x": [1, 2]}}));
    check_reversible(&mut s, json!({"op": "set_prop", "id": "a", "key": "k", "value": "новое"}));
    check_reversible(&mut s, json!({"op": "set_prop", "id": "a", "key": "k", "value": null}));
    check_reversible(&mut s, json!({"op": "set_formula", "id": "a", "port": "out", "expr": "1 + 1"}));
    check_reversible(&mut s, json!({"op": "set_formula", "id": "a", "port": "out", "expr": "2 + 2"}));
    check_reversible(&mut s, json!({"op": "set_formula", "id": "a", "port": "out"}));
    check_reversible(&mut s, json!({"op": "set_layer", "id": "a", "layer": "финансы"}));
    check_reversible(&mut s, json!({"op": "set_layer", "id": "a", "layer": null}));
    check_reversible(&mut s, json!({"op": "set_parent", "id": "a", "parent": "b"}));
    check_reversible(&mut s, json!({"op": "set_parent", "id": "a", "parent": null}));
    check_reversible(&mut s, json!({"op": "add_edge", "id": "e", "from": {"node": "a", "port": "o"}, "to": {"node": "b", "port": "i"}}));
    check_reversible(&mut s, json!({"op": "remove_edge", "id": "e"}));
    check_reversible(&mut s, json!({"op": "group", "id": "g", "ids": ["b", "a", "a"], "title": "Группа"}));
    check_reversible(&mut s, json!({"op": "ungroup", "id": "g"}));
    check_reversible(&mut s, json!({"op": "add_scenario", "id": "s", "name": "Сценарий"}));
    check_reversible(&mut s, json!({"op": "set_override", "scenario": "s", "id": "a", "key": "k", "value": 1}));
    check_reversible(&mut s, json!({"op": "set_override", "scenario": "s", "id": "a", "key": "k", "value": 2}));
    check_reversible(&mut s, json!({"op": "clear_override", "scenario": "s", "id": "a", "key": "k"}));
    check_reversible(&mut s, json!({"op": "set_override", "scenario": "s", "id": "b", "key": "k", "value": 3}));
    check_reversible(&mut s, json!({"op": "remove_scenario", "id": "s"}));
    check_reversible(&mut s, json!({"op": "remove_node", "id": "a"}));
}

#[test]
fn set_prop_distinguishes_absent_key_from_old_value() {
    let mut s = Session::new();
    add_node(&mut s, "a");

    // Ключа не было: обратная операция его удаляет.
    let applied = apply(&mut s, json!({"op": "set_prop", "id": "a", "key": "k", "value": 1})).unwrap();
    assert_eq!(applied.inverse, Op::SetProp { id: n("a"), key: "k".into(), value: None });
    // Ключ был: обратная возвращает старое значение.
    let applied = apply(&mut s, json!({"op": "set_prop", "id": "a", "key": "k", "value": 2})).unwrap();
    assert_eq!(applied.inverse, Op::SetProp { id: n("a"), key: "k".into(), value: Some(json!(1)) });
    // null и отсутствие value одинаково удаляют ключ.
    let applied = apply(&mut s, json!({"op": "set_prop", "id": "a", "key": "k"})).unwrap();
    assert_eq!(applied.inverse, Op::SetProp { id: n("a"), key: "k".into(), value: Some(json!(2)) });
    assert!(!s.document().node(&n("a")).unwrap().props.contains_key("k"));
    // Явный Some(null) из кода нормализуется так же.
    apply(&mut s, json!({"op": "set_prop", "id": "a", "key": "k", "value": 7})).unwrap();
    s.apply(Op::SetProp { id: n("a"), key: "k".into(), value: Some(Value::Null) }).unwrap();
    assert!(s.document().node(&n("a")).unwrap().props.is_empty());
    // null в add_node не сохраняется.
    apply(&mut s, json!({"op": "add_node", "id": "b", "type": "note", "position": {"x": 0, "y": 0}, "size": {"w": 1, "h": 1}, "props": {"x": null, "y": 1}})).unwrap();
    assert_eq!(s.document().node(&n("b")).unwrap().props.len(), 1);
    s.document().validate().unwrap();
}

#[test]
fn no_op_changes_are_not_recorded() {
    let mut s = Session::new();
    add_node(&mut s, "a");
    apply(&mut s, json!({"op": "add_scenario", "id": "s", "name": "s"})).unwrap();
    s.undo().unwrap();
    assert_eq!((s.undo_len(), s.redo_len()), (1, 1));
    let before = s.document().clone();
    for value in [
        json!({"op": "move_node", "id": "a", "position": {"x": 0, "y": 0}}),
        json!({"op": "resize_node", "id": "a", "size": {"w": 10, "h": 10}}),
        json!({"op": "set_prop", "id": "a", "key": "missing", "value": null}),
        json!({"op": "set_formula", "id": "a", "port": "missing", "expr": null}),
        json!({"op": "set_layer", "id": "a", "layer": null}),
        json!({"op": "set_parent", "id": "a", "parent": null}),
        json!({"op": "batch", "ops": []}),
        json!({"op": "batch", "ops": [{"op": "set_layer", "id": "a"}]}),
    ] {
        let applied = apply(&mut s, value).unwrap();
        assert!(applied.changes.is_empty());
    }
    assert_eq!(s.document(), &before);
    // Пустые изменения не трогают ни отмену, ни повтор.
    assert_eq!((s.undo_len(), s.redo_len()), (1, 1));
}

#[test]
fn new_apply_clears_redo() {
    let mut s = Session::new();
    add_node(&mut s, "a");
    add_node(&mut s, "b");
    s.undo().unwrap();
    assert!(s.can_redo());
    add_node(&mut s, "c");
    assert!(!s.can_redo());
    assert!(s.redo().unwrap().is_none());
    // Отклонённая операция повтор не очищает.
    s.undo().unwrap();
    assert!(apply(&mut s, json!({"op": "remove_node", "id": "ghost"})).is_err());
    assert!(s.can_redo());
    assert!(s.can_undo());
}

#[test]
fn edge_rejections() {
    let mut s = Session::new();
    for id in ["a", "b", "c"] {
        add_node(&mut s, id);
    }
    add_edge(&mut s, "a", "b").unwrap();
    add_edge(&mut s, "b", "c").unwrap();
    let before = s.document().clone();

    assert_eq!(add_edge(&mut s, "a", "ghost"), Err(OpError::NodeNotFound { id: n("ghost") }));
    assert_eq!(add_edge(&mut s, "ghost", "a"), Err(OpError::NodeNotFound { id: n("ghost") }));
    assert_eq!(add_edge(&mut s, "a", "b"), Err(OpError::DuplicateEdge { existing: EdgeId::from("e1") }));
    // Петля, короткий и длинный цикл.
    assert_eq!(add_edge(&mut s, "a", "a"), Err(OpError::EdgeCycle { from: n("a"), to: n("a") }));
    assert_eq!(add_edge(&mut s, "b", "a"), Err(OpError::EdgeCycle { from: n("b"), to: n("a") }));
    assert_eq!(add_edge(&mut s, "c", "a"), Err(OpError::EdgeCycle { from: n("c"), to: n("a") }));
    // Занятый id и пустой порт.
    assert_eq!(
        apply(&mut s, json!({"op": "add_edge", "id": "e1", "from": {"node": "a", "port": "x"}, "to": {"node": "c", "port": "y"}})),
        Err(OpError::EdgeExists { id: EdgeId::from("e1") })
    );
    assert_eq!(
        apply(&mut s, json!({"op": "add_edge", "from": {"node": "a", "port": ""}, "to": {"node": "c", "port": "y"}})),
        Err(OpError::EmptyField { field: "port" })
    );
    assert_eq!(apply(&mut s, json!({"op": "remove_edge", "id": "nope"})), Err(OpError::EdgeNotFound { id: EdgeId::from("nope") }));
    assert_eq!(s.document(), &before);

    // Та же пара узлов через другие порты — не дубликат; a → c цикла не создаёт.
    apply(&mut s, json!({"op": "add_edge", "from": {"node": "a", "port": "out2"}, "to": {"node": "b", "port": "in"}})).unwrap();
    add_edge(&mut s, "a", "c").unwrap();
    // После удаления b → c обратное направление становится допустимым.
    apply(&mut s, json!({"op": "remove_edge", "id": "e2"})).unwrap();
    add_edge(&mut s, "c", "b").unwrap();
    s.document().validate().unwrap();
}

#[test]
fn parent_rejections() {
    let mut s = Session::new();
    for id in ["a", "b", "c"] {
        add_node(&mut s, id);
    }
    apply(&mut s, json!({"op": "set_parent", "id": "b", "parent": "a"})).unwrap();
    apply(&mut s, json!({"op": "set_parent", "id": "c", "parent": "b"})).unwrap();
    let before = s.document().clone();

    assert_eq!(
        apply(&mut s, json!({"op": "set_parent", "id": "a", "parent": "a"})),
        Err(OpError::ParentCycle { id: n("a"), parent: n("a") })
    );
    assert_eq!(
        apply(&mut s, json!({"op": "set_parent", "id": "a", "parent": "b"})),
        Err(OpError::ParentCycle { id: n("a"), parent: n("b") })
    );
    assert_eq!(
        apply(&mut s, json!({"op": "set_parent", "id": "a", "parent": "c"})),
        Err(OpError::ParentCycle { id: n("a"), parent: n("c") })
    );
    assert_eq!(apply(&mut s, json!({"op": "set_parent", "id": "a", "parent": "ghost"})), Err(OpError::NodeNotFound { id: n("ghost") }));
    assert_eq!(apply(&mut s, json!({"op": "set_parent", "id": "ghost", "parent": "a"})), Err(OpError::NodeNotFound { id: n("ghost") }));
    assert_eq!(
        apply(&mut s, json!({"op": "add_node", "id": "d", "type": "note", "position": {"x": 0, "y": 0}, "size": {"w": 1, "h": 1}, "parent": "ghost"})),
        Err(OpError::NodeNotFound { id: n("ghost") })
    );
    assert_eq!(s.document(), &before);

    // Перенос внутри дерева без цикла разрешён.
    apply(&mut s, json!({"op": "set_parent", "id": "c", "parent": "a"})).unwrap();
    assert_eq!(s.document().children(&n("a")), vec![n("b"), n("c")]);
}

#[test]
fn remove_node_with_children_is_rejected() {
    let mut s = Session::new();
    add_node(&mut s, "board");
    apply(&mut s, json!({"op": "add_node", "id": "child", "type": "note", "position": {"x": 0, "y": 0}, "size": {"w": 1, "h": 1}, "parent": "board"})).unwrap();
    let before = s.document().clone();
    let err = apply(&mut s, json!({"op": "remove_node", "id": "board"})).unwrap_err();
    assert_eq!(err, OpError::HasChildren { id: n("board"), children: vec![n("child")] });
    assert!(err.to_string().contains("child"));
    assert_eq!(s.document(), &before);

    // Рекомендуемый путь: открепить потомков и удалить в одном пакете.
    check_reversible(&mut s, json!({"op": "batch", "ops": [
        {"op": "set_parent", "id": "child", "parent": null},
        {"op": "remove_node", "id": "board"}
    ]}));
    assert!(s.document().node(&n("board")).is_none());
    assert_eq!(s.document().node(&n("child")).unwrap().parent, None);
}

#[test]
fn remove_node_restores_edges_groups_overrides() {
    let mut s = Session::new();
    apply(&mut s, json!({"op": "batch", "ops": [
        {"op": "add_node", "id": "board", "type": "canvas", "position": {"x": 0, "y": 0}, "size": {"w": 9, "h": 9}},
        {"op": "add_node", "id": "a", "type": "param", "position": {"x": 0, "y": 0}, "size": {"w": 1, "h": 1}},
        {"op": "add_node", "id": "mid", "type": "calc", "position": {"x": 7, "y": 8}, "size": {"w": 3, "h": 4},
         "props": {"k": 1, "obj": {"deep": [1, 2]}}, "formulas": {"out": "a * 2"}, "layer": "финансы", "parent": "board"},
        {"op": "add_node", "id": "z", "type": "chart", "position": {"x": 0, "y": 0}, "size": {"w": 1, "h": 1}},
        {"op": "add_edge", "id": "in1", "from": {"node": "a", "port": "out"}, "to": {"node": "mid", "port": "in"}},
        {"op": "add_edge", "id": "out1", "from": {"node": "mid", "port": "out"}, "to": {"node": "z", "port": "in"}},
        {"op": "add_edge", "id": "out2", "from": {"node": "mid", "port": "out"}, "to": {"node": "z", "port": "in2"}},
        {"op": "add_edge", "id": "other", "from": {"node": "a", "port": "out"}, "to": {"node": "z", "port": "in3"}},
        {"op": "group", "id": "g1", "ids": ["a", "mid"], "title": "первая"},
        {"op": "group", "id": "g2", "ids": ["mid"], "title": "вторая"},
        {"op": "group", "id": "g3", "ids": ["z"], "title": "третья"},
        {"op": "add_scenario", "id": "s1", "name": "один"},
        {"op": "add_scenario", "id": "s2", "name": "два"},
        {"op": "set_override", "scenario": "s1", "id": "mid", "key": "k", "value": 2},
        {"op": "set_override", "scenario": "s1", "id": "mid", "key": "extra", "value": [1]},
        {"op": "set_override", "scenario": "s1", "id": "a", "key": "k", "value": 3},
        {"op": "set_override", "scenario": "s2", "id": "mid", "key": "k", "value": 4}
    ]})).unwrap();
    let before = s.document().clone();

    let applied = apply(&mut s, json!({"op": "remove_node", "id": "mid"})).unwrap();
    let doc = s.document();
    doc.validate().unwrap();
    assert!(doc.node(&n("mid")).is_none());
    assert_eq!(doc.edges().keys().map(|e| e.as_str()).collect::<Vec<_>>(), vec!["other"]);
    assert_eq!(doc.groups()["g1"].members.len(), 1);
    assert!(doc.groups()["g2"].members.is_empty(), "опустевшая группа остаётся");
    assert_eq!(doc.groups()["g3"].members.len(), 1);
    assert!(!doc.scenarios()["s1"].overrides.contains_key("mid"));
    assert!(doc.scenarios()["s1"].overrides.contains_key("a"));
    assert!(doc.scenarios()["s2"].overrides.is_empty());
    for expected in [
        Change::NodeRemoved(n("mid")),
        Change::EdgeRemoved("in1".into()),
        Change::EdgeRemoved("out1".into()),
        Change::EdgeRemoved("out2".into()),
        Change::GroupChanged("g1".into()),
        Change::GroupChanged("g2".into()),
        Change::ScenarioChanged("s1".into()),
        Change::ScenarioChanged("s2".into()),
    ] {
        assert!(applied.changes.contains(&expected), "нет изменения {expected:?}");
    }
    assert_eq!(applied.changes.len(), 8);
    assert!(matches!(applied.inverse, Op::RestoreNode { .. }));

    // Обратная операция переживает JSON и восстанавливает всё в точности.
    let inverse: Op = serde_json::from_str(&serde_json::to_string(&applied.inverse).unwrap()).unwrap();
    let mut via_json = Session::from_document(s.document().clone()).unwrap();
    via_json.apply(inverse).unwrap();
    assert_eq!(via_json.document(), &before);

    let after = s.document().clone();
    s.undo().unwrap().unwrap();
    assert_eq!(s.document(), &before);
    s.redo().unwrap().unwrap();
    assert_eq!(s.document(), &after);
    s.undo().unwrap().unwrap();
    assert_eq!(s.document(), &before);
}

#[test]
fn restore_node_is_validated_and_atomic() {
    let mut s = Session::new();
    for id in ["a", "b"] {
        add_node(&mut s, id);
    }
    add_edge(&mut s, "a", "b").unwrap();
    apply(&mut s, json!({"op": "group", "id": "g", "ids": [], "title": "g"})).unwrap();
    let before = s.document().clone();
    let node = json!({"id": "m", "type": "note", "position": {"x": 0, "y": 0}, "size": {"w": 1, "h": 1}});
    let edge = |id: &str, from: &str, to: &str| json!({"id": id, "from": {"node": from, "port": "o"}, "to": {"node": to, "port": "i"}});

    // Цикл b → m → a при существующей a → b: вторая связь отклоняется, первая откатывается.
    let err = apply(&mut s, json!({"op": "restore_node", "node": node, "edges": [edge("x", "b", "m"), edge("y", "m", "a")]})).unwrap_err();
    assert_eq!(err, OpError::EdgeCycle { from: n("m"), to: n("a") });
    assert_eq!(s.document(), &before);

    let err = apply(&mut s, json!({"op": "restore_node", "node": node, "edges": [edge("x", "a", "b")]})).unwrap_err();
    assert_eq!(err, OpError::EdgeNotIncident { edge: "x".into(), node: n("m") });
    let err = apply(&mut s, json!({"op": "restore_node", "node": node, "edges": [edge("x", "a", "m"), edge("x", "m", "b")]})).unwrap_err();
    assert_eq!(err, OpError::EdgeExists { id: "x".into() });
    let err = apply(&mut s, json!({"op": "restore_node", "node": node, "groups": ["ghost"]})).unwrap_err();
    assert_eq!(err, OpError::GroupNotFound { id: "ghost".into() });
    let err = apply(&mut s, json!({"op": "restore_node", "node": node, "overrides": {"ghost": {"k": 1}}})).unwrap_err();
    assert_eq!(err, OpError::ScenarioNotFound { id: "ghost".into() });
    let err = apply(&mut s, json!({"op": "restore_node", "node": {"id": "a", "type": "note", "position": {"x": 0, "y": 0}, "size": {"w": 1, "h": 1}}})).unwrap_err();
    assert_eq!(err, OpError::NodeExists { id: n("a") });
    assert_eq!(s.document(), &before);

    check_reversible(&mut s, json!({"op": "restore_node", "node": node, "edges": [edge("x", "a", "m"), edge("y", "m", "b")], "groups": ["g", "g"]}));
}

#[test]
fn batch_is_all_or_nothing() {
    let mut s = Session::new();
    add_node(&mut s, "a");
    apply(&mut s, json!({"op": "set_prop", "id": "a", "key": "k", "value": 1})).unwrap();
    let before = s.document().clone();
    let history = (s.undo_len(), s.redo_len());

    // Последняя операция пакета недопустима: всё предыдущее откатывается.
    let err = apply(&mut s, json!({"op": "batch", "ops": [
        {"op": "add_node", "id": "b", "type": "note", "position": {"x": 0, "y": 0}, "size": {"w": 1, "h": 1}},
        {"op": "add_edge", "from": {"node": "a", "port": "o"}, "to": {"node": "b", "port": "i"}},
        {"op": "set_prop", "id": "a", "key": "k", "value": 2},
        {"op": "set_prop", "id": "a", "key": "new", "value": true},
        {"op": "group", "ids": ["a", "b"], "title": "g"},
        {"op": "add_scenario", "id": "s", "name": "s"},
        {"op": "set_override", "scenario": "s", "id": "b", "key": "k", "value": 5},
        {"op": "remove_node", "id": "a"},
        {"op": "batch", "ops": [{"op": "move_node", "id": "b", "position": {"x": 9, "y": 9}}]},
        {"op": "add_edge", "from": {"node": "b", "port": "o"}, "to": {"node": "ghost", "port": "i"}}
    ]})).unwrap_err();
    assert_eq!(err, OpError::Batch { index: 9, source: Box::new(OpError::NodeNotFound { id: n("ghost") }) });
    assert!(err.to_string().contains("№10"));
    assert_eq!(s.document(), &before, "документ не изменился");
    assert_eq!((s.undo_len(), s.redo_len()), history, "история не изменилась");

    // Ошибка во вложенном пакете сообщает полный путь.
    let err = apply(&mut s, json!({"op": "batch", "ops": [
        {"op": "set_layer", "id": "a", "layer": "x"},
        {"op": "batch", "ops": [{"op": "set_layer", "id": "a", "layer": "y"}, {"op": "ungroup", "id": "ghost"}]}
    ]})).unwrap_err();
    assert_eq!(err, OpError::Batch {
        index: 1,
        source: Box::new(OpError::Batch { index: 1, source: Box::new(OpError::GroupNotFound { id: "ghost".into() }) }),
    });
    assert_eq!(s.document(), &before);
}

#[test]
fn batch_is_one_undo_step_with_reversed_inverse() {
    let mut s = Session::new();
    let before = s.document().clone();
    let applied = apply(&mut s, json!({"op": "batch", "ops": [
        {"op": "add_node", "type": "note", "position": {"x": 0, "y": 0}, "size": {"w": 1, "h": 1}},
        {"op": "add_node", "type": "note", "position": {"x": 0, "y": 0}, "size": {"w": 1, "h": 1}},
        {"op": "add_edge", "from": {"node": "n1", "port": "o"}, "to": {"node": "n2", "port": "i"}}
    ]})).unwrap();
    assert_eq!(
        applied.inverse,
        op(json!({"op": "batch", "ops": [
            {"op": "remove_edge", "id": "e1"},
            {"op": "remove_node", "id": "n2"},
            {"op": "remove_node", "id": "n1"}
        ]}))
    );
    assert_eq!(applied.changes.len(), 3);
    assert_eq!(s.undo_len(), 1);
    let after = s.document().clone();
    s.undo().unwrap();
    assert_eq!(s.document(), &before);
    assert!(s.undo().unwrap().is_none());
    s.redo().unwrap();
    assert_eq!(s.document(), &after);
}

#[test]
fn scenario_overrides_fall_back_to_base() {
    let mut s = Session::new();
    add_node(&mut s, "a");
    apply(&mut s, json!({"op": "set_prop", "id": "a", "key": "value", "value": 5})).unwrap();
    apply(&mut s, json!({"op": "set_prop", "id": "a", "key": "unit", "value": "шт"})).unwrap();
    apply(&mut s, json!({"op": "add_scenario", "id": "s", "name": "S"})).unwrap();
    let (a, sc) = (n("a"), ScenarioId::from("s"));

    // Без переопределения сценарий видит базу.
    assert_eq!(s.document().effective_prop(Some(&sc), &a, "value"), Some(&json!(5)));

    let set = apply(&mut s, json!({"op": "set_override", "scenario": "s", "id": "a", "key": "value", "value": 10})).unwrap();
    assert_eq!(set.inverse, op(json!({"op": "clear_override", "scenario": "s", "id": "a", "key": "value"})));
    assert_eq!(set.changes, vec![Change::ScenarioChanged(sc.clone())]);
    let doc = s.document();
    assert_eq!(doc.effective_prop(None, &a, "value"), Some(&json!(5)));
    assert_eq!(doc.effective_prop(Some(&sc), &a, "value"), Some(&json!(10)));
    assert_eq!(doc.effective_prop(Some(&sc), &a, "unit"), Some(&json!("шт")));
    assert_eq!(doc.effective_prop(Some(&sc), &a, "missing"), None);
    assert_eq!(doc.effective_prop(Some(&"ghost".into()), &a, "value"), Some(&json!(5)));
    assert_eq!(doc.effective_prop(Some(&sc), &n("ghost"), "value"), None);

    // Изменение базы не трогает переопределение, но видно остальным.
    apply(&mut s, json!({"op": "set_prop", "id": "a", "key": "value", "value": 6})).unwrap();
    assert_eq!(s.document().effective_prop(None, &a, "value"), Some(&json!(6)));
    assert_eq!(s.document().effective_prop(Some(&sc), &a, "value"), Some(&json!(10)));

    // Сценарий может задать свойство, которого нет в базе.
    apply(&mut s, json!({"op": "set_override", "scenario": "s", "id": "a", "key": "only", "value": true})).unwrap();
    assert_eq!(s.document().effective_prop(None, &a, "only"), None);
    assert_eq!(s.document().effective_prop(Some(&sc), &a, "only"), Some(&json!(true)));

    // Повторная установка возвращает старое переопределение, а не снимает его.
    let again = apply(&mut s, json!({"op": "set_override", "scenario": "s", "id": "a", "key": "value", "value": 11})).unwrap();
    assert_eq!(again.inverse, op(json!({"op": "set_override", "scenario": "s", "id": "a", "key": "value", "value": 10})));
    let clear = apply(&mut s, json!({"op": "clear_override", "scenario": "s", "id": "a", "key": "value"})).unwrap();
    assert_eq!(clear.inverse, op(json!({"op": "set_override", "scenario": "s", "id": "a", "key": "value", "value": 11})));
    assert_eq!(s.document().effective_prop(Some(&sc), &a, "value"), Some(&json!(6)));
    // set_override с null — то же, что clear_override.
    apply(&mut s, json!({"op": "set_override", "scenario": "s", "id": "a", "key": "only", "value": null})).unwrap();
    assert!(s.document().scenario(&sc).unwrap().overrides.is_empty());

    // Отказы.
    assert_eq!(
        apply(&mut s, json!({"op": "set_override", "scenario": "ghost", "id": "a", "key": "k", "value": 1})),
        Err(OpError::ScenarioNotFound { id: "ghost".into() })
    );
    assert_eq!(
        apply(&mut s, json!({"op": "set_override", "scenario": "s", "id": "ghost", "key": "k", "value": 1})),
        Err(OpError::NodeNotFound { id: n("ghost") })
    );
    assert_eq!(apply(&mut s, json!({"op": "add_scenario", "name": "S"})), Err(OpError::ScenarioNameTaken { name: "S".into() }));
    assert_eq!(apply(&mut s, json!({"op": "add_scenario", "id": "s", "name": "T"})), Err(OpError::ScenarioExists { id: sc.clone() }));
}

#[test]
fn remove_scenario_restores_its_overrides() {
    let mut s = Session::new();
    add_node(&mut s, "a");
    add_node(&mut s, "b");
    apply(&mut s, json!({"op": "add_scenario", "id": "s", "name": "S"})).unwrap();
    apply(&mut s, json!({"op": "set_override", "scenario": "s", "id": "a", "key": "x", "value": 1})).unwrap();
    apply(&mut s, json!({"op": "set_override", "scenario": "s", "id": "b", "key": "y", "value": {"z": 2}})).unwrap();
    let before = s.document().clone();
    let applied = apply(&mut s, json!({"op": "remove_scenario", "id": "s"})).unwrap();
    assert_eq!(
        applied.inverse,
        op(json!({"op": "add_scenario", "id": "s", "name": "S", "overrides": {"a": {"x": 1}, "b": {"y": {"z": 2}}}}))
    );
    assert!(s.document().scenarios().is_empty());
    s.undo().unwrap();
    assert_eq!(s.document(), &before);
}

#[test]
fn bad_input_is_rejected_without_panic() {
    let mut s = Session::new();
    add_node(&mut s, "a");
    let before = s.document().clone();
    let node = |extra: Value| {
        let mut base = json!({"op": "add_node", "type": "note", "position": {"x": 0, "y": 0}, "size": {"w": 1, "h": 1}});
        base.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        base
    };
    let cases = [
        (node(json!({"id": "a"})), OpError::NodeExists { id: n("a") }),
        (node(json!({"id": ""})), OpError::EmptyField { field: "id" }),
        (node(json!({"type": ""})), OpError::EmptyField { field: "type" }),
        (node(json!({"size": {"w": -1, "h": 1}})), OpError::InvalidNumber { field: "size" }),
        (node(json!({"props": {"": 1}})), OpError::EmptyField { field: "key" }),
        (node(json!({"formulas": {"": "1"}})), OpError::EmptyField { field: "port" }),
        (json!({"op": "remove_node", "id": "ghost"}), OpError::NodeNotFound { id: n("ghost") }),
        (json!({"op": "move_node", "id": "ghost", "position": {"x": 0, "y": 0}}), OpError::NodeNotFound { id: n("ghost") }),
        (json!({"op": "resize_node", "id": "a", "size": {"w": 1, "h": -0.5}}), OpError::InvalidNumber { field: "size" }),
        (json!({"op": "set_prop", "id": "ghost", "key": "k", "value": 1}), OpError::NodeNotFound { id: n("ghost") }),
        (json!({"op": "set_prop", "id": "a", "key": "", "value": 1}), OpError::EmptyField { field: "key" }),
        (json!({"op": "set_formula", "id": "a", "port": "", "expr": "1"}), OpError::EmptyField { field: "port" }),
        (json!({"op": "set_layer", "id": "ghost", "layer": "x"}), OpError::NodeNotFound { id: n("ghost") }),
        (json!({"op": "group", "ids": ["a", "ghost"], "title": "g"}), OpError::NodeNotFound { id: n("ghost") }),
        (json!({"op": "ungroup", "id": "ghost"}), OpError::GroupNotFound { id: "ghost".into() }),
        (json!({"op": "add_scenario", "name": ""}), OpError::EmptyField { field: "name" }),
        (json!({"op": "add_scenario", "name": "x", "overrides": {"ghost": {"k": 1}}}), OpError::NodeNotFound { id: n("ghost") }),
        (json!({"op": "remove_scenario", "id": "ghost"}), OpError::ScenarioNotFound { id: "ghost".into() }),
        (json!({"op": "clear_override", "scenario": "ghost", "id": "a", "key": "k"}), OpError::ScenarioNotFound { id: "ghost".into() }),
    ];
    for (value, expected) in cases {
        let err = apply(&mut s, value.clone()).unwrap_err();
        assert_eq!(err, expected, "операция {value}");
        assert!(!err.to_string().is_empty());
        assert_eq!(s.document(), &before, "операция {value} изменила документ");
    }
    // NaN и бесконечность в JSON не выразить — проверяем из кода.
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let position = fluxboard_core::Position { x: bad, y: 0.0 };
        let size = fluxboard_core::Size { w: 1.0, h: bad };
        assert_eq!(s.apply(Op::MoveNode { id: n("a"), position }), Err(OpError::InvalidNumber { field: "position" }));
        assert_eq!(s.apply(Op::ResizeNode { id: n("a"), size }), Err(OpError::InvalidNumber { field: "size" }));
    }
    assert_eq!(s.document(), &before);
    assert_eq!(s.undo_len(), 1);
}

#[test]
fn op_json_shape_is_strict_and_stable() {
    // Форма, которую будет выдавать ИИ по JSON-схеме.
    let parsed = op(json!({"op": "add_node", "type": "param", "position": {"x": 1, "y": 2}, "size": {"w": 3, "h": 4}}));
    assert!(matches!(&parsed, Op::AddNode { id: None, kind, props, .. } if kind == "param" && props.is_empty()));
    assert_eq!(parsed.name(), "add_node");
    assert_eq!(
        serde_json::to_value(&parsed).unwrap(),
        json!({"op": "add_node", "type": "param", "position": {"x": 1.0, "y": 2.0}, "size": {"w": 3.0, "h": 4.0}, "props": {}})
    );
    assert_eq!(
        serde_json::to_value(Op::SetProp { id: n("a"), key: "k".into(), value: None }).unwrap(),
        json!({"op": "set_prop", "id": "a", "key": "k", "value": null})
    );

    // Опечатка в имени поля — ошибка разбора, а не молчаливое удаление значения.
    assert!(serde_json::from_value::<Op>(json!({"op": "set_prop", "id": "a", "key": "k", "valeu": 1})).is_err());
    assert!(serde_json::from_value::<Op>(json!({"op": "explode"})).is_err());
    assert!(serde_json::from_value::<Op>(json!({"op": "move_node", "id": "a"})).is_err());
    assert!(serde_json::from_value::<Op>(json!({"op": "move_node", "id": "a", "position": {"x": 1, "y": 2, "z": 3}})).is_err());

    // Ошибка и результат применения тоже уходят в интерфейс как JSON.
    let mut s = Session::new();
    let applied = apply(&mut s, json!({"op": "add_node", "type": "note", "position": {"x": 0, "y": 0}, "size": {"w": 1, "h": 1}})).unwrap();
    assert_eq!(serde_json::to_value(&applied.changes).unwrap(), json!([{"kind": "node_added", "id": "n1"}]));
    assert_eq!(serde_json::to_value(&applied).unwrap()["inverse"], json!({"op": "remove_node", "id": "n1"}));
    let err = apply(&mut s, json!({"op": "batch", "ops": [{"op": "remove_node", "id": "x"}]})).unwrap_err();
    assert_eq!(
        serde_json::to_value(&err).unwrap(),
        json!({"code": "batch", "index": 0, "source": {"code": "node_not_found", "id": "x"}})
    );
}

/// Сквозной пример: модель аренды пауэрбанков.
/// 5 станций × 4 аренды в день × 20 MDL × 30 дней и сценарий «10 станций».
#[test]
fn power_bank_rental_model() {
    let mut s = Session::new();
    let param = |id: &str, title: &str, value: i64, y: i64| {
        json!({"op": "add_node", "id": id, "type": "param",
               "position": {"x": 0, "y": y}, "size": {"w": 220, "h": 80},
               "props": {"name": id, "title": title, "value": value}, "layer": "финансы"})
    };
    // Так приходит ответ ИИ: один пакет.
    let answer = json!({"op": "batch", "ops": [
        param("stations", "Станций", 5, 0),
        param("rentals_per_day", "Аренд в день на станцию", 4, 100),
        param("price", "Цена аренды, MDL", 20, 200),
        param("days", "Дней в месяце", 30, 300),
        {"op": "set_prop", "id": "price", "key": "currency", "value": "MDL"},
        {"op": "add_node", "id": "revenue", "type": "metric",
         "position": {"x": 400, "y": 150}, "size": {"w": 260, "h": 120},
         "props": {"title": "Выручка в месяц", "currency": "MDL"}, "layer": "финансы"},
        {"op": "set_formula", "id": "revenue", "port": "value", "expr": "stations * rentals_per_day * price * days"},
        {"op": "add_edge", "from": {"node": "stations", "port": "value"}, "to": {"node": "revenue", "port": "stations"}},
        {"op": "add_edge", "from": {"node": "rentals_per_day", "port": "value"}, "to": {"node": "revenue", "port": "rentals_per_day"}},
        {"op": "add_edge", "from": {"node": "price", "port": "value"}, "to": {"node": "revenue", "port": "price"}},
        {"op": "add_edge", "from": {"node": "days", "port": "value"}, "to": {"node": "revenue", "port": "days"}},
        {"op": "group", "ids": ["stations", "rentals_per_day", "price", "days", "revenue"], "title": "Аренда пауэрбанков"},
        {"op": "add_scenario", "id": "x10", "name": "10 станций"},
        {"op": "set_override", "scenario": "x10", "id": "stations", "key": "value", "value": 10}
    ]});
    apply(&mut s, answer).unwrap();
    let doc = s.document();
    doc.validate().unwrap();

    assert_eq!(doc.nodes().len(), 5);
    assert_eq!(doc.edges().len(), 4);
    assert_eq!(doc.node(&n("revenue")).unwrap().formulas["value"], "stations * rentals_per_day * price * days");
    assert_eq!(doc.scenarios()["x10"].name, "10 станций");

    let x10 = ScenarioId::from("x10");
    let value = |scenario: Option<&ScenarioId>, id: &str| {
        doc.effective_prop(scenario, &n(id), "value").and_then(Value::as_i64).unwrap()
    };
    // База: 5 станций.
    assert_eq!(value(None, "stations"), 5);
    assert_eq!(value(None, "rentals_per_day"), 4);
    assert_eq!(value(None, "price"), 20);
    assert_eq!(value(None, "days"), 30);
    // Сценарий: переопределены только станции, остальное берётся из базы.
    assert_eq!(value(Some(&x10), "stations"), 10);
    assert_eq!(value(Some(&x10), "rentals_per_day"), 4);
    assert_eq!(value(Some(&x10), "price"), 20);
    assert_eq!(value(Some(&x10), "days"), 30);
    assert_eq!(doc.effective_prop(Some(&x10), &n("price"), "currency"), Some(&json!("MDL")));

    // Вычисление формул — другой модуль; здесь лишь сверяем входы на разницу сценариев.
    let revenue = |scenario: Option<&ScenarioId>| {
        ["stations", "rentals_per_day", "price", "days"].iter().map(|id| value(scenario, id)).product::<i64>()
    };
    assert_eq!(revenue(None), 12_000);
    assert_eq!(revenue(Some(&x10)), 24_000);

    // Модель переживает сохранение, а весь ответ ИИ отменяется одним шагом.
    let saved = doc.to_json();
    assert_eq!(Document::from_json(&saved).unwrap().to_json(), saved);
    s.undo().unwrap().unwrap();
    assert_eq!(s.document(), &Document::new());
}

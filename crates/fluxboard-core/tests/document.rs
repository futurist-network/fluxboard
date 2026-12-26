//! «Документ сохраняется и читается без потерь».

use fluxboard_core::{Document, DocumentError, NodeId, Op, ScenarioId, Session};
use serde_json::json;

fn op(value: serde_json::Value) -> Op {
    serde_json::from_value(value).expect("операция должна разбираться")
}

/// Документ, в котором заполнено каждое поле модели.
fn full_document() -> Document {
    let mut s = Session::new();
    let ops = json!({"op": "batch", "ops": [
        {"op": "add_node", "id": "board", "type": "canvas",
         "position": {"x": -120.5, "y": 0.1}, "size": {"w": 800, "h": 600.25},
         "props": {"title": "Проект «Пауэрбанки»"}, "layer": "финансы"},
        {"op": "add_node", "id": "a", "type": "param",
         "position": {"x": 1e-7, "y": 123456789.125}, "size": {"w": 200, "h": 80},
         "props": {"name": "stations", "value": 5, "unit": "шт",
                   "meta": {"z": [1, 2.5, "три", true, null], "a": {"b": {"c": 0.1}}}},
         "parent": "board", "layer": "финансы"},
        {"op": "add_node", "id": "b", "type": "chart",
         "position": {"x": 300, "y": 40}, "size": {"w": 0, "h": 0},
         "formulas": {"out": "a.value * 2", "total": "sum(a.value)"},
         "parent": "board"},
        {"op": "add_node", "type": "note", "position": {"x": 0, "y": 0}, "size": {"w": 1, "h": 1}},
        {"op": "add_edge", "id": "link", "from": {"node": "a", "port": "value"}, "to": {"node": "b", "port": "in"}},
        {"op": "add_edge", "from": {"node": "a", "port": "value"}, "to": {"node": "b", "port": "in2"}},
        {"op": "group", "id": "space", "ids": ["a", "b"], "title": "Модель"},
        {"op": "group", "ids": [], "title": "Пустое пространство"},
        {"op": "add_scenario", "id": "x10", "name": "10 станций"},
        {"op": "set_override", "scenario": "x10", "id": "a", "key": "value", "value": 10},
        {"op": "set_override", "scenario": "x10", "id": "a", "key": "meta", "value": {"k": [1, {"y": 1, "x": 2}]}},
        {"op": "add_scenario", "name": "пустой"}
    ]});
    s.apply(op(ops)).expect("пакет должен примениться");
    s.into_document()
}

#[test]
fn round_trip_is_lossless_and_byte_identical() {
    let doc = full_document();
    doc.validate().unwrap();

    let saved = doc.to_json();
    let loaded = Document::from_json(&saved).unwrap();
    assert_eq!(loaded, doc, "после чтения документ тот же");
    assert_eq!(loaded.to_json(), saved, "повторное сохранение побайтно совпадает");

    // Каждое поле действительно дошло до файла и обратно.
    let a = loaded.node(&NodeId::from("a")).unwrap();
    assert_eq!(a.kind, "param");
    assert_eq!(a.position.x, 1e-7);
    assert_eq!(a.position.y, 123456789.125);
    assert_eq!(a.size.w, 200.0);
    assert_eq!(a.props["meta"], json!({"z": [1, 2.5, "три", true, null], "a": {"b": {"c": 0.1}}}));
    assert_eq!(a.layer.as_deref(), Some("финансы"));
    assert_eq!(a.parent, Some(NodeId::from("board")));
    let b = loaded.node(&NodeId::from("b")).unwrap();
    assert_eq!(b.formulas["out"], "a.value * 2");
    assert_eq!(b.layer, None);
    assert_eq!(loaded.edges().len(), 2);
    assert_eq!(loaded.edges()["link"].to.port, "in");
    assert_eq!(loaded.groups()["space"].members.len(), 2);
    assert_eq!(loaded.groups()["space"].title, "Модель");
    assert_eq!(loaded.scenarios()["x10"].name, "10 станций");
    assert_eq!(loaded.scenarios()["x10"].overrides[&NodeId::from("a")]["value"], json!(10));
    assert_eq!(loaded.children(&NodeId::from("board")).len(), 2);
}

#[test]
fn serialization_does_not_depend_on_insertion_order() {
    let mut first = Session::new();
    let mut second = Session::new();
    let n = json!({"op": "add_node", "id": "n", "type": "note", "position": {"x": 0, "y": 0}, "size": {"w": 1, "h": 1}});
    first.apply(op(n.clone())).unwrap();
    second.apply(op(n)).unwrap();
    for (key, value) in [("b", json!({"y": 1, "x": 2})), ("a", json!(1)), ("c", json!([{"q": 1, "p": 2}]))] {
        first.apply(op(json!({"op": "set_prop", "id": "n", "key": key, "value": value}))).unwrap();
    }
    for (key, value) in [("c", json!([{"p": 2, "q": 1}])), ("a", json!(1)), ("b", json!({"x": 2, "y": 1}))] {
        second.apply(op(json!({"op": "set_prop", "id": "n", "key": key, "value": value}))).unwrap();
    }
    assert_eq!(first.document(), second.document());
    assert_eq!(first.document().to_json(), second.document().to_json());
}

#[test]
fn empty_document_round_trips() {
    let doc = Document::new();
    assert!(doc.is_empty());
    let saved = doc.to_json();
    assert_eq!(Document::from_json(&saved).unwrap(), doc);
    assert_eq!(Document::from_json(r#"{"version":1}"#).unwrap(), doc);
}

#[test]
fn awkward_floats_survive_round_trip() {
    let mut s = Session::new();
    s.apply(op(json!({"op": "add_node", "id": "n", "type": "note", "position": {"x": 0, "y": 0}, "size": {"w": 1, "h": 1}}))).unwrap();
    let values = [0.1 + 0.2, 1.0 / 3.0, -0.0, 5e-324, 1.7976931348623157e308, 2.2250738585072014e-308, 123456.789e-30, 9007199254740993.0];
    for (i, x) in values.into_iter().enumerate() {
        s.apply(Op::MoveNode { id: "n".into(), position: fluxboard_core::Position { x, y: -x } }).unwrap();
        s.apply(op(json!({"op": "set_prop", "id": "n", "key": format!("k{i}"), "value": x}))).unwrap();
        let saved = s.document().to_json();
        let loaded = Document::from_json(&saved).unwrap();
        assert_eq!(loaded.node(&"n".into()).unwrap().position.x.to_bits(), x.to_bits());
        assert_eq!(loaded.to_json(), saved);
    }
}

#[test]
fn from_json_rejects_broken_documents() {
    let node = |id: &str, extra: &str| {
        format!(r#""{id}": {{"id": "{id}", "type": "note", "position": {{"x": 0, "y": 0}}, "size": {{"w": 1, "h": 1}}{extra}}}"#)
    };
    let invariant = |text: String| match Document::from_json(&text) {
        Err(DocumentError::Invariant(what)) => what,
        other => panic!("ожидалась ошибка инварианта, получено {other:?}"),
    };

    // Не JSON, неизвестное поле, чужая версия.
    assert!(matches!(Document::from_json("{"), Err(DocumentError::Json(_))));
    assert!(matches!(Document::from_json(r#"{"version":1,"oops":1}"#), Err(DocumentError::Json(_))));
    assert!(matches!(
        Document::from_json(r#"{"version":2}"#),
        Err(DocumentError::UnsupportedVersion { found: 2, supported: 1 })
    ));

    // Ключ не совпадает с id.
    invariant(format!(r#"{{"version":1,"nodes":{{"zzz": {}}}}}"#, node("a", "").split_once(": ").unwrap().1));
    // Несуществующий родитель и цикл родителей.
    invariant(format!(r#"{{"version":1,"nodes":{{{}}}}}"#, node("a", r#","parent":"ghost""#)));
    invariant(format!(
        r#"{{"version":1,"nodes":{{{},{}}}}}"#,
        node("a", r#","parent":"b""#),
        node("b", r#","parent":"a""#)
    ));
    // null в свойствах.
    invariant(format!(r#"{{"version":1,"nodes":{{{}}}}}"#, node("a", r#","props":{"k":null}"#)));
    // Связь в никуда, дубликат и цикл.
    let two = format!("{},{}", node("a", ""), node("b", ""));
    invariant(format!(
        r#"{{"version":1,"nodes":{{{two}}},"edges":{{"e":{{"id":"e","from":{{"node":"a","port":"o"}},"to":{{"node":"ghost","port":"i"}}}}}}}}"#
    ));
    invariant(format!(
        r#"{{"version":1,"nodes":{{{two}}},"edges":{{
            "e1":{{"id":"e1","from":{{"node":"a","port":"o"}},"to":{{"node":"b","port":"i"}}}},
            "e2":{{"id":"e2","from":{{"node":"a","port":"o"}},"to":{{"node":"b","port":"i"}}}}}}}}"#
    ));
    invariant(format!(
        r#"{{"version":1,"nodes":{{{two}}},"edges":{{
            "e1":{{"id":"e1","from":{{"node":"a","port":"o"}},"to":{{"node":"b","port":"i"}}}},
            "e2":{{"id":"e2","from":{{"node":"b","port":"o"}},"to":{{"node":"a","port":"i"}}}}}}}}"#
    ));
    // Группа и сценарий со ссылками на несуществующий узел.
    invariant(r#"{"version":1,"groups":{"g":{"id":"g","title":"t","members":["ghost"]}}}"#.to_string());
    invariant(r#"{"version":1,"scenarios":{"s":{"id":"s","name":"n","overrides":{"ghost":{"k":1}}}}}"#.to_string());

    // Повреждённый документ не принимает и сессия.
    let broken: Document = serde_json::from_str(r#"{"version":1,"groups":{"g":{"id":"g","title":"t","members":["ghost"]}}}"#).unwrap();
    assert!(Session::from_document(broken).is_err());
}

#[test]
fn effective_props_merges_base_and_overrides() {
    let doc = full_document();
    let a = NodeId::from("a");
    let x10 = ScenarioId::from("x10");
    let base = doc.effective_props(None, &a).unwrap();
    assert_eq!(base["value"], &json!(5));
    let over = doc.effective_props(Some(&x10), &a).unwrap();
    assert_eq!(over["value"], &json!(10));
    assert_eq!(over["unit"], &json!("шт"));
    assert_eq!(over.len(), base.len());
    assert!(doc.effective_props(Some(&x10), &NodeId::from("ghost")).is_none());
}

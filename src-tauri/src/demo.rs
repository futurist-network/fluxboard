//! Демо-доска «Аренда пауэрбанков»: на одном полотне все основные виды блоков —
//! источники, расчёт со сценариями, схема, план, анализ, карта и макет экрана.
//! Её открывает кнопка на пустом полотне; `examples/demo.rs` пишет её в файл из терминала.

#![allow(clippy::too_many_arguments, clippy::type_complexity)]

use serde_json::{Value, json};

/// Название демо-проекта.
pub const TITLE: &str = "Демо: аренда пауэрбанков";

const CARD_W: i32 = 280;
const GAP: i32 = 20;
const PAD: i32 = 24;
const HEAD: i32 = 64;
const STAGE_GAP: i32 = 60;

/// Собирает операции: этап за этапом, карточки внутри этапа — кладкой в колонки.
struct Board {
    ops: Vec<Value>,
}

struct Card {
    id: &'static str,
    kind: &'static str,
    /// Сколько колонок занимает.
    span: i32,
    h: i32,
    props: Value,
    formula: Option<&'static str>,
}

fn card(id: &'static str, kind: &'static str, span: i32, h: i32, props: Value) -> Card {
    Card { id, kind, span, h, props, formula: None }
}

fn formula(id: &'static str, title: &str, unit: &str, expr: &'static str) -> Card {
    Card { id, kind: "formula", span: 1, h: 120, props: json!({"title": title, "unit": unit}), formula: Some(expr) }
}

fn param(id: &'static str, title: &str, value: f64, unit: &str) -> Card {
    card(id, "param", 1, 96, json!({"title": title, "value": value, "unit": unit}))
}

impl Board {
    fn node(&mut self, id: &str, kind: &str, parent: Option<&str>, at: (i32, i32), size: (i32, i32), props: Value, layer: Option<&str>) {
        let mut op = json!({"op": "add_node", "id": id, "type": kind,
            "position": {"x": at.0, "y": at.1}, "size": {"w": size.0, "h": size.1}, "props": props});
        if let Some(parent) = parent {
            op["parent"] = json!(parent);
        }
        if let Some(layer) = layer {
            op["layer"] = json!(layer);
        }
        self.ops.push(op);
    }

    fn edge(&mut self, from: &str, to: &str) {
        self.ops.push(json!({"op": "add_edge",
            "from": {"node": from, "port": "value"}, "to": {"node": to, "port": "in"}}));
    }

    /// Этап с карточками в `columns` колонок; возвращает его размер.
    fn stage(&mut self, id: &str, title: &str, at: (i32, i32), columns: i32, layer: &str, cards: Vec<Card>) -> (i32, i32) {
        let mut heights = vec![HEAD; columns as usize];
        let mut placed = Vec::new();
        for c in cards {
            let span = c.span.clamp(1, columns) as usize;
            let (start, y) = (0..=columns as usize - span)
                .map(|s| (s, *heights[s..s + span].iter().max().unwrap_or(&HEAD)))
                .min_by_key(|&(_, y)| y)
                .unwrap_or((0, HEAD));
            for height in &mut heights[start..start + span] {
                *height = y + c.h + GAP;
            }
            let w = span as i32 * CARD_W + (span as i32 - 1) * GAP;
            placed.push((c, PAD + start as i32 * (CARD_W + GAP), y, w));
        }
        let size = (
            PAD * 2 + columns * CARD_W + (columns - 1) * GAP,
            heights.iter().max().unwrap_or(&HEAD) - GAP + PAD,
        );
        self.node(id, "stage", None, at, size, json!({"title": title}), None);
        for (c, x, y, w) in placed {
            self.node(c.id, c.kind, Some(id), (x, y), (w, c.h), c.props, Some(layer));
            if let Some(expr) = c.formula {
                let last = self.ops.len() - 1;
                self.ops[last]["formulas"] = json!({"value": expr});
            }
        }
        size
    }
}

/// Операция (пакет), которая собирает демо-доску на пустом полотне.
pub fn board() -> Value {
    let mut b = Board { ops: Vec::new() };

    // ---------- 1. рынок и источники ----------
    let (w1, h1) = b.stage("market", "1. Рынок и источники", (0, 0), 3, "рынок", vec![
        card("m_note", "note", 1, 150, json!({"title": "Идея", "text": "Станции с пауэрбанками в кафе, ТЦ и на вокзалах: взял в одном месте — вернул в другом. Доход — почасовая аренда."})),
        card("m_link1", "link", 1, 150, json!({"title": "Обзор рынка шеринга пауэрбанков", "url": "https://example.com/powerbank-sharing-market", "text": "Рост сегмента, средний чек и окупаемость станции по странам."})),
        card("m_warn", "callout", 1, 150, json!({"title": "Риск", "text": "Невозврат и поломки: закладываем 3–5 % парка в месяц на замену.", "tone": "warn"})),
        card("m_table", "table", 2, 250, json!({"title": "Конкуренты", "columns": ["Сервис", "Цена за час", "Станций", "Возврат в другой точке"],
            "rows": [["ChargeGo", "15 MDL", "40", "да"], ["PowerBox", "20 MDL", "25", "нет"], ["Мы (план)", "20 MDL", "5 → 30", "да"]]})),
        card("m_quote", "callout", 1, 130, json!({"title": "Владелец кафе", "text": "Гости сидят дольше, когда телефон заряжается.", "tone": "quote"})),
        card("m_bar", "chart", 2, 270, json!({"title": "Аренд в день по типам точек", "chart": "bar", "unit": "шт.",
            "labels": ["Кафе", "ТЦ", "Вокзал", "Университет", "Парк"], "values": [4, 7, 9, 5, 2]})),
        card("m_link2", "link", 1, 130, json!({"title": "Поставщик станций", "url": "https://example.com/stations", "text": "Станция на 8 слотов, доставка 3 недели."})),
        card("m_ok", "callout", 1, 120, json!({"title": "Вывод", "text": "Начинаем с вокзала и двух ТЦ — там спрос выше всего.", "tone": "success"})),
    ]);

    // ---------- 2. финансовая модель ----------
    let x2 = w1 + STAGE_GAP;
    let (w2, h2) = b.stage("finance", "3. Финансовая модель", (x2, 0), 4, "финансы", vec![
        param("stations", "Станций", 5.0, "шт."),
        param("rentals", "Аренд на станцию в день", 4.0, ""),
        param("price", "Цена аренды", 20.0, "MDL"),
        param("days", "Дней в месяце", 30.0, ""),
        param("station_cost", "Расходы на станцию", 900.0, "MDL/мес"),
        param("fixed_cost", "Постоянные расходы", 3000.0, "MDL/мес"),
        formula("rentals_total", "Аренд в месяц", "", "@stations * @rentals * @days"),
        formula("revenue", "Выручка", "MDL/мес", "@rentals_total * @price"),
        formula("costs", "Расходы", "MDL/мес", "@stations * @station_cost + @fixed_cost"),
        formula("profit", "Прибыль", "MDL/мес", "@revenue - @costs"),
        formula("margin", "Маржа", "%", "round(@profit / @revenue * 100, 1)"),
        formula("per_station", "Прибыль на станцию", "MDL/мес", "round(@profit / @stations)"),
        card("f_metric1", "metric", 1, 166, json!({"title": "Окупаемость станции", "value": "7", "unit": "мес", "delta": "−2", "text": "после переноса на вокзал"})),
        card("f_metric2", "metric", 1, 166, json!({"title": "Загрузка парка", "value": "62", "unit": "%", "delta": "+8 %", "progress": 62})),
        card("f_line", "chart", 2, 314, json!({"title": "Выручка по месяцам", "chart": "line", "unit": "тыс. MDL",
            "labels": ["янв", "фев", "мар", "апр", "май", "июн"], "values": [8, 10, 12, 15, 19, 24]})),
        card("f_pie", "chart", 2, 306, json!({"title": "Структура расходов", "chart": "pie",
            "labels": ["Аренда мест", "Замена пауэрбанков", "Связь и софт", "Обслуживание"], "values": [40, 25, 15, 20]})),
        card("f_hint", "callout", 2, 110, json!({"title": "Сценарии", "text": "Переключите сценарий в шапке: «10 станций», «Цена 25 MDL» или «Слабый спрос» — формулы пересчитаются и покажут разницу с базой.", "tone": "info"})),
    ]);

    // ---------- архитектура ----------
    b.node("arch", "stage", None, (x2, h2 + STAGE_GAP), (w2, 480), json!({"title": "4. Как устроен сервис"}), None);
    let blocks: [(&str, &str, &str, &str, &str, (i32, i32), (i32, i32)); 9] = [
        ("a_user", "Клиент", "сканирует QR на станции", "user", "pill", (24, 190), (230, 76)),
        ("a_app", "Приложение", "iOS и Android", "mobile", "box", (310, 100), (230, 76)),
        ("a_web", "Сайт", "оплата без установки", "web", "box", (310, 280), (230, 76)),
        ("a_api", "API", "точка входа", "api", "box", (596, 190), (230, 76)),
        ("a_pay", "Оплата", "банк-эквайер", "none", "cloud", (596, 320), (240, 130)),
        ("a_core", "Сервис аренды", "тарифы, залог, возврат", "service", "box", (882, 100), (230, 76)),
        ("a_db", "PostgreSQL", "аренды и клиенты", "postgresql", "cylinder", (882, 210), (230, 104)),
        ("a_queue", "Kafka", "события станций", "kafka", "box", (882, 350), (230, 76)),
        ("a_station", "Станция", "8 слотов, связь 4G", "none", "hexagon", (596, 76), (240, 76)),
    ];
    for (id, title, text, icon, shape, at, size) in blocks {
        let mut props = json!({"title": title, "text": text, "icon": icon});
        if shape != "box" {
            props["shape"] = json!(shape);
        }
        b.node(id, "block", Some("arch"), at, size, props, Some("техника"));
    }
    for (from, to) in [
        ("a_user", "a_app"), ("a_user", "a_web"), ("a_app", "a_api"), ("a_web", "a_api"),
        ("a_api", "a_core"), ("a_api", "a_pay"), ("a_core", "a_db"), ("a_station", "a_core"), ("a_core", "a_queue"),
    ] {
        b.edge(from, to);
    }

    // ---------- план запуска ----------
    b.stage("plan", "2. План запуска", (0, h1 + STAGE_GAP), 3, "план", vec![
        card("p_road", "roadmap", 2, 244, json!({"title": "Дорожная карта", "scale": ["Янв", "Фев", "Мар", "Апр", "Май"],
            "items": [{"title": "Договоры с точками", "from": 0, "to": 2}, {"title": "Закупка станций", "from": 1, "to": 3},
                      {"title": "Приложение", "from": 1, "to": 4}, {"title": "Запуск", "from": 4, "to": 5}]})),
        card("p_check", "checklist", 1, 240, json!({"title": "До запуска", "items": [
            {"text": "Зарегистрировать компанию", "done": true}, {"text": "Подключить эквайринг", "done": true},
            {"text": "Договор с вокзалом", "done": false}, {"text": "Страховка парка", "done": false}]})),
        card("p_t1", "task", 1, 140, json!({"title": "Заказать 5 станций", "text": "Сверить сертификаты и гарантию.", "status": "doing", "assignee": "Анна", "due": "15.02", "priority": "высокий"})),
        card("p_t2", "task", 1, 140, json!({"title": "Тест оплаты по QR", "status": "todo", "assignee": "Игорь", "due": "01.03"})),
        card("p_t3", "task", 1, 140, json!({"title": "Логотип и наклейки", "status": "done", "assignee": "Мария"})),
        card("p_s1", "sticker", 1, 200, json!({"text": "Первый час бесплатно в день открытия?", "color": "yellow", "author": "Анна"})),
        card("p_s2", "sticker", 1, 200, json!({"text": "Партнёрство с такси у вокзала", "color": "blue"})),
        card("p_s3", "sticker", 1, 200, json!({"text": "Проверить зимнюю ёмкость батарей", "color": "pink"})),
    ]);

    // ---------- 5. анализ ----------
    let x3 = x2 + w2 + STAGE_GAP;
    let (_, h5) = b.stage("analysis", "5. Анализ", (x3, 0), 4, "анализ", vec![
        card("an_swot", "matrix", 2, 380, json!({"title": "SWOT", "cells": [
            {"title": "Сильные стороны", "items": ["возврат в любой точке", "оплата без приложения"]},
            {"title": "Слабые стороны", "items": ["мало станций на старте", "зависимость от поставщика"]},
            {"title": "Возможности", "items": ["фестивали и выставки", "реклама на станциях"]},
            {"title": "Угрозы", "items": ["демпинг конкурентов", "вандализм"]}]})),
        card("an_pyr", "pyramid", 2, 330, json!({"title": "Воронка клиента", "levels": [
            {"title": "Увидели станцию", "text": "1000 человек в день"}, {"title": "Отсканировали QR", "text": "60"},
            {"title": "Взяли пауэрбанк", "text": "25"}, {"title": "Вернулись ещё раз", "text": "9"}]})),
        card("an_persona", "persona", 1, 240, json!({"title": "Дана, 24 года", "role": "Студентка, много в дороге",
            "text": "Телефон садится к вечеру, свой пауэрбанк забывает дома.", "traits": ["платит картой", "не ставит лишних приложений", "ценит скорость"]})),
        card("an_comment", "comment", 1, 96, json!({"author": "Игорь", "text": "Для Даны критична оплата без установки — держим сайт в приоритете."})),
        card("an_mind", "mindmap", 2, 230, json!({"title": "Где брать клиентов", "branches": [
            {"title": "Точки", "items": ["вокзал", "ТЦ", "кафе"]}, {"title": "Онлайн", "items": ["карты", "соцсети"]},
            {"title": "Партнёры", "items": ["такси", "фестивали"]}, {"title": "Акции", "items": ["первый час", "промокоды"]}]})),
        card("an_matrix", "matrix", 2, 400, json!({"title": "Приоритеты", "axisX": "Срочность", "axisY": "Важность", "cells": [
            {"title": "Важно, не срочно", "items": ["своё приложение"]}, {"title": "Важно и срочно", "items": ["договор с вокзалом", "эквайринг"]},
            {"title": "Не важно, не срочно", "items": ["мерч"]}, {"title": "Срочно, не важно", "items": ["визитки"]}]})),
    ]);

    // ---------- 6. точки и продукт ----------
    b.stage("product", "6. Точки и продукт", (x3, h5 + STAGE_GAP), 4, "продукт", vec![
        card("pr_map", "map", 2, 420, json!({"title": "Первые точки в Кишинёве", "route": true, "points": [
            {"title": "Ж/д вокзал", "text": "станция №1", "lat": 47.0131, "lon": 28.8589},
            {"title": "ТЦ в центре", "text": "станция №2", "lat": 47.0245, "lon": 28.8323},
            {"title": "Университет", "text": "станция №3", "lat": 47.0227, "lon": 28.8195}]})),
        card("pr_phone", "device", 1, 590, json!({"title": "Экран аренды", "device": "phone", "screen": [
            {"kind": "header", "text": "Пауэрбанк рядом"}, {"kind": "image", "text": ""}, {"kind": "title", "text": "Станция «Вокзал»"},
            {"kind": "text", "text": "Свободно 6 из 8 · 20 MDL в час"}, {"kind": "button", "text": "Взять пауэрбанк"}]})),
        card("pr_doc", "doc", 2, 220, json!({"title": "Правила аренды", "html":
            "<h2>Коротко</h2><ul><li>Первые 5 минут бесплатно.</li><li>Час — 20 MDL, сутки — не больше 100 MDL.</li><li>Вернуть можно на любой станции.</li></ul><p>Через 3 суток пауэрбанк считается <b>купленным</b>, залог не возвращается.</p>"})),
        card("pr_code", "code", 2, 170, json!({"title": "tariff.ts", "lang": "ts",
            "code": "export const price = (hours: number) =>\n  Math.min(Math.ceil(hours) * 20, 100); // MDL, не больше суточного потолка"})),
        card("pr_label", "label", 1, 78, json!({"title": "Цель: 30 станций к осени", "size": "m"})),
    ]);

    // ---------- сценарии ----------
    for (id, name, node, value) in [("x10", "10 станций", "stations", 10), ("price25", "Цена 25 MDL", "price", 25), ("slow", "Слабый спрос", "rentals", 2)] {
        b.ops.push(json!({"op": "add_scenario", "id": id, "name": name}));
        b.ops.push(json!({"op": "set_override", "scenario": id, "id": node, "key": "value", "value": value}));
    }

    json!({"op": "batch", "ops": b.ops})
}

#[cfg(test)]
mod tests {
    #[test]
    fn demo_board_applies_to_an_empty_document() {
        let op: fluxboard_core::Op = serde_json::from_value(super::board()).expect("операции демо разбираются");
        let mut session = fluxboard_core::Session::new();
        session.apply(op).expect("демо применяется к пустому полотну");
        let doc = session.document();
        assert!(doc.nodes().len() > 50 && doc.edges().len() == 9 && doc.scenarios().len() == 3);
    }
}

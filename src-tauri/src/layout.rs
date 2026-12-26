//! Раскладка полотна: карточки внутри этапа — кладкой в несколько колонок, сами этапы —
//! плотным «облаком» с разумными пропорциями, а не одной длинной лентой.

use std::collections::BTreeMap;

use fluxboard_core::Document;
use serde_json::{Value, json};

pub const CARD_W: f64 = 280.0;
pub const GAP: f64 = 20.0;
pub const PAD: f64 = 24.0;
pub const HEAD: f64 = 64.0;
pub const STAGE_GAP: f64 = 60.0;
/// Сколько колонок схемы помещается в один ряд, прежде чем она переносится.
pub const FLOW_ROW: usize = 4;
pub const FLOW_BAND_GAP: f64 = 56.0;
/// Желаемое отношение ширины картины к высоте — примерно как у экрана.
const ASPECT: f64 = 1.6;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// Число колонок этапа по числу «единиц»: обычная карточка — одна, широкая — две.
pub fn columns_for(units: usize) -> usize {
    match units {
        0..=4 => 2,
        5..=8 => 3,
        _ => 4,
    }
}

/// Сколько колонок занимает карточка такой ширины.
pub fn span_of(w: f64, columns: usize) -> usize {
    (((w + GAP) / (CARD_W + GAP)).ceil() as usize).clamp(1, columns)
}

/// Кладка: каждая карточка встаёт в самую низкую колонку (широкая — в самую низкую пару).
/// Возвращает места карточек внутри этапа и размер этапа.
pub fn masonry(sizes: &[(f64, f64)], columns: usize, floor: f64) -> (Vec<(f64, f64)>, (f64, f64)) {
    let columns = columns.max(1);
    let mut heights = vec![floor; columns];
    let mut places = Vec::with_capacity(sizes.len());
    for &(w, h) in sizes {
        let span = span_of(w, columns);
        let (start, y) = (0..=columns - span)
            .map(|s| (s, heights[s..s + span].iter().copied().fold(floor, f64::max)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .unwrap_or((0, floor));
        places.push((PAD + start as f64 * (CARD_W + GAP), y));
        for height in &mut heights[start..start + span] {
            *height = y + h + GAP;
        }
    }
    let bottom = heights.iter().copied().fold(floor + GAP, f64::max);
    let width = PAD * 2.0 + columns as f64 * CARD_W + (columns - 1) as f64 * GAP;
    (places, (width, bottom - GAP + PAD))
}

/// Плотная укладка прямоугольников: каждый встаёт как можно выше и левее, не шире целевой ширины.
/// `obstacles` — то, что уже лежит и двигаться не будет. Начало координат — у вызывающего.
pub fn pack(items: &[(f64, f64)], obstacles: &[Rect], gap: f64) -> Vec<(f64, f64)> {
    let area: f64 = items.iter().map(|(w, h)| (w + gap) * (h + gap)).sum::<f64>()
        + obstacles.iter().map(|r| (r.w + gap) * (r.h + gap)).sum::<f64>();
    let widest = items.iter().map(|i| i.0).fold(0.0, f64::max);
    let limit = (area * ASPECT).sqrt().max(widest);
    let mut placed: Vec<Rect> = obstacles.to_vec();
    let mut out = Vec::with_capacity(items.len());
    for &(w, h) in items {
        let mut xs: Vec<f64> = vec![0.0];
        xs.extend(placed.iter().map(|r| r.x + r.w + gap).filter(|x| *x >= 0.0 && x + w <= limit));
        let mut best: Option<(f64, f64)> = None;
        for x in xs {
            // Опускаем прямоугольник, пока он на что-то налезает.
            let mut y: f64 = 0.0;
            while let Some(hit) = placed
                .iter()
                .find(|r| x < r.x + r.w + gap && r.x < x + w + gap && y < r.y + r.h + gap && r.y < y + h + gap)
            {
                y = hit.y + hit.h + gap;
            }
            if best.is_none_or(|(bx, by)| y < by - 0.5 || ((y - by).abs() <= 0.5 && x < bx)) {
                best = Some((x, y));
            }
        }
        let (x, y) = best.unwrap_or((0.0, 0.0));
        placed.push(Rect { x, y, w, h });
        out.push((x, y));
    }
    out
}

fn moved(id: &str, x: f64, y: f64) -> Value {
    json!({"op": "move_node", "id": id, "position": {"x": x.round(), "y": y.round()}})
}

/// Размеры карточек, как они на самом деле нарисованы: узел → (ширина, высота).
/// Карточка с длинным текстом выше, чем записано в документе, — без этих размеров
/// раскладка ставила бы соседей внахлёст.
pub type Measured = BTreeMap<String, (f64, f64)>;

/// Операции, приводящие полотно в порядок: ничего не создаётся и не удаляется,
/// карточки только переставляются, а этапы подгоняются под содержимое.
pub fn tidy(doc: &Document, measured: &Measured) -> Vec<Value> {
    let nodes = doc.nodes();
    let mut ops: Vec<Value> = Vec::new();
    // Настоящий размер карточки; этапы считаются заново, для них замер не нужен.
    let size_of = |n: &fluxboard_core::Node| -> (f64, f64) {
        match measured.get(n.id.as_str()) {
            Some(&(w, h)) if n.kind != "stage" && w > 0.0 && h > 0.0 && w.is_finite() && h.is_finite() => (w, h),
            _ => (n.size.w, n.size.h),
        }
    };
    // Запоминаем выросшую высоту: по ней же считают место новые ответы ИИ.
    for node in nodes.values().filter(|n| n.kind != "stage") {
        let (_, h) = size_of(node);
        if h > node.size.h + 2.0 {
            ops.push(json!({"op": "resize_node", "id": node.id.as_str(), "size": {"w": node.size.w, "h": h.ceil()}}));
        }
    }
    let mut children: BTreeMap<&str, Vec<&fluxboard_core::Node>> = BTreeMap::new();
    for node in nodes.values() {
        if let Some(parent) = &node.parent {
            children.entry(parent.as_str()).or_default().push(node);
        }
    }
    // Новые размеры этапов: по ним потом укладываются сами этапы.
    let mut stage_size: BTreeMap<&str, (f64, f64)> = BTreeMap::new();

    for stage in nodes.values().filter(|n| n.kind == "stage") {
        let Some(kids) = children.get(stage.id.as_str()) else { continue };
        // Этап с вложенными этапами оставляем как есть: его собирали руками.
        if kids.iter().any(|k| k.kind == "stage") {
            continue;
        }
        let mut kids = kids.clone();
        let blocks = kids.iter().filter(|k| k.kind == "block").count();
        let linked = doc.edges().values().any(|e| {
            kids.iter().any(|k| k.id == e.from.node) && kids.iter().any(|k| k.id == e.to.node)
        });
        let (places, size): (Vec<(f64, f64)>, (f64, f64)) = if linked && blocks * 2 >= kids.len() {
            // Схема: колонки остаются колонками, но длинный ряд переносится на следующие.
            kids.sort_by(|a, b| a.position.x.total_cmp(&b.position.x).then(a.position.y.total_cmp(&b.position.y)));
            let mut column_x: Vec<f64> = Vec::new();
            let column: Vec<usize> = kids
                .iter()
                .map(|k| {
                    if column_x.last().is_none_or(|x| k.position.x - x > 60.0) {
                        column_x.push(k.position.x);
                    }
                    column_x.len() - 1
                })
                .collect();
            if column_x.len() <= FLOW_ROW + 1 {
                continue;
            }
            let bands = column_x.len().div_ceil(FLOW_ROW);
            let band_of = |c: usize| c / FLOW_ROW;
            let mut top = vec![f64::INFINITY; bands];
            let mut bottom = vec![f64::NEG_INFINITY; bands];
            for (kid, &c) in kids.iter().zip(&column) {
                top[band_of(c)] = top[band_of(c)].min(kid.position.y);
                bottom[band_of(c)] = bottom[band_of(c)].max(kid.position.y + size_of(kid).1);
            }
            let mut band_y = vec![HEAD; bands];
            for b in 1..bands {
                band_y[b] = band_y[b - 1] + (bottom[b - 1] - top[b - 1]) + FLOW_BAND_GAP;
            }
            let places: Vec<(f64, f64)> = kids
                .iter()
                .zip(&column)
                .map(|(kid, &c)| {
                    let b = band_of(c);
                    (kid.position.x - column_x[b * FLOW_ROW] + PAD, kid.position.y - top[b] + band_y[b])
                })
                .collect();
            let width = kids.iter().zip(&places).map(|(k, p)| p.0 + size_of(k).0).fold(0.0, f64::max) + PAD;
            let height = band_y[bands - 1] + (bottom[bands - 1] - top[bands - 1]) + PAD;
            (places, (width, height))
        } else {
            // Порядок чтения сохраняется: сверху вниз, слева направо.
            kids.sort_by(|a, b| a.position.y.total_cmp(&b.position.y).then(a.position.x.total_cmp(&b.position.x)));
            let sizes: Vec<(f64, f64)> = kids.iter().map(|k| size_of(k)).collect();
            let units: usize = sizes.iter().map(|s| span_of(s.0, 2)).sum();
            masonry(&sizes, columns_for(units), HEAD)
        };
        for (kid, place) in kids.iter().zip(&places) {
            if (kid.position.x - place.0).abs() > 0.5 || (kid.position.y - place.1).abs() > 0.5 {
                ops.push(moved(kid.id.as_str(), place.0, place.1));
            }
        }
        if (stage.size.w - size.0).abs() > 0.5 || (stage.size.h - size.1).abs() > 0.5 {
            ops.push(json!({"op": "resize_node", "id": stage.id.as_str(), "size": {"w": size.0.round(), "h": size.1.round()}}));
        }
        stage_size.insert(stage.id.as_str(), size);
    }

    // Верхний уровень: одиночные карточки держатся одной группой, этапы — каждый сам по себе.
    let roots: Vec<_> = nodes.values().filter(|n| n.parent.is_none()).collect();
    if roots.is_empty() {
        return ops;
    }
    let origin_x = roots.iter().map(|n| n.position.x).fold(f64::INFINITY, f64::min);
    let origin_y = roots.iter().map(|n| n.position.y).fold(f64::INFINITY, f64::min);
    let loose: Vec<_> = roots.iter().filter(|n| n.kind != "stage").collect();
    let mut stages: Vec<_> = roots.iter().filter(|n| n.kind == "stage").collect();
    stages.sort_by(|a, b| a.position.x.total_cmp(&b.position.x).then(a.position.y.total_cmp(&b.position.y)));

    let mut items: Vec<(f64, f64)> = Vec::new();
    let loose_box = (!loose.is_empty()).then(|| {
        let x = loose.iter().map(|n| n.position.x).fold(f64::INFINITY, f64::min);
        let y = loose.iter().map(|n| n.position.y).fold(f64::INFINITY, f64::min);
        let right = loose.iter().map(|n| n.position.x + size_of(n).0).fold(f64::NEG_INFINITY, f64::max);
        let bottom = loose.iter().map(|n| n.position.y + size_of(n).1).fold(f64::NEG_INFINITY, f64::max);
        Rect { x, y, w: right - x, h: bottom - y }
    });
    if let Some(group) = loose_box {
        items.push((group.w, group.h));
    }
    for stage in &stages {
        items.push(stage_size.get(stage.id.as_str()).copied().unwrap_or((stage.size.w, stage.size.h)));
    }
    let mut spots = pack(&items, &[], STAGE_GAP).into_iter();
    if let (Some(group), Some(spot)) = (loose_box, loose_box.and_then(|_| spots.next())) {
        let (dx, dy) = (origin_x + spot.0 - group.x, origin_y + spot.1 - group.y);
        if dx.abs() > 0.5 || dy.abs() > 0.5 {
            for node in &loose {
                ops.push(moved(node.id.as_str(), node.position.x + dx, node.position.y + dy));
            }
        }
    }
    for (stage, spot) in stages.iter().zip(spots) {
        let (x, y) = (origin_x + spot.0, origin_y + spot.1);
        if (stage.position.x - x).abs() > 0.5 || (stage.position.y - y).abs() > 0.5 {
            ops.push(moved(stage.id.as_str(), x, y));
        }
    }
    ops
}

#[cfg(test)]
mod tests {
    use super::*;

    fn overlap(a: Rect, b: Rect) -> bool {
        a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
    }

    #[test]
    fn packing_makes_a_cloud_not_a_strip_and_never_overlaps() {
        let items = vec![(628.0, 1566.0), (628.0, 887.0), (628.0, 1567.0), (628.0, 2052.0), (1200.0, 400.0), (628.0, 1352.0), (1560.0, 730.0)];
        let spots = pack(&items, &[], 60.0);
        let rects: Vec<Rect> = items.iter().zip(&spots).map(|(i, s)| Rect { x: s.0, y: s.1, w: i.0, h: i.1 }).collect();
        for (i, a) in rects.iter().enumerate() {
            for b in &rects[i + 1..] {
                assert!(!overlap(*a, *b), "{a:?} налезает на {b:?}");
            }
        }
        let width = rects.iter().map(|r| r.x + r.w).fold(0.0, f64::max);
        let height = rects.iter().map(|r| r.y + r.h).fold(0.0, f64::max);
        assert!(width / height < 3.0 && height / width < 3.0, "картина вытянута: {width}×{height}");
    }

    #[test]
    fn packing_goes_around_what_already_lies_there() {
        let wall = Rect { x: 0.0, y: 0.0, w: 3000.0, h: 500.0 };
        let spots = pack(&[(600.0, 400.0), (600.0, 400.0)], &[wall], 60.0);
        for spot in spots {
            assert!(!overlap(Rect { x: spot.0, y: spot.1, w: 600.0, h: 400.0 }, wall));
        }
    }

    #[test]
    fn masonry_puts_wide_cards_across_two_columns_without_overlaps() {
        let sizes = vec![(280.0, 100.0), (580.0, 200.0), (280.0, 150.0), (280.0, 90.0), (280.0, 300.0), (580.0, 120.0)];
        let (places, (width, height)) = masonry(&sizes, 4, HEAD);
        let rects: Vec<Rect> = sizes.iter().zip(&places).map(|(s, p)| Rect { x: p.0, y: p.1, w: s.0, h: s.1 }).collect();
        for (i, a) in rects.iter().enumerate() {
            assert!(a.x >= PAD && a.x + a.w <= width - PAD + 0.5 && a.y + a.h <= height - PAD + 0.5);
            for b in &rects[i + 1..] {
                assert!(!overlap(*a, *b));
            }
        }
    }
}

//! Связь интерфейса с ядром: открытый проект, его реактивный граф и команды.
//!
//! Здесь нет логики полотна: команды передают операции в `fluxboard-store`
//! (который применяет их через `ops` и пишет журнал), обновляют граф и
//! возвращают интерфейсу полное состояние.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Mutex;

use fluxboard_core::Op;
use fluxboard_graph::{CellValue, Graph, Scope};
use fluxboard_store::{EntryKind, PersistentSession, ProjectId, Seq, Store};
use serde::Serialize;
use serde_json::{Value, json};

/// Открытый проект: документ с журналом и производные от него значения.
struct Open {
    session: PersistentSession,
    graph: Graph,
    /// Записи истории, которые сделала сама программа вслед за действием человека
    /// (этап подрос за карточкой). Отмена и повтор проходят их заодно с самим действием.
    auto: std::collections::HashSet<fluxboard_store::Seq>,
}

impl Open {
    fn new(session: PersistentSession) -> Self {
        let graph = Graph::new(session.document());
        Self { session, graph, auto: Default::default() }
    }
}

/// Состояние приложения: путь к файлу и открытый проект (открывается при первой команде,
/// чтобы ошибку открытия увидел интерфейс, а не только консоль).
pub struct CoreState {
    path: PathBuf,
    open: Mutex<Option<Open>>,
}

impl CoreState {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            open: Mutex::new(None),
        }
    }
}

#[derive(Serialize)]
pub struct ProjectRow {
    id: ProjectId,
    title: String,
    updated_ms: i64,
}

#[derive(Serialize)]
pub struct RefRow {
    from: String,
    to: String,
}

/// узел → порт → `{"value": число}` либо `{"error": {...}}`.
type ScopeValues = BTreeMap<String, BTreeMap<String, Value>>;

#[derive(Serialize)]
pub struct Values {
    base: ScopeValues,
    scenarios: BTreeMap<String, ScopeValues>,
}

/// Полное состояние открытого проекта (см. `CanvasState` в `src/core.ts`).
#[derive(Serialize)]
pub struct CanvasState {
    projects: Vec<ProjectRow>,
    project: ProjectId,
    document: Value,
    values: Values,
    refs: Vec<RefRow>,
    can_undo: bool,
    can_redo: bool,
}

type CmdResult = Result<CanvasState, String>;

impl CoreState {
    /// Открытый проект и копия его документа — контекст для запроса к ИИ.
    pub fn context(&self) -> Result<(ProjectId, fluxboard_core::Document), String> {
        let mut guard = self.open.lock().map_err(text)?;
        if guard.is_none() {
            *guard = Some(Open::new(PersistentSession::open(&self.path).map_err(text)?));
        }
        let open = guard.as_ref().expect("проект только что открыт");
        Ok((open.session.project(), open.session.document().clone()))
    }

    /// Применяет операцию, построенную по текущему документу, если открыт всё тот же проект
    /// (пока ИИ думал, пользователь мог переключиться на другой).
    pub fn apply_built(
        &self,
        project: ProjectId,
        origin: &str,
        build: impl FnOnce(&fluxboard_core::Document) -> Result<Op, String>,
    ) -> CmdResult {
        with_open(self, |open| {
            if open.session.project() != project {
                return Err("пока ИИ работал, открыт другой проект — ответ не применён".into());
            }
            let op = build(open.session.document())?;
            let committed = open.session.apply(op, origin).map_err(text)?;
            open.graph.update(open.session.document(), &committed.applied.changes);
            Ok(())
        })
    }
}

fn text(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn cell_json(value: &CellValue) -> Value {
    match value {
        Ok(x) => json!({ "value": x }),
        Err(e) => json!({ "error": e }),
    }
}

fn snapshot(open: &Open) -> CmdResult {
    let Open { session, graph, .. } = open;
    let doc = session.document();

    let mut values = Values {
        base: ScopeValues::new(),
        scenarios: BTreeMap::new(),
    };
    for scope in graph.scopes() {
        let mut out = ScopeValues::new();
        for (cell, value) in graph.values(scope).into_iter().flatten() {
            out.entry(cell.node.as_str().to_owned())
                .or_default()
                .insert(cell.port.clone(), cell_json(value));
        }
        match scope {
            Scope::Base => values.base = out,
            Scope::Scenario(id) => {
                values.scenarios.insert(id.as_str().to_owned(), out);
            }
        }
    }

    // Зависимости по формулам и входам, свёрнутые до узлов: интерфейс рисует их пунктиром.
    let mut refs: BTreeSet<(String, String)> = BTreeSet::new();
    for cell in graph.order() {
        for dep in graph.dependencies(cell) {
            if dep.node != cell.node && doc.node(&dep.node).is_some() {
                refs.insert((dep.node.as_str().to_owned(), cell.node.as_str().to_owned()));
            }
        }
    }

    Ok(CanvasState {
        projects: session
            .store()
            .list_projects()
            .map_err(text)?
            .into_iter()
            .map(|p| ProjectRow {
                id: p.id,
                title: p.title,
                updated_ms: p.updated_ms,
            })
            .collect(),
        project: session.project(),
        document: serde_json::to_value(doc).map_err(text)?,
        values,
        refs: refs.into_iter().map(|(from, to)| RefRow { from, to }).collect(),
        can_undo: session.can_undo(),
        can_redo: session.can_redo(),
    })
}

/// Выполняет действие над открытым проектом (открывая последний, если ещё не открыт)
/// и возвращает новое состояние.
fn with_open(state: &CoreState, action: impl FnOnce(&mut Open) -> Result<(), String>) -> CmdResult {
    let mut guard = state.open.lock().map_err(text)?;
    if guard.is_none() {
        *guard = Some(Open::new(PersistentSession::open(&state.path).map_err(text)?));
    }
    let open = guard.as_mut().expect("проект только что открыт");
    action(open)?;
    snapshot(open)
}

/// Закрывает открытый проект и открывает другой; при неудаче возвращается к последнему открытому.
fn switch(state: &CoreState, target: Option<ProjectId>, before: impl FnOnce() -> Result<(), String>) -> CmdResult {
    let mut guard = state.open.lock().map_err(text)?;
    if let Some(open) = guard.take() {
        open.session.close().map_err(text)?;
    }
    let outcome = before().and_then(|()| match target {
        Some(id) => PersistentSession::open_project(&state.path, id).map_err(text),
        None => PersistentSession::open(&state.path).map_err(text),
    });
    match outcome {
        Ok(session) => {
            let open = guard.insert(Open::new(session));
            snapshot(open)
        }
        Err(e) => {
            if let Ok(session) = PersistentSession::open(&state.path) {
                *guard = Some(Open::new(session));
            }
            Err(e)
        }
    }
}

#[tauri::command]
pub fn canvas_state(state: tauri::State<'_, CoreState>) -> CmdResult {
    with_open(&state, |_| Ok(()))
}

/// Наводит порядок на полотне: карточки и этапы переставляются компактно, одним отменяемым шагом.
#[tauri::command]
pub fn canvas_tidy(state: tauri::State<'_, CoreState>, sizes: Option<crate::layout::Measured>) -> CmdResult {
    let sizes = sizes.unwrap_or_default();
    let (project, doc) = state.context()?;
    if crate::layout::tidy(&doc, &sizes).is_empty() {
        return with_open(&state, |_| Ok(()));
    }
    state.apply_built(project, "tidy", |doc| {
        serde_json::from_value::<Op>(serde_json::json!({"op": "batch", "ops": crate::layout::tidy(doc, &sizes)})).map_err(text)
    })
}

/// Единая точка изменений: и интерфейс, и (позже) ИИ шлют сюда операции.
#[tauri::command]
pub fn canvas_apply(state: tauri::State<'_, CoreState>, op: Op, origin: String) -> CmdResult {
    with_open(&state, |open| apply_step(open, op, &origin))
}

fn apply_step(open: &mut Open, op: Op, origin: &str) -> Result<(), String> {
    let committed = open.session.apply(op, origin).map_err(text)?;
    if origin == AUTO {
        open.auto.extend(committed.seq);
    }
    open.graph.update(open.session.document(), &committed.applied.changes);
    Ok(())
}

/// Источник правок, которые программа делает сама вслед за действием человека.
const AUTO: &str = "auto";

/// Отмена одного действия человека: подгонка, сделанная программой после него, уходит вместе с ним.
fn undo_step(open: &mut Open) -> Result<(), String> {
    loop {
        let top = open.session.undo_top();
        let Some(committed) = open.session.undo().map_err(text)? else { return Ok(()) };
        open.graph.update(open.session.document(), &committed.applied.changes);
        if !top.is_some_and(|seq| open.auto.remove(&seq)) {
            return Ok(());
        }
        open.auto.extend(open.session.redo_top());
    }
}

/// Повтор действия человека вместе с подгонкой, которая шла за ним.
fn redo_step(open: &mut Open) -> Result<(), String> {
    let Some(committed) = open.session.redo().map_err(text)? else { return Ok(()) };
    open.graph.update(open.session.document(), &committed.applied.changes);
    while let Some(seq) = open.session.redo_top().filter(|seq| open.auto.contains(seq)) {
        open.auto.remove(&seq);
        let Some(committed) = open.session.redo().map_err(text)? else { break };
        open.graph.update(open.session.document(), &committed.applied.changes);
        open.auto.extend(open.session.undo_top());
    }
    Ok(())
}

#[tauri::command]
pub fn canvas_undo(state: tauri::State<'_, CoreState>) -> CmdResult {
    with_open(&state, undo_step)
}

#[tauri::command]
pub fn canvas_redo(state: tauri::State<'_, CoreState>) -> CmdResult {
    with_open(&state, redo_step)
}

#[tauri::command]
pub fn project_open(state: tauri::State<'_, CoreState>, id: ProjectId) -> CmdResult {
    switch(&state, Some(id), || Ok(()))
}

/// Создаёт проект и сразу открывает его.
#[tauri::command]
pub fn project_create(state: tauri::State<'_, CoreState>, title: String) -> CmdResult {
    let created = Store::open(&state.path)
        .and_then(|store| store.create_project(&title))
        .map_err(text)?;
    switch(&state, Some(created.id), || Ok(()))
}

#[tauri::command]
pub fn project_rename(state: tauri::State<'_, CoreState>, id: ProjectId, title: String) -> CmdResult {
    with_open(&state, |open| {
        open.session.store().rename_project(id, &title).map(drop).map_err(text)
    })
}

/// Создаёт проект с демо-доской и открывает его.
#[tauri::command]
pub fn demo_create(state: tauri::State<'_, CoreState>) -> CmdResult {
    let created = Store::open(&state.path)
        .and_then(|store| store.create_project(crate::demo::TITLE))
        .map_err(text)?;
    switch(&state, Some(created.id), || Ok(()))?;
    with_open(&state, |open| {
        let op: Op = serde_json::from_value(crate::demo::board()).map_err(text)?;
        let committed = open.session.apply(op, "demo").map_err(text)?;
        open.graph.update(open.session.document(), &committed.applied.changes);
        Ok(())
    })
}

// ---------- переписка с ИИ ----------

/// Переписки лежат рядом с файлом проектов: `<файл>.chats/<номер проекта>.json`.
fn chat_file(state: &CoreState, project: ProjectId) -> PathBuf {
    let mut dir = state.path.clone().into_os_string();
    dir.push(".chats");
    PathBuf::from(dir).join(format!("{}.json", project.0))
}

/// Переписка проекта; пустой список, если её ещё нет или файл повреждён.
#[tauri::command]
pub fn chat_load(state: tauri::State<'_, CoreState>, project: ProjectId) -> Value {
    std::fs::read(chat_file(&state, project))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .filter(Value::is_array)
        .unwrap_or_else(|| json!([]))
}

/// Сохраняет переписку проекта (последние 200 сообщений). Запись через временный файл:
/// сбой посреди записи не портит прежнюю переписку.
#[tauri::command]
pub fn chat_save(state: tauri::State<'_, CoreState>, project: ProjectId, entries: Vec<Value>) -> Result<(), String> {
    let file = chat_file(&state, project);
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(text)?;
    }
    let skip = entries.len().saturating_sub(200);
    let bytes = serde_json::to_vec(&entries[skip..]).map_err(text)?;
    let tmp = file.with_extension("json.tmp");
    std::fs::write(&tmp, bytes).map_err(text)?;
    std::fs::rename(&tmp, &file).map_err(text)
}

// ---------- файл проекта: экспорт и импорт ----------

const EXPORT_FORMAT: &str = "fluxboard-project";

fn safe_file_name(name: &str) -> bool {
    !name.is_empty() && !name.contains(['/', '\\']) && !name.contains("..")
}

/// Операция, воссоздающая документ на пустом полотне: узлы (родители раньше детей),
/// связи, группы и сценарии с теми же идентификаторами.
pub fn rebuild_ops(document: &Value) -> Result<Value, String> {
    let map = |key: &str| document.get(key).and_then(Value::as_object).cloned().unwrap_or_default();
    let nodes = map("nodes");
    let depth = |id: &str| {
        let mut depth = 0;
        let mut at = id;
        while let Some(parent) = nodes.get(at).and_then(|n| n["parent"].as_str()) {
            depth += 1;
            at = parent;
            if depth > nodes.len() {
                break;
            }
        }
        depth
    };
    let mut order: Vec<&String> = nodes.keys().collect();
    order.sort_by_key(|id| depth(id));
    let mut ops: Vec<Value> = Vec::new();
    let tagged = |name: &str, mut value: Value| {
        if let Some(object) = value.as_object_mut() {
            object.insert("op".into(), json!(name));
        }
        value
    };
    for id in order {
        ops.push(tagged("add_node", nodes[id].clone()));
    }
    for edge in map("edges").values() {
        ops.push(tagged("add_edge", edge.clone()));
    }
    for group in map("groups").values() {
        ops.push(json!({"op": "group", "id": group["id"], "title": group["title"],
                        "ids": group.get("members").cloned().unwrap_or_else(|| json!([]))}));
    }
    for scenario in map("scenarios").values() {
        ops.push(tagged("add_scenario", scenario.clone()));
    }
    Ok(json!({"op": "batch", "ops": ops}))
}

fn shots_dir(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    use tauri::Manager;
    Ok(app.path().app_data_dir().map_err(text)?.join("shots"))
}

/// Сохраняет открытый проект в один файл (вместе с картинками): его можно передать
/// и открыть на другом компьютере. `false` — пользователь закрыл окно выбора файла.
#[tauri::command(async)]
pub fn project_export(app: tauri::AppHandle, state: tauri::State<'_, CoreState>) -> Result<bool, String> {
    use base64::Engine;
    use tauri_plugin_dialog::DialogExt;
    let (project, doc) = state.context()?;
    let title = Store::open(&state.path)
        .and_then(|store| store.list_projects())
        .map_err(text)?
        .into_iter()
        .find(|p| p.id == project)
        .map(|p| p.title)
        .unwrap_or_default();
    let stem: String = title.chars().map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' { c } else { '_' }).collect();
    let Some(target) = app
        .dialog()
        .file()
        .set_file_name(format!("{}.fluxboard.json", if stem.trim().is_empty() { "project" } else { stem.trim() }))
        .add_filter("Fluxboard", &["json"])
        .blocking_save_file()
    else {
        return Ok(false);
    };
    let target = target.into_path().map_err(text)?;
    let dir = shots_dir(&app)?;
    let mut images = serde_json::Map::new();
    for node in doc.nodes().values() {
        if let Some(name) = node.props.get("image").and_then(Value::as_str)
            && safe_file_name(name)
            && !images.contains_key(name)
            && let Ok(bytes) = std::fs::read(dir.join(name))
        {
            images.insert(name.to_owned(), json!(base64::engine::general_purpose::STANDARD.encode(bytes)));
        }
    }
    let file = json!({"format": EXPORT_FORMAT, "version": 1, "title": title,
                      "document": serde_json::to_value(&doc).map_err(text)?, "images": images});
    std::fs::write(target, serde_json::to_vec(&file).map_err(text)?).map_err(text)?;
    Ok(true)
}

/// Открывает файл проекта как новый проект. Если окно выбора закрыли — состояние не меняется.
#[tauri::command(async)]
pub fn project_import(app: tauri::AppHandle, state: tauri::State<'_, CoreState>) -> CmdResult {
    use base64::Engine;
    use tauri_plugin_dialog::DialogExt;
    let Some(source) = app.dialog().file().add_filter("Fluxboard", &["json"]).blocking_pick_file() else {
        return with_open(&state, |_| Ok(()));
    };
    let bytes = std::fs::read(source.into_path().map_err(text)?).map_err(text)?;
    let file: Value = serde_json::from_slice(&bytes).map_err(|_| "это не файл проекта Fluxboard".to_owned())?;
    if file["format"] != EXPORT_FORMAT {
        return Err("это не файл проекта Fluxboard".into());
    }
    // Сначала проверяем, что документ собирается, и только потом создаём проект.
    let op: Op = serde_json::from_value(rebuild_ops(&file["document"])?).map_err(|e| format!("файл проекта повреждён: {e}"))?;
    fluxboard_core::Session::new().apply(op.clone()).map_err(|e| format!("файл проекта повреждён: {e}"))?;

    let dir = shots_dir(&app)?;
    std::fs::create_dir_all(&dir).map_err(text)?;
    for (name, data) in file["images"].as_object().into_iter().flatten() {
        let target = dir.join(name);
        if safe_file_name(name)
            && !target.exists()
            && let Some(bytes) = data.as_str().and_then(|d| base64::engine::general_purpose::STANDARD.decode(d).ok())
        {
            std::fs::write(target, bytes).map_err(text)?;
        }
    }
    let title = file["title"].as_str().map(str::trim).filter(|t| !t.is_empty()).unwrap_or("Импорт");
    let created = Store::open(&state.path)
        .and_then(|store| store.create_project(title))
        .map_err(text)?;
    switch(&state, Some(created.id), || Ok(()))?;
    with_open(&state, |open| {
        let committed = open.session.apply(op, "import").map_err(text)?;
        open.graph.update(open.session.document(), &committed.applied.changes);
        Ok(())
    })
}

/// Сохраняет снимок полотна (PNG) в файл, который выберет пользователь.
#[tauri::command(async)]
pub fn export_png(app: tauri::AppHandle, data: String, name: String) -> Result<bool, String> {
    use base64::Engine;
    use tauri_plugin_dialog::DialogExt;
    let bytes = base64::engine::general_purpose::STANDARD.decode(data.as_bytes()).map_err(text)?;
    let stem: String = name.chars().map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' { c } else { '_' }).collect();
    let Some(target) = app
        .dialog()
        .file()
        .set_file_name(format!("{}.png", if stem.trim().is_empty() { "canvas" } else { stem.trim() }))
        .add_filter("PNG", &["png"])
        .blocking_save_file()
    else {
        return Ok(false);
    };
    std::fs::write(target.into_path().map_err(text)?, bytes).map_err(text)?;
    Ok(true)
}

/// Удаляет проект. Если удалён открытый, открывается последний из оставшихся;
/// если проектов не осталось — создаётся новый пустой.
#[tauri::command]
pub fn project_delete(state: tauri::State<'_, CoreState>, id: ProjectId) -> CmdResult {
    let _ = std::fs::remove_file(chat_file(&state, id));
    let current = {
        let guard = state.open.lock().map_err(text)?;
        guard.as_ref().map(|open| open.session.project())
    };
    if current == Some(id) {
        let path = state.path.clone();
        switch(&state, None, move || {
            Store::open(&path)
                .and_then(|store| store.delete_project(id))
                .map_err(text)
        })
    } else {
        with_open(&state, |open| open.session.store().delete_project(id).map_err(text))
    }
}

// ---------- история изменений ----------
//
// Источник записи журнала — строка. Два соглашения поверх неё:
// * `ai:<текст запроса>` — пакет, пришедший от ИИ (без текста — просто `ai`);
// * `revert:<номер>` — откат к состоянию сразу после записи с этим номером.
// Интерфейсу источник отдаётся уже разобранным: `origin` — часть до двоеточия.

/// Наибольшая длина текста запроса, который запоминается в источнике записи.
const AI_LABEL_CHARS: usize = 120;
const HISTORY_PAGE_MAX: usize = 200;

/// Источник записи для ответа ИИ на вопрос `question`: лента истории покажет
/// этот текст как «Запрос: …».
pub fn ai_origin(question: &str) -> String {
    let flat = question.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.is_empty() {
        return "ai".into();
    }
    let mut label: String = flat.chars().take(AI_LABEL_CHARS).collect();
    if flat.chars().count() > AI_LABEL_CHARS {
        label.push('…');
    }
    format!("ai:{label}")
}

/// Строка ленты истории (см. `HistoryEntry` в `src/core.ts`).
#[derive(Serialize)]
pub struct HistoryRow {
    seq: Seq,
    ts_ms: i64,
    /// Кто сделал запись: `ui`, `ai`, `revert`, `undo`, `redo`, `voice`…
    origin: String,
    kind: EntryKind,
    /// Что запись сделала — коротко, на языке интерфейса.
    summary: String,
    /// Текст запроса к ИИ, если запись — его ответ.
    label: Option<String>,
    /// Для отката: к какой записи вернулись (0 — к пустому полотну) и когда она сделана.
    target: Option<Seq>,
    target_ts_ms: Option<i64>,
}

/// Состояние полотна в прошлом — для предпросмотра перед откатом.
#[derive(Serialize)]
pub struct HistoryPreview {
    seq: Seq,
    nodes: usize,
    edges: usize,
    document: Value,
}

/// Счётчики простых операций внутри записи (пакеты разворачиваются).
#[derive(Default)]
struct OpCounts {
    total: usize,
    added: usize,
    removed: usize,
    moved: usize,
    resized: usize,
    text: usize,
    props: usize,
    formulas: usize,
    edges_added: usize,
    edges_removed: usize,
    grouped: usize,
    ungrouped: usize,
    arranged: usize,
    scenarios: usize,
    overrides: usize,
}

fn count_ops(op: &Op, out: &mut OpCounts) {
    if let Op::Batch { ops } = op {
        ops.iter().for_each(|op| count_ops(op, out));
        return;
    }
    out.total += 1;
    match op {
        Op::AddNode { .. } | Op::RestoreNode { .. } => out.added += 1,
        Op::RemoveNode { .. } => out.removed += 1,
        Op::MoveNode { .. } => out.moved += 1,
        Op::ResizeNode { .. } => out.resized += 1,
        Op::SetProp { key, .. } if matches!(key.as_str(), "text" | "title" | "name" | "html") => out.text += 1,
        Op::SetProp { .. } => out.props += 1,
        Op::SetFormula { .. } => out.formulas += 1,
        Op::AddEdge { .. } => out.edges_added += 1,
        Op::RemoveEdge { .. } => out.edges_removed += 1,
        Op::Group { .. } => out.grouped += 1,
        Op::Ungroup { .. } => out.ungrouped += 1,
        Op::SetLayer { .. } | Op::SetParent { .. } => out.arranged += 1,
        Op::AddScenario { .. } | Op::RemoveScenario { .. } => out.scenarios += 1,
        Op::SetOverride { .. } | Op::ClearOverride { .. } => out.overrides += 1,
        Op::Batch { .. } => {}
    }
}

/// Короткое описание одной простой операции на языке интерфейса (`en` — английский).
fn describe_single(op: &Op, en: bool) -> &'static str {
    let (ru, eng) = match op {
        Op::AddNode { .. } => ("Добавлена карточка", "Card added"),
        Op::RestoreNode { .. } => ("Возвращена карточка", "Card restored"),
        Op::RemoveNode { .. } => ("Удалена карточка", "Card deleted"),
        Op::MoveNode { .. } => ("Перемещение", "Moved"),
        Op::ResizeNode { .. } => ("Изменён размер", "Resized"),
        Op::SetProp { key, .. } if matches!(key.as_str(), "text" | "title" | "name" | "html") => {
            ("Изменён текст", "Text edited")
        }
        Op::SetProp { .. } => ("Изменено свойство", "Property changed"),
        Op::SetFormula { .. } => ("Изменена формула", "Formula changed"),
        Op::AddEdge { .. } => ("Добавлена связь", "Connection added"),
        Op::RemoveEdge { .. } => ("Удалена связь", "Connection deleted"),
        Op::Group { .. } => ("Группировка", "Grouped"),
        Op::Ungroup { .. } => ("Разгруппировка", "Ungrouped"),
        Op::SetLayer { .. } => ("Изменён слой", "Layer changed"),
        Op::SetParent { .. } => ("Изменена вложенность", "Nesting changed"),
        Op::AddScenario { .. } => ("Добавлен сценарий", "Scenario added"),
        Op::RemoveScenario { .. } => ("Удалён сценарий", "Scenario deleted"),
        Op::SetOverride { .. } | Op::ClearOverride { .. } => ("Изменено значение сценария", "Scenario value changed"),
        Op::Batch { .. } => ("Изменение", "Change"),
    };
    if en { eng } else { ru }
}

/// Единственная простая операция записи, если запись состоит ровно из неё.
fn single(op: &Op) -> Option<&Op> {
    match op {
        Op::Batch { ops } => match ops.as_slice() {
            [only] => single(only),
            _ => None,
        },
        other => Some(other),
    }
}

/// Что сделала операция — коротко, на языке интерфейса: одна операция называется прямо,
/// пакет описывается счётчиками по видам (не больше трёх самых заметных).
fn summarize(op: &Op, en: bool) -> String {
    if let Some(only) = single(op) {
        return describe_single(only, en).into();
    }
    let mut c = OpCounts::default();
    count_ops(op, &mut c);
    if c.total == 0 {
        return if en { "No changes" } else { "Без изменений" }.into();
    }
    let parts = [
        ("Добавлено карточек", "Cards added", c.added),
        ("Удалено карточек", "Cards deleted", c.removed),
        ("Добавлено связей", "Connections added", c.edges_added),
        ("Удалено связей", "Connections deleted", c.edges_removed),
        ("Перемещено", "Moved", c.moved),
        ("Изменён текст", "Text edits", c.text),
        ("Изменено формул", "Formulas changed", c.formulas),
        ("Изменено свойств", "Properties changed", c.props),
        ("Изменён размер", "Resized", c.resized),
        ("Групп", "Groups", c.grouped),
        ("Разгруппировано", "Ungrouped", c.ungrouped),
        ("Слои и вложенность", "Layers and nesting", c.arranged),
        ("Сценарии", "Scenarios", c.scenarios),
        ("Значения сценариев", "Scenario values", c.overrides),
    ];
    let mut shown: Vec<String> = Vec::new();
    for (ru, eng, count) in parts.into_iter().filter(|(_, _, count)| *count > 0).take(3) {
        let title = if en { eng } else { ru };
        // После первой части остальные идут со строчной: «Добавлено карточек: 6, добавлено связей: 5».
        let title = if shown.is_empty() {
            title.to_string()
        } else {
            let mut chars = title.chars();
            chars.next().map(|first| first.to_lowercase().chain(chars).collect()).unwrap_or_default()
        };
        shown.push(format!("{title}: {count}"));
    }
    shown.join(", ")
}

/// Разбирает источник записи: (кто, текст запроса к ИИ, цель отката).
fn parse_origin(origin: &str) -> (&str, Option<&str>, Option<Seq>) {
    match origin.split_once(':') {
        Some(("ai", label)) => ("ai", Some(label.trim()).filter(|l| !l.is_empty()), None),
        Some(("revert", seq)) => ("revert", None, seq.parse().ok()),
        _ => (origin, None, None),
    }
}

fn revert_summary(target: Option<Seq>, en: bool) -> String {
    match (target, en) {
        (Some(0), false) => "Откат к пустому полотну".into(),
        (Some(0), true) => "Rolled back to an empty canvas".into(),
        (Some(seq), false) => format!("Откат к записи №{seq}"),
        (Some(seq), true) => format!("Rolled back to entry #{seq}"),
        (None, false) => "Откат".into(),
        (None, true) => "Rollback".into(),
    }
}

/// Лента истории открытого проекта: от новых записей к старым, не больше `limit`,
/// начиная с записей старше `before` (`None` — с самой свежей). `lang` — язык описаний:
/// `en` — английский, иначе русский.
#[tauri::command]
pub fn history_list(
    state: tauri::State<'_, CoreState>,
    before: Option<Seq>,
    limit: usize,
    lang: Option<String>,
) -> Result<Vec<HistoryRow>, String> {
    let en = lang.as_deref() == Some("en");
    let word = |ru: &str, eng: &str| if en { eng } else { ru }.to_string();
    let mut guard = state.open.lock().map_err(text)?;
    if guard.is_none() {
        *guard = Some(Open::new(PersistentSession::open(&state.path).map_err(text)?));
    }
    let session = &guard.as_ref().expect("проект только что открыт").session;
    let headers = session.headers(before, limit.clamp(1, HISTORY_PAGE_MAX)).map_err(text)?;
    let rows = headers
        .into_iter()
        .map(|header| {
            let (origin, label, target) = parse_origin(&header.origin);
            let summary = match header.kind {
                EntryKind::Undo => word("Отмена", "Undo"),
                EntryKind::Redo => word("Повтор", "Redo"),
                EntryKind::Apply if origin == "revert" => revert_summary(target, en),
                // Запись читается отдельно: повреждённая не ломает всю ленту.
                EntryKind::Apply => match session.store().entry(session.project(), header.seq) {
                    Ok(entry) => summarize(&entry.op, en),
                    Err(_) => word("Запись повреждена", "Entry is damaged"),
                },
            };
            let target_ts_ms = target.filter(|seq| *seq > 0).and_then(|seq| {
                let found = session.headers(Some(seq + 1), 1).ok()?.pop()?;
                (found.seq == seq).then_some(found.ts_ms)
            });
            HistoryRow {
                seq: header.seq,
                ts_ms: header.ts_ms,
                origin: origin.to_string(),
                kind: header.kind,
                summary,
                label: label.map(str::to_string),
                target,
                target_ts_ms,
            }
        })
        .collect();
    Ok(rows)
}

/// Возвращает полотно к состоянию сразу после записи `seq` (0 — пустое полотно).
/// Откат — новая запись журнала: история не стирается, а сам откат отменяется как любое действие.
#[tauri::command]
pub fn history_revert(state: tauri::State<'_, CoreState>, seq: Seq) -> CmdResult {
    with_open(&state, |open| {
        let committed = open.session.revert_to(seq, &format!("revert:{seq}")).map_err(text)?;
        if committed.seq.is_some() {
            // Откат затрагивает произвольно большую часть полотна — граф проще пересобрать.
            open.graph = Graph::new(open.session.document());
        }
        Ok(())
    })
}

/// Создаёт новый проект с полотном, каким оно было сразу после записи `seq`
/// открытого проекта, и открывает его. Исходный проект не меняется.
#[tauri::command]
pub fn history_branch(state: tauri::State<'_, CoreState>, seq: Seq, title: String) -> CmdResult {
    let source = {
        let mut guard = state.open.lock().map_err(text)?;
        if guard.is_none() {
            *guard = Some(Open::new(PersistentSession::open(&state.path).map_err(text)?));
        }
        guard.as_ref().expect("проект только что открыт").session.project()
    };
    let created = Store::open(&state.path)
        .and_then(|store| store.branch_project(source, seq, &title))
        .map_err(text)?;
    switch(&state, Some(created.id), || Ok(()))
}

/// Полотно сразу после записи `seq` — ничего не меняет.
#[tauri::command]
pub fn history_preview(state: tauri::State<'_, CoreState>, seq: Seq) -> Result<HistoryPreview, String> {
    let mut guard = state.open.lock().map_err(text)?;
    if guard.is_none() {
        *guard = Some(Open::new(PersistentSession::open(&state.path).map_err(text)?));
    }
    let session = &guard.as_ref().expect("проект только что открыт").session;
    let document = session.document_at(seq).map_err(text)?;
    Ok(HistoryPreview {
        seq,
        nodes: document.nodes().len(),
        edges: document.edges().len(),
        document: serde_json::to_value(&document).map_err(text)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exported_document_is_rebuilt_exactly() {
        let mut session = fluxboard_core::Session::new();
        session.apply(serde_json::from_value(crate::demo::board()).unwrap()).unwrap();
        let exported = serde_json::to_value(session.document()).unwrap();
        let mut copy = fluxboard_core::Session::new();
        copy.apply(serde_json::from_value(rebuild_ops(&exported).unwrap()).unwrap()).unwrap();
        assert_eq!(serde_json::to_value(copy.document()).unwrap(), exported);
    }

    /// Этап подрос сам вслед за карточкой: отмена и повтор проходят оба шага за один раз.
    #[test]
    fn auto_step_is_undone_and_redone_with_the_action() {
        let path = std::env::temp_dir().join(format!("fluxboard-auto-{}.fluxboard", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let mut open = Open::new(PersistentSession::open(&path).unwrap());
        let stage = json!({"op": "add_node", "id": "s", "type": "stage", "position": {"x": 0, "y": 0},
                           "size": {"w": 100, "h": 100}, "props": {"title": "э"}});
        apply_step(&mut open, op(stage), "ui").unwrap();
        apply_step(&mut open, op(note("а")), "ui").unwrap();
        let grow = json!({"op": "resize_node", "id": "s", "size": {"w": 300, "h": 100}});
        apply_step(&mut open, op(grow), AUTO).unwrap();
        let width = |open: &Open| serde_json::to_value(open.session.document()).unwrap()["nodes"]["s"]["size"]["w"].as_f64();
        let count = |open: &Open| serde_json::to_value(open.session.document()).unwrap()["nodes"].as_object().map_or(0, |nodes| nodes.len());
        assert_eq!((count(&open), width(&open)), (2, Some(300.0)));

        undo_step(&mut open).unwrap();
        assert_eq!((count(&open), width(&open)), (1, Some(100.0)), "одна отмена убирает и карточку, и подгонку");
        redo_step(&mut open).unwrap();
        assert_eq!((count(&open), width(&open)), (2, Some(300.0)), "один повтор возвращает оба шага");
        undo_step(&mut open).unwrap();
        undo_step(&mut open).unwrap();
        assert_eq!(count(&open), 0);
        drop(open);
        let _ = std::fs::remove_file(&path);
    }

    fn op(value: Value) -> Op {
        serde_json::from_value(value).expect("операция для теста")
    }

    fn note(text: &str) -> Value {
        json!({"op": "add_node", "type": "note", "position": {"x": 0, "y": 0},
               "size": {"w": 10, "h": 10}, "props": {"text": text}})
    }

    #[test]
    fn single_ops_are_named_and_batches_are_counted() {
        assert_eq!(summarize(&op(note("а")), false), "Добавлена карточка");
        assert_eq!(
            summarize(&op(json!({"op": "move_node", "id": "n1", "position": {"x": 1, "y": 2}})), false),
            "Перемещение"
        );
        assert_eq!(
            summarize(&op(json!({"op": "set_prop", "id": "n1", "key": "text", "value": "б"})), false),
            "Изменён текст"
        );
        // Пакет из одной операции — то же, что сама операция.
        assert_eq!(summarize(&op(json!({"op": "batch", "ops": [note("а")]})), false), "Добавлена карточка");
        let answer = op(json!({"op": "batch", "ops": [
            note("а"), note("б"),
            {"op": "batch", "ops": [note("в")]},
            {"op": "add_edge", "from": {"node": "n1", "port": "value"}, "to": {"node": "n2", "port": "in"}},
            {"op": "move_node", "id": "n1", "position": {"x": 1, "y": 2}},
            {"op": "resize_node", "id": "n1", "size": {"w": 5, "h": 5}}
        ]}));
        assert_eq!(summarize(&answer, false), "Добавлено карточек: 3, добавлено связей: 1, перемещено: 1");
        assert_eq!(summarize(&op(json!({"op": "batch", "ops": []})), false), "Без изменений");

        // Те же записи на английском.
        assert_eq!(summarize(&op(note("а")), true), "Card added");
        assert_eq!(
            summarize(&op(json!({"op": "set_prop", "id": "n1", "key": "text", "value": "б"})), true),
            "Text edited"
        );
        assert_eq!(summarize(&answer, true), "Cards added: 3, connections added: 1, moved: 1");
        assert_eq!(summarize(&op(json!({"op": "batch", "ops": []})), true), "No changes");
    }

    #[test]
    fn origin_carries_the_request_text_and_the_revert_target() {
        assert_eq!(ai_origin("  сравни\n тарифы  "), "ai:сравни тарифы");
        assert_eq!(ai_origin("   "), "ai");
        let long = ai_origin(&"я".repeat(500));
        assert_eq!(long.chars().count(), "ai:".len() + AI_LABEL_CHARS + 1);
        assert!(long.ends_with('…'));

        assert_eq!(parse_origin("ai:сравни: тарифы"), ("ai", Some("сравни: тарифы"), None));
        assert_eq!(parse_origin("ai"), ("ai", None, None));
        assert_eq!(parse_origin("revert:12"), ("revert", None, Some(12)));
        assert_eq!(parse_origin("ui"), ("ui", None, None));
        assert_eq!(parse_origin("voice:x"), ("voice:x", None, None));
        assert_eq!(revert_summary(Some(0), false), "Откат к пустому полотну");
        assert_eq!(revert_summary(Some(7), false), "Откат к записи №7");
        assert_eq!(revert_summary(Some(0), true), "Rolled back to an empty canvas");
        assert_eq!(revert_summary(Some(7), true), "Rolled back to entry #7");
        assert_eq!(revert_summary(None, true), "Rollback");
    }
}

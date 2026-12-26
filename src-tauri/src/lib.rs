//! Оболочка приложения: команды полотна (`core`), проверка связи и замер скорости.

mod ai;
mod core;
pub mod demo;
pub mod providers;
mod layout;

use serde::Serialize;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Serialize)]
struct Pong {
    message: String,
    core_version: &'static str,
    received_at_ms: u128,
}

/// Проверка канала: интерфейс шлёт строку, ядро возвращает её с отметкой времени.
#[tauri::command]
fn ping(message: String) -> Pong {
    Pong {
        message,
        core_version: env!("CARGO_PKG_VERSION"),
        received_at_ms: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0),
    }
}

#[derive(Serialize)]
struct BenchConfig {
    autorun: bool,
    nodes: usize,
    background: bool,
    minimap: bool,
    controls: bool,
    mode: String,
    phases: Vec<String>,
    duration_ms: u32,
    label: String,
    /// Профиль питания системы (`power-saver`, `balanced`, `performance`) или пусто, если неизвестен.
    power_profile: String,
    /// Какие переменные окружения ядро выставило само перед созданием окна.
    applied_env: Vec<String>,
}

/// Профиль питания из power-profiles-daemon. В режиме `power-saver` WebKitGTK включает
/// «режим низкого энергопотребления» и вдвое урезает частоту кадров (30 вместо 60) —
/// интерфейс предупреждает об этом пользователя.
fn power_profile() -> String {
    #[cfg(target_os = "linux")]
    {
        if let Ok(out) = std::process::Command::new("powerprofilesctl")
            .arg("get")
            .output()
        {
            return String::from_utf8_lossy(&out.stdout).trim().to_owned();
        }
    }
    String::new()
}

/// Текущий профиль питания — для настройки «Энергосбережение» в интерфейсе.
#[tauri::command]
fn power_profile_get() -> String {
    power_profile()
}

/// Настройка «Энергосбережение»: переключает профиль питания системы между
/// `power-saver` и `balanced`. Возвращает профиль, который получился на деле.
#[tauri::command]
fn power_saver_set(enabled: bool) -> Result<String, String> {
    let profile = if enabled { "power-saver" } else { "balanced" };
    let out = std::process::Command::new("powerprofilesctl")
        .args(["set", profile])
        .output()
        .map_err(|e| format!("не удалось запустить powerprofilesctl: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "профиль питания не переключился: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(power_profile())
}

static APPLIED_ENV: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();

/// Настройка WebKitGTK под видеокарту; вызывается до создания окна и до запуска потоков.
///
/// На проприетарном драйвере NVIDIA под X11 отрисовка через DMABUF (по умолчанию) на замерах
/// давала ~26 кадров/с при панораме 1000 узлов против ~55 без неё, поэтому в этой связке
/// её отключаем. Под Wayland и на других драйверах ничего не трогаем: там не мерили.
/// Значение, заданное пользователем в окружении, не переопределяется.
#[cfg(target_os = "linux")]
fn tune_webkit_env() -> Vec<String> {
    const VAR: &str = "WEBKIT_DISABLE_DMABUF_RENDERER";
    let nvidia = std::path::Path::new("/proc/driver/nvidia/version").exists();
    let x11 = std::env::var_os("WAYLAND_DISPLAY").is_none()
        || std::env::var("GDK_BACKEND").is_ok_and(|v| v == "x11");
    if nvidia && x11 && std::env::var_os(VAR).is_none() {
        // SAFETY: вызывается первым делом в `run()`, других потоков ещё нет.
        unsafe { std::env::set_var(VAR, "1") };
        return vec![format!("{VAR}=1")];
    }
    Vec::new()
}

#[cfg(not(target_os = "linux"))]
fn tune_webkit_env() -> Vec<String> {
    Vec::new()
}

fn env_is(name: &str, value: &str) -> bool {
    std::env::var(name).is_ok_and(|v| v == value)
}

/// `FLUXBOARD_BENCH=1` запускает замер сразу после старта и закрывает приложение по окончании.
/// `FLUXBOARD_BENCH_NODES` — число узлов (по умолчанию 200).
/// `FLUXBOARD_BENCH_BG=0`, `FLUXBOARD_BENCH_MINIMAP=0`, `FLUXBOARD_BENCH_CONTROLS=0` убирают фон-сетку,
/// мини-карту и кнопки, чтобы найти узкое место.
/// `FLUXBOARD_BENCH_MODE=input` — вместо программных сценариев ждать настоящих жестов мыши.
/// `FLUXBOARD_BENCH_PHASES=idle,paint,pancss,pan,zoom,drag` — список сценариев,
/// `FLUXBOARD_BENCH_MS` — длительность каждого, `FLUXBOARD_BENCH_LABEL` — метка в отчёте.
#[tauri::command]
fn bench_config() -> BenchConfig {
    BenchConfig {
        autorun: env_is("FLUXBOARD_BENCH", "1"),
        nodes: std::env::var("FLUXBOARD_BENCH_NODES")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(200),
        background: !env_is("FLUXBOARD_BENCH_BG", "0"),
        minimap: !env_is("FLUXBOARD_BENCH_MINIMAP", "0"),
        controls: !env_is("FLUXBOARD_BENCH_CONTROLS", "0"),
        mode: if env_is("FLUXBOARD_BENCH_MODE", "input") {
            "input".into()
        } else {
            "auto".into()
        },
        phases: std::env::var("FLUXBOARD_BENCH_PHASES")
            .map(|v| {
                v.split(',')
                    .filter(|p| !p.is_empty())
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default(),
        duration_ms: std::env::var("FLUXBOARD_BENCH_MS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(4000),
        label: std::env::var("FLUXBOARD_BENCH_LABEL").unwrap_or_default(),
        power_profile: power_profile(),
        applied_env: APPLIED_ENV.get().cloned().unwrap_or_default(),
    }
}

/// Отчёт принимается как произвольный JSON: состав полей задаёт интерфейс (`src/ipc.ts`).
#[tauri::command]
fn bench_report(app: tauri::AppHandle, report: serde_json::Value) {
    println!("BENCH {report}");
    if env_is("FLUXBOARD_BENCH", "1") {
        app.exit(0);
    }
}

/// Служебная строка замера в stdout (например, координаты целей для xdotool).
#[tauri::command]
fn bench_log(line: String) {
    use std::io::Write;
    println!("{line}");
    let _ = std::io::stdout().flush();
}

/// Пункты меню значка в трее: подписи меняются вместе с языком интерфейса.
struct TrayItems {
    show: tauri::menu::MenuItem<tauri::Wry>,
    quit: tauri::menu::MenuItem<tauri::Wry>,
}

fn show_window(app: &tauri::AppHandle) {
    use tauri::Manager;
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

/// Значок в трее: щелчок показывает или прячет окно, в меню — «Открыть» и «Выход».
fn build_tray(app: &tauri::App) -> tauri::Result<()> {
    use tauri::Manager;
    use tauri::menu::{Menu, MenuItem};
    use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};

    let show = MenuItem::with_id(app, "show", "Открыть Fluxboard", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Выход", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &quit])?;
    let mut tray = TrayIconBuilder::with_id("main")
        .tooltip("Fluxboard")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "show" => show_window(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                let app = tray.app_handle();
                match app.get_webview_window("main") {
                    Some(window) if window.is_visible().unwrap_or(false) && !window.is_minimized().unwrap_or(false) => {
                        let _ = window.hide();
                    }
                    _ => show_window(app),
                }
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    app.manage(TrayItems { show, quit });
    Ok(())
}

/// Подписи меню трея на языке интерфейса.
#[tauri::command]
fn tray_labels(app: tauri::AppHandle, show: String, quit: String) {
    use tauri::Manager;
    if let Some(items) = app.try_state::<TrayItems>() {
        let _ = items.show.set_text(show);
        let _ = items.quit.set_text(quit);
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let _ = APPLIED_ENV.set(tune_webkit_env());
    let mut builder = tauri::Builder::default().plugin(tauri_plugin_dialog::init());
    // Второй запуск не открывает второе окно над тем же файлом, а показывает уже открытое.
    // Со своим файлом (`FLUXBOARD_FILE`) и в замере копии независимы.
    if std::env::var_os("FLUXBOARD_FILE").is_none() && !env_is("FLUXBOARD_BENCH", "1") {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| show_window(app)));
    }
    builder
        .setup(|app| {
            use tauri::Manager;
            // `FLUXBOARD_FILE` подменяет файл с проектами (для проверок на чистом файле).
            let path = match std::env::var_os("FLUXBOARD_FILE") {
                Some(path) => std::path::PathBuf::from(path),
                None => {
                    let dir = app.path().app_data_dir()?;
                    std::fs::create_dir_all(&dir)?;
                    dir.join("canvas.fluxboard")
                }
            };
            app.manage(core::CoreState::new(path));
            app.manage(ai::AiState::default());
            // Без трея приложение работает как обычно: на части систем его просто нет.
            if !env_is("FLUXBOARD_BENCH", "1")
                && let Err(error) = build_tray(app)
            {
                eprintln!("значок в трее не создан: {error}");
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            ping,
            bench_config,
            bench_report,
            bench_log,
            power_profile_get,
            power_saver_set,
            tray_labels,
            core::canvas_state,
            core::canvas_apply,
            core::canvas_undo,
            core::canvas_redo,
            core::project_open,
            core::project_create,
            core::project_rename,
            core::project_delete,
            core::project_export,
            core::project_import,
            core::export_png,
            core::demo_create,
            core::chat_load,
            core::chat_save,
            core::history_list,
            core::history_revert,
            core::history_branch,
            core::history_preview,
            ai::ai_ask,
            core::canvas_tidy,
            ai::ai_text,
            ai::ai_cancel,
            ai::ai_status,
            ai::ai_key_set,
            ai::ai_models,
            ai::ai_check,
            ai::ai_settings_get,
            ai::ai_settings_set,
            ai::shot_data,
            ai::image_save,
            ai::clipboard_image,
            ai::clipboard_text,
            ai::open_url
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

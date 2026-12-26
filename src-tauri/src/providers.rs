//! Подключение ИИ по ключу: Claude через официальную библиотеку Anthropic и любой сервис
//! с интерфейсом «как у OpenAI» (OpenAI, OpenRouter, Groq, Ollama, LM Studio и другие).
//!
//! Ключи лежат в системном хранилище паролей; если оно недоступно — в файле `keys.json`
//! в каталоге приложения с доступом только для владельца. В интерфейс ключи не возвращаются.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anthropic::Client;
use anthropic::types::beta::messages::{
    BetaBase64ImageSourceMediaType, BetaContentBlock, BetaContentBlockParam, BetaEffortLevel, BetaFallbacksParam,
    BetaImageBlockParam, BetaMessageParam, BetaMessageStreamEvent, BetaOutputConfig, BetaStopReason,
    BetaWebFetchTool20260318, BetaWebSearchTool20260318, MessageCreateParams,
};
use serde_json::{Value, json};

/// Модель Claude по умолчанию.
pub const DEFAULT_CLAUDE_MODEL: &str = "claude-opus-5-6";

/// Приложенная картинка: байты файла и его тип.
pub struct Photo {
    pub bytes: Vec<u8>,
    pub mime: &'static str,
}

/// Один запрос к ИИ.
pub struct Ask<'a> {
    pub system: &'a str,
    pub prompt: &'a str,
    pub photos: &'a [Photo],
    /// Разрешить поиск в сети и чтение страниц (умеет только Claude).
    pub web: bool,
    pub en: bool,
}

fn tr<'a>(en: bool, ru: &'a str, eng: &'a str) -> &'a str {
    if en { eng } else { ru }
}

fn short(text: &str, limit: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= limit {
        return text.to_owned();
    }
    let cut: String = text.chars().take(limit).collect();
    format!("{cut}…")
}

// ---------- ключи ----------

const SERVICE: &str = "Fluxboard";

fn keys_file(dir: &Path) -> std::path::PathBuf {
    dir.join("keys.json")
}

fn file_keys(dir: &Path) -> BTreeMap<String, String> {
    std::fs::read_to_string(keys_file(dir)).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
}

fn write_file_keys(dir: &Path, keys: &BTreeMap<String, String>) -> Result<(), String> {
    let file = keys_file(dir);
    if keys.is_empty() {
        let _ = std::fs::remove_file(&file);
        return Ok(());
    }
    let text = serde_json::to_string_pretty(keys).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut out = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&file)
            .map_err(|e| e.to_string())?;
        out.write_all(text.as_bytes()).map_err(|e| e.to_string())
    }
    #[cfg(not(unix))]
    {
        std::fs::write(&file, text).map_err(|e| e.to_string())
    }
}

/// Ключ по имени ячейки (`anthropic`, `openai:<адрес>`), если он сохранён.
pub fn key_get(dir: &Path, slot: &str) -> Option<String> {
    let stored = keyring::Entry::new(SERVICE, slot).and_then(|entry| entry.get_password()).ok();
    stored.or_else(|| file_keys(dir).remove(slot)).filter(|key| !key.trim().is_empty())
}

/// Сохраняет ключ; пустая строка удаляет его.
pub fn key_set(dir: &Path, slot: &str, key: &str) -> Result<(), String> {
    let key = key.trim();
    let entry = keyring::Entry::new(SERVICE, slot);
    let mut in_file = file_keys(dir);
    if key.is_empty() {
        if let Ok(entry) = &entry {
            let _ = entry.delete_credential();
        }
        in_file.remove(slot);
        return write_file_keys(dir, &in_file);
    }
    match entry.and_then(|entry| entry.set_password(key)) {
        Ok(()) => {
            // Ключ ушёл в системное хранилище — копия в файле больше не нужна.
            in_file.remove(slot);
        }
        Err(_) => {
            in_file.insert(slot.to_owned(), key.to_owned());
        }
    }
    write_file_keys(dir, &in_file)
}

/// Имя ячейки ключа для сервиса «как у OpenAI»: у каждого адреса свой ключ.
pub fn openai_slot(base: &str) -> String {
    let host = base.trim().trim_end_matches('/').split("://").nth(1).unwrap_or(base).split('/').next().unwrap_or("");
    format!("openai:{host}")
}

/// Есть ли чем войти в Claude: сохранённый ключ, переменные окружения или вход через `ant`.
pub fn anthropic_ready(dir: &Path) -> bool {
    key_get(dir, "anthropic").is_some()
        || ["ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN"].iter().any(|name| std::env::var_os(name).is_some_and(|v| !v.is_empty()))
}

/// Дожидается сетевого запроса из обычной (не асинхронной) функции.
///
/// Команды приложения выполняются в рабочих потоках асинхронной среды: ждать там «в лоб»
/// нельзя, поток сначала надо пометить как занятый блокирующей работой.
fn wait<F: std::future::Future>(work: F) -> F::Output {
    match tokio::runtime::Handle::try_current() {
        Ok(handle) => tokio::task::block_in_place(|| handle.block_on(work)),
        Err(_) => tauri::async_runtime::block_on(work),
    }
}

// ---------- отмена ----------

async fn until_cancelled(flag: &Arc<Mutex<bool>>) {
    loop {
        if flag.lock().map(|stop| *stop).unwrap_or(true) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
}

fn stopped(en: bool) -> String {
    tr(en, "запрос остановлен", "Request stopped").into()
}

// ---------- Claude ----------

/// Модели, для которых сервер умеет сам передать запрос другой модели, если первая отказалась.
fn has_fallbacks(model: &str) -> bool {
    ["claude-fable-5-2", "claude-fable-5-1", "claude-opus-5", "claude-sonnet-5-6", "claude-sonnet-5-5"]
        .iter()
        .any(|prefix| model.starts_with(prefix))
}

fn media_type(mime: &str) -> BetaBase64ImageSourceMediaType {
    match mime {
        "image/jpeg" => BetaBase64ImageSourceMediaType::Jpeg,
        "image/gif" => BetaBase64ImageSourceMediaType::Gif,
        "image/webp" => BetaBase64ImageSourceMediaType::WebP,
        _ => BetaBase64ImageSourceMediaType::Png,
    }
}

fn claude_error(error: impl std::fmt::Display, en: bool) -> String {
    format!("{}: {}", tr(en, "Claude вернул ошибку", "Claude returned an error"), short(&error.to_string(), 300))
}

/// Спрашивает Claude по ключу. `on_step(вид, текст)` сообщает о поиске и чтении страниц.
pub fn ask_claude(
    client: Result<Client, String>,
    model: &str,
    ask: &Ask,
    cancelled: &Arc<Mutex<bool>>,
    on_step: &dyn Fn(&str, String),
) -> Result<String, String> {
    let en = ask.en;
    let client = client?;
    let mut content: Vec<BetaContentBlockParam> =
        ask.photos.iter().map(|photo| BetaImageBlockParam::from_bytes(&photo.bytes, media_type(photo.mime)).into()).collect();
    content.push(BetaContentBlockParam::text(ask.prompt));
    // Мышление у новых моделей включено всегда; глубину задаёт `effort`.
    let mut params = MessageCreateParams::new(model, [BetaMessageParam::user(content)], 64_000)
        .system(ask.system)
        .output_config(BetaOutputConfig::new().effort(BetaEffortLevel::Medium));
    if has_fallbacks(model) {
        params = params.add_beta("server-side-fallback-2026-07-01").fallbacks(BetaFallbacksParam::Default);
    }
    if ask.web {
        params = params
            .add_tool(BetaWebSearchTool20260318::new().max_uses(8))
            .add_tool(BetaWebFetchTool20260318::new().max_uses(8));
    }

    wait(async {
        // Поиск идёт на стороне сервера; длинный ход он может приостановить — тогда продолжаем.
        for _ in 0..6 {
            let call = client.beta().messages().create_stream(&params).accumulate();
            let mut stream = tokio::select! {
                () = until_cancelled(cancelled) => return Err(stopped(en)),
                stream = call => stream.map_err(|e| claude_error(e, en))?,
            };
            loop {
                let event = tokio::select! {
                    () = until_cancelled(cancelled) => return Err(stopped(en)),
                    event = stream.try_next() => event.map_err(|e| claude_error(e, en))?,
                };
                let Some(event) = event else { break };
                if !matches!(event, BetaMessageStreamEvent::ContentBlockStop(_)) {
                    continue;
                }
                let last = stream.message_so_far().and_then(|message| message.content.last());
                if let Some(BetaContentBlock::ServerToolUse(call)) = last {
                    if let Some(query) = call.input["query"].as_str() {
                        on_step("search", query.to_owned());
                    } else if let Some(url) = call.input["url"].as_str() {
                        on_step("read", host(url));
                    }
                }
            }
            let message = stream.final_message().await.map_err(|e| claude_error(e, en))?;
            match message.stop_reason {
                Some(BetaStopReason::PauseTurn) => {
                    if let Some(container) = &message.container {
                        params = params.container(&container.id);
                    }
                    params = params.add_message(message);
                }
                Some(BetaStopReason::Refusal) => {
                    return Err(tr(en, "Claude отказался отвечать на этот запрос", "Claude declined this request").into());
                }
                Some(BetaStopReason::MaxTokens) => {
                    return Err(tr(en, "ответ оборвался: он оказался слишком длинным", "The answer was cut off: it was too long").into());
                }
                _ => return Ok(message.text()),
            }
        }
        Err(tr(en, "Claude не закончил ответ", "Claude did not finish the answer").into())
    })
}

/// Клиент Claude: сохранённый ключ, а без него — вход из окружения (переменные или `ant auth login`).
pub fn claude_client(key: Option<String>, en: bool) -> Result<Client, String> {
    let made = match key {
        Some(key) => Client::new(key).map_err(|e| e.to_string()),
        None => Client::from_env().map_err(|e| e.to_string()),
    };
    made.map_err(|e| format!("{}: {}", tr(en, "нет ключа Claude — добавьте его в настройках", "No Claude key — add one in Settings"), short(&e, 200)))
}

fn host(url: &str) -> String {
    url.split("://").nth(1).unwrap_or(url).split('/').next().unwrap_or("").trim_start_matches("www.").to_owned()
}

// ---------- сервисы «как у OpenAI» ----------

fn http(en: bool) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(20))
        .timeout(Duration::from_secs(600))
        .build()
        .map_err(|e| format!("{}: {e}", tr(en, "не удалось подготовить соединение", "could not prepare the connection")))
}

fn endpoint(base: &str, path: &str) -> String {
    format!("{}/{path}", base.trim().trim_end_matches('/'))
}

/// Текст ошибки из ответа сервиса: у большинства он лежит в `error.message`.
fn service_error(status: reqwest::StatusCode, body: &str, en: bool) -> String {
    let detail = serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|v| v["error"]["message"].as_str().or(v["error"].as_str()).or(v["message"].as_str()).map(str::to_owned))
        .unwrap_or_else(|| body.to_owned());
    let hint = match status.as_u16() {
        401 | 403 => tr(en, "ключ не подошёл", "the key was rejected"),
        404 => tr(en, "адрес или модель не найдены", "address or model not found"),
        429 => tr(en, "превышен лимит запросов или закончились средства", "rate limit reached or out of credit"),
        _ => tr(en, "сервис вернул ошибку", "the service returned an error"),
    };
    format!("{hint} ({}): {}", status.as_u16(), short(&detail, 300))
}

fn connect_error(error: &reqwest::Error, en: bool) -> String {
    if error.is_timeout() {
        return tr(en, "сервис не ответил вовремя", "the service did not answer in time").into();
    }
    if error.is_builder() {
        return tr(en, "адрес сервиса или ключ записаны с ошибкой", "the service address or the key is malformed").into();
    }
    if error.is_connect() {
        return tr(en, "не удалось подключиться: проверьте адрес и что сервис запущен", "could not connect: check the address and that the service is running")
            .into();
    }
    format!("{}: {}", tr(en, "ошибка соединения", "connection error"), short(&error.to_string(), 200))
}

/// Спрашивает сервис с интерфейсом «как у OpenAI» (`POST <адрес>/chat/completions`).
pub fn ask_openai(base: &str, key: Option<&str>, model: &str, ask: &Ask, cancelled: &Arc<Mutex<bool>>) -> Result<String, String> {
    use base64::Engine;
    let en = ask.en;
    let user: Value = if ask.photos.is_empty() {
        json!(ask.prompt)
    } else {
        let mut parts: Vec<Value> = ask
            .photos
            .iter()
            .map(|photo| {
                let data = base64::engine::general_purpose::STANDARD.encode(&photo.bytes);
                json!({"type": "image_url", "image_url": {"url": format!("data:{};base64,{data}", photo.mime)}})
            })
            .collect();
        parts.push(json!({"type": "text", "text": ask.prompt}));
        json!(parts)
    };
    let body = json!({
        "model": model,
        "stream": false,
        "messages": [{"role": "system", "content": ask.system}, {"role": "user", "content": user}],
    });
    let client = http(en)?;
    let mut request = client.post(endpoint(base, "chat/completions")).json(&body);
    if let Some(key) = key {
        request = request.bearer_auth(key);
    }
    wait(async {
        let exchange = async {
            let response = request.send().await.map_err(|e| connect_error(&e, en))?;
            let status = response.status();
            let text = response.text().await.map_err(|e| connect_error(&e, en))?;
            Ok::<_, String>((status, text))
        };
        let (status, text) = tokio::select! {
            () = until_cancelled(cancelled) => return Err(stopped(en)),
            done = exchange => done?,
        };
        if !status.is_success() {
            return Err(service_error(status, &text, en));
        }
        let reply: Value = serde_json::from_str(&text)
            .map_err(|_| format!("{}: {}", tr(en, "непонятный ответ сервиса", "unexpected service reply"), short(&text, 200)))?;
        let content = &reply["choices"][0]["message"]["content"];
        // Обычно это строка; часть сервисов отдаёт список кусков текста.
        let answer = match content {
            Value::String(text) => text.clone(),
            Value::Array(parts) => parts.iter().filter_map(|part| part["text"].as_str()).collect::<Vec<_>>().join(""),
            _ => String::new(),
        };
        if answer.trim().is_empty() {
            return Err(tr(en, "ИИ вернул пустой ответ", "The AI returned an empty answer").into());
        }
        Ok(answer)
    })
}

/// Список моделей сервиса (`GET <адрес>/models`), по алфавиту.
pub fn openai_models(base: &str, key: Option<&str>, en: bool) -> Result<Vec<String>, String> {
    let client = http(en)?;
    let mut request = client.get(endpoint(base, "models")).timeout(Duration::from_secs(30));
    if let Some(key) = key {
        request = request.bearer_auth(key);
    }
    wait(async {
        let response = request.send().await.map_err(|e| connect_error(&e, en))?;
        let status = response.status();
        let text = response.text().await.map_err(|e| connect_error(&e, en))?;
        if !status.is_success() {
            return Err(service_error(status, &text, en));
        }
        let reply: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        let list = reply["data"].as_array().or(reply["models"].as_array()).or(reply.as_array());
        let mut names: Vec<String> = list
            .into_iter()
            .flatten()
            .filter_map(|item| item["id"].as_str().or(item["name"].as_str()).or(item.as_str()))
            .map(str::to_owned)
            .collect();
        names.sort();
        names.dedup();
        Ok(names)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    /// Одноразовый сервер: отвечает заданным текстом и возвращает полученный запрос.
    fn serve_once(status: &'static str, reply: &'static str) -> (String, std::thread::JoinHandle<String>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("порт");
        let base = format!("http://{}/v1", listener.local_addr().expect("адрес"));
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("соединение");
            let mut seen = Vec::new();
            let mut chunk = [0u8; 4096];
            loop {
                let n = stream.read(&mut chunk).expect("чтение");
                seen.extend_from_slice(&chunk[..n]);
                let text = String::from_utf8_lossy(&seen);
                let Some(head_end) = text.find("\r\n\r\n") else { continue };
                let length = text
                    .lines()
                    .find_map(|line| line.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap_or(0)))
                    .unwrap_or(0);
                if n == 0 || seen.len() >= head_end + 4 + length {
                    break;
                }
            }
            let answer = format!("HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{reply}", reply.len());
            stream.write_all(answer.as_bytes()).expect("ответ");
            String::from_utf8_lossy(&seen).into_owned()
        });
        (base, handle)
    }

    fn ask<'a>(photos: &'a [Photo]) -> Ask<'a> {
        Ask { system: "система", prompt: "вопрос", photos, web: false, en: false }
    }

    #[test]
    fn openai_compatible_request_and_answer() {
        let (base, server) = serve_once("200 OK", r#"{"choices":[{"message":{"role":"assistant","content":"готово"}}]}"#);
        let photos = [Photo { bytes: vec![1, 2, 3], mime: "image/png" }];
        let answer = ask_openai(&base, Some("sk-test"), "m1", &ask(&photos), &Arc::default()).expect("ответ");
        assert_eq!(answer, "готово");
        let request = server.join().expect("сервер");
        assert!(request.starts_with("POST /v1/chat/completions"));
        assert!(request.to_ascii_lowercase().contains("authorization: bearer sk-test"));
        assert!(request.contains(r#""model":"m1""#) && request.contains("data:image/png;base64,AQID"));
    }

    #[test]
    fn openai_compatible_error_is_readable() {
        let (base, server) = serve_once("401 Unauthorized", r#"{"error":{"message":"bad key"}}"#);
        let error = ask_openai(&base, None, "m1", &ask(&[]), &Arc::default()).expect_err("ошибка");
        assert!(error.contains("ключ не подошёл") && error.contains("bad key"), "{error}");
        let request = server.join().expect("сервер");
        assert!(!request.to_ascii_lowercase().contains("authorization:"));
    }

    #[test]
    fn models_are_listed_and_sorted() {
        let (base, server) = serve_once("200 OK", r#"{"data":[{"id":"b"},{"id":"a"},{"id":"b"}]}"#);
        assert_eq!(openai_models(&base, None, false).expect("список"), ["a", "b"]);
        assert!(server.join().expect("сервер").starts_with("GET /v1/models"));
    }

    /// Поток событий ответа Claude: один текстовый блок и причина остановки.
    fn claude_events(text: &str, stop: &str) -> Vec<(&'static str, Value)> {
        let message = json!({"id": "msg_1", "type": "message", "role": "assistant", "model": "claude-opus-5-6", "content": [],
            "stop_reason": null, "stop_sequence": null, "usage": {"input_tokens": 1, "output_tokens": 1}});
        vec![
            ("message_start", json!({"type": "message_start", "message": message})),
            ("content_block_start", json!({"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}})),
            ("content_block_delta", json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": text}})),
            ("content_block_stop", json!({"type": "content_block_stop", "index": 0})),
            ("message_delta", json!({"type": "message_delta", "delta": {"stop_reason": stop, "stop_sequence": null}, "usage": {"output_tokens": 2}})),
            ("message_stop", json!({"type": "message_stop"})),
        ]
    }

    #[test]
    fn claude_request_and_answer() {
        let api = anthropic::transport::mock::MockHttpClient::new();
        api.push_events(claude_events("готово", "end_turn"));
        let photos = [Photo { bytes: vec![1, 2, 3], mime: "image/jpeg" }];
        let request = Ask { system: "система", prompt: "вопрос", photos: &photos, web: true, en: false };
        let answer = ask_claude(Ok(api.client()), "claude-opus-5-6", &request, &Arc::default(), &|_, _| {}).expect("ответ");
        assert_eq!(answer, "готово");
        let sent = api.last_request();
        let body = sent.json();
        assert_eq!(body["model"], "claude-opus-5-6");
        assert_eq!(body["system"], "система");
        assert_eq!(body["stream"], true);
        assert_eq!(body["fallbacks"], "default");
        assert_eq!(body["output_config"]["effort"], "medium");
        let tools: Vec<&str> = body["tools"].as_array().expect("tools").iter().filter_map(|t| t["type"].as_str()).collect();
        assert_eq!(tools, ["web_search_20260318", "web_fetch_20260318"]);
        let content = &body["messages"][0]["content"];
        assert_eq!(content[0]["source"]["media_type"], "image/jpeg");
        assert_eq!(content[1]["text"], "вопрос");
        assert!(sent.header("anthropic-beta").is_some_and(|v| v.contains("server-side-fallback-2026-07-01")));
    }

    #[test]
    fn claude_refusal_and_plain_text_request() {
        let api = anthropic::transport::mock::MockHttpClient::new();
        api.push_events(claude_events("", "refusal"));
        let request = Ask { system: "с", prompt: "в", photos: &[], web: false, en: false };
        let error = ask_claude(Ok(api.client()), "claude-haiku-5-5", &request, &Arc::default(), &|_, _| {}).expect_err("отказ");
        assert!(error.contains("отказался"), "{error}");
        let body = api.last_request().json();
        // Без сети инструментов нет; у этой модели сервер не умеет передавать запрос другой.
        assert!(body.get("tools").is_none() && body.get("fallbacks").is_none());
    }

    #[test]
    fn malformed_key_gives_a_clear_error() {
        let error = ask_openai("http://127.0.0.1:9/v1", Some("ключ"), "m1", &ask(&[]), &Arc::default()).expect_err("ошибка");
        assert!(error.contains("с ошибкой"), "{error}");
    }

    #[test]
    fn key_slot_depends_on_the_address() {
        assert_eq!(openai_slot("https://api.openai.com/v1"), "openai:api.openai.com");
        assert_eq!(openai_slot("http://localhost:11434/v1/"), "openai:localhost:11434");
    }

    #[test]
    fn keys_fall_back_to_a_private_file() {
        let dir = std::env::temp_dir().join(format!("fluxboard-keys-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("каталог");
        let mut keys = BTreeMap::new();
        keys.insert("openai:x".to_owned(), "k".to_owned());
        write_file_keys(&dir, &keys).expect("запись");
        assert_eq!(file_keys(&dir).get("openai:x").map(String::as_str), Some("k"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(keys_file(&dir)).expect("файл").permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        write_file_keys(&dir, &BTreeMap::new()).expect("очистка");
        assert!(!keys_file(&dir).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

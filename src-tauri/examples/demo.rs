//! Пишет демо-доску в файл проектов (приложение должно быть закрыто):
//! `cargo run -p fluxboard --example demo -- <путь к файлу>`
//! Затем: `FLUXBOARD_FILE=<путь к файлу> fluxboard`.

use fluxboard_lib::demo;
use fluxboard_store::{PersistentSession, Store};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args().nth(1).ok_or("нужен путь к файлу проектов")?;
    let project = Store::open(&path)?.create_project(demo::TITLE)?;
    let mut session = PersistentSession::open_project(&path, project.id)?;
    session.apply(serde_json::from_value(demo::board())?, "demo")?;
    session.close()?;
    println!("проект «{}» создан в {path}", project.title);
    Ok(())
}

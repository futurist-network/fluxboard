# Fluxboard

Большое полотно, которое ИИ собирает по запросу в чате: ищет в сети, читает сайты, делает снимки страниц и раскладывает итог карточками по этапам. Числа и формулы со сценариями — один из видов карточек.

Автор — Futurist Network.

## Скачать

Последняя версия — на странице [Releases](https://github.com/futurist-network/fluxboard/releases/latest).

| Система | Файл |
|---|---|
| Windows | [установщик .exe](https://github.com/futurist-network/fluxboard/releases/download/v0.1.0/Fluxboard_0.1.0_x64-setup.exe) · [.msi](https://github.com/futurist-network/fluxboard/releases/download/v0.1.0/Fluxboard_0.1.0_x64_en-US.msi) |
| macOS, Apple Silicon | [.dmg](https://github.com/futurist-network/fluxboard/releases/download/v0.1.0/Fluxboard_0.1.0_aarch64.dmg) |
| macOS, Intel | [.dmg](https://github.com/futurist-network/fluxboard/releases/download/v0.1.0/Fluxboard_0.1.0_x64.dmg) |
| Linux | [.deb](https://github.com/futurist-network/fluxboard/releases/download/v0.1.0/Fluxboard_0.1.0_amd64.deb) · [.rpm](https://github.com/futurist-network/fluxboard/releases/download/v0.1.0/Fluxboard-0.1.0-1.x86_64.rpm) · [.AppImage](https://github.com/futurist-network/fluxboard/releases/download/v0.1.0/Fluxboard_0.1.0_amd64.AppImage) |

Установщики не подписаны: Windows и macOS при первом запуске покажут предупреждение — его нужно подтвердить вручную.

## Что внутри

- **Полотно** — 60 видов блоков в девяти группах: заметки, ссылки, таблицы, диаграммы, задачи, канбан, SWOT, схемы, карты, макеты устройств, этапы.
- **Чат с ИИ** — подключение у каждого своё и выбирается в настройках: Claude Code на этом компьютере, Claude по ключу API, любой сервис с интерфейсом «как у OpenAI» (OpenAI, OpenRouter, Gemini, Groq, DeepSeek, Mistral, локальные Ollama и LM Studio) или своя команда.
- **Фото** — приложите снимки к запросу скрепкой, вставкой Ctrl+V или перетаскиванием: ИИ посмотрит их, подпишет и положит в подходящие этапы. Ctrl+V вне чата кладёт картинку прямо на полотно.
- **Значок в трее** — щелчок показывает или прячет окно, в меню «Открыть» и «Выход».
- **Работа с карточками** — правка текста двойным щелчком прямо на карточке, копирование и дублирование (Ctrl+C / Ctrl+V / Ctrl+D), меню по правой кнопке, выравнивание выделенного, подписи на стрелках, поиск по доске (Ctrl+F).
- **Файл** — снимок доски в PNG, сохранение проекта в один файл с картинками и открытие его на другом компьютере.
- **История** — каждое изменение записано, любое можно отменить, к любому моменту можно вернуться или ответвить от него проект.
- **Языки** — русский и английский.

## Подключение ИИ

Ключей и чужих входов в приложении нет: каждый подключает свой ИИ в «Настройки → ИИ». Там же кнопка «Проверить подключение».

| Подключение | Что нужно | Поиск в сети |
|---|---|---|
| Claude Code | установленная программа `claude` и вход в неё | да |
| Claude по ключу | ключ API из Claude Console | да |
| Другой ИИ | адрес сервиса «как у OpenAI», модель и ключ (локальным ключ не нужен) | нет |
| Своя команда | любая команда: запрос на входе, JSON на выходе | зависит от команды |

Ключи хранятся в хранилище паролей системы (если его нет — в файле с доступом только для владельца) и не попадают в файлы проектов. Без ИИ полотно, карточки, формулы и экспорт работают как обычно.

## Запуск из исходников

Нужны [Rust](https://rustup.rs), Node.js 22+ и [системные библиотеки Tauri](https://tauri.app/start/prerequisites/).

```
npm ci
npm run tauri dev
```

Сборка установщика под текущую систему: `npm run tauri build`.

## Демо-доска

На пустом полотне есть кнопка «Открыть демо-доску» (она же в меню «Файл»). То же из терминала:

```
cargo run -p fluxboard --example demo -- demo.fluxboard
FLUXBOARD_FILE=demo.fluxboard npm run tauri dev
```

Переменная `FLUXBOARD_FILE` подменяет файл с проектами, свои доски при этом не затрагиваются.

## Сборка под Linux, Windows и macOS

Установщики собирает GitHub Actions (`.github/workflows/release.yml`):

```
git tag v0.1.0
git push origin v0.1.0
```

Через несколько минут во вкладке Releases появится черновик релиза с файлами `.deb`, `.rpm`, `.AppImage`, `.msi`, `.exe` и `.dmg` (Apple Silicon и Intel). Номер версии берётся из `src-tauri/tauri.conf.json`.

Сборки не подписаны: Windows и macOS при первом запуске покажут предупреждение.

## Устройство

| Каталог | Что в нём |
| --- | --- |
| `crates/fluxboard-core` | документ полотна и операции над ним |
| `crates/fluxboard-expr` | разбор и вычисление формул |
| `crates/fluxboard-graph` | граф зависимостей и пересчёт значений |
| `crates/fluxboard-store` | хранение в SQLite: снимок и журнал операций |
| `src-tauri` | оболочка приложения, ИИ, раскладка |
| `src` | интерфейс на React |

## Проверки

```
npm run build
node scripts/check-i18n.mjs
cargo test --workspace
```

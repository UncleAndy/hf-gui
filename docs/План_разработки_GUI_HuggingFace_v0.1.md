# План разработки GUI Hugging Face («HF GUI») v0.1

> **For agentic workers:** REQUIRED SUB-SKILL: superpowers:subagent-driven-development (recommended) или superpowers:executing-plans. Шаги используют синтаксис `- [ ]` для отслеживания.

**Goal:** Desktop-приложение на Rust + GTK4 (libadwaita) для работы с Hugging Face Hub через родной CLI-клиент `hf`: поиск моделей, каталог загруженных моделей, менеджер загрузок, настройка системного каталога хранения.

**Architecture:** Единственный GTK-поток не блокируется; все вызовы `hf` выполняются в воркерских потоках (`std::thread`) и доставляют результаты в GTK-поток через `glib::MainContext::invoke_once`. Модуль `cli/` — единственная точка интеграции с `hf`; UI никогда не вызывает `hf` напрямую. Очередь загрузок и прогресс — в памяти (`DownloadManager`), состояние — в AppState. Состояние конфига сохраняется атомарно в TOML.

**Tech Stack:** Rust (edition 2021), gtk4-rs (`gtk4`), libadwaita (`adw`), serde/serde_json/toml/dirs, glib (channels → main context), std::thread. Без async-рантайма.

**Spec:** `docs/ТЗ_GUI_HuggingFace_v0.1.md`

---

## Global Constraints

- Только Linux; GTK4 + libadwaita; stable Rust.
- `hf` — единственный интерфейс к Hub. Никакого прямого HTTP.
- Никаких операций ввода-вывода в GTK-потоке; GUI остаётся отзывчивым.
- Все списочные/детальные команды `hf` вызываются с `--json`; парсинг по JSON, никогда human tables.
- `HF_HUB_DISABLE_UPDATE_CHECK=1` — env для всех `hf`-вызовов.
- Значение каталога по умолчанию: стандартный кэш `hf` (`HF_HOME`, иначе `~/.cache/huggingface`); выбор пользователя — через `--cache-dir`.
- Ошибки не приводят к panic; длинные операции отображаются как in-flight и допускают отмену.
- Токены и секреты не пишутся в лог и не показываются в UI.

## Review Focus

- **hf отсутствует в PATH** — приложение стартует, статус-бар показывает «hf CLI не найден», все hf-действия disabled, окно остаётся рабочим. (Задача 5.1)
- **hf медленно отвечает / недоступен** — search/download не блокирует GUI; spinner/indeterminate; новые запросы отменяют устаревшие процессы. (Задачи 3.1, 4.1)
- **Большой каталог (>1000 репозиториев)** — virtualized `GtkListView`, а не eager-заполнение; фильтр локальный. (Задача 2.3)
- **Схема JSON отличается от ожидаемой (старая/новая hf)** — serde с default-значениями; отсутствие полей → `None`; parse error → banner + пустая страница. (Задачи 1.2, 1.3)
- **Отмена загрузки в любой момент** — SIGTERM → SIGKILL через 5 с; статус «отменено»; UI не падает; temp-файлы hf не видны каталогу. (Задачи 4.1, 4.3)
- **Некорректный каталог (недоступный, без прав)** — валидация; выбор отклоняется с ошибкой; конфиг не меняется. (Задачи 1.4, 2.2)

---

## Фаза 0 — Каркас

### Задача 0.1: Cargo-проект с каркасом UI

**Files:**
- Create: `Cargo.toml`
- Create: `src/main.rs`, `src/app.rs`
- Create: `src/cli/mod.rs`, `src/cli/runner.rs`, `src/cli/hf.rs`, `src/cli/models.rs`
- Create: `src/ui/mod.rs`, `src/ui/sidebar.rs`, `src/ui/catalog.rs`, `src/ui/search.rs`, `src/ui/downloads.rs`, `src/ui/settings.rs`, `src/ui/widgets.rs`
- Create: `src/downloads.rs`, `src/config.rs`, `src/state.rs`

**Interfaces:**
- Produces: crate `hf-gui` (binary); `app::run()` — точка входа. Модули пустые, но компилябельны.

- [ ] **Шаг 1:** Создать Cargo.toml (имя `hf-gui`, edition 2021, bin) со списком deps.
- [ ] **Шаг 2:** Создать все файлы из таблицы; `main.rs` вызывает `app::run()`; `app.rs` создаёт `AdwApplication` + окно 900×620 с боковым меню (Каталог/Поиск/Загрузки/Настройки) и заглушками страниц.
- [ ] **Шаг 3:** Проверка: `cargo check` (0 ошибок), `cargo run` — окно открывается.
- [ ] **Шаг 4:** `git add <пути> && git commit -m "chore: каркас приложения"`

**Контрольный проход:** окно открывается, sidebar кликабельный, никаких ошибок при запуске.

---

## Фаза 1 — CLI-ядро

### Задача 1.1: `cli/runner.rs` — spawn/capture/kill/timeout

**Files:**
- Create: `src/cli/runner.rs`
- Test: `tests/fixtures/fake_hf.sh` (shell-скрипт: печатает фиксированный JSON, при вызове `download` — ждёт и выходит с ошибкой по `--sleep`)

**Interfaces:**
- Produces: `pub enum RunnerError { Io(io::Error), Timeout(Duration), Exit(i32), Spawn(io::Error) }`; `pub fn capture_stdout(cmd: &mut Command, timeout: Duration) -> Result<CapturedOutput, RunnerError>`; `pub fn capture_with_stderr(cmd: &mut Command, timeout: Duration) -> Result<CapturedProcess, RunnerError>` (stdout/stderr по отдельности).

- [ ] **Шаг 1 (красный тест):** написать unit-тест с `fake_hf.sh`: проверить, что capture_stdout возвращает stdout+код выхода, парсинг stderr; проверить, что timeout-kill работает (sleep 10 с + timeout 500 мс).
- [ ] **Шаг 2:** реализовать capture (Command::new, Stdio::piped, spawn, чтение stderr в отдельном потоке, wait_with_timeout, kill по истечении).
- [ ] **Шаг 3:** `cargo test` — зелёный.
- [ ] **Шаг 4:** commit `feat: CLI-runner spawn/capture/kill`.

### Задача 1.2: `cli/models.rs` — serde-типы с default-значениями и парсинг JSON

**Files:**
- Create: `src/cli/models.rs`
- Test: `tests/fixtures/search_models.json`, `tests/fixtures/cache_ls.json`

**Interfaces:**
- Produces: structs `ModelInfo`, `CacheEntry`, `DownloadTask` (см. ТЗ §4.5); `pub fn parse_search_json(&str) -> Result<Vec<ModelInfo>, ParseError>`; `pub fn parse_cache_json(&str) -> Result<Vec<CacheEntry>, ParseError>`.

- [ ] **Шаг 1 (красный тест):** unit-тесты парсинга фикстур: пустые поля → `None`, `missing_tags` → `vec![]`; битый JSON → `ParseError`.
- [ ] **Шаг 2:** реализовать serde-типы (`#[derive(Deserialize)]`, `#[serde(default)]`, `#[serde(rename_all = "camelCase")]` where needed) и функции парсинга.
- [ ] **Шаг 3:** `cargo test` — зелёный.
- [ ] **Шаг 4:** commit `feat: модели и парсеры JSON`.

### Задача 1.3: `cli/hf.rs` — типизированные обёртки над `hf`

**Files:**
- Create: `src/cli/hf.rs`

**Interfaces:**
- Consumes: `cli::runner::capture_with_stderr`, `cli::models::{parse_search_json, parse_cache_json, ModelInfo, CacheEntry}`.
- Produces: `pub struct HfClient { hf_bin: PathBuf, cache_dir: Option<PathBuf> }`; `impl HfClient`:
  - `search_models(&self, query: &str, limit: u32) -> Result<Vec<ModelInfo>, ClientError>`
  - `cache_list(&self) -> Result<Vec<CacheEntry>, ClientError>`
  - `model_info(&self, repo_id: &str) -> Result<ModelInfo, ClientError>`
  - `version(&self) -> Result<String, ClientError>`
  - `whoami(&self) -> Result<Option<String>, ClientError>` (`None` = не авторизован)
  - `download(&self, repo_id: &str, on_stderr: mpsc::Sender<String>) -> Result<PathBuf, ClientError>` (stream строк stderr в `on_stderr`; stdout — путь результата)
  - `cache_rm(&self, repo_id: &str) -> Result<(), ClientError>`
- `src/state.rs`: `HfStatus { Missing, Found { version: String }, Error(String) }`, `AppState { hf_status, auth: CliAuthState, cache_dir: Option<PathBuf>, config: Config }`.

- [ ] **Шаг 1 (красный тест):** написать тест с `fake_hf.sh`: `search_models` возвращает список; `cache_list` парсит фикстуру; `whoami` возвращает ник; `version` парится.
- [ ] **Шаг 2:** реализовать `HfClient` (конструирует команды с `--json`/`--cache-dir`/`--quiet`; аргументы как argv, не shell).
- [ ] **Шаг 3:** `cargo test` — зелёный.
- [ ] **Шаг 4:** commit `feat: типизированные обёртки над hf`.

### Задача 1.4: `config.rs` — конфиг и валидация каталога

**Files:**
- Create: `src/config.rs`
- Test: `tests/fixtures/` (нет); юнит-тесты с `tempfile`

**Interfaces:**
- Produces: `pub struct Config { cache_dir: Option<PathBuf>, default_concurrent_downloads: u32, last_search_query: Option<String> }`; `Config::load_or_default(path) -> Self`; `config.save(path) -> Result<(), io::Error>` (атомарно); `pub fn validate_cache_dir(path: &Path) -> Result<(), ValidationError>` (exists + writable probe); `Config::default_cache_dir()` (HF_HOME, иначе `~/.cache/huggingface`).

- [ ] **Шаг 1 (красный тест):** тест `validate_cache_dir`: (а) несуществующий путь → `ValidationError::NotFound`; (б) путь к файлу → `NotADirectory`; (в) существующая без записи → `NotWritable`; (г) существующая с записью → `Ok`. Тест `save`: запись → чтение → совпадение; `tempfile`.
- [ ] **Шаг 2:** реализовать `config.rs`.
- [ ] **Шаг 3:** `cargo test` — зелёный.
- [ ] **Шаг 4:** commit `feat: конфиг и валидация каталога`.

### Задача 1.5: `hf`-detect (`version`, `whoami`) на старте

**Files:**
- Modify: `src/state.rs`, `src/cli/hf.rs`
- Test: юнит-тест с `fake_hf.sh`

**Interfaces:**
- Produces: `HfStatus::detect(path: &Path) -> HfStatus`; `AppState::refresh_hf_status()`.

- [ ] **Шаг 1 (красный тест):** тест `HfStatus::detect("nonexistent")` → `Missing`; `detect("fake_hf")` → `Found { version: "test-1.0" }`.
- [ ] **Шаг 2:** реализовать detect (`hf --version` с таймаутом 5 с, извлечь версию из stdout).
- [ ] **Шаг 3:** `cargo test` — зелёный.
- [ ] **Шаг 4:** commit `feat: определение hf и whoami`.

**Контрольный проход (Фаза 1):** `cargo test` зелёный. `HfClient`, `config.rs`, `models.rs`, `runner.rs` покрыты юнит-тестами с fake_hf.

---

## Фаза 2 — Каталог и Настройки

### Задача 2.1: Окно + sidebar + статус-бар

**Files:**
- Modify: `src/app.rs`, `src/ui/sidebar.rs`, `src/ui/widgets.rs`

**Interfaces:**
- Produces: `app::run()` открывает окно с окном, sidebar (`GtkStack`), статус-бар (версия hf, whoami, выбранный каталог, in-flight загрузки).

- [ ] **Шаг 1:** реализовать контейнеры окна, stack-страниц, sidebar-акций.
- [ ] **Шаг 2:** реализовать статус-бар, который обновляется из `AppState` по кнопке «Обновить».
- [ ] **Шаг 3:** ручной тест: окно открывается, статус-бар показывает hf-статус.
- [ ] **Шаг 4:** commit `feat: окно и статус-бар`.

### Задача 2.2: Страница настроек (выбор каталога)

**Files:**
- Modify: `src/ui/settings.rs`, `src/config.rs`

**Interfaces:**
- Consumes: `config::validate_cache_dir`, `AppState`.
- Produces: страницу с файловым диалогом; `GtkFileDialog`, валидация, сохранение, сброс к дефолту, отмена с пояснением.

- [ ] **Шаг 1:** реализовать страницу (виджеты, диалог, поля состояния).
- [ ] **Шаг 2:** реализовать валидацию + `save`; при ошибке — баннер; состояние текущего каталога отображается.
- [ ] **Шаг 3:** ручной тест: выбор каталога → сохранение → `hf cache ls` использует его; выбор отсутствующего каталога → ошибка.
- [ ] **Шаг 4:** commit `feat: настройка каталога хранения`.

### Задача 2.3: Страница каталога

**Files:**
- Modify: `src/ui/catalog.rs`, `src/state.rs`

**Interfaces:**
- Consumes: `cli::hf::HfClient::cache_list`, `AppState`.
- Produces: страницу с virtualized `GtkListView`, фильтром по имени, 3 состояниями (загрузка/пусто/ошибка), кнопкой удаления с диалогом подтверждения и вызовом `cache_rm`.

- [ ] **Шаг 1:** реализовать layout, list, фильтр (text-search по id).
- [ ] **Шаг 2:** реализовать загрузку + состояния + удаление с подтверждением.
- [ ] **Шаг 3:** ручной тест: каталог показывает реальные модели; удаление работает.
- [ ] **Шаг 4:** commit `feat: страница каталога`.

**Контрольный проход (Фаза 2):** окно открывается, каталог показывает модели (если `hf` установлен), удаление работает, настройки сохраняют каталог.

---

## Фаза 3 — Поиск

### Задача 3.1: Страница поиска

**Files:**
- Modify: `src/ui/search.rs`, `src/state.rs`

**Interfaces:**
- Consumes: `cli::hf::HfClient::search_models`, `AppState`.
- Produces: страницу с полем ввода, debounce 300 мс, spinner, список `GtkListView` с бейджами, баннер ошибок, stale-отмена (процесс прежнего запроса завершается).

- [ ] **Шаг 1:** реализовать layout, input, debounce.
- [ ] **Шаг 2:** реализовать вызов и рендер результатов; бейджи: gated, pipeline-tag, downloads/likes.
- [ ] **Шаг 3:** stale-отмена: новый запрос убивает in-flight `hf models ls`.
- [ ] **Шаг 4:** ручной тест: набран запрос → результаты; переключение запроса отменяет старый.
- [ ] **Шаг 5:** commit `feat: страница поиска`.

**Контрольный проход (Фаза 3):** поиск показывает реальные результаты.

---

## Фаза 4 — Менеджер загрузок

### Задача 4.1: `DownloadManager`

**Files:**
- Modify: `src/downloads.rs`, `src/state.rs`
- Test: `tests/fixtures/fake_hf.sh` (новый под-режим `download`)

**Interfaces:**
- Produces: `struct DownloadManager { queue: VecDeque<DownloadTask>, max_concurrent: u32, running: HashMap<String, ChildGuard> }`; `fn enqueue(&mut self, repo_id: String)`; `fn cancel(&mut self, task_id: &str) -> bool`; `fn poll(&mut self, state: &mut AppState, events: mpsc::Sender<StateEvent>)` — всем задачам доставляет события.

- [ ] **Шаг 1 (красный тест):** юнит-тест: `enqueue` + `poll` → задача уходит в running (через fake_hf); `cancel` → задача переходит в `Cancelled`.
- [ ] **Шаг 2:** реализовать `poll` (запускает доступную задачу, проверяет завершение по kill/wait).
- [ ] **Шаг 3:** `cargo test` — зелёный.
- [ ] **Шаг 4:** commit `feat: DownloadManager`.

### Задача 4.2: Прогресс парсинг stderr

**Files:**
- Modify: `src/downloads.rs`
- Test: `tests/fixtures/tqdm_lines.txt` (tqdm-подобные строки)

**Interfaces:**
- Produces: `fn parse_tqdm_line(&str) -> Option<(f64, Option<(u64, u64)>)>` (pct, bytes); `fn progress_from_stderr(line: &str) -> ProgressEvent`.

- [ ] **Шаг 1 (красный тест):** юнит-тест фикстур tqdm-строк → правильно извлекается процент.
- [ ] **Шаг 2:** реализовать парсинг.
- [ ] **Шаг 3:** `cargo test` — зелёный.
- [ ] **Шаг 4:** commit `feat: парсинг tqdm-прогресса`.

### Задача 4.3: Страница загрузок + кнопки «Скачать»

**Files:**
- Modify: `src/ui/downloads.rs`, `src/ui/search.rs`, `src/ui/catalog.rs`

**Interfaces:**
- Consumes: `DownloadManager`, `cli::hf::HfClient::download`, `parse_tqdm_line`.
- Produces: страницу загрузок (список tasks, прогресс, отмена, очистка завершённых); кнопка «Скачать» на карточке поиска и в каталоге.

- [ ] **Шаг 1:** реализовать страницу и кнопки.
- [ ] **Шаг 2:** кнопка «Скачать» в search/catalog → `DownloadManager::enqueue`; прогресс отображается.
- [ ] **Шаг 3:** после завершения задачи — обновление каталога.
- [ ] **Шаг 4:** ручной тест: скачивание реальной модели (маленькой), прогресс, отмена.
- [ ] **Шаг 5:** commit `feat: менеджер загрузок`.

**Контрольный проход (Фаза 4):** реальная загрузка работает; прогресс отображается (или indeterminate); отмена работает; каталог обновляется.

---

## Фаза 5 — Сборка и приёмка

### Задача 5.1: Статус-бар + баннеры

**Files:**
- Modify: `src/ui/widgets.rs`, `src/app.rs`

**Interfaces:**
- Produces: статус-бар (версия hf, auth, каталог, in-flight загрузки); баннеры (hf отсутствует, ошибка операции, предупреждение об отмене).

- [ ] **Шаг 1:** реализовать статус-бар + баннеры.
- [ ] **Шаг 2:** ручной тест: статус-бар корректно показывает состояние.
- [ ] **Шаг 3:** commit `feat: статус-бар и баннеры`.

### Задача 5.2: Приёмка и README

**Files:**
- Create: `README.md`
- Modify: `docs/` (отметить версию)

**Interfaces:**
- Produces: README с кратким описанием, требованием hf, инструкцией установки и запуска; `docs/` с обоими версиями.

- [ ] **Шаг 1:** README.
- [ ] **Шаг 2:** ручная приёмка по всем критериям §8 ТЗ: A1–A9.
- [ ] **Шаг 3:** commit `docs: README и приёмка`.

**Контрольный проход (Фаза 5):** статус-бар корректен, README написан, проверка по критериям приёмки пройдена.

---

## Self-review: spec → task mapping

| ТЗ | Задача |
|---|---|
| §3.1 отзывчивость (нет блокировки GUI) | 0.1, 1.1, 2.1 (UI off main), 4.1 (in-flight), 4.3 (UI) |
| §3.2 запуск/проверка | 1.5, 2.1 |
| §3.3 поиск | 3.1 |
| §3.4 каталог | 2.3 |
| §3.5 каталог хранения | 1.4, 2.2 |
| §3.6 настройки | 2.2 |
| §3.7 статус hf | 1.5, 5.1 |
| §3.8 менеджер загрузок | 4.1, 4.2, 4.3 |
| §4.1 потоки | 1.1, 4.1 |
| §4.2 структура | 0.1 |
| §4.3 контракт hf | 1.3 |
| §4.4 конфиг | 1.4 |
| §4.5 serde-типы | 1.2 |
| §4.7 таймауты | 1.1, 1.5 |
| §8 приёмка | 5.2 |
| Review Focus | 5.1 (hf missing), 3.1 (stale-cancel), 2.3 (virtualized), 1.2/1.3 (lenient), 4.1 (cancel), 1.4/2.2 (dir validation) |

**Review Focus coverage:** каждое из 6 условий Review Focus покрыто тестом или ручной проверкой в соответствующей фазе.

## Что не фиксируется здесь

- Точная версия минимального hf — определяется при первом запуске с реальным hf; фиксация — в README или в §6 ТЗ.
- План упаковки (.deb, AppImage, flake.nix) — отдельная задача вне этого плана.
- Детализация pipeline-tag/gated-флагов в UI — в фазе 3 при реальном `--json`-выводе.

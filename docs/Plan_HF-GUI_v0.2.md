# HF-GUI Roadmap: Covering `hf` CLI Capabilities (v0.2)

> **Status:** planned, not started. Analysis date: 2026-12-28.
> **Contract source:** `hf 1.16.0` (`python3Packages.huggingface-hub`), actual `--help`/`--json` output in the environment. PyPI already has 2.8.0; pin the contract to 1.16.0 and keep parsers tolerant of new/missing fields.
> **Principle:** the only interface to the Hub is the `hf` CLI (argv, no shell); the app makes no direct HTTP calls.

**Goal:** extend HF-GUI from "search/download models + flat local catalog" to a subdirectory-aware local catalog and GUI coverage of every `hf 1.16.0` command group: models, datasets, spaces, repository files, downloads/uploads, cache, auth, repository management, discussions/PRs, collections, webhooks, papers, Inference Endpoints, Jobs, Buckets/Sync, and CLI service commands.

**Architecture:** keep the existing design — the GTK thread never blocks, `hf` calls run on `std::thread`, events return to GTK via a channel + `glib::timeout_add_local`; `cli/` remains the only integration point. Extend `cli/` with typed wrappers and models per command group, add a shared long-running operation manager (downloads/uploads/logs/sync/jobs), and shared UI components (virtualized lists, Markdown card view, log viewer, confirmations).

**Tech Stack:** Rust 2021, gtk4 0.11, libadwaita 0.9, serde/serde_json/toml, ureq/resvg (for README images only), std::thread + mpsc.

**Current state (verified in code):**
- Pages: Catalog (flat local scan of `<root>/<author>/<model>`, no nested subdirectories; Phase 0 changes the new layout to `<root>/<subdir>/<model>.<author>`), Search (only `hf models ls --search <q> --limit 50 --json`), Downloads (models, `--local-dir`, progress/pause/resume, concurrency 1–3), Settings (storage dir, concurrency, HF_TOKEN in `secrets.toml`).
- README: double-click, `hf download <id> README.md --local-dir <tmp>`, native renderer (tables, images, Ctrl+± zoom, 95% width).
- Auth: app stores its token in `secrets.toml` and passes `HF_TOKEN` to every `hf` call; status via `hf auth whoami --json`.
- Catalog/status: `hf --version`, `hf auth whoami`, local filesystem walk; `hf cache ls` is not used (downloads go to `--local-dir`, not the HF cache).

---

## 1. `hf 1.16.0` inventory and current GUI coverage

### 1.1 Currently covered

| `hf` command | Use in HF-GUI |
|---|---|
| `hf --version` | status bar, environment check |
| `hf auth whoami --json` | auth status |
| `hf models ls --search <q> --limit 50 --json` | Search page |
| `hf download <id> README.md --local-dir <tmp> --quiet` | README window |
| `hf download <id> --local-dir <root>/<author>/<model>` | Downloads (models, no extra options) |
| `hf models ls <id> --recursive --json` | total repo size only, for paused-download progress |

### 1.2 Not covered (all `hf` groups)

| Group | `hf 1.16.0` capabilities | Coverage | GUI location / phase |
|---|---|---|---|
| `models` | `ls` (filters `--search/--author/--filter/--num-parameters/--sort/--limit/--expand`, files `--recursive/--tree/--revision`), `info` (+`--revision/--expand`), `card` (`--metadata/--text`, `--json`) | partial (`ls --search`, `ls -R` for size) | Hub → Models; repo detail page (P2) |
| `datasets` | `ls` (filters/sorts/expand, files), `info`, `card`, `leaderboard` (`--limit`), `parquet` (`--subset/--split`), `sql` (DuckDB query) | none | Hub → Datasets (P5) |
| `spaces` | `ls`, `search` (`--filter/--sdk/--include-non-running/--description/--limit`), `info`, `card`, `logs` (`--build`, `--follow`), `pause`, `restart` (`--factory-reboot`), `dev-mode` (`--stop`), `hot-reload` (`--local-file`, skip-checks/summary), `settings` (`--sleep-time/--hardware`), `secrets/variables/volumes`, `hardware` | none | Hub → Spaces (P5) |
| `download` | `--type model/dataset/space`, `--revision`, `--include/--exclude`, `--local-dir`/`--cache-dir`, `--force-download`, `--dry-run`, `--max-workers`, `--token`, `--format/--json/-q` | partial (models only into `--local-dir`, no filters/revision) | Downloads → task options (P3) |
| `upload` | file/folder, `--type`, `--revision`, `--private`, `--include/--exclude/--delete`, `--commit-message/--commit-description`, `--create-pr`, `--every`, `--token` | none | Uploads / repo detail page (P3) |
| `upload-large-folder` | resumable upload, `--type`, `--revision`, `--private`, `--include/--exclude`, `--num-workers`, `--no-report`, `--no-bars` | none | Uploads (P3) |
| `repos` | `create` (type, space-sdk, private/public/protected, resource-group/region/flavor/storage/sleep/secrets/env), `delete` (`--missing-ok`), `delete-files` (patterns, revision, commit, `--create-pr`), `duplicate`, `move`, `settings` (`--private/--public/--gated/--protected`), `branch create/delete`, `tag create/delete/list` | none | Repo detail → Settings/Files/Branches (P4) |
| `cache` | `ls` (`--revisions`, `--filter`, `--sort`, `--limit`, `--cache-dir`), `rm` (targets, `--dry-run`, `-y`), `prune` (`--dry-run`, `-y`), `verify` (repo/type/revision/cache-dir/local-dir, fail-on-missing/extra) | none (app scans its own local-dir tree — a different store) | HF Cache page + local library verification (P4) |
| `auth` | `whoami`, `token`, `list`, `login` (`--token`, `--add-to-git-credential`, `--force`), `logout --token-name`, `switch --token-name` | `whoami` only | Account/Auth page (P4) |
| `discussions` | `list` (`--author/--limit/--type`), `info`, `create` (`--title/--body/--body-file/--pr`), `comment`, `close`, `reopen`, `rename`, `diff`, `merge` | none | Repo detail → Discussions/PRs (P6) |
| `collections` | `list`, `info`, `create`, `update`, `delete`, `add-item`, `delete-item`, `update-item` | none | Collections page (P6) |
| `webhooks` | `list`, `info`, `create`, `update`, `delete`, `enable`, `disable` | none | Webhooks page (P6) |
| `papers` | `list` (`--date/--week/--month/--submitter/--sort/--limit`), `search`, `info`, `read` | none | Papers page + reuse Markdown window (P6) |
| `jobs` | `ps`, `run` (image/cwd/command, `--env-file/--secrets-file/--flavor/--timeout/--namespace`), `inspect`, `logs`, `cancel`, `stats`, `hardware`, `uv`; `scheduled run/ps/inspect/delete/suspend/resume/uv` | none | Jobs page (P7) |
| `endpoints` | `list`, `describe`, `deploy`, `update`, `delete`, `pause`, `resume`, `scale-to-zero`, `catalog list/deploy` | none | Inference Endpoints page (P7) |
| `buckets` / `sync` | `buckets list/info/create/delete/move/cp/remove (rm)/sync`; `hf sync` (local↔bucket, `--dry-run/--plan/--apply/--delete/--ignore-times/--ignore-sizes/--include/--exclude/--filter-from/--existing/--ignore-existing/--verbose`) | none | Buckets & Sync page (P7) |
| `env` / `version` / `update` | environment diagnostics, version, CLI update, completion | `--version` | Settings → About/Diagnostics (P8) |
| `skills` | `list`, `add`, `update`, `preview` | none | Settings → CLI Skills (P8, low priority) |
| `extensions` | `list`, `search`, `install`, `remove`, `exec` | none | Settings → CLI Extensions (P8, security warning) |

**Contract notes (verified on 1.16.0):**
- `hf models ls <id> -R --json` returns a file array with `path`, `size`, `tree_id`/`blob_id`, `last_commit{oid,title,date}`, `security{...}` — enough for a file browser and size display.
- `hf models info --json` returns `author/card_data/config/created_at/downloads/gated/last_modified/library_name/likes/pipeline_tag/private/safetensors/sha/siblings/...`; `ModelInfo` currently parses only a subset — extend it.
- `hf auth list --json` prints a human-readable line (`No access tokens found.`) instead of JSON when no tokens exist; `hf env --json` ignores `--json` and prints text. Such commands need text fallbacks.
- `hf models card <id> --text` (and `--metadata --json`) gets README/metadata without downloading a file to a temp dir — replace the current `fetch_readme` (or keep it as a fallback for older versions).
- `hf cache` operates on the HF cache (`HF_HOME`/`--cache-dir`), while the app's current library is `--local-dir` trees; these are different stores and must be separated in the UI rather than mixing commands.

---

## 2. Target architecture

### 2.1 CLI layer (`src/cli/`)

- `cli/hf.rs` — extend `HfClient`:
  - `run_json(args, timeout) -> Result<serde_json::Value, HfError>` (adds `--json`/`--format json` only for commands that support it; uses `base_hf_cmd`, `HF_TOKEN` env, `HF_HUB_DISABLE_UPDATE_CHECK=1`);
  - `run_text(args, timeout)`, `run_streaming(args, on_line, cancel)` for logs/upload/sync/jobs;
  - `run_command(args, timeout)` for mutations (`repos delete`, `cache rm`, `merge`, etc.) returning exit status/error.
- `cli/types.rs` (or extend `cli/models.rs` + new `cli/types_*.rs`) — serde types with `#[serde(default)]`:
  - `RepoType { Model, Dataset, Space }` → `--type model|dataset|space`;
  - `RepoRef { kind, id, revision }`;
  - extend `ModelInfo`: `created_at`, `last_modified`, `private`, `sha`, `library_name`, `safetensors.parameters`, `config.architectures/model_type`, `card_data`, `siblings`;
  - `DatasetInfo`, `SpaceInfo`, `RepoFile { path, size, last_commit, security }`;
  - `CacheEntryCli { id, type, size, accessed_at, modified_at, revisions, ... }` (pin the actual `hf cache ls --json` shape with a fixture);
  - `AuthTokenInfo`, `DiscussionInfo`, `CollectionInfo`, `WebhookInfo`, `PaperInfo`, `EndpointInfo`, `JobInfo`, `BucketEntry`, `SqlResult`, etc. — from actual JSON samples.
- Per-group wrappers (one file per group so `hf.rs` does not balloon):
  - `cli/models.rs` (models ls/info/card, files);
  - `cli/datasets.rs`, `cli/spaces.rs`, `cli/repos.rs`, `cli/cache.rs`, `cli/auth.rs`;
  - `cli/social.rs` (discussions, collections, webhooks);
  - `cli/papers.rs`, `cli/jobs.rs`, `cli/endpoints.rs`, `cli/buckets.rs`, `cli/meta.rs` (env/version/skills/extensions).
- All commands use argv only; no shell. Non-zero exit → `HfError` with the last meaningful stderr line; large JSON handled as a stream or with a cap.

### 2.2 Long-running operations (`src/ops.rs` + extend `downloads.rs`)

Currently only downloads are long-running. Full coverage needs a shared layer:
- `Operation { id, kind, title, status, progress: Option<f64>, log_tail, cancel_flag }`, `OperationKind { Download, Upload, UploadLargeFolder, Sync, SpaceLogs, JobLogs, ... }`.
- Extend `TransferTask` with `repo_type`, `revision`, `include/exclude`, `force`, `dry_run`, `max_workers`, `source_local`, `dest_subdir`, `path_in_repo`, `commit_message`, `create_pr`, `delete_patterns`; the UI provides a parameter form before enqueueing.
- Shared `OperationManager`: queue, concurrency (reuse 1–3), cancel (SIGTERM/SIGKILL via runner), history, GTK events (`OperationEvent` alongside/instead of `ManagerEvent`).
- Follow-logs (`spaces logs -f`, `jobs logs -f`): separate `LogStream` with an N-line buffer and a Stop button; one-shot commands (`jobs run`, `endpoints deploy`, `sync`): the same manager with log and status.
- Progress: `download` — current tqdm parser; `upload-large-folder`/`sync` — best-effort report parsing, indeterminate on failure; never invent percentages.

### 2.3 UI shell and reusable components

- **Navigation (sidebar, already resizable):** group entries:
  - **Hub:** Models, Datasets, Spaces, Papers;
  - **Local:** My Models, HF Cache, Downloads, Uploads;
  - **Repository:** detail page (opened from lists; tabs Overview / Files / README / Discussions / Settings);
  - **Infrastructure:** Endpoints, Jobs, Buckets;
  - **Organization:** Collections, Webhooks;
  - **Account:** Authorization;
  - **Settings:** storage dir, concurrency, cache, CLI diagnostics, Skills/Extensions.
  Implementation: `sidebar.rs` → section headers; `Stack` pages + `ui/repo_page.rs` for details (not just the README window).
- **Shared widgets** (create `ui/widgets.rs`):
  - virtualized lists (`gtk4::ListView`/`ColumnView` + `gio::ListStore`) for models/datasets/files/cache/discussions/logs so large catalogs stay fast (current lists use `Box`/`ListBox`);
  - error/success banners, confirm dialog (type the exact id for deletion), file/folder picker, filter row, tag chips;
  - result table (reuse/extract table rendering from `readme_view` for SQL/leaderboard/cache).
- **Markdown card** (generalize `ui/readme_view.rs`): window/tab with `title`, `base_url` (for relative images), `block_mode`; source — `hf models/datasets/spaces card --text`, `hf papers read`. Keep the current `hf download README.md --local-dir` fallback for models.
- **Log viewer** (`ui/log_view.rs`): monospace `TextView`/`GtkLabel` with follow, clear, copy, cancel button.
- **Forms** (`ui/forms.rs`): `RepoType/Sort/Hardware/SDK` combos, required-field validation, argv assembly in `cli/` (not in UI).
- **State/events:** `state.rs` — add request_id/operation events; async responses keyed by `RepoRef`/id so stale responses are dropped (as `search_id` does now).

### 2.4 Security and constraints

- Tokens never go to logs/UI; show `auth token` and Space secrets only on an explicit "show/copy" action, never log them.
- Destructive operations (`repos delete`, `cache rm/prune`, `delete-files`, `collections delete`, `webhooks delete`, `jobs cancel`, `endpoints delete`, `spaces restart`) require confirmation; deleting a repo/model requires typing the exact id.
- Paid/resource-consuming actions (`endpoints deploy/update`, `jobs run/scheduled`, `spaces settings --hardware`) show a cost/limit warning and explicit confirmation.
- Auth-required commands show a "token needed" banner with a link to the Account page on `NotAuthenticated`.
- Ignore unknown JSON fields; parse errors show a banner with a raw excerpt (no tokens); the list stays usable.
- Options introduced in newer `hf` releases must not break the UI: unknown fields/commands never panic; show the CLI version in About.

---

## 3. Phases and tasks

Estimates are rough person-days for one developer including tests; the order is the recommended priority (phases 5–8 can be reordered as desired; dependencies are noted).

### Phase 0 — Local catalog subdirectories (P0, ~2–3 days)

**Goal:** allow models to live in arbitrary nested subdirectories of the local storage root and ask the user which subdirectory to use when downloading a new model.

**Behavior:**
- The storage root (`cache_dir`, default `~/models`) keeps an arbitrary user folder tree. A model directory is `<root>/<relative_subdir>/<model>.<author>` (a single directory name carrying both model and author, e.g. `LLM/Qwen/Qwen2.5-7B-Instruct.Qwen`); an empty subdir means `<root>/<model>.<author>`. Future datasets/spaces reuse the same naming `<name>.<author>` with `repo_type` recorded in metadata.
- When the user clicks "Download" on a model that is not present in the local catalog, show a modal "Choose download folder" dialog **before** enqueueing: a tree/list of existing subdirectories under the root, breadcrumbs, a "New folder…" action (one or several levels, e.g. `LLM/Qwen`), an editable relative path, and a "Download here" button. Cancel must not enqueue anything.
- Remember the last used subdirectory per repo type as the default suggestion; add a setting "Ask for folder on new model" (default on). If the model already exists in any subdir, show its current path and offer "Resume/re-download here" or "Choose another folder" (explicit choice, no silent duplicates). Incomplete downloads always resume in the stored subdir. Reject a second active task for the same repo id unless the user explicitly chooses to replace it.
- Persist a metadata sidecar `<model_dir>/.hf-gui.json` (`schema`, `repo_id`, `repo_type`, `revision`, `dest_subdir`, `started_at`, `completed_at`) when a download task is enqueued/started, updated on completion/failure. The scanner uses the sidecar as the source of truth for the exact `author/model` id (dot-splitting `<model>.<author>` is ambiguous when names contain dots: use the last dot as a fallback, never as the primary source for new dirs). Legacy `<root>/<author>/<model>` directories without a sidecar remain recognized by the existing two-level heuristic; existing models are not moved automatically. Add an explicit "Migrate legacy layout" action (confirmation, move `<root>/<author>/<model>` → `<root>/<subdir>/<model>.<author>`, write sidecar) rather than silent migration.
- Catalog scanner: recursive walk of the storage root (skip hidden directories such as `.cache`/`.git` while still reading `.hf-gui.json` sidecars; protect against symlink loops), detect models by sidecar or legacy layout, compute size/date/last-modified, and detect `.incomplete` downloads. Catalog UI gets a subdirectory tree/breadcrumbs and a subdirectory filter; model cards show the local path/subdir. Downloads keep pause/resume/delete semantics (delete removes the model dir and its sidecar).
- Validation: accept only relative paths; reject absolute paths, `..` segments, empty/`.`, reserved names and symlink escapes; normalize separators and trim spaces; allow Unicode. Reject collisions where the target dir belongs to another repo (sidecar mismatch) with a clear message. Directory creation happens off the GTK thread (in the download worker or before spawn in a worker).
- Tests: path validation/normalization; scanner over nested/legacy/sidecar/incomplete trees; collision detection; fake-hf argv contains `--local-dir <root>/<subdir>/<model>.<author>`; headless-Wayland smoke of the dialog (open/cancel/confirm) and nested catalog listing; manual E2E: download a new model into `LLM/Qwen`, verify files/catalog/resume after cancel/delete.

**Files:**
- Modify: `src/config.rs` (`last_subdir`, `ask_subdir_on_new_model`), `src/storage.rs` (recursive scanner, sidecar, path validation), `src/downloads.rs` (`dest_subdir` in task, duplicate check), `src/ui/catalog_page.rs` (tree/breadcrumbs/filter), `src/ui/search_page.rs` and future `repo_page.rs` (invoke the dialog on Download), `src/ui/downloads_page.rs` (show subdir/full path), `src/ui/settings_page.rs`.
- Create: `src/ui/subdir_dialog.rs` (folder tree + "New folder…" + relative path input).
- Test: unit tests in `storage.rs`/`config.rs`, fake-hf/UI smoke, fixtures for nested local trees.

**Verification:** the dialog appears for new models only; Cancel queues nothing; files land in the chosen nested folder; nested models and legacy models are both listed; resume/delete work; path traversal and collisions are rejected; `cargo test` and smoke are green.

### Phase 1 — Foundation (P0, ~2–3 days)

**Goal:** prepare CLI types, shared UI components, and the operations layer without changing current behavior.

- **1.1.** `cli/hf.rs`: `run_json/run_text/run_streaming/run_command`; `RepoType`, `RepoRef`; tests for argv and timeout/cancel; keep existing `version/whoami/search_models/fetch_readme/spawn_download` working.
- **1.2.** `cli/models.rs`: extend `ModelInfo`, add `RepoFile`, `DatasetInfo`, `SpaceInfo`, `CacheEntryCli`, `AuthTokenInfo` (types + parsers with `serde(default)`); real 1.16.0 JSON fixtures in `tests/fixtures/` (models info/ls files, datasets info, spaces info/card, cache ls, auth list fallback, discussion/list, paper).
- **1.3.** `ui/widgets.rs`: `make_list_view` (virtualized list), `confirm_dialog`, `error_banner`, `file_picker`; no widget unit tests required, verify via headless-Wayland smoke.
- **1.4.** `ui/log_view.rs` and `ui/card_view` (extract shared code from `readme_view` or parameterize `readme_view` `show_loading`/`set_markdown` with a card source).
- **1.5.** `ops.rs`: `OperationManager`/`Operation` event skeleton; keep `downloads.rs` working and plug new operation kinds in through `OpKind`; status/queue tests (matching existing `downloads.rs` tests).
- **1.6.** `state.rs/app.rs`: operation events and request_id; card data source switch.
- **Verification:** `cargo test` green (current 65 + new parser/queue tests); app starts and old features still work; README window smoke unchanged.

### Phase 2 — Hub: models, filtered search, repo card and files (P1, ~4–6 days)

- **2.1.** `ui/search_page.rs` → unified search page with `models/datasets/spaces` tabs/selector; filters: `--search`, `--author`, `--filter` (multi-select tags), `--num-parameters` (models only, `min:6B,max:128B` string), `--sort`, `--limit`, `--expand` (for details); virtualized results showing downloads/likes/last_modified/private/gated/tags; debounce/cancel stale requests; buttons "Download", "Open", "README".
- **2.2.** `ui/repo_page.rs`: repository detail page (opened from Hub/local lists):
  - "Overview" tab: `hf <type> info <id> --json` (id, author, downloads, likes, created/modified, tags, private/gated, pipeline, library, safetensors parameters, sha, license/card metadata);
  - "Files" tab: `hf <type> ls <id> --recursive --json` (path/size/last_commit/security), tree/table, sort by size, file selection and "Download selected" (`--include` globs);
  - "README" tab: `hf models|datasets|spaces card <id> --text` via the shared Markdown viewer (fallback `download README.md`), "Show metadata" button (`card --metadata --json`);
  - "Discussions" and "Settings/Branches" tabs are wired in P4/P6.
- **2.3.** Model search/details: `hf models ls/info/card`; show `gated/private` badges; copy id; open on huggingface.co ("Open in browser" via `UriLauncher`).
- **2.4.** Switch `fetch_readme` to `hf models card --text` (with fallback), removing temp dirs; fixture test.
- **Verification:** author/tag/sort/num-parameters search returns correct results on public models; files and sizes match `hf models ls -R --json`; README/metadata opens; large lists stay responsive (virtualized); parser tests and smoke.

### Phase 3 — Downloads and uploads (P1, ~4–6 days)

- **3.1.** Extend the download form/task (`ui/downloads_page.rs`, `downloads.rs`): `repo_type` (model/dataset/space), `revision`, `include/exclude` (globs), `force_download`, `dry_run`, `max_workers`; invoke `hf download` with the matching flags; `--dry-run` preview; keep `--local-dir` storage; datasets/spaces use the same Phase 0 mechanism `<root>/<subdir>/<name>.<author>` with `repo_type` in the sidecar and default suggested subdirs `datasets/` and `spaces/`.
- **3.2.** "Uploads": new page/tab (`ui/uploads_page.rs`, `ops.rs`):
  - `hf upload`: file/folder (file picker), `--type`, `--revision`, `--private`, `--include/--exclude/--delete`, `--commit-message/--commit-description`, `--create-pr`; overwrite confirm dialog; log/status/cancel;
  - `hf upload-large-folder`: folder, `--type`, `--revision`, `--private`, `--include/--exclude`, `--num-workers`, `--no-report/--no-bars`; resumable upload, best-effort progress, cancel;
  - auth is mandatory: on `NotAuthenticated` show a banner and link to Account; upload history (like download history, stored in `~/.config/hf-gui/uploads_history.json`).
- **3.3.** Shared upload-parameter dialogs from the repo detail page ("Upload file/folder").
- **Verification:** dataset/space download with `--revision`/`--include`; `--dry-run` downloads nothing; upload a test file to a personal test repo (manual E2E), cancel mid-upload; progress parser fixtures; UI smoke.

### Phase 4 — Local library, HF cache, auth, repository management (P1/P2, ~5–7 days)

- **4.1. Local models:** support the Phase 0 layout `<root>/<subdir>/<model>.<author>` plus legacy `<root>/<author>/<model>`; add a "Files" tab/panel (local walk, sizes, dates), "Verify integrity" (`hf cache verify <id> --local-dir <dir> --json`), "Open folder" (`UriLauncher`/file manager), delete with confirmation; support `datasets/` and `spaces/` layouts from P3.
- **4.2. HF cache:** separate "HF Cache" page:
  - `hf cache ls --json` (+ `--revisions`, `--filter` (size/type/accessed), `--sort`, `--limit`, `--cache-dir` override from settings);
  - `hf cache rm` with multi-select, `--dry-run` and `-y` confirmation;
  - `hf cache prune` (`--dry-run`, confirmation);
  - `hf cache verify` (repo/revision/type, `--fail-on-missing-files`/`--fail-on-extra-files`);
  - clearly distinguish "My Models" (`--local-dir`) from "HF Cache"; show a clear message when the cache is empty/missing.
- **4.3. Account/Auth:**
  - `hf auth whoami --json` (already), `hf auth list` (name/token table, active marker), `login --token` (hidden input; `--add-to-git-credential`, `--force`), `logout --token-name`, `switch --token-name`, `token` (only via "Show/Copy", never logged);
  - define the token precedence rule (see open question 1) and show the active source in the status bar.
- **4.4. Repositories (Settings tab in repo detail + actions):**
  - `repos create` (model/dataset/space; space: sdk/private/public/protected/region/flavor/storage/sleep/secrets/env), `repos delete` (`--missing-ok`, type id to confirm), `repos duplicate`, `repos move`;
  - `repos delete-files` (patterns, revision, commit message/description, `--create-pr`);
  - `repos settings` (`--private/--public/--gated/--protected`);
  - `repos branch create/delete`, `repos tag create/delete/list`;
  - file tab buttons: "Upload" (P3), "Delete selected" (confirm), "New branch/tag".
- **Verification:** cache list/filters/sorts against a real `HF_HOME` (or temp `--cache-dir`), `cache rm --dry-run` deletes nothing; auth login/logout/switch with a test token; create/delete a test repo; JSON/text fixtures; UI smoke.

### Phase 5 — Datasets and Spaces (P2, ~5–8 days)

- **5.1. Datasets:** "Datasets" page with search (same filters as models, minus num-parameters; `--filter`, `--sort`, `--limit`, `--author`), `datasets info`, `datasets card`, `datasets leaderboard` (`--limit`, result table), `datasets parquet` (`--subset/--split`, URL list with copy), `datasets sql` (SQL input, run, table/JSON results, in-memory query history; load/limit warning); dataset detail in `repo_page` (files, README, discussions).
- **5.2. Spaces:** "Spaces" page: `spaces search` (query, filter, sdk, include-non-running, description, limit) and `spaces ls` (filters/sort); Space detail: info/card, files; `logs` (run/build + follow stream with stop), `pause`, `restart` (`--factory-reboot`), `dev-mode` (`--stop`), `settings` (`--sleep-time`, `--hardware`), `spaces hardware` (reference list), `secrets`/`variables` (list/add/delete) and `volumes` (list/set/delete), secrets masked; `hot-reload` (choose local file `-f`; no embedded editor — see question 6).
- **5.3.** Generalize `repo_page` for `dataset`/`space` (tabs, actions, `type=dataset/space` in calls).
- **Verification:** search/info/card/leaderboard/parquet on public datasets; SQL query on public parquet; logs and pause/restart on a personal test Space (manual E2E); fixtures; smoke.

### Phase 6 — Discussions/PRs, collections, webhooks, papers (P2, ~4–6 days)

- **6.1. Discussions/PRs** (repo detail tab): `discussions list` (author/limit/type), `info`, `diff` (render unified diff/JSON), `create` (title/body/body-file, `--pr`), `comment`, `close`, `reopen`, `rename`, `merge` (confirm); Markdown editor based on `TextView` + preview via the Markdown viewer.
- **6.2. Collections** ("Collections" page): `list`, `info`, `create`, `update`, `delete`, `add-item`, `delete-item`, `update-item`; item type selector (model/dataset/space/paper per CLI contract), confirmations.
- **6.3. Webhooks** ("Webhooks" page): `list`, `info`, `create`, `update`, `delete`, `enable`, `disable`; URL/watch-filter/secret fields per the actual 1.16 `--help`; secrets masked.
- **6.4. Papers** ("Papers" page): `papers list` (date/week/month/submitter/sort/limit), `papers search` (query/limit), `papers info`, `papers read` (Markdown viewer); link to the paper/arXiv page in the browser.
- **Verification:** discussion/comment in a test repo; collections/webhooks CRUD on a test account (or read-only if external side effects are unwanted); papers list/search/read on public data; fixtures; smoke.

### Phase 7 — Jobs, Inference Endpoints, Buckets/Sync (P2/P3, ~8–12 days)

- **7.1. Jobs** ("Jobs" page): `jobs ps` (namespace, table/json), `run` (image, command args, env-file/secrets-file, flavor, timeout, namespace), `inspect`, `logs` (follow → log viewer), `stats`, `cancel`, `hardware`; `jobs scheduled` (run/ps/inspect/delete/suspend/resume/uv) and `jobs uv`; paid-resource warning and launch confirmation; manual/timed list refresh.
- **7.2. Inference Endpoints** ("Endpoints" page): `catalog list`, `catalog deploy`/`deploy` (repo, framework, accelerator, instance-size/type, region, vendor, namespace, task, min/max-replica), `list`, `describe`, `update` (including scaling-metric/threshold/scale-to-zero-timeout), `pause`, `resume`, `scale-to-zero`, `delete` (confirm); statuses/links; cost warning.
- **7.3. Buckets and Sync** ("Buckets" page): `buckets list/info/create/delete/move/cp/remove (rm)/sync`; `hf sync` local↔bucket with `--dry-run`/`--plan`/`--apply`, `--delete`, `--ignore-times/--ignore-sizes`, `--include/--exclude/--filter-from`, `--existing/--ignore-existing`, `--verbose`; show the plan before applying, progress, delete confirmation; log viewer.
- **Verification:** `jobs hardware`, `jobs ps`, `jobs run` with a harmless command (or form + dry-run only if paid), follow/stop logs; endpoints catalog/list/describe (no paid endpoint creation without permission); buckets list/info + sync `--dry-run`; fixtures; smoke.

### Phase 8 — CLI meta and service pages (P3, ~2–3 days)

- **8.1. "About/Diagnostics"** (Settings): `hf --version`, `hf version`, `hf env` (text + copy), token/cache paths, "Update CLI" button (`hf update` with confirmation and result output; error banner on failure); `--show-completion` not required in the GUI.
- **8.2. CLI Skills:** `skills list`, `skills add`, `skills update`, `skills preview` (view SKILL.md in the Markdown viewer), with a warning about third-party data.
- **8.3. CLI Extensions:** `extensions list/search` (list/search), `install/remove` with a security warning and confirmation; do not run `exec` from the GUI (or only show the command to copy) until a separate decision (question 7).
- **Verification:** env/version displayed; skills list/preview; extensions list/search; no secrets in logs; tests for text `env` parsing.

---

## 4. Files to add/change

**CLI:**
- modify: `src/cli/hf.rs`, `src/cli/models.rs`, `src/cli/runner.rs` (streaming/timeout helpers if needed);
- create: `src/cli/types.rs` (or `cli/types/*`), `src/cli/datasets.rs`, `spaces.rs`, `repos.rs`, `cache.rs`, `auth.rs`, `social.rs`, `papers.rs`, `jobs.rs`, `endpoints.rs`, `buckets.rs`, `meta.rs`.

**Core/state:**
- create `src/ops.rs` (shared operations/log manager);
- modify `src/downloads.rs` (extend fields/options, integrate with ops), `src/state.rs`, `src/config.rs` (new settings: `cache_dir_hf`, `default_repo_type`, only what is needed), `src/storage.rs` (dataset/space layouts in the local tree), `src/app.rs` (routing, pages, events).

**UI:**
- create `src/ui/subdir_dialog.rs`, `src/ui/widgets.rs`, `src/ui/log_view.rs`, `src/ui/repo_page.rs`, `src/ui/uploads_page.rs`, `src/ui/cache_page.rs`, `src/ui/auth_page.rs`, `src/ui/datasets_page.rs`, `src/ui/spaces_page.rs`, `src/ui/discussions_page.rs` (or repo tab), `src/ui/collections_page.rs`, `src/ui/webhooks_page.rs`, `src/ui/papers_page.rs`, `src/ui/jobs_page.rs`, `src/ui/endpoints_page.rs`, `src/ui/buckets_page.rs`, `src/ui/meta_page.rs` (env/skills/extensions);
- modify `src/ui/sidebar.rs` (sections), `src/ui/search_page.rs` (unified search), `src/ui/catalog_page.rs`, `src/ui/downloads_page.rs`, `src/ui/settings_page.rs`, `src/ui/readme_view.rs` (generalize card/source).

**Tests/docs:**
- `tests/fixtures/` — real 1.16.0 JSON/text responses (anonymized), a `fake_hf` script for integration calls; parser/queue unit tests; headless-Wayland smoke binary for windows.
- update `docs/ТЗ_GUI_HuggingFace_v0.1.md` (or issue v0.2) after phase approval; this roadmap is the basis for v0.2.

---

## 5. Verification and acceptance criteria

1. **Parser unit tests** per group (1.16.0 fixtures): missing fields → `None`, broken JSON → clear error, text fallback for `auth list`/`env`.
2. **Fake-hf integration:** argv checks for key mutations (flags, `--type`, `--revision`, `--include`, `--create-pr`, `--dry-run`, `-y`), timeouts/cancel.
3. **Headless-Wayland smoke:** pages open, lists build, errors do not crash the app, README/card windows work; new windows close/reopen without panics.
4. **Manual E2E checklist** (personal test namespace, no secrets in logs):
   - download a new model into a chosen nested subdirectory (`LLM/Qwen/Qwen2.5-7B-Instruct.Qwen`), verify catalog tree, resume after cancel, delete, legacy models still listed, and the optional legacy-layout migration;
   - search/filters/sorts; model/dataset/space card; files and selective download;
   - download with revision/include/exclude, dry-run; cancel;
   - file/folder upload and large-folder upload, cancel;
   - cache ls/verify/rm --dry-run/prune --dry-run;
   - auth list/login/logout/switch with a test token;
   - create/delete test repo, delete-files, branch/tag;
   - discussion/comment; collections/webhooks (if creation is allowed);
   - papers list/search/read;
   - jobs hardware/ps (run only with warning and permission), endpoints catalog/list/describe, buckets list/info/sync --dry-run;
   - env/version/skills list/preview/extensions list.
5. **Non-functional:** GTK thread never blocks (all `hf` calls on worker threads), long operations are cancellable, tokens/secrets never reach logs or config diffs, destructive actions require confirmation, UI stays usable when `hf`/network is missing or JSON fails.

---

## 6. Open questions

### Blocking the start of the relevant phase

1. **Token source and precedence (P4).** The app stores a token in `~/.config/hf-gui/secrets.toml` and passes it as `HF_TOKEN` to every call, so `hf auth switch/logout` cannot affect requests while that env token is set.
   - Option A: move to `hf auth` as the single source (GUI calls `hf auth login --token`/`logout`/`switch`), migrate the old secret once after confirmation; pro — single source of truth and full auth command support; con — migration and changed behavior.
   - Option B: keep `secrets.toml` as a "manual override" and let the Auth page manage `hf` tokens with an explicit "override active, switch has no effect" indicator; pro — nothing breaks; con — two sources and confusion.
   - **Recommendation:** A with explicit migration and a fallback read of the old secret; blocks P4 (and correct repo mutations).
2. **Dangerous and paid operations in the GUI (P4/P7).** Include `repos delete`, `cache rm/prune`, `endpoints deploy/update`, `jobs run`, `webhooks create` in the GUI?
   - Option A: include everything with confirmations/typed ids and cost warnings; pro — full coverage; con — risk of accidental spend/deletion.
   - Option B: include only safe/read-only actions, leave dangerous ones to the CLI; pro — safer; con — not "all capabilities".
   - **Recommendation:** A with strict confirmations (typed exact id for deletion, an "I understand the cost" checkbox for paid actions); blocks the scope of P4/P7.
3. **Local library vs HF cache (P2/P4).** Keep the local-dir library with the Phase 0 layout `<root>/<subdir>/<model>.<author>` (legacy `<root>/<author>/<model>` read-compatible) and add a separate HF Cache page — or migrate to the HF cache (`hf cache ls/rm`)?
   - Option A: keep local-dir as the primary store, HF cache as a separate page/optional download mode; pro — compatible with existing users and avoids Xet pitfalls; con — two stores.
   - Option B: migrate to the HF cache; pro — one mechanism and all `hf cache` commands; con — breaks the existing layout/scan and resume behavior.
   - **Recommendation:** A; blocks the design of P2/P4 pages.

### Can be decided along the way

4. **Phase order.** Recommended: 0 → 1 → 2 → 3 → 4 → 5 → 6 → 7 → 8; if infrastructure matters more, move 7 ahead of 5/6. Does not block the start.
5. **Download and upload queues.** Separate queues (recommended: "Downloads" and "Uploads" with their own concurrency) or one shared pool? Recommendation — separate; does not block.
6. **Spaces hot-reload.** Limit to uploading a local file (`--local-file`) without an embedded editor (recommended; a full editor is a separate large project), or build an editor? Does not block P5.
7. **CLI extensions (`extensions exec`) and `hf update`.** Recommendation: `extensions` — list/search/install/remove with a warning, do not run `exec` from the GUI (only show the command); `hf update` — button with confirmation. Does not block P8.
8. **E2E against real paid/public services.** Automated tests — only fake_hf/fixtures; real downloads/uploads/Jobs/Endpoints — a manual checklist using a personal test namespace (recommended). Does not block implementation, defines acceptance.

---

## 7. Rough estimate

| Phase | Estimate | Outcome |
|---|---|---|
| 0. Local catalog subdirectories | 2–3 days | nested folders, download-folder dialog, recursive catalog, sidecar metadata |
| 1. Foundation | 2–3 days | types, shared widgets, ops skeleton |
| 2. Hub (models/files/cards) | 4–6 days | filtered search, model detail, files, README |
| 3. Downloads/uploads | 4–6 days | download options, upload, upload-large-folder |
| 4. Local/cache/auth/repos | 5–7 days | HF cache, verify, auth page, repo management |
| 5. Datasets/Spaces | 5–8 days | search/cards/leaderboard/parquet/sql, Space management |
| 6. Discussions/collections/webhooks/papers | 4–6 days | social and reference sections |
| 7. Jobs/Endpoints/Buckets/Sync | 8–12 days | infrastructure sections |
| 8. CLI meta (env/skills/extensions) | 2–3 days | diagnostics and service pages |
| **Total** | **~36–54 days** | full coverage of `hf 1.16.0` command groups |

Full coverage is reached after phases 0–8; phases 0–4 deliver the main practical value (search/files/downloads/uploads/cache/repositories), and phases 5–8 cover the remaining `hf` commands.

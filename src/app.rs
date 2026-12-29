//! Точка входа, построение окна и центр управления состоянием.
//!
//! Живая архитектура: вся логика в GTK-потоке (`Rc<RefCell<AppCtx>>`),
//! долгие операции (hf, поиск, каталог, загрузки) — в воркер-потоках,
//! доставка событий — канал `UiEvent`, цикл обновления — `timeout_add_local` (~200 мс).

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gtk4::prelude::*;
use gtk4::{gio, glib, Stack};
use libadwaita as adw;
use libadwaita::prelude::*;

use crate::cli::hf::{DownloadOptions, HfClient, HfError};
use crate::cli::models::{RepoType, SearchFilters};
use crate::config::{self, Config, Secrets};
use crate::downloads::{DownloadManager, DownloadTask, ManagerEvent, PausedTask};
use crate::storage::LocalModel;
use crate::log;
use crate::state::{AppCtx, AppState, AuthState, HfStatus, UiEvent};
use crate::uploads::{UploadMode, UploadManager, UploadTask};
use crate::ui::status_bar;
use crate::ui::{buckets_page, cache_page, catalog_page, collections_page, datasets_page, downloads_page, endpoints_page, jobs_page, meta_page, papers_page, readme_view, repo_page, repos_page, search_page, settings_page, sidebar, spaces_page, subdir_dialog, token_dialog, uploads_page, webhooks_page};

/// Хранилище виджетов и состояния страницы, совместное с GTK-потоком.
struct Ui {
    window: adw::ApplicationWindow,
    search: search_page::SearchWidgets,
    catalog: catalog_page::CatalogWidgets,
    downloads: downloads_page::DownloadsWidgets,
    settings: settings_page::SettingsWidgets,
    repo: repo_page::RepoWidgets,
    uploads: uploads_page::UploadsWidgets,
    datasets: datasets_page::DatasetsWidgets,
    spaces: spaces_page::SpacesWidgets,
    collections: collections_page::CollectionsWidgets,
    webhooks: webhooks_page::WebhooksWidgets,
    papers: papers_page::PapersWidgets,
    jobs: jobs_page::JobsWidgets,
    endpoints: endpoints_page::EndpointsWidgets,
    buckets: buckets_page::BucketsWidgets,
    meta: meta_page::MetaWidgets,
    cache: cache_page::CacheWidgets,
    repos: repos_page::ReposWidgets,
    stack: Stack,
    repo_current: Rc<std::cell::RefCell<String>>,
    repo_current_type: Rc<std::cell::RefCell<RepoType>>,
    repo_return_page: Rc<std::cell::RefCell<String>>,
    search_kind: Rc<std::cell::RefCell<RepoType>>,
    status_labels: Rc<std::cell::RefCell<status_bar::Labels>>,
    /// Посеты поиска — не нужны, результаты рисуются сразу.
    /// Записи кэша (по последнему полученному списку).
    catalog_entries: std::cell::RefCell<Vec<LocalModel>>,
    /// All user subdirectories found by the last catalog scan.
    catalog_subdirs: std::cell::RefCell<Vec<String>>,
    /// Current folder in the catalog list ("" = storage root).
    catalog_folder: Rc<std::cell::RefCell<String>>,
    /// Токен последнего дебаунс-поиска.
    search_debounce: Rc<Cell<u64>>,
    /// Флаг «программно меняем spin» (не сохранять в конфиг).
    spin_programmatic: Rc<Cell<bool>>,
    /// Метка последней перерисовки страницы загрузок.
    last_downloads_render: std::cell::RefCell<Option<Instant>>,
    /// Естественное требование перерисовать загрузки (кнопки).
    downloads_dirty: bool,
    uploads_dirty: bool,
    last_uploads_render: std::cell::RefCell<Option<Instant>>,
}

/// Точка входа: создать приложение, привязать activate, запустить главный цикл.
pub fn run() {
    let config = Config::load(&Config::config_path());
    let hf_bin = PathBuf::from("hf");
    let storage_dir = config.cache_dir.clone();
    let max_concurrent = config.default_concurrent_downloads.max(1);
    let hf_token = Secrets::load_hf_token(&Secrets::secrets_path());

    // Убеждаемся, что каталог хранения существует (создать дефолт ~/models).
    {
        let root = storage_dir.clone().unwrap_or_else(crate::storage::default_storage_dir);
        if let Err(e) = std::fs::create_dir_all(&root) {
            log::op("APP", &format!("не удалось создать каталог хранения {}: {e}", root.display()));
        }
    }

    let mgr_client = HfClient::new(hf_bin).with_storage_dir(storage_dir).with_hf_token(hf_token.clone());
    let mut mgr = DownloadManager::new(mgr_client.clone(), max_concurrent);
    let upload_mgr = UploadManager::new(mgr_client);
    // История загрузок переживает перезапуск приложения.
    let history_path = Config::config_path()
        .parent()
        .map(|d| d.join("downloads_history.json"))
        .unwrap_or_else(|| PathBuf::from("downloads_history.json"));
    mgr.attach_history_file(history_path);
    let mut state = AppState::new(config);
    state.hf_token = hf_token;
    let ctx = Rc::new(std::cell::RefCell::new(AppCtx::new(state, mgr, upload_mgr)));
    log::op("APP", &format!("запущено, каталог хранения: {}", ctx.borrow().state.effective_storage_dir().display()));

    let app = adw::Application::new(
        Some("com.uncleandyv.hfgui"),
        gio::ApplicationFlags::empty(),
    );

    let ctx_for_activate = ctx.clone();
    let window_built = Rc::new(Cell::new(false));
    let window_built_for_activate = window_built.clone();
    app.connect_activate(move |app| {
        if window_built_for_activate.get() {
            return;
        }
        window_built_for_activate.set(true);
        build_window(app, &ctx_for_activate);
    });

    let code = app.run();
    std::process::exit(code.get() as i32);
}

/// Построить окно и все страницы, привязать обработчики.
fn build_window(app: &adw::Application, ctx: &Rc<std::cell::RefCell<AppCtx>>) {
    let window = adw::ApplicationWindow::new(app);
    window.set_title(Some("HF GUI"));
    window.set_default_size(1100, 700);
    window.set_resizable(true);

    let stack = Stack::new();
    stack.set_hexpand(true);
    stack.set_vexpand(true);

    let sidebar_bar = sidebar::build(&stack);

    let headerbar = adw::HeaderBar::new();
    headerbar.set_title_widget(Some(&gtk4::Label::new(Some("HF GUI"))));

    let (status_box, status_labels) = status_bar::build();

    let (search_root, search_w) = search_page::build();
    let (catalog_root, catalog_w) = catalog_page::build();
    let (downloads_root, downloads_w) = downloads_page::build();
    let (settings_root, settings_w) = settings_page::build();
    let (repo_root, repo_w) = repo_page::build();
    let (uploads_root, uploads_w) = uploads_page::build();
    let (datasets_root, datasets_w) = datasets_page::build();
    let (spaces_root, spaces_w) = spaces_page::build();
    let (collections_root, collections_w) = collections_page::build();
    let (webhooks_root, webhooks_w) = webhooks_page::build();
    let (papers_root, papers_w) = papers_page::build();
    let (jobs_root, jobs_w) = jobs_page::build();
    let (endpoints_root, endpoints_w) = endpoints_page::build();
    let (buckets_root, buckets_w) = buckets_page::build();
    let (meta_root, meta_w) = meta_page::build();
    let (cache_root, cache_w) = cache_page::build();
    let (repos_root, repos_w) = repos_page::build();

    stack.add_named(&search_root, Some("search"));
    stack.add_named(&catalog_root, Some("catalog"));
    stack.add_named(&downloads_root, Some("downloads"));
    stack.add_named(&settings_root, Some("settings"));
    stack.add_named(&repo_root, Some("repo"));
    stack.add_named(&uploads_root, Some("uploads"));
    stack.add_named(&datasets_root, Some("datasets"));
    stack.add_named(&spaces_root, Some("spaces"));
    stack.add_named(&collections_root, Some("collections"));
    stack.add_named(&webhooks_root, Some("webhooks"));
    stack.add_named(&papers_root, Some("papers"));
    stack.add_named(&jobs_root, Some("jobs"));
    stack.add_named(&endpoints_root, Some("endpoints"));
    stack.add_named(&buckets_root, Some("buckets"));
    stack.add_named(&meta_root, Some("meta"));
    stack.add_named(&cache_root, Some("cache"));
    stack.add_named(&repos_root, Some("repos"));
    stack.set_visible_child_name("search");

    let main_col = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    main_col.append(&headerbar);
    main_col.append(&stack);
    main_col.append(&status_box);
    main_col.set_hexpand(true);
    main_col.set_vexpand(true);

    // Разделитель между sidebar и содержимым: ширину sidebar можно менять
    // перетягиванием линии.
    let root = gtk4::Paned::new(gtk4::Orientation::Horizontal);
    root.add_css_class("sidebar-paned");
    root.set_start_child(Some(&sidebar_bar));
    root.set_end_child(Some(&main_col));
    root.set_resize_start_child(false);
    root.set_resize_end_child(true);
    root.set_shrink_start_child(false);
    root.set_shrink_end_child(false);
    root.set_position(160);
    root.set_hexpand(true);
    root.set_vexpand(true);

    window.set_content(Some(&root));

    let ui = Rc::new(std::cell::RefCell::new(Ui {
        window: window.clone(),
        search: search_w,
        catalog: catalog_w,
        downloads: downloads_w,
        settings: settings_w,
        repo: repo_w,
        uploads: uploads_w,
        datasets: datasets_w,
        spaces: spaces_w,
        collections: collections_w,
        webhooks: webhooks_w,
        papers: papers_w,
        jobs: jobs_w,
        endpoints: endpoints_w,
        buckets: buckets_w,
        meta: meta_w,
        cache: cache_w,
        repos: repos_w,
        stack: stack.clone(),
        repo_current: Rc::new(std::cell::RefCell::new(String::new())),
        repo_current_type: Rc::new(std::cell::RefCell::new(RepoType::Model)),
        repo_return_page: Rc::new(std::cell::RefCell::new(String::new())),
        search_kind: Rc::new(std::cell::RefCell::new(RepoType::Model)),
        status_labels: status_labels.clone(),
        catalog_entries: std::cell::RefCell::new(Vec::new()),
        catalog_subdirs: std::cell::RefCell::new(Vec::new()),
        catalog_folder: Rc::new(std::cell::RefCell::new(String::new())),
        search_debounce: Rc::new(Cell::new(0)),
        spin_programmatic: Rc::new(Cell::new(false)),
        last_downloads_render: std::cell::RefCell::new(None),
        downloads_dirty: false,
        uploads_dirty: false,
        last_uploads_render: std::cell::RefCell::new(None),
    }));

    wire_sidebar_stack(&stack, ui.clone(), ctx.clone());
    wire_search(&stack, ui.clone(), ctx.clone());
    wire_catalog(&ui.clone(), &ctx.clone());
    wire_downloads(&ui.clone(), &ctx.clone());
    wire_settings(&ui.clone(), &ctx.clone());
    wire_repo(&ui.clone(), &ctx.clone());
    wire_uploads(&ui.clone(), &ctx.clone());
    wire_datasets(&ui.clone(), &ctx.clone());
    wire_spaces(&ui.clone(), &ctx.clone());
    wire_collections(&ui.clone(), &ctx.clone());
    wire_webhooks(&ui.clone(), &ctx.clone());
    wire_papers(&ui.clone(), &ctx.clone());
    wire_jobs(&ui.clone(), &ctx.clone());
    wire_endpoints(&ui.clone(), &ctx.clone());
    wire_buckets(&ui.clone(), &ctx.clone());
    wire_meta(&ui.clone(), &ctx.clone());
    wire_cache(&ui.clone(), &ctx.clone());
    wire_repos(&ui.clone(), &ctx.clone());

    fill_settings(&ui, ctx);

    // Начальные проверки окружения в фоне.
    spawn_hf_detection(ctx.clone());
    spawn_catalog_refresh(ctx.clone());

    // Цикл обновления.
    let ctx_tick = ctx.clone();
    let ui_tick = ui.clone();
    let stack_tick = stack.clone();
    glib::timeout_add_local(Duration::from_millis(200), move || {
        tick(&ctx_tick, &ui_tick, &stack_tick);
        glib::ControlFlow::Continue
    });

    window.present();
}

/// Перерисовывать видимую страницу при переключении вкладок.
fn wire_sidebar_stack(stack: &Stack, ui: Rc<std::cell::RefCell<Ui>>, ctx: Rc<std::cell::RefCell<AppCtx>>) {
    let ui_c = ui.clone();
    let ctx_c = ctx.clone();
    stack.connect_visible_child_name_notify(move |stack| {
        let child = stack.visible_child_name().map(|n| n.to_string()).unwrap_or_default();
        match child.as_str() {
            "search" => {
                // ничего: результаты уже нарисованы
            }
            "catalog" => {
                render_catalog_filtered(&ui_c, &ctx_c);
            }
            "downloads" => {
                render_downloads(&ctx_c, &ui_c);
            }
            "uploads" => {
                render_uploads(&ctx_c, &ui_c);
            }
            "datasets" | "spaces" | "collections" | "webhooks" | "papers" | "jobs"
            | "endpoints" | "buckets" | "meta" | "cache" | "repos" => {}
            "settings" => {
                fill_settings(&ui_c, &ctx_c);
            }
            _ => {}
        }
    });
}

/// Обработчики страницы поиска.
fn wire_search(stack: &Stack, ui: Rc<std::cell::RefCell<Ui>>, ctx: Rc<std::cell::RefCell<AppCtx>>) {
    // Кнопка «Найти» и Enter в поле.
    let ui_btn = ui.clone();
    let ctx_btn = ctx.clone();
    let stack_btn = stack.clone();
    ui.borrow().search.search_btn.connect_clicked(move |_| {
        do_search(&ctx_btn, &ui_btn, &stack_btn);
    });

    let ui_act = ui.clone();
    let ctx_act = ctx.clone();
    let stack_act = stack.clone();
    ui.borrow().search.entry.connect_activate(move |_| {
        do_search(&ctx_act, &ui_act, &stack_act);
    });

    // Apply filters on Enter / sort change.
    {
        let ui_f = ui.clone();
        let ctx_f = ctx.clone();
        let stack_f = stack.clone();
        ui.borrow().search.author.connect_activate(move |_| do_search(&ctx_f, &ui_f, &stack_f));
        let ui_g = ui.clone();
        let ctx_g = ctx.clone();
        let stack_g = stack.clone();
        ui.borrow().search.tags.connect_activate(move |_| do_search(&ctx_g, &ui_g, &stack_g));
        let ui_n = ui.clone();
        let ctx_n = ctx.clone();
        let stack_n = stack.clone();
        ui.borrow().search.num_params.connect_activate(move |_| do_search(&ctx_n, &ui_n, &stack_n));
        let ui_s = ui.clone();
        let ctx_s = ctx.clone();
        let stack_s = stack.clone();
        ui.borrow().search.sort.connect_changed(move |_| do_search(&ctx_s, &ui_s, &stack_s));
    }

    // Дебаунс поиска при наборе: 300 мс после паузы.
    let ui_deb = ui.clone();
    let ctx_deb = ctx.clone();
    let stack_deb = stack.clone();
    ui.borrow().search.entry.connect_changed(move |_| {
        let gen = {
            let g = ui_deb.borrow().search_debounce.clone();
            let g = g;
            let v = g.get() + 1;
            g.set(v);
            v
        };
        let g_check = ui_deb.borrow().search_debounce.clone();
        let ctx_t = ctx_deb.clone();
        let ui_t = ui_deb.clone();
        let stack_t = stack_deb.clone();
        glib::timeout_add_local(Duration::from_millis(300), move || {
            if g_check.get() == gen {
                do_search(&ctx_t, &ui_t, &stack_t);
            }
            glib::ControlFlow::Break
        });
    });
}

/// Обработчики страницы каталога.
fn wire_catalog(ui: &Rc<std::cell::RefCell<Ui>>, ctx: &Rc<std::cell::RefCell<AppCtx>>) {
    // Фильтр (живой, без поиска hf).
    let ui_f = ui.clone();
    let ctx_f = ctx.clone();
    ui.borrow().catalog.filter.connect_changed(move |_| {
        render_catalog_filtered(&ui_f, &ctx_f);
    });

    // Go up one folder in the catalog.
    let ui_back = ui.clone();
    let ctx_back = ctx.clone();
    ui.borrow().catalog.back_btn.connect_clicked(move |_| {
        let folder_rc = {
            let w = ui_back.borrow();
            w.catalog_folder.clone()
        };
        let current = folder_rc.borrow().clone();
        if current.is_empty() {
            return;
        }
        let parent = current
            .rsplit_once('/')
            .map(|(p, _)| p.to_string())
            .unwrap_or_default();
        {
            let w = ui_back.borrow();
            *w.catalog_folder.borrow_mut() = parent;
        }
        render_catalog_filtered(&ui_back, &ctx_back);
    });

    // Manual refresh button.
    let ctx_r = ctx.clone();
    ui.borrow().catalog.refresh_btn.connect_clicked(move |_| {
        spawn_catalog_refresh(ctx_r.clone());
    });
}

/// Обработчики страницы загрузок.
fn wire_downloads(ui: &Rc<std::cell::RefCell<Ui>>, ctx: &Rc<std::cell::RefCell<AppCtx>>) {
    let ui_c = ui.clone();
    let ctx_c = ctx.clone();
    ui.borrow().downloads.clear_btn.connect_clicked(move |_| {
        ctx_c.borrow_mut().download_manager.clear_finished();
        ui_c.borrow_mut().downloads_dirty = true;
        render_downloads(&ctx_c, &ui_c);
    });
}

/// Обработчики страницы настроек.
fn wire_settings(ui: &Rc<std::cell::RefCell<Ui>>, ctx: &Rc<std::cell::RefCell<AppCtx>>) {
    // Строллбар параллельных загрузок.
    let ui_s = ui.clone();
    let ctx_s = ctx.clone();
    let spin = ui.borrow().settings.concurrency_spin.clone();
    let guard = ui.borrow().spin_programmatic.clone();
    spin.connect_value_changed(move |spin| {
        if guard.get() {
            return;
        }
        let n = (spin.value().round() as i32).clamp(1, 3) as u32;
        let mut cfg = ctx_s.borrow().state.config.clone();
        cfg.default_concurrent_downloads = n;
        ctx_s.borrow_mut().state.config = cfg;
        apply_config(&ui_s, &ctx_s);
    });

    // Кнопка выбора каталога.
    let ui_b = ui.clone();
    let ctx_b = ctx.clone();
    let window = ui.borrow().window.clone();
    ui.borrow().settings.choose_btn.connect_clicked(move |_| {
        let dialog = gtk4::FileDialog::new();
        let ui_d = ui_b.clone();
        let ctx_d = ctx_b.clone();
        let window_d = window.clone();
        dialog.select_folder(Some(&window_d), None::<&gtk4::gio::Cancellable>, move |result| {
            if let Ok(file) = result {
                if let Some(path) = file.path() {
                    apply_cache_dir(&ui_d, &ctx_d, path);
                }
            }
        });
    });

    // Кнопка сброса каталога к стандартному.
    let ui_rs = ui.clone();
    let ctx_rs = ctx.clone();
    ui.borrow().settings.reset_btn.connect_clicked(move |_| {
        let mut cfg = ctx_rs.borrow().state.config.clone();
        cfg.cache_dir = None;
        ctx_rs.borrow_mut().state.config = cfg;
        apply_config(&ui_rs, &ctx_rs);
        fill_settings(&ui_rs, &ctx_rs);
        spawn_catalog_refresh(ctx_rs.clone());
    });

    // Кнопка «Сохранить» токен HF_TOKEN из настроек.
    let ui_t = ui.clone();
    let ctx_t = ctx.clone();
    ui.borrow().settings.token_save_btn.connect_clicked(move |_| {
        let token = ui_t.borrow().settings.token_entry.text().trim().to_string();
        if token.is_empty() {
            ui_t.borrow().settings.token_info.set_text("Введите токен (hf_…)");
            return;
        }
        apply_token(&ctx_t, &ui_t, &token);
        let w = ui_t.borrow();
        w.settings.token_entry.set_text("");
        settings_page::update_token(&w.settings, true, None);
    });

    // Кнопка «Очистить» — удалить сохранённый токен.
    let ui_c = ui.clone();
    let ctx_c = ctx.clone();
    ui.borrow().settings.token_clear_btn.connect_clicked(move |_| {
        clear_token(&ctx_c, &ui_c);
    });

    // Ask-for-subdirectory setting.
    let ui_ask = ui.clone();
    let ctx_ask = ctx.clone();
    let guard_ask = ui.borrow().spin_programmatic.clone();
    let ask = ui.borrow().settings.ask_subdir_check.clone();
    ask.connect_toggled(move |btn| {
        if guard_ask.get() {
            return;
        }
        let mut cfg = ctx_ask.borrow().state.config.clone();
        cfg.ask_subdir_on_new_model = btn.is_active();
        ctx_ask.borrow_mut().state.config = cfg.clone();
        let _ = cfg.save(&Config::config_path());
        let _ = ui_ask;
    });
}

/// Repository detail page handlers.
fn wire_repo(ui: &Rc<std::cell::RefCell<Ui>>, ctx: &Rc<std::cell::RefCell<AppCtx>>) {
    // Back to the previous page.
    let ui_b = ui.clone();
    ui.borrow().repo.back_btn.connect_clicked(move |_| {
        let (stack, page) = {
            let w = ui_b.borrow();
            let page = w.repo_return_page.borrow().clone();
            (w.stack.clone(), page)
        };
        let page = if page.is_empty() || page == "repo" {
            "search".to_string()
        } else {
            page
        };
        stack.set_visible_child_name(&page);
    });

    // Refresh repository details.
    let ui_r = ui.clone();
    let ctx_r = ctx.clone();
    ui.borrow().repo.refresh_btn.connect_clicked(move |_| {
        let current_rc = {
            let w = ui_r.borrow();
            w.repo_current.clone()
        };
        let repo = current_rc.borrow().clone();
        if repo.is_empty() {
            return;
        }
        let kind = { *ui_r.borrow().repo_current_type.borrow() };
        {
            let w = ui_r.borrow();
            repo_page::show_loading(&w.repo, kind, &repo);
        }
        load_repo_page(&ctx_r, kind, &repo);
    });

    // Open README window.
    let ui_m = ui.clone();
    let ctx_m = ctx.clone();
    ui.borrow().repo.readme_btn.connect_clicked(move |_| {
        let (repo_rc, window, kind_rc) = {
            let w = ui_m.borrow();
            (
                w.repo_current.clone(),
                w.window.clone(),
                w.repo_current_type.clone(),
            )
        };
        let repo = repo_rc.borrow().clone();
        let kind = *kind_rc.borrow();
        if !repo.is_empty() {
            spawn_readme_kind(ctx_m.clone(), &window, kind, repo);
        }
    });

    // Download checked files.
    let ui_d = ui.clone();
    let ctx_d = ctx.clone();
    ui.borrow().repo.files_download_btn.connect_clicked(move |_| {
        let (repo_rc, files, window, stack, kind_rc) = {
            let w = ui_d.borrow();
            (
                w.repo_current.clone(),
                repo_page::selected_files(&w.repo),
                w.window.clone(),
                w.stack.clone(),
                w.repo_current_type.clone(),
            )
        };
        let repo = repo_rc.borrow().clone();
        let kind = *kind_rc.borrow();
        if repo.is_empty() {
            return;
        }
        if files.is_empty() {
            show_info_dialog(
                &window,
                "Файлы не выбраны",
                "Отметьте хотя бы один файл во вкладке «Файлы».",
            );
            return;
        }
        let opts = DownloadOptions {
            repo_type: kind.as_str().to_string(),
            include: files,
            ..DownloadOptions::default()
        };
        start_download_flow(&ctx_d, &ui_d, &stack, &repo, opts);
    });

    wire_repo_discussions(ui, ctx);
}

/// Uploads page handlers.
fn wire_uploads(ui: &Rc<std::cell::RefCell<Ui>>, ctx: &Rc<std::cell::RefCell<AppCtx>>) {
    // File picker.
    {
        let ui_f = ui.clone();
        let window = ui.borrow().window.clone();
        let dialog = gtk4::FileDialog::new();
        let entry = ui.borrow().uploads.local_path.clone();
        let ui_cb = ui_f.clone();
        ui.borrow().uploads.pick_file_btn.connect_clicked(move |_| {
            let entry_c = entry.clone();
            let ui_c = ui_cb.clone();
            dialog.open(
                Some(&window),
                None::<&gio::Cancellable>,
                move |result| {
                    if let Ok(file) = result {
                        if let Some(path) = file.path() {
                            entry_c.set_text(&path.to_string_lossy());
                            let w = ui_c.borrow();
                            w.uploads.mode.set_active_id(Some("single"));
                        }
                    }
                },
            );
        });
    }
    // Folder picker.
    {
        let window = ui.borrow().window.clone();
        let dialog = gtk4::FileDialog::new();
        let entry = ui.borrow().uploads.local_path.clone();
        ui.borrow().uploads.pick_folder_btn.connect_clicked(move |_| {
            let entry_c = entry.clone();
            let dialog_c = dialog.clone();
            let window_c = window.clone();
            let _ = &dialog_c;
            dialog_c.select_folder(
                Some(&window_c),
                None::<&gio::Cancellable>,
                move |result| {
                    if let Ok(file) = result {
                        if let Some(path) = file.path() {
                            entry_c.set_text(&path.to_string_lossy());
                        }
                    }
                },
            );
        });
    }

    // Enqueue upload.
    let ui_u = ui.clone();
    let ctx_u = ctx.clone();
    ui.borrow().uploads.upload_btn.connect_clicked(move |_| {
        let data = {
            let w = ui_u.borrow();
            let up = &w.uploads;
            (
                up.repo_id.text().trim().to_string(),
                up.repo_type
                    .active_id()
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| "model".into()),
                up.mode.active_id().map(|s| s.to_string()).unwrap_or_else(|| "single".into()),
                up.local_path.text().trim().to_string(),
                up.path_in_repo.text().trim().to_string(),
                up.revision.text().trim().to_string(),
                split_csv(&up.include.text()),
                split_csv(&up.exclude.text()),
                split_csv(&up.delete.text()),
                up.commit_message.text().trim().to_string(),
                up.commit_description.text().trim().to_string(),
                up.private_check.is_active(),
                up.create_pr_check.is_active(),
                up.workers_spin.value().round() as u32,
            )
        };
        let (
            repo_id,
            repo_type,
            mode_id,
            local_path,
            path_in_repo,
            revision,
            include,
            exclude,
            delete,
            commit_message,
            commit_description,
            private,
            create_pr,
            workers,
        ) = data;
        if repo_id.is_empty() || local_path.is_empty() {
            let w = ui_u.borrow();
            w.uploads
                .status
                .set_text("Укажите репозиторий и локальный файл/папку");
            return;
        }
        let mode = if mode_id == "large" {
            UploadMode::LargeFolder
        } else {
            UploadMode::Single
        };
        let options = crate::cli::hf::UploadOptions {
            repo_type: repo_type.clone(),
            revision: if revision.is_empty() { None } else { Some(revision) },
            private,
            include,
            exclude,
            delete,
            commit_message: if commit_message.is_empty() { None } else { Some(commit_message) },
            commit_description: if commit_description.is_empty() {
                None
            } else {
                Some(commit_description)
            },
            create_pr,
            every: None,
            num_workers: if workers > 0 { Some(workers) } else { None },
            no_report: false,
            no_bars: false,
        };
        let result = ctx_u.borrow_mut().upload_manager.add(
            repo_id.clone(),
            repo_type,
            PathBuf::from(local_path),
            if path_in_repo.is_empty() { None } else { Some(path_in_repo) },
            mode,
            options,
        );
        match result {
            Ok(id) => {
                log::op("UPLOAD", &format!("поставлена из UI: {repo_id} (id={id})"));
                ui_u.borrow_mut().uploads_dirty = true;
                render_uploads(&ctx_u, &ui_u);
            }
            Err(e) => {
                ui_u.borrow().uploads.status.set_text(&format!("Ошибка: {e}"));
            }
        }
    });
}

fn split_csv(text: &str) -> Vec<String> {
    text.split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

fn render_uploads(ctx: &Rc<std::cell::RefCell<AppCtx>>, ui: &Rc<std::cell::RefCell<Ui>>) {
    let w = ui.borrow();
    let tasks: Vec<UploadTask> = {
        let mgr = &ctx.borrow().upload_manager;
        let mut t = Vec::new();
        if let Some(r) = mgr.running_task() {
            t.push(r.clone());
        }
        t.extend(mgr.queued_tasks().iter().cloned());
        t.extend(mgr.history().iter().rev().take(50).cloned());
        t
    };
    let (running, queued, completed, history_len) = {
        let mgr = &ctx.borrow().upload_manager;
        (
            if mgr.running_task().is_some() { 1 } else { 0 },
            mgr.queued_tasks().len(),
            mgr.history()
                .iter()
                .filter(|t| t.status == crate::uploads::UploadStatus::Completed)
                .count(),
            mgr.history().len(),
        )
    };
    let status = format!(
        "Активных: {running} • В очереди: {queued} • Завершено: {completed} • История: {history_len}"
    );
    let ctx_c = ctx.clone();
    let ui_c = ui.clone();
    uploads_page::render_tasks(&w.uploads, &status, &tasks, move |id| {
        let ok = ctx_c.borrow_mut().upload_manager.cancel(id);
        log::op("UPLOAD", &format!("отмена {id}: {ok}"));
        ui_c.borrow_mut().uploads_dirty = true;
    });
}

/// Datasets tools page handlers.
fn wire_datasets(ui: &Rc<std::cell::RefCell<Ui>>, ctx: &Rc<std::cell::RefCell<AppCtx>>) {
    let ui_l = ui.clone();
    let ctx_l = ctx.clone();
    ui.borrow().datasets.leaderboard_btn.connect_clicked(move |_| {
        let (id, limit) = {
            let w = ui_l.borrow();
            (
                w.datasets.id.text().trim().to_string(),
                w.datasets.leaderboard_limit.value().round() as u32,
            )
        };
        if id.is_empty() {
            ui_l.borrow()
                .datasets
                .status
                .set_text("Укажите ID датасета");
            return;
        }
        ui_l.borrow()
            .datasets
            .status
            .set_text("Leaderboard: запрос…");
        run_dataset_tool(&ctx_l, move |c| {
            c.datasets_leaderboard(&id, limit)
                .map(json_pretty)
                .map_err(|e| e.to_string())
        });
    });

    let ui_p = ui.clone();
    let ctx_p = ctx.clone();
    ui.borrow().datasets.parquet_btn.connect_clicked(move |_| {
        let (id, subset, split) = {
            let w = ui_p.borrow();
            (
                w.datasets.id.text().trim().to_string(),
                w.datasets.subset.text().trim().to_string(),
                w.datasets.split.text().trim().to_string(),
            )
        };
        if id.is_empty() {
            ui_p.borrow()
                .datasets
                .status
                .set_text("Укажите ID датасета");
            return;
        }
        ui_p.borrow().datasets.status.set_text("Parquet: запрос…");
        let subset_opt = if subset.is_empty() { None } else { Some(subset) };
        let split_opt = if split.is_empty() { None } else { Some(split) };
        run_dataset_tool(&ctx_p, move |c| {
            c.datasets_parquet(&id, subset_opt.as_deref(), split_opt.as_deref())
                .map(json_pretty)
                .map_err(|e| e.to_string())
        });
    });

    let ui_s = ui.clone();
    let ctx_s = ctx.clone();
    ui.borrow().datasets.sql_btn.connect_clicked(move |_| {
        let sql = { ui_s.borrow().datasets.sql.text().trim().to_string() };
        if sql.is_empty() {
            ui_s.borrow()
                .datasets
                .status
                .set_text("Введите SQL-запрос");
            return;
        }
        ui_s.borrow().datasets.status.set_text("SQL: выполнение…");
        run_dataset_tool(&ctx_s, move |c| {
            c.datasets_sql(&sql).map_err(|e| e.to_string())
        });
    });
}

fn json_pretty(v: serde_json::Value) -> String {
    serde_json::to_string_pretty(&v).unwrap_or_else(|_| v.to_string())
}

fn run_dataset_tool<F>(ctx: &Rc<std::cell::RefCell<AppCtx>>, f: F)
where
    F: FnOnce(&HfClient) -> Result<String, String> + Send + 'static,
{
    let client = client_for(ctx);
    let evt_tx = ctx.borrow().evt_tx.clone();
    std::thread::spawn(move || {
        let res = f(&client);
        match &res {
            Ok(out) => log::op("DATASET", &format!("ok ({} симв.)", out.len())),
            Err(e) => log::op("DATASET", &format!("ошибка: {e}")),
        }
        let _ = evt_tx.send(UiEvent::DatasetToolDone(res));
    });
}

fn run_space_tool<F>(ctx: &Rc<std::cell::RefCell<AppCtx>>, f: F)
where
    F: FnOnce(&HfClient) -> Result<String, String> + Send + 'static,
{
    let client = client_for(ctx);
    let evt_tx = ctx.borrow().evt_tx.clone();
    std::thread::spawn(move || {
        let res = f(&client);
        match &res {
            Ok(out) => log::op("SPACE", &format!("ok ({} симв.)", out.len())),
            Err(e) => log::op("SPACE", &format!("ошибка: {e}")),
        }
        let _ = evt_tx.send(UiEvent::SpacesToolDone(res));
    });
}

fn ask_confirm<F>(ui: &Rc<std::cell::RefCell<Ui>>, title: &str, detail: &str, on_yes: F)
where
    F: FnOnce() + 'static,
{
    let window = ui.borrow().window.clone();
    crate::ui::widgets::confirm_dialog(&window, title, detail, on_yes);
}

/// Spaces tools page handlers.
fn wire_spaces(ui: &Rc<std::cell::RefCell<Ui>>, ctx: &Rc<std::cell::RefCell<AppCtx>>) {
    // Logs
    let ui_l = ui.clone();
    let ctx_l = ctx.clone();
    ui.borrow().spaces.logs_btn.connect_clicked(move |_| {
        let (id, build, tail) = {
            let w = ui_l.borrow();
            let tail_n = w.spaces.tail_spin.value().round() as u32;
            (
                w.spaces.id.text().trim().to_string(),
                w.spaces.build_check.is_active(),
                if tail_n > 0 { Some(tail_n) } else { None },
            )
        };
        if id.is_empty() {
            ui_l.borrow().spaces.status.set_text("Укажите ID пространства");
            return;
        }
        ui_l.borrow().spaces.status.set_text("Логи: загрузка…");
        run_space_tool(&ctx_l, move |c| {
            c.space_logs(&id, build, tail).map_err(|e| e.to_string())
        });
    });

    // Pause / restart / factory reboot / dev-mode stop
    let ui_p = ui.clone();
    let ctx_p = ctx.clone();
    ui.borrow().spaces.pause_btn.connect_clicked(move |_| {
        let id = { ui_p.borrow().spaces.id.text().trim().to_string() };
        if id.is_empty() {
            return;
        }
        let ui_c = ui_p.clone();
        let ctx_c = ctx_p.clone();
        let detail = id.clone();
        ask_confirm(&ui_p, "Приостановить Space?", &detail, move || {
            ui_c.borrow().spaces.status.set_text("Пауза…");
            run_space_tool(&ctx_c, move |c| c.space_pause(&id).map_err(|e| e.to_string()));
        });
    });

    let ui_r = ui.clone();
    let ctx_r = ctx.clone();
    ui.borrow().spaces.restart_btn.connect_clicked(move |_| {
        let id = { ui_r.borrow().spaces.id.text().trim().to_string() };
        if id.is_empty() {
            return;
        }
        let ui_c = ui_r.clone();
        let ctx_c = ctx_r.clone();
        let detail = id.clone();
        ask_confirm(&ui_r, "Перезапустить Space?", &detail, move || {
            ui_c.borrow().spaces.status.set_text("Перезапуск…");
            run_space_tool(&ctx_c, move |c| {
                c.space_restart(&id, false).map_err(|e| e.to_string())
            });
        });
    });

    let ui_f = ui.clone();
    let ctx_f = ctx.clone();
    ui.borrow()
        .spaces
        .factory_restart_btn
        .connect_clicked(move |_| {
            let id = { ui_f.borrow().spaces.id.text().trim().to_string() };
            if id.is_empty() {
                return;
            }
            let ui_c = ui_f.clone();
            let ctx_c = ctx_f.clone();
            ask_confirm(
                &ui_f,
                "Перезапустить с пересборкой?",
                "Space будет пересобран с нуля.",
                move || {
                    ui_c.borrow().spaces.status.set_text("Пересборка…");
                    run_space_tool(&ctx_c, move |c| {
                        c.space_restart(&id, true).map_err(|e| e.to_string())
                    });
                },
            );
        });

    let ui_d = ui.clone();
    let ctx_d = ctx.clone();
    ui.borrow().spaces.dev_stop_btn.connect_clicked(move |_| {
        let id = { ui_d.borrow().spaces.id.text().trim().to_string() };
        if id.is_empty() {
            return;
        }
        let ui_c = ui_d.clone();
        let ctx_c = ctx_d.clone();
        let detail = id.clone();
        ask_confirm(&ui_d, "Остановить dev-mode?", &detail, move || {
            ui_c.borrow().spaces.status.set_text("Остановка dev-mode…");
            run_space_tool(&ctx_c, move |c| {
                c.space_dev_mode(&id, true).map_err(|e| e.to_string())
            });
        });
    });

    // Hardware list
    let ui_h = ui.clone();
    let ctx_h = ctx.clone();
    ui.borrow().spaces.hardware_btn.connect_clicked(move |_| {
        log::op("SPACE", "spaces hardware: запрос");
        run_space_tool(&ctx_h, |c| c.spaces_hardware().map_err(|e| e.to_string()));
        let _ = &ui_h;
    });

    // Settings: sleep-time + hardware
    let ui_ss = ui.clone();
    let ctx_ss = ctx.clone();
    ui.borrow().spaces.settings_btn.connect_clicked(move |_| {
        let (id, sleep_raw, hw) = {
            let w = ui_ss.borrow();
            (
                w.spaces.id.text().trim().to_string(),
                w.spaces.sleep_entry.text().trim().to_string(),
                w.spaces.hardware_entry.text().trim().to_string(),
            )
        };
        if id.is_empty() {
            return;
        }
        if sleep_raw.is_empty() && hw.is_empty() {
            ui_ss
                .borrow()
                .spaces
                .status
                .set_text("Укажите sleep-time и/или hardware");
            return;
        }
        let sleep = if sleep_raw.is_empty() {
            None
        } else {
            match sleep_raw.parse::<u32>() {
                Ok(v) => Some(v),
                Err(_) => {
                    ui_ss
                        .borrow()
                        .spaces
                        .status
                        .set_text("sleep-time должен быть числом");
                    return;
                }
            }
        };
        let hw_opt = if hw.is_empty() { None } else { Some(hw) };
        ui_ss.borrow().spaces.status.set_text("Настройки: применяем…");
        run_space_tool(&ctx_ss, move |c| {
            c.space_settings(&id, sleep, hw_opt.as_deref())
                .map_err(|e| e.to_string())
        });
    });

    // Hot reload: file picker + run
    {
        let window = ui.borrow().window.clone();
        let dialog = gtk4::FileDialog::new();
        let entry = ui.borrow().spaces.reload_local.clone();
        ui.borrow().spaces.reload_pick_btn.connect_clicked(move |_| {
            let entry_c = entry.clone();
            dialog.open(Some(&window), None::<&gio::Cancellable>, move |res| {
                if let Ok(file) = res {
                    if let Some(path) = file.path() {
                        entry_c.set_text(&path.to_string_lossy());
                    }
                }
            });
        });
    }
    let ui_hr = ui.clone();
    let ctx_hr = ctx.clone();
    ui.borrow().spaces.reload_btn.connect_clicked(move |_| {
        let (id, remote, local) = {
            let w = ui_hr.borrow();
            (
                w.spaces.id.text().trim().to_string(),
                w.spaces.reload_remote.text().trim().to_string(),
                w.spaces.reload_local.text().trim().to_string(),
            )
        };
        if id.is_empty() || local.is_empty() {
            ui_hr
                .borrow()
                .spaces
                .status
                .set_text("Укажите ID пространства и локальный файл");
            return;
        }
        let remote_opt = if remote.is_empty() { None } else { Some(remote) };
        ui_hr.borrow().spaces.status.set_text("Hot reload…");
        let local_path = PathBuf::from(local);
        run_space_tool(&ctx_hr, move |c| {
            c.space_hot_reload(&id, remote_opt.as_deref(), &local_path)
                .map_err(|e| e.to_string())
        });
    });

    // Credentials kind changes visibility
    {
        let value = ui.borrow().spaces.cred_value.clone();
        ui.borrow().spaces.cred_kind.connect_changed(move |combo| {
            let secret = combo.active_id().map(|s| s.to_string()).as_deref() == Some("secret");
            value.set_visibility(!secret);
            value.set_input_purpose(if secret {
                gtk4::InputPurpose::Password
            } else {
                gtk4::InputPurpose::FreeForm
            });
        });
    }

    // Credentials add
    let ui_ca = ui.clone();
    let ctx_ca = ctx.clone();
    ui.borrow().spaces.cred_add_btn.connect_clicked(move |_| {
        let (id, kind, key, value) = {
            let w = ui_ca.borrow();
            (
                w.spaces.id.text().trim().to_string(),
                w.spaces
                    .cred_kind
                    .active_id()
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| "secret".into()),
                w.spaces.cred_key.text().trim().to_string(),
                w.spaces.cred_value.text().trim().to_string(),
            )
        };
        if id.is_empty() {
            return;
        }
        if kind == "volume" {
            if value.is_empty() {
                ui_ca
                    .borrow()
                    .spaces
                    .status
                    .set_text("Укажите volume spec в поле значения");
                return;
            }
            ui_ca.borrow().spaces.status.set_text("Volumes set…");
            let specs = vec![value];
            run_space_tool(&ctx_ca, move |c| {
                c.space_volumes_set(&id, &specs).map_err(|e| e.to_string())
            });
            return;
        }
        if key.is_empty() {
            ui_ca.borrow().spaces.status.set_text("Укажите KEY");
            return;
        }
        let pair = format!("{key}={value}");
        ui_ca.borrow().spaces.status.set_text("Сохранение…");
        if kind == "variable" {
            run_space_tool(&ctx_ca, move |c| {
                c.space_variables_add(&id, &[pair]).map_err(|e| e.to_string())
            });
        } else {
            run_space_tool(&ctx_ca, move |c| {
                c.space_secrets_add(&id, &[pair]).map_err(|e| e.to_string())
            });
        }
    });

    // Credentials delete
    let ui_cd = ui.clone();
    let ctx_cd = ctx.clone();
    ui.borrow().spaces.cred_delete_btn.connect_clicked(move |_| {
        let (id, kind, key) = {
            let w = ui_cd.borrow();
            (
                w.spaces.id.text().trim().to_string(),
                w.spaces
                    .cred_kind
                    .active_id()
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| "secret".into()),
                w.spaces.cred_key.text().trim().to_string(),
            )
        };
        if id.is_empty() {
            return;
        }
        if kind != "volume" && key.is_empty() {
            ui_cd.borrow().spaces.status.set_text("Укажите KEY");
            return;
        }
        let ui_c = ui_cd.clone();
        let ctx_c = ctx_cd.clone();
        let detail = if kind == "volume" {
            "Удалить все volumes у Space?".to_string()
        } else {
            format!("Удалить {kind} «{key}» у {id}?")
        };
        ask_confirm(&ui_cd, "Удалить?", &detail, move || {
            ui_c.borrow().spaces.status.set_text("Удаление…");
            if kind == "volume" {
                run_space_tool(&ctx_c, move |c| {
                    c.space_volumes_delete(&id).map_err(|e| e.to_string())
                });
            } else if kind == "variable" {
                run_space_tool(&ctx_c, move |c| {
                    c.space_variables_delete(&id, &key).map_err(|e| e.to_string())
                });
            } else {
                run_space_tool(&ctx_c, move |c| {
                    c.space_secrets_delete(&id, &key).map_err(|e| e.to_string())
                });
            }
        });
    });

    // Credentials list
    let ui_cl = ui.clone();
    let ctx_cl = ctx.clone();
    ui.borrow().spaces.cred_list_btn.connect_clicked(move |_| {
        let (id, kind) = {
            let w = ui_cl.borrow();
            (
                w.spaces.id.text().trim().to_string(),
                w.spaces
                    .cred_kind
                    .active_id()
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| "secret".into()),
            )
        };
        if id.is_empty() {
            return;
        }
        ui_cl.borrow().spaces.status.set_text("Список…");
        match kind.as_str() {
            "variable" => run_space_tool(&ctx_cl, move |c| {
                c.space_variables_list(&id).map_err(|e| e.to_string())
            }),
            "volume" => run_space_tool(&ctx_cl, move |c| {
                c.space_volumes_list(&id).map_err(|e| e.to_string())
            }),
            _ => run_space_tool(&ctx_cl, move |c| {
                c.space_secrets_list(&id).map_err(|e| e.to_string())
            }),
        };
    });
}

fn current_repo(ui: &Rc<std::cell::RefCell<Ui>>) -> (String, RepoType) {
    let (rc, trc) = {
        let w = ui.borrow();
        (w.repo_current.clone(), w.repo_current_type.clone())
    };
    let id = rc.borrow().clone();
    let kind = *trc.borrow();
    (id, kind)
}

fn parse_num(text: &str) -> Option<u32> {
    text.trim().parse::<u32>().ok()
}

fn run_misc_tool<F>(ctx: &Rc<std::cell::RefCell<AppCtx>>, tag: &'static str, f: F)
where
    F: FnOnce(&HfClient) -> Result<String, String> + Send + 'static,
{
    let client = client_for(ctx);
    let evt_tx = ctx.borrow().evt_tx.clone();
    std::thread::spawn(move || {
        let res = f(&client);
        match &res {
            Ok(out) => log::op("TOOL", &format!("{tag}: ok ({} симв.)", out.len())),
            Err(e) => log::op("TOOL", &format!("{tag}: ошибка: {e}")),
        }
        let _ = evt_tx.send(UiEvent::MiscToolDone(tag.to_string(), res));
    });
}

fn set_disc_status(ui: &Rc<std::cell::RefCell<Ui>>, text: &str) {
    repo_page::set_disc_result(&ui.borrow().repo, text);
}

fn wire_repo_discussions(ui: &Rc<std::cell::RefCell<Ui>>, ctx: &Rc<std::cell::RefCell<AppCtx>>) {
    // List
    let ui_l = ui.clone();
    let ctx_l = ctx.clone();
    ui.borrow().repo.disc_list_btn.connect_clicked(move |_| {
        let (id, kind) = current_repo(&ui_l);
        if id.is_empty() {
            return;
        }
        set_disc_status(&ui_l, "Список обсуждений…");
        run_misc_tool(&ctx_l, "discussions", move |c| {
            c.discussions_list(kind, &id, None, 30)
                .map(json_pretty)
                .map_err(|e| e.to_string())
        });
    });

    // Info
    let ui_i = ui.clone();
    let ctx_i = ctx.clone();
    ui.borrow().repo.disc_info_btn.connect_clicked(move |_| {
        let (id, kind) = current_repo(&ui_i);
        let num = { parse_num(&ui_i.borrow().repo.disc_num.text()) };
        let Some(num) = num else {
            set_disc_status(&ui_i, "Укажите номер обсуждения");
            return;
        };
        set_disc_status(&ui_i, "Инфо…");
        run_misc_tool(&ctx_i, "discussions", move |c| {
            c.discussion_info(kind, &id, num)
                .map(json_pretty)
                .map_err(|e| e.to_string())
        });
    });

    // Diff
    let ui_df = ui.clone();
    let ctx_df = ctx.clone();
    ui.borrow().repo.disc_diff_btn.connect_clicked(move |_| {
        let (id, kind) = current_repo(&ui_df);
        let Some(num) = parse_num(&ui_df.borrow().repo.disc_num.text()) else {
            set_disc_status(&ui_df, "Укажите номер обсуждения");
            return;
        };
        set_disc_status(&ui_df, "Diff…");
        run_misc_tool(&ctx_df, "discussions", move |c| {
            c.discussion_diff(kind, &id, num).map_err(|e| e.to_string())
        });
    });

    // Create
    let ui_cr = ui.clone();
    let ctx_cr = ctx.clone();
    ui.borrow().repo.disc_create_btn.connect_clicked(move |_| {
        let (id, kind) = current_repo(&ui_cr);
        let (title, body, pr) = {
            let w = ui_cr.borrow();
            (
                w.repo.disc_title.text().trim().to_string(),
                w.repo.disc_body.text().to_string(),
                w.repo.disc_pr.is_active(),
            )
        };
        if id.is_empty() || title.is_empty() {
            set_disc_status(&ui_cr, "Укажите репозиторий и заголовок");
            return;
        }
        set_disc_status(&ui_cr, "Создание…");
        run_misc_tool(&ctx_cr, "discussions", move |c| {
            c.discussion_create(kind, &id, &title, &body, pr)
                .map_err(|e| e.to_string())
        });
    });

    // Comment
    let ui_cm = ui.clone();
    let ctx_cm = ctx.clone();
    ui.borrow().repo.disc_comment_btn.connect_clicked(move |_| {
        let (id, kind) = current_repo(&ui_cm);
        let (num, body) = {
            let w = ui_cm.borrow();
            (
                parse_num(&w.repo.disc_num.text()),
                w.repo.disc_body.text().to_string(),
            )
        };
        let Some(num) = num else {
            set_disc_status(&ui_cm, "Укажите номер обсуждения");
            return;
        };
        if body.trim().is_empty() {
            set_disc_status(&ui_cm, "Введите текст комментария");
            return;
        }
        set_disc_status(&ui_cm, "Комментарий…");
        run_misc_tool(&ctx_cm, "discussions", move |c| {
            c.discussion_comment(kind, &id, num, &body)
                .map_err(|e| e.to_string())
        });
    });

    // Close
    let ui_cl = ui.clone();
    let ctx_cl = ctx.clone();
    ui.borrow().repo.disc_close_btn.connect_clicked(move |_| {
        let (id, kind) = current_repo(&ui_cl);
        let (num, body) = {
            let w = ui_cl.borrow();
            (
                parse_num(&w.repo.disc_num.text()),
                w.repo.disc_body.text().to_string(),
            )
        };
        let Some(num) = num else {
            set_disc_status(&ui_cl, "Укажите номер обсуждения");
            return;
        };
        let ui_c = ui_cl.clone();
        let ctx_c = ctx_cl.clone();
        let detail = format!("Закрыть обсуждение #{num}?");
        let id_c = id.clone();
        let body_c = body.clone();
        ask_confirm(&ui_cl, "Закрыть обсуждение?", &detail, move || {
            set_disc_status(&ui_c, "Закрытие…");
            run_misc_tool(&ctx_c, "discussions", move |c| {
                let comment = if body_c.trim().is_empty() {
                    None
                } else {
                    Some(body_c.as_str())
                };
                c.discussion_close(kind, &id_c, num, comment)
                    .map_err(|e| e.to_string())
            });
        });
    });

    // Reopen
    let ui_ro = ui.clone();
    let ctx_ro = ctx.clone();
    ui.borrow().repo.disc_reopen_btn.connect_clicked(move |_| {
        let (id, kind) = current_repo(&ui_ro);
        let (num, body) = {
            let w = ui_ro.borrow();
            (
                parse_num(&w.repo.disc_num.text()),
                w.repo.disc_body.text().to_string(),
            )
        };
        let Some(num) = num else {
            set_disc_status(&ui_ro, "Укажите номер обсуждения");
            return;
        };
        set_disc_status(&ui_ro, "Открытие…");
        run_misc_tool(&ctx_ro, "discussions", move |c| {
            let comment = if body.trim().is_empty() {
                None
            } else {
                Some(body.as_str())
            };
            c.discussion_reopen(kind, &id, num, comment)
                .map_err(|e| e.to_string())
        });
    });

    // Rename
    let ui_rn = ui.clone();
    let ctx_rn = ctx.clone();
    ui.borrow().repo.disc_rename_btn.connect_clicked(move |_| {
        let (id, kind) = current_repo(&ui_rn);
        let (num, title) = {
            let w = ui_rn.borrow();
            (
                parse_num(&w.repo.disc_num.text()),
                w.repo.disc_title.text().trim().to_string(),
            )
        };
        let Some(num) = num else {
            set_disc_status(&ui_rn, "Укажите номер обсуждения");
            return;
        };
        if title.is_empty() {
            set_disc_status(&ui_rn, "Введите новый заголовок");
            return;
        }
        set_disc_status(&ui_rn, "Переименование…");
        run_misc_tool(&ctx_rn, "discussions", move |c| {
            c.discussion_rename(kind, &id, num, &title)
                .map_err(|e| e.to_string())
        });
    });

    // Merge
    let ui_mg = ui.clone();
    let ctx_mg = ctx.clone();
    ui.borrow().repo.disc_merge_btn.connect_clicked(move |_| {
        let (id, kind) = current_repo(&ui_mg);
        let (num, body) = {
            let w = ui_mg.borrow();
            (
                parse_num(&w.repo.disc_num.text()),
                w.repo.disc_body.text().to_string(),
            )
        };
        let Some(num) = num else {
            set_disc_status(&ui_mg, "Укажите номер обсуждения");
            return;
        };
        let ui_c = ui_mg.clone();
        let ctx_c = ctx_mg.clone();
        let detail = format!("Слить pull request #{num}?");
        let id_c = id.clone();
        ask_confirm(&ui_mg, "Слить PR?", &detail, move || {
            set_disc_status(&ui_c, "Слияние…");
            run_misc_tool(&ctx_c, "discussions", move |c| {
                let comment = if body.trim().is_empty() {
                    None
                } else {
                    Some(body.as_str())
                };
                c.discussion_merge(kind, &id_c, num, comment)
                    .map_err(|e| e.to_string())
            });
        });
    });
}

/// Collections page handlers.
fn wire_collections(ui: &Rc<std::cell::RefCell<Ui>>, ctx: &Rc<std::cell::RefCell<AppCtx>>) {
    let ui_l = ui.clone();
    let ctx_l = ctx.clone();
    ui.borrow().collections.list_btn.connect_clicked(move |_| {
        let (owner, item, sort, limit) = {
            let w = ui_l.borrow();
            let c = &w.collections;
            let sort_id = c.sort.active_id().map(|s| s.to_string()).unwrap_or_default();
            (
                c.owner.text().trim().to_string(),
                c.item_id.text().trim().to_string(),
                if sort_id.is_empty() { None } else { Some(sort_id) },
                c.limit.value().round() as u32,
            )
        };
        collections_page::set_result(&ui_l.borrow().collections, "Список…", "");
        let owner_opt = if owner.is_empty() { None } else { Some(owner) };
        let item_opt = if item.is_empty() { None } else { Some(item) };
        run_misc_tool(&ctx_l, "collections", move |c| {
            c.collections_list(owner_opt.as_deref(), item_opt.as_deref(), sort.as_deref(), limit)
                .map(json_pretty)
                .map_err(|e| e.to_string())
        });
    });

    let ui_i = ui.clone();
    let ctx_i = ctx.clone();
    ui.borrow().collections.info_btn.connect_clicked(move |_| {
        let slug = { ui_i.borrow().collections.slug.text().trim().to_string() };
        if slug.is_empty() {
            return;
        }
        collections_page::set_result(&ui_i.borrow().collections, "Инфо…", "");
        run_misc_tool(&ctx_i, "collections", move |c| {
            c.collection_info(&slug).map(json_pretty).map_err(|e| e.to_string())
        });
    });

    let ui_cr = ui.clone();
    let ctx_cr = ctx.clone();
    ui.borrow().collections.create_btn.connect_clicked(move |_| {
        let (title, namespace, desc, private) = {
            let w = ui_cr.borrow();
            let c = &w.collections;
            (
                c.title.text().trim().to_string(),
                c.owner.text().trim().to_string(),
                c.description.text().trim().to_string(),
                c.private_check.is_active(),
            )
        };
        if title.is_empty() {
            return;
        }
        collections_page::set_result(&ui_cr.borrow().collections, "Создание…", "");
        let ns = if namespace.is_empty() { None } else { Some(namespace) };
        let d = if desc.is_empty() { None } else { Some(desc) };
        run_misc_tool(&ctx_cr, "collections", move |c| {
            c.collection_create(&title, ns.as_deref(), d.as_deref(), private)
                .map_err(|e| e.to_string())
        });
    });

    let ui_up = ui.clone();
    let ctx_up = ctx.clone();
    ui.borrow().collections.update_btn.connect_clicked(move |_| {
        let (slug, title, desc, private) = {
            let w = ui_up.borrow();
            let c = &w.collections;
            (
                c.slug.text().trim().to_string(),
                c.title.text().trim().to_string(),
                c.description.text().trim().to_string(),
                c.private_check.is_active(),
            )
        };
        if slug.is_empty() {
            return;
        }
        collections_page::set_result(&ui_up.borrow().collections, "Обновление…", "");
        let t = if title.is_empty() { None } else { Some(title) };
        let d = if desc.is_empty() { None } else { Some(desc) };
        run_misc_tool(&ctx_up, "collections", move |c| {
            c.collection_update(&slug, t.as_deref(), d.as_deref(), private)
                .map_err(|e| e.to_string())
        });
    });

    let ui_del = ui.clone();
    let ctx_del = ctx.clone();
    ui.borrow().collections.delete_btn.connect_clicked(move |_| {
        let slug = { ui_del.borrow().collections.slug.text().trim().to_string() };
        if slug.is_empty() {
            return;
        }
        let ui_c = ui_del.clone();
        let ctx_c = ctx_del.clone();
        let detail = format!("Удалить коллекцию {slug}?");
        let slug_c = slug.clone();
        ask_confirm(&ui_del, "Удалить коллекцию?", &detail, move || {
            collections_page::set_result(&ui_c.borrow().collections, "Удаление…", "");
            run_misc_tool(&ctx_c, "collections", move |c| {
                c.collection_delete(&slug_c).map_err(|e| e.to_string())
            });
        });
    });

    let ui_add = ui.clone();
    let ctx_add = ctx.clone();
    ui.borrow().collections.add_item_btn.connect_clicked(move |_| {
        let (slug, item_id, item_type, note) = {
            let w = ui_add.borrow();
            let c = &w.collections;
            (
                c.slug.text().trim().to_string(),
                c.item_id.text().trim().to_string(),
                c.item_type.active_id().map(|s| s.to_string()).unwrap_or_else(|| "model".into()),
                c.note.text().trim().to_string(),
            )
        };
        if slug.is_empty() || item_id.is_empty() {
            return;
        }
        collections_page::set_result(&ui_add.borrow().collections, "Добавление…", "");
        let n = if note.is_empty() { None } else { Some(note) };
        run_misc_tool(&ctx_add, "collections", move |c| {
            c.collection_add_item(&slug, &item_id, &item_type, n.as_deref())
                .map_err(|e| e.to_string())
        });
    });

    let ui_upd = ui.clone();
    let ctx_upd = ctx.clone();
    ui.borrow().collections.update_item_btn.connect_clicked(move |_| {
        let (slug, obj_id, note, pos_raw) = {
            let w = ui_upd.borrow();
            let c = &w.collections;
            (
                c.slug.text().trim().to_string(),
                c.item_object_id.text().trim().to_string(),
                c.note.text().trim().to_string(),
                c.position.text().trim().to_string(),
            )
        };
        if slug.is_empty() || obj_id.is_empty() {
            return;
        }
        let pos = if pos_raw.is_empty() { None } else { pos_raw.parse::<i64>().ok() };
        let n = if note.is_empty() { None } else { Some(note) };
        collections_page::set_result(&ui_upd.borrow().collections, "Обновление item…", "");
        run_misc_tool(&ctx_upd, "collections", move |c| {
            c.collection_update_item(&slug, &obj_id, n.as_deref(), pos)
                .map_err(|e| e.to_string())
        });
    });

    let ui_di = ui.clone();
    let ctx_di = ctx.clone();
    ui.borrow().collections.delete_item_btn.connect_clicked(move |_| {
        let (slug, obj_id) = {
            let w = ui_di.borrow();
            let c = &w.collections;
            (
                c.slug.text().trim().to_string(),
                c.item_object_id.text().trim().to_string(),
            )
        };
        if slug.is_empty() || obj_id.is_empty() {
            return;
        }
        let ui_c = ui_di.clone();
        let ctx_c = ctx_di.clone();
        let detail = format!("Удалить item {obj_id} из {slug}?");
        ask_confirm(&ui_di, "Удалить item?", &detail, move || {
            collections_page::set_result(&ui_c.borrow().collections, "Удаление item…", "");
            run_misc_tool(&ctx_c, "collections", move |c| {
                c.collection_delete_item(&slug, &obj_id).map_err(|e| e.to_string())
            });
        });
    });
}

/// Webhooks page handlers.
fn wire_webhooks(ui: &Rc<std::cell::RefCell<Ui>>, ctx: &Rc<std::cell::RefCell<AppCtx>>) {
    let ui_l = ui.clone();
    let ctx_l = ctx.clone();
    ui.borrow().webhooks.list_btn.connect_clicked(move |_| {
        webhooks_page::set_result(&ui_l.borrow().webhooks, "Список…", "");
        run_misc_tool(&ctx_l, "webhooks", |c| {
            c.webhooks_list().map(json_pretty).map_err(|e| e.to_string())
        });
    });

    let ui_i = ui.clone();
    let ctx_i = ctx.clone();
    ui.borrow().webhooks.info_btn.connect_clicked(move |_| {
        let id = { ui_i.borrow().webhooks.id.text().trim().to_string() };
        if id.is_empty() {
            return;
        }
        webhooks_page::set_result(&ui_i.borrow().webhooks, "Инфо…", "");
        run_misc_tool(&ctx_i, "webhooks", move |c| {
            c.webhook_info(&id).map(json_pretty).map_err(|e| e.to_string())
        });
    });

    let ui_cr = ui.clone();
    let ctx_cr = ctx.clone();
    ui.borrow().webhooks.create_btn.connect_clicked(move |_| {
        let (url, watch, domain, secret) = {
            let w = ui_cr.borrow();
            let wh = &w.webhooks;
            (
                wh.url.text().trim().to_string(),
                wh.watch.text().trim().to_string(),
                wh.domain.active_id().map(|s| s.to_string()).unwrap_or_else(|| "repo".into()),
                wh.secret.text().trim().to_string(),
            )
        };
        webhooks_page::set_result(&ui_cr.borrow().webhooks, "Создание…", "");
        let u = if url.is_empty() { None } else { Some(url) };
        let wv = if watch.is_empty() { None } else { Some(watch) };
        let d = if domain.is_empty() { None } else { Some(domain) };
        let s = if secret.is_empty() { None } else { Some(secret) };
        run_misc_tool(&ctx_cr, "webhooks", move |c| {
            c.webhook_create(u.as_deref(), wv.as_deref(), d.as_deref(), s.as_deref())
                .map_err(|e| e.to_string())
        });
    });

    let ui_up = ui.clone();
    let ctx_up = ctx.clone();
    ui.borrow().webhooks.update_btn.connect_clicked(move |_| {
        let (id, url, watch, domain, secret) = {
            let w = ui_up.borrow();
            let wh = &w.webhooks;
            (
                wh.id.text().trim().to_string(),
                wh.url.text().trim().to_string(),
                wh.watch.text().trim().to_string(),
                wh.domain.active_id().map(|s| s.to_string()).unwrap_or_else(|| "repo".into()),
                wh.secret.text().trim().to_string(),
            )
        };
        if id.is_empty() {
            return;
        }
        webhooks_page::set_result(&ui_up.borrow().webhooks, "Обновление…", "");
        let u = if url.is_empty() { None } else { Some(url) };
        let wv = if watch.is_empty() { None } else { Some(watch) };
        let d = if domain.is_empty() { None } else { Some(domain) };
        let s = if secret.is_empty() { None } else { Some(secret) };
        run_misc_tool(&ctx_up, "webhooks", move |c| {
            c.webhook_update(&id, u.as_deref(), wv.as_deref(), d.as_deref(), s.as_deref())
                .map_err(|e| e.to_string())
        });
    });

    let ui_del = ui.clone();
    let ctx_del = ctx.clone();
    ui.borrow().webhooks.delete_btn.connect_clicked(move |_| {
        let id = { ui_del.borrow().webhooks.id.text().trim().to_string() };
        if id.is_empty() {
            return;
        }
        let ui_c = ui_del.clone();
        let ctx_c = ctx_del.clone();
        let detail = format!("Удалить вебхук {id}?");
        let id_c = id.clone();
        ask_confirm(&ui_del, "Удалить вебхук?", &detail, move || {
            webhooks_page::set_result(&ui_c.borrow().webhooks, "Удаление…", "");
            run_misc_tool(&ctx_c, "webhooks", move |c| {
                c.webhook_delete(&id_c).map_err(|e| e.to_string())
            });
        });
    });

    for enable in [true, false] {
        let ui_e = ui.clone();
        let ctx_e = ctx.clone();
        let btn = if enable {
            ui.borrow().webhooks.enable_btn.clone()
        } else {
            ui.borrow().webhooks.disable_btn.clone()
        };
        btn.connect_clicked(move |_| {
            let id = { ui_e.borrow().webhooks.id.text().trim().to_string() };
            if id.is_empty() {
                return;
            }
            webhooks_page::set_result(
                &ui_e.borrow().webhooks,
                if enable { "Включение…" } else { "Выключение…" },
                "",
            );
            run_misc_tool(&ctx_e, "webhooks", move |c| {
                c.webhook_set_enabled(&id, enable).map_err(|e| e.to_string())
            });
        });
    }
}

/// Papers page handlers.
fn wire_papers(ui: &Rc<std::cell::RefCell<Ui>>, ctx: &Rc<std::cell::RefCell<AppCtx>>) {
    let ui_l = ui.clone();
    let ctx_l = ctx.clone();
    ui.borrow().papers.list_btn.connect_clicked(move |_| {
        let (date, week, month, submitter, sort, limit) = {
            let w = ui_l.borrow();
            let p = &w.papers;
            let sort_id = p.sort.active_id().map(|s| s.to_string()).unwrap_or_default();
            (
                p.date.text().trim().to_string(),
                p.week.text().trim().to_string(),
                p.month.text().trim().to_string(),
                p.submitter.text().trim().to_string(),
                if sort_id.is_empty() { None } else { Some(sort_id) },
                p.limit.value().round() as u32,
            )
        };
        papers_page::set_result(&ui_l.borrow().papers, "Список статей…", "");
        let d = if date.is_empty() { None } else { Some(date) };
        let wk = if week.is_empty() { None } else { Some(week) };
        let mo = if month.is_empty() { None } else { Some(month) };
        let sub = if submitter.is_empty() { None } else { Some(submitter) };
        run_misc_tool(&ctx_l, "papers", move |c| {
            c.papers_list(d.as_deref(), wk.as_deref(), mo.as_deref(), sub.as_deref(), sort.as_deref(), limit)
                .map(json_pretty)
                .map_err(|e| e.to_string())
        });
    });

    let ui_s = ui.clone();
    let ctx_s = ctx.clone();
    ui.borrow().papers.search_btn.connect_clicked(move |_| {
        let (query, limit) = {
            let w = ui_s.borrow();
            (
                w.papers.query.text().trim().to_string(),
                w.papers.limit.value().round() as u32,
            )
        };
        if query.is_empty() {
            return;
        }
        papers_page::set_result(&ui_s.borrow().papers, "Поиск…", "");
        run_misc_tool(&ctx_s, "papers", move |c| {
            c.papers_search(&query, limit).map(json_pretty).map_err(|e| e.to_string())
        });
    });

    let ui_i = ui.clone();
    let ctx_i = ctx.clone();
    ui.borrow().papers.info_btn.connect_clicked(move |_| {
        let id = { ui_i.borrow().papers.paper_id.text().trim().to_string() };
        if id.is_empty() {
            return;
        }
        papers_page::set_result(&ui_i.borrow().papers, "Инфо…", "");
        run_misc_tool(&ctx_i, "papers", move |c| {
            c.paper_info(&id).map(json_pretty).map_err(|e| e.to_string())
        });
    });

    let ui_r = ui.clone();
    let ctx_r = ctx.clone();
    ui.borrow().papers.read_btn.connect_clicked(move |_| {
        let id = { ui_r.borrow().papers.paper_id.text().trim().to_string() };
        if id.is_empty() {
            return;
        }
        let key = format!("paper-{id}");
        let window = ui_r.borrow().window.clone();
        readme_view::show_loading(&window, &key);
        let evt_tx = ctx_r.borrow().evt_tx.clone();
        let client = client_for(&ctx_r);
        std::thread::spawn(move || {
            let res = client.paper_read(&id).map_err(|e| e.to_string());
            let _ = evt_tx.send(UiEvent::PaperReadDone(key, res));
        });
    });
}

fn parse_opt_u32(s: &str) -> Option<u32> {
    s.trim().parse::<u32>().ok()
}

fn parse_opt_f64(s: &str) -> Option<f64> {
    s.trim().parse::<f64>().ok()
}

fn split_ws(text: &str) -> Vec<String> {
    text.split_whitespace().map(|s| s.to_string()).collect()
}

fn wire_jobs(ui: &Rc<std::cell::RefCell<Ui>>, ctx: &Rc<std::cell::RefCell<AppCtx>>) {
    // ps
    let ui_ps = ui.clone();
    let ctx_ps = ctx.clone();
    ui.borrow().jobs.ps_btn.connect_clicked(move |_| {
        let ns = { ui_ps.borrow().jobs.namespace.text().trim().to_string() };
        jobs_page::set_result(&ui_ps.borrow().jobs, "jobs ps…", "");
        let ns_opt = if ns.is_empty() { None } else { Some(ns) };
        run_misc_tool(&ctx_ps, "jobs", move |c| {
            c.jobs_ps(ns_opt.as_deref()).map(json_pretty).map_err(|e| e.to_string())
        });
    });

    // run
    let ui_run = ui.clone();
    let ctx_run = ctx.clone();
    ui.borrow().jobs.run_btn.connect_clicked(move |_| {
        let (ns, image, command, env_file, secrets_file, flavor, timeout) = {
            let w = ui_run.borrow();
            let j = &w.jobs;
            (
                j.namespace.text().trim().to_string(),
                j.image.text().trim().to_string(),
                j.command.text().trim().to_string(),
                j.env_file.text().trim().to_string(),
                j.secrets_file.text().trim().to_string(),
                j.flavor.text().trim().to_string(),
                j.timeout.text().trim().to_string(),
            )
        };
        if image.is_empty() {
            jobs_page::set_result(&ui_run.borrow().jobs, "Укажите образ", "");
            return;
        }
        let ui_c = ui_run.clone();
        let ctx_c = ctx_run.clone();
        ask_confirm(
            &ui_run,
            "Запустить Job?",
            "Ресурсы HF Jobs могут быть платными. Продолжить?",
            move || {
                jobs_page::set_result(&ui_c.borrow().jobs, "Запуск Job…", "");
                let ns_o = if ns.is_empty() { None } else { Some(ns.clone()) };
                let ef = if env_file.is_empty() { None } else { Some(env_file.clone()) };
                let sf = if secrets_file.is_empty() { None } else { Some(secrets_file.clone()) };
                let fl = if flavor.is_empty() { None } else { Some(flavor.clone()) };
                let to = if timeout.is_empty() { None } else { Some(timeout.clone()) };
                run_misc_tool(&ctx_c, "jobs", move |c| {
                    c.jobs_run(&image, &command, ef.as_deref(), sf.as_deref(), fl.as_deref(), to.as_deref(), ns_o.as_deref())
                        .map_err(|e| e.to_string())
                });
            },
        );
    });

    // inspect
    let ui_i = ui.clone();
    let ctx_i = ctx.clone();
    ui.borrow().jobs.inspect_btn.connect_clicked(move |_| {
        let (ns, id) = {
            let w = ui_i.borrow();
            (w.jobs.namespace.text().trim().to_string(), w.jobs.job_id.text().trim().to_string())
        };
        if id.is_empty() {
            return;
        }
        jobs_page::set_result(&ui_i.borrow().jobs, "inspect…", "");
        let ns_o = if ns.is_empty() { None } else { Some(ns) };
        run_misc_tool(&ctx_i, "jobs", move |c| {
            c.jobs_inspect(&id, ns_o.as_deref()).map(json_pretty).map_err(|e| e.to_string())
        });
    });

    // logs
    let ui_l = ui.clone();
    let ctx_l = ctx.clone();
    ui.borrow().jobs.logs_btn.connect_clicked(move |_| {
        let (ns, id, tail) = {
            let w = ui_l.borrow();
            let t = w.jobs.tail.value().round() as u32;
            (
                w.jobs.namespace.text().trim().to_string(),
                w.jobs.job_id.text().trim().to_string(),
                if t > 0 { Some(t) } else { None },
            )
        };
        if id.is_empty() {
            return;
        }
        jobs_page::set_result(&ui_l.borrow().jobs, "logs…", "");
        let ns_o = if ns.is_empty() { None } else { Some(ns) };
        run_misc_tool(&ctx_l, "jobs", move |c| {
            c.jobs_logs(&id, ns_o.as_deref(), tail).map_err(|e| e.to_string())
        });
    });

    // cancel
    let ui_c = ui.clone();
    let ctx_c = ctx.clone();
    ui.borrow().jobs.cancel_btn.connect_clicked(move |_| {
        let (ns, id) = {
            let w = ui_c.borrow();
            (w.jobs.namespace.text().trim().to_string(), w.jobs.job_id.text().trim().to_string())
        };
        if id.is_empty() {
            return;
        }
        let ui_cc = ui_c.clone();
        let ctx_cc = ctx_c.clone();
        let detail = format!("Отменить job {id}?");
        let id_c = id.clone();
        ask_confirm(&ui_c, "Отменить Job?", &detail, move || {
            jobs_page::set_result(&ui_cc.borrow().jobs, "cancel…", "");
            let ns_o = if ns.is_empty() { None } else { Some(ns.clone()) };
            run_misc_tool(&ctx_cc, "jobs", move |c| {
                c.jobs_cancel(&id_c, ns_o.as_deref()).map_err(|e| e.to_string())
            });
        });
    });

    // stats
    let ui_st = ui.clone();
    let ctx_st = ctx.clone();
    ui.borrow().jobs.stats_btn.connect_clicked(move |_| {
        let (ns, id) = {
            let w = ui_st.borrow();
            (w.jobs.namespace.text().trim().to_string(), w.jobs.job_id.text().trim().to_string())
        };
        jobs_page::set_result(&ui_st.borrow().jobs, "stats…", "");
        let ns_o = if ns.is_empty() { None } else { Some(ns) };
        run_misc_tool(&ctx_st, "jobs", move |c| {
            c.jobs_stats(&id, ns_o.as_deref()).map(json_pretty).map_err(|e| e.to_string())
        });
    });

    // hardware
    let ui_h = ui.clone();
    let ctx_h = ctx.clone();
    ui.borrow().jobs.hardware_btn.connect_clicked(move |_| {
        jobs_page::set_result(&ui_h.borrow().jobs, "hardware…", "");
        run_misc_tool(&ctx_h, "jobs", |c| c.jobs_hardware().map_err(|e| e.to_string()));
    });

    // uv run
    let ui_uv = ui.clone();
    let ctx_uv = ctx.clone();
    ui.borrow().jobs.uv_run_btn.connect_clicked(move |_| {
        let (ns, script, args, image, flavor, env_file, secrets_file, timeout, with_pkg, python, detach) = {
            let w = ui_uv.borrow();
            let j = &w.jobs;
            (
                j.namespace.text().trim().to_string(),
                j.uv_script.text().trim().to_string(),
                j.command.text().trim().to_string(),
                j.image.text().trim().to_string(),
                j.flavor.text().trim().to_string(),
                j.env_file.text().trim().to_string(),
                j.secrets_file.text().trim().to_string(),
                j.timeout.text().trim().to_string(),
                j.uv_with.text().trim().to_string(),
                j.uv_python.text().trim().to_string(),
                j.uv_detach.is_active(),
            )
        };
        if script.is_empty() {
            jobs_page::set_result(&ui_uv.borrow().jobs, "Укажите UV script", "");
            return;
        }
        let opt = |v: String| if v.is_empty() { None } else { Some(v) };
        let ns = opt(ns);
        let image = opt(image);
        let flavor = opt(flavor);
        let env_file = opt(env_file);
        let secrets_file = opt(secrets_file);
        let timeout = opt(timeout);
        let with_pkg = opt(with_pkg);
        let python = opt(python);
        let ui_c = ui_uv.clone();
        let ctx_c = ctx_uv.clone();
        ask_confirm(
            &ui_uv,
            "Запустить UV script?",
            "HF Jobs — платный ресурс. Продолжить?",
            move || {
                jobs_page::set_result(&ui_c.borrow().jobs, "uv run…", "");
                let script_c = script.clone();
                run_misc_tool(&ctx_c, "jobs", move |c| {
                    c.jobs_uv_run(
                        &script_c,
                        &args,
                        image.as_deref(),
                        flavor.as_deref(),
                        env_file.as_deref(),
                        secrets_file.as_deref(),
                        timeout.as_deref(),
                        detach,
                        ns.as_deref(),
                        with_pkg.as_deref(),
                        python.as_deref(),
                    )
                    .map_err(|e| e.to_string())
                });
            },
        );
    });

    // scheduled ps
    let ui_sp = ui.clone();
    let ctx_sp = ctx.clone();
    ui.borrow().jobs.sched_ps_btn.connect_clicked(move |_| {
        let ns = { ui_sp.borrow().jobs.namespace.text().trim().to_string() };
        jobs_page::set_result(&ui_sp.borrow().jobs, "scheduled ps…", "");
        let ns_o = if ns.is_empty() { None } else { Some(ns) };
        run_misc_tool(&ctx_sp, "jobs", move |c| {
            c.jobs_scheduled_ps(ns_o.as_deref()).map(json_pretty).map_err(|e| e.to_string())
        });
    });

    // scheduled inspect
    let ui_si = ui.clone();
    let ctx_si = ctx.clone();
    ui.borrow().jobs.sched_inspect_btn.connect_clicked(move |_| {
        let (ns, ids) = {
            let w = ui_si.borrow();
            (
                w.jobs.namespace.text().trim().to_string(),
                w.jobs.job_id.text().trim().to_string(),
            )
        };
        if ids.is_empty() {
            return;
        }
        jobs_page::set_result(&ui_si.borrow().jobs, "scheduled inspect…", "");
        let ns_o = if ns.is_empty() { None } else { Some(ns) };
        run_misc_tool(&ctx_si, "jobs", move |c| {
            c.jobs_scheduled_inspect(&ids, ns_o.as_deref())
                .map(json_pretty)
                .map_err(|e| e.to_string())
        });
    });

    // scheduled run
    let ui_sr = ui.clone();
    let ctx_sr = ctx.clone();
    ui.borrow().jobs.sched_run_btn.connect_clicked(move |_| {
        let (ns, schedule, image, command, flavor) = {
            let w = ui_sr.borrow();
            let j = &w.jobs;
            (
                j.namespace.text().trim().to_string(),
                j.schedule.text().trim().to_string(),
                j.image.text().trim().to_string(),
                j.command.text().trim().to_string(),
                j.flavor.text().trim().to_string(),
            )
        };
        if schedule.is_empty() || image.is_empty() {
            jobs_page::set_result(&ui_sr.borrow().jobs, "Укажите расписание и образ", "");
            return;
        }
        let ui_c = ui_sr.clone();
        let ctx_c = ctx_sr.clone();
        ask_confirm(&ui_sr, "Создать scheduled Job?", "Scheduled jobs могут быть платными.", move || {
            jobs_page::set_result(&ui_c.borrow().jobs, "scheduled run…", "");
            let ns_o = if ns.is_empty() { None } else { Some(ns.clone()) };
            let fl = if flavor.is_empty() { None } else { Some(flavor.clone()) };
            run_misc_tool(&ctx_c, "jobs", move |c| {
                c.jobs_scheduled_run(&schedule, &image, &command, fl.as_deref(), ns_o.as_deref())
                    .map_err(|e| e.to_string())
            });
        });
    });

    // scheduled actions: suspend/resume/delete
    for action in ["suspend", "resume", "delete"] {
        let ui_a = ui.clone();
        let ctx_a = ctx.clone();
        let btn = match action {
            "suspend" => ui.borrow().jobs.sched_suspend_btn.clone(),
            "resume" => ui.borrow().jobs.sched_resume_btn.clone(),
            _ => ui.borrow().jobs.sched_delete_btn.clone(),
        };
        btn.connect_clicked(move |_| {
            let (ns, id) = {
                let w = ui_a.borrow();
                (w.jobs.namespace.text().trim().to_string(), w.jobs.job_id.text().trim().to_string())
            };
            if id.is_empty() {
                return;
            }
            let ui_c = ui_a.clone();
            let ctx_c = ctx_a.clone();
            let detail = format!("Удалить scheduled job {id}?");
            let run = move || {
                jobs_page::set_result(&ui_c.borrow().jobs, &format!("scheduled {action}…"), "");
                let ns_o = if ns.is_empty() { None } else { Some(ns.clone()) };
                let action_s = action.to_string();
                let id_s = id.clone();
                run_misc_tool(&ctx_c, "jobs", move |c| {
                    c.jobs_scheduled_action(&action_s, &id_s, ns_o.as_deref())
                        .map_err(|e| e.to_string())
                });
            };
            if action == "delete" {
                ask_confirm(&ui_a, "Удалить scheduled job?", &detail, run);
            } else {
                run();
            }
        });
    }
}

fn wire_endpoints(ui: &Rc<std::cell::RefCell<Ui>>, ctx: &Rc<std::cell::RefCell<AppCtx>>) {
    let ui_l = ui.clone();
    let ctx_l = ctx.clone();
    ui.borrow().endpoints.list_btn.connect_clicked(move |_| {
        let ns = { ui_l.borrow().endpoints.namespace.text().trim().to_string() };
        endpoints_page::set_result(&ui_l.borrow().endpoints, "list…", "");
        let ns_o = if ns.is_empty() { None } else { Some(ns) };
        run_misc_tool(&ctx_l, "endpoints", move |c| {
            c.endpoints_list(ns_o.as_deref()).map(json_pretty).map_err(|e| e.to_string())
        });
    });

    let ui_d = ui.clone();
    let ctx_d = ctx.clone();
    ui.borrow().endpoints.describe_btn.connect_clicked(move |_| {
        let (ns, name) = {
            let w = ui_d.borrow();
            (w.endpoints.namespace.text().trim().to_string(), w.endpoints.name.text().trim().to_string())
        };
        if name.is_empty() {
            return;
        }
        endpoints_page::set_result(&ui_d.borrow().endpoints, "describe…", "");
        let ns_o = if ns.is_empty() { None } else { Some(ns) };
        run_misc_tool(&ctx_d, "endpoints", move |c| {
            c.endpoint_describe(&name, ns_o.as_deref()).map(json_pretty).map_err(|e| e.to_string())
        });
    });

    let ui_cat = ui.clone();
    let ctx_cat = ctx.clone();
    ui.borrow().endpoints.catalog_btn.connect_clicked(move |_| {
        endpoints_page::set_result(&ui_cat.borrow().endpoints, "catalog list…", "");
        run_misc_tool(&ctx_cat, "endpoints", |c| {
            c.endpoints_catalog_list().map(json_pretty).map_err(|e| e.to_string())
        });
    });

    let ui_dep = ui.clone();
    let ctx_dep = ctx.clone();
    ui.borrow().endpoints.deploy_btn.connect_clicked(move |_| {
        let d = {
            let w = ui_dep.borrow();
            let e = &w.endpoints;
            (
                e.namespace.text().trim().to_string(),
                e.name.text().trim().to_string(),
                e.repo.text().trim().to_string(),
                e.framework.text().trim().to_string(),
                e.accelerator.text().trim().to_string(),
                e.instance_size.text().trim().to_string(),
                e.instance_type.text().trim().to_string(),
                e.region.text().trim().to_string(),
                e.vendor.text().trim().to_string(),
                e.task.text().trim().to_string(),
                parse_opt_u32(&e.min_replica.text()),
                parse_opt_u32(&e.max_replica.text()),
                parse_opt_u32(&e.scale_timeout.text()),
                e.scaling_metric.active_id().map(|s| s.to_string()).unwrap_or_default(),
                parse_opt_f64(&e.threshold.text()),
            )
        };
        if d.1.is_empty() {
            endpoints_page::set_result(&ui_dep.borrow().endpoints, "Укажите имя endpoint", "");
            return;
        }
        let ui_c = ui_dep.clone();
        let ctx_c = ctx_dep.clone();
        ask_confirm(&ui_dep, "Задеплоить endpoint?", "Inference Endpoints — платный ресурс. Продолжить?", move || {
            endpoints_page::set_result(&ui_c.borrow().endpoints, "deploy…", "");
            let opt = |v: &str| if v.is_empty() { None } else { Some(v.to_string()) };
            let (ns, name, repo, fw, acc, isz, ityp, reg, ven, task, minr, maxr, stz, sm, th) = d.clone();
            run_misc_tool(&ctx_c, "endpoints", move |c| {
                c.endpoint_deploy(
                    &name,
                    opt(&ns).as_deref(),
                    opt(&repo).as_deref(),
                    opt(&fw).as_deref(),
                    opt(&acc).as_deref(),
                    opt(&isz).as_deref(),
                    opt(&ityp).as_deref(),
                    opt(&reg).as_deref(),
                    opt(&ven).as_deref(),
                    opt(&task).as_deref(),
                    minr,
                    maxr,
                    stz,
                    opt(&sm).as_deref(),
                    th,
                )
                .map_err(|e| e.to_string())
            });
        });
    });

    let ui_cd = ui.clone();
    let ctx_cd = ctx.clone();
    ui.borrow().endpoints.catalog_deploy_btn.connect_clicked(move |_| {
        let (ns, name, repo, acc) = {
            let w = ui_cd.borrow();
            let e = &w.endpoints;
            (
                e.namespace.text().trim().to_string(),
                e.name.text().trim().to_string(),
                e.repo.text().trim().to_string(),
                e.accelerator.text().trim().to_string(),
            )
        };
        let ui_c = ui_cd.clone();
        let ctx_c = ctx_cd.clone();
        ask_confirm(&ui_cd, "Catalog deploy?", "Inference Endpoints — платный ресурс. Продолжить?", move || {
            endpoints_page::set_result(&ui_c.borrow().endpoints, "catalog deploy…", "");
            let r = if repo.is_empty() { None } else { Some(repo.clone()) };
            let n = if name.is_empty() { None } else { Some(name.clone()) };
            let a = if acc.is_empty() { None } else { Some(acc.clone()) };
            let ns_o = if ns.is_empty() { None } else { Some(ns.clone()) };
            run_misc_tool(&ctx_c, "endpoints", move |c| {
                c.endpoint_catalog_deploy(r.as_deref(), n.as_deref(), a.as_deref(), ns_o.as_deref())
                    .map_err(|e| e.to_string())
            });
        });
    });

    let ui_ur = ui.clone();
    let ctx_ur = ctx.clone();
    ui.borrow().endpoints.update_btn.connect_clicked(move |_| {
        let d = {
            let w = ui_ur.borrow();
            let e = &w.endpoints;
            (
                e.namespace.text().trim().to_string(),
                e.name.text().trim().to_string(),
                e.repo.text().trim().to_string(),
                e.framework.text().trim().to_string(),
                e.accelerator.text().trim().to_string(),
                e.instance_size.text().trim().to_string(),
                e.instance_type.text().trim().to_string(),
                e.region.text().trim().to_string(),
                e.vendor.text().trim().to_string(),
                e.task.text().trim().to_string(),
                parse_opt_u32(&e.min_replica.text()),
                parse_opt_u32(&e.max_replica.text()),
                parse_opt_u32(&e.scale_timeout.text()),
                e.scaling_metric.active_id().map(|s| s.to_string()).unwrap_or_default(),
                parse_opt_f64(&e.threshold.text()),
            )
        };
        if d.1.is_empty() {
            endpoints_page::set_result(&ui_ur.borrow().endpoints, "Укажите имя endpoint", "");
            return;
        }
        let ui_c = ui_ur.clone();
        let ctx_c = ctx_ur.clone();
        ask_confirm(&ui_ur, "Обновить endpoint?", "Изменение платного ресурса. Продолжить?", move || {
            endpoints_page::set_result(&ui_c.borrow().endpoints, "update…", "");
            let opt = |v: &str| if v.is_empty() { None } else { Some(v.to_string()) };
            let (ns, name, repo, fw, acc, isz, ityp, reg, ven, task, minr, maxr, stz, sm, th) = d.clone();
            run_misc_tool(&ctx_c, "endpoints", move |c| {
                c.endpoint_update(
                    &name,
                    opt(&ns).as_deref(),
                    opt(&repo).as_deref(),
                    opt(&fw).as_deref(),
                    opt(&acc).as_deref(),
                    opt(&isz).as_deref(),
                    opt(&ityp).as_deref(),
                    opt(&reg).as_deref(),
                    opt(&ven).as_deref(),
                    opt(&task).as_deref(),
                    minr,
                    maxr,
                    stz,
                    opt(&sm).as_deref(),
                    th,
                )
                .map_err(|e| e.to_string())
            });
        });
    });

    for action in ["pause", "resume", "scale-to-zero", "delete"] {
        let ui_a = ui.clone();
        let ctx_a = ctx.clone();
        let btn = match action {
            "pause" => ui.borrow().endpoints.pause_btn.clone(),
            "resume" => ui.borrow().endpoints.resume_btn.clone(),
            "scale-to-zero" => ui.borrow().endpoints.scale_zero_btn.clone(),
            _ => ui.borrow().endpoints.delete_btn.clone(),
        };
        btn.connect_clicked(move |_| {
            let (ns, name) = {
                let w = ui_a.borrow();
                (
                    w.endpoints.namespace.text().trim().to_string(),
                    w.endpoints.name.text().trim().to_string(),
                )
            };
            if name.is_empty() {
                return;
            }
            let ui_c = ui_a.clone();
            let ctx_c = ctx_a.clone();
            let detail = format!("Удалить endpoint {name}?");
            let run = move || {
                endpoints_page::set_result(&ui_c.borrow().endpoints, &format!("{action}…"), "");
                let ns_o = if ns.is_empty() { None } else { Some(ns.clone()) };
                let action_s = action.to_string();
                let name_s = name.clone();
                run_misc_tool(&ctx_c, "endpoints", move |c| {
                    c.endpoint_action(&action_s, &name_s, ns_o.as_deref())
                        .map_err(|e| e.to_string())
                });
            };
            if action == "delete" {
                ask_confirm(&ui_a, "Удалить endpoint?", &detail, run);
            } else {
                run();
            }
        });
    }
}

fn wire_buckets(ui: &Rc<std::cell::RefCell<Ui>>, ctx: &Rc<std::cell::RefCell<AppCtx>>) {
    let ui_l = ui.clone();
    let ctx_l = ctx.clone();
    ui.borrow().buckets.list_btn.connect_clicked(move |_| {
        let arg = { ui_l.borrow().buckets.bucket_id.text().trim().to_string() };
        buckets_page::set_result(&ui_l.borrow().buckets, "list…", "");
        let a = if arg.is_empty() { None } else { Some(arg) };
        run_misc_tool(&ctx_l, "buckets", move |c| {
            c.buckets_list(a.as_deref(), None).map(json_pretty).map_err(|e| e.to_string())
        });
    });

    let ui_i = ui.clone();
    let ctx_i = ctx.clone();
    ui.borrow().buckets.info_btn.connect_clicked(move |_| {
        let id = { ui_i.borrow().buckets.bucket_id.text().trim().to_string() };
        if id.is_empty() {
            return;
        }
        buckets_page::set_result(&ui_i.borrow().buckets, "info…", "");
        run_misc_tool(&ctx_i, "buckets", move |c| {
            c.bucket_info(&id).map(json_pretty).map_err(|e| e.to_string())
        });
    });

    let ui_cr = ui.clone();
    let ctx_cr = ctx.clone();
    ui.borrow().buckets.create_btn.connect_clicked(move |_| {
        let (id, private, region) = {
            let w = ui_cr.borrow();
            let b = &w.buckets;
            let r = b.region.active_id().map(|s| s.to_string()).unwrap_or_default();
            (
                b.bucket_id.text().trim().to_string(),
                b.private_check.is_active(),
                if r.is_empty() { None } else { Some(r) },
            )
        };
        if id.is_empty() {
            return;
        }
        buckets_page::set_result(&ui_cr.borrow().buckets, "create…", "");
        run_misc_tool(&ctx_cr, "buckets", move |c| {
            c.bucket_create(&id, private, region.as_deref()).map_err(|e| e.to_string())
        });
    });

    let ui_del = ui.clone();
    let ctx_del = ctx.clone();
    ui.borrow().buckets.delete_btn.connect_clicked(move |_| {
        let id = { ui_del.borrow().buckets.bucket_id.text().trim().to_string() };
        if id.is_empty() {
            return;
        }
        let ui_c = ui_del.clone();
        let ctx_c = ctx_del.clone();
        let detail = format!("Удалить bucket {id}?");
        let id_c = id.clone();
        ask_confirm(&ui_del, "Удалить bucket?", &detail, move || {
            buckets_page::set_result(&ui_c.borrow().buckets, "delete…", "");
            run_misc_tool(&ctx_c, "buckets", move |c| {
                c.bucket_delete(&id_c).map_err(|e| e.to_string())
            });
        });
    });

    let ui_mv = ui.clone();
    let ctx_mv = ctx.clone();
    ui.borrow().buckets.move_btn.connect_clicked(move |_| {
        let (from, to) = {
            let w = ui_mv.borrow();
            (w.buckets.from_id.text().trim().to_string(), w.buckets.to_id.text().trim().to_string())
        };
        if from.is_empty() || to.is_empty() {
            return;
        }
        buckets_page::set_result(&ui_mv.borrow().buckets, "move…", "");
        run_misc_tool(&ctx_mv, "buckets", move |c| {
            c.bucket_move(&from, &to).map_err(|e| e.to_string())
        });
    });

    let ui_cp = ui.clone();
    let ctx_cp = ctx.clone();
    ui.borrow().buckets.cp_btn.connect_clicked(move |_| {
        let (src, dst) = {
            let w = ui_cp.borrow();
            (w.buckets.source.text().trim().to_string(), w.buckets.dest.text().trim().to_string())
        };
        if src.is_empty() || dst.is_empty() {
            return;
        }
        buckets_page::set_result(&ui_cp.borrow().buckets, "cp…", "");
        run_misc_tool(&ctx_cp, "buckets", move |c| {
            c.bucket_cp(&src, &dst).map_err(|e| e.to_string())
        });
    });

    let ui_rm = ui.clone();
    let ctx_rm = ctx.clone();
    ui.borrow().buckets.rm_btn.connect_clicked(move |_| {
        let (id, src, include, exclude, dry) = {
            let w = ui_rm.borrow();
            let b = &w.buckets;
            let path = {
                let s = b.source.text().trim().to_string();
                if s.is_empty() { b.bucket_id.text().trim().to_string() } else { s }
            };
            (
                path,
                String::new(),
                split_csv(&b.include.text()),
                split_csv(&b.exclude.text()),
                b.dry_run_check.is_active(),
            )
        };
        let _ = src;
        if id.is_empty() {
            return;
        }
        let ui_c = ui_rm.clone();
        let ctx_c = ctx_rm.clone();
        let detail = format!("Удалить файлы в {id}?");
        let run = move || {
            buckets_page::set_result(&ui_c.borrow().buckets, "rm…", "");
            let path = id.clone();
            run_misc_tool(&ctx_c, "buckets", move |c| {
                c.bucket_rm(&path, dry, &include, &exclude).map_err(|e| e.to_string())
            });
        };
        if dry {
            run();
        } else {
            ask_confirm(&ui_rm, "Удалить файлы bucket?", &detail, run);
        }
    });

    let ui_sy = ui.clone();
    let ctx_sy = ctx.clone();
    ui.borrow().buckets.sync_btn.connect_clicked(move |_| {
        let (src, dst, inc, exc, filter_from, plan, apply, delete, it, isz, dry, existing, ignore_existing, verbose) = {
            let w = ui_sy.borrow();
            let b = &w.buckets;
            (
                b.source.text().trim().to_string(),
                b.dest.text().trim().to_string(),
                split_csv(&b.include.text()),
                split_csv(&b.exclude.text()),
                b.filter_from.text().trim().to_string(),
                b.plan.text().trim().to_string(),
                b.apply.text().trim().to_string(),
                b.delete_check.is_active(),
                b.ignore_times_check.is_active(),
                b.ignore_sizes_check.is_active(),
                b.dry_run_check.is_active(),
                b.existing_check.is_active(),
                b.ignore_existing_check.is_active(),
                b.verbose_check.is_active(),
            )
        };
        if src.is_empty() || dst.is_empty() {
            buckets_page::set_result(&ui_sy.borrow().buckets, "Укажите source и dest", "");
            return;
        }
        let ui_c = ui_sy.clone();
        let ctx_c = ctx_sy.clone();
        let detail = format!("Синхронизировать {src} -> {dst}?");
        let run = move || {
            buckets_page::set_result(&ui_c.borrow().buckets, "sync…", "");
            let filter_o = if filter_from.is_empty() { None } else { Some(filter_from.clone()) };
            let plan_o = if plan.is_empty() { None } else { Some(plan.clone()) };
            let apply_o = if apply.is_empty() { None } else { Some(apply.clone()) };
            run_misc_tool(&ctx_c, "buckets", move |c| {
                c.bucket_sync(&src, &dst, delete, it, isz, dry, filter_o.as_deref(), &inc, &exc, plan_o.as_deref(), apply_o.as_deref(), existing, ignore_existing, verbose)
                    .map_err(|e| e.to_string())
            });
        };
        if dry {
            run();
        } else {
            ask_confirm(&ui_sy, "Синхронизация", &detail, run);
        }
    });

    let ui_hs = ui.clone();
    let ctx_hs = ctx.clone();
    ui.borrow().buckets.hf_sync_btn.connect_clicked(move |_| {
        let (src, dst, inc, exc, filter_from, plan, apply, delete, it, isz, dry, existing, ignore_existing, verbose) = {
            let w = ui_hs.borrow();
            let b = &w.buckets;
            (
                b.source.text().trim().to_string(),
                b.dest.text().trim().to_string(),
                split_csv(&b.include.text()),
                split_csv(&b.exclude.text()),
                b.filter_from.text().trim().to_string(),
                b.plan.text().trim().to_string(),
                b.apply.text().trim().to_string(),
                b.delete_check.is_active(),
                b.ignore_times_check.is_active(),
                b.ignore_sizes_check.is_active(),
                b.dry_run_check.is_active(),
                b.existing_check.is_active(),
                b.ignore_existing_check.is_active(),
                b.verbose_check.is_active(),
            )
        };
        if src.is_empty() || dst.is_empty() {
            buckets_page::set_result(&ui_hs.borrow().buckets, "Укажите source и dest", "");
            return;
        }
        let ui_c = ui_hs.clone();
        let ctx_c = ctx_hs.clone();
        let detail = format!("hf sync {src} -> {dst}?");
        let run = move || {
            buckets_page::set_result(&ui_c.borrow().buckets, "hf sync…", "");
            let filter_o = if filter_from.is_empty() { None } else { Some(filter_from.clone()) };
            let plan_o = if plan.is_empty() { None } else { Some(plan.clone()) };
            let apply_o = if apply.is_empty() { None } else { Some(apply.clone()) };
            run_misc_tool(&ctx_c, "buckets", move |c| {
                c.hf_sync(&src, &dst, delete, it, isz, dry, filter_o.as_deref(), &inc, &exc, plan_o.as_deref(), apply_o.as_deref(), existing, ignore_existing, verbose)
                    .map_err(|e| e.to_string())
            });
        };
        if dry {
            run();
        } else {
            ask_confirm(&ui_hs, "hf sync", &detail, run);
        }
    });
}

fn wire_meta(ui: &Rc<std::cell::RefCell<Ui>>, ctx: &Rc<std::cell::RefCell<AppCtx>>) {
    let ui_e = ui.clone();
    let ctx_e = ctx.clone();
    ui.borrow().meta.env_btn.connect_clicked(move |_| {
        meta_page::set_result(&ui_e.borrow().meta, "hf env…", "");
        run_misc_tool(&ctx_e, "meta", |c| c.env_info().map_err(|e| e.to_string()));
    });

    let ui_v = ui.clone();
    let ctx_v = ctx.clone();
    ui.borrow().meta.version_btn.connect_clicked(move |_| {
        meta_page::set_result(&ui_v.borrow().meta, "Версия…", "");
        run_misc_tool(&ctx_v, "meta", |c| c.version().map_err(|e| e.to_string()));
    });

    let ui_u = ui.clone();
    let ctx_u = ctx.clone();
    ui.borrow().meta.update_btn.connect_clicked(move |_| {
        let ui_c = ui_u.clone();
        let ctx_c = ctx_u.clone();
        ask_confirm(
            &ui_u,
            "Обновить CLI hf?",
            "Будет выполнено hf update (сетевые изменения).",
            move || {
                meta_page::set_result(&ui_c.borrow().meta, "hf update…", "");
                run_misc_tool(&ctx_c, "meta", |c| c.update_cli().map_err(|e| e.to_string()));
            },
        );
    });

    let ui_sl = ui.clone();
    let ctx_sl = ctx.clone();
    ui.borrow().meta.skills_list_btn.connect_clicked(move |_| {
        meta_page::set_result(&ui_sl.borrow().meta, "skills list…", "");
        run_misc_tool(&ctx_sl, "meta", |c| c.skills_list().map_err(|e| e.to_string()));
    });

    let ui_sa = ui.clone();
    let ctx_sa = ctx.clone();
    ui.borrow().meta.skills_add_btn.connect_clicked(move |_| {
        let (name, dest, claude, global, force) = {
            let w = ui_sa.borrow();
            let m = &w.meta;
            (
                m.skill_name.text().trim().to_string(),
                m.skill_dest.text().trim().to_string(),
                m.skill_claude.is_active(),
                m.skill_global.is_active(),
                m.skill_force.is_active(),
            )
        };
        meta_page::set_result(&ui_sa.borrow().meta, "skills add…", "");
        let n = if name.is_empty() { None } else { Some(name) };
        let d = if dest.is_empty() { None } else { Some(dest) };
        run_misc_tool(&ctx_sa, "meta", move |c| {
            c.skills_add(n.as_deref(), claude, global, d.as_deref(), force)
                .map_err(|e| e.to_string())
        });
    });

    let ui_su = ui.clone();
    let ctx_su = ctx.clone();
    ui.borrow().meta.skills_update_btn.connect_clicked(move |_| {
        let (name, dest, claude, global) = {
            let w = ui_su.borrow();
            let m = &w.meta;
            (
                m.skill_name.text().trim().to_string(),
                m.skill_dest.text().trim().to_string(),
                m.skill_claude.is_active(),
                m.skill_global.is_active(),
            )
        };
        meta_page::set_result(&ui_su.borrow().meta, "skills update…", "");
        let n = if name.is_empty() { None } else { Some(name) };
        let d = if dest.is_empty() { None } else { Some(dest) };
        run_misc_tool(&ctx_su, "meta", move |c| {
            c.skills_update(n.as_deref(), claude, global, d.as_deref())
                .map_err(|e| e.to_string())
        });
    });

    let ui_sp = ui.clone();
    let ctx_sp = ctx.clone();
    ui.borrow().meta.skills_preview_btn.connect_clicked(move |_| {
        meta_page::set_result(&ui_sp.borrow().meta, "skills preview…", "");
        run_misc_tool(&ctx_sp, "meta", |c| c.skills_preview().map_err(|e| e.to_string()));
    });

    let ui_el = ui.clone();
    let ctx_el = ctx.clone();
    ui.borrow().meta.ext_list_btn.connect_clicked(move |_| {
        meta_page::set_result(&ui_el.borrow().meta, "extensions list…", "");
        run_misc_tool(&ctx_el, "meta", |c| c.extensions_list().map_err(|e| e.to_string()));
    });

    let ui_es = ui.clone();
    let ctx_es = ctx.clone();
    ui.borrow().meta.ext_search_btn.connect_clicked(move |_| {
        let q = { ui_es.borrow().meta.ext_query.text().trim().to_string() };
        meta_page::set_result(&ui_es.borrow().meta, "extensions search…", "");
        let q_opt = if q.is_empty() { None } else { Some(q) };
        run_misc_tool(&ctx_es, "meta", move |c| {
            c.extensions_search(q_opt.as_deref()).map_err(|e| e.to_string())
        });
    });

    let ui_ei = ui.clone();
    let ctx_ei = ctx.clone();
    ui.borrow().meta.ext_install_btn.connect_clicked(move |_| {
        let repo = { ui_ei.borrow().meta.ext_repo.text().trim().to_string() };
        if repo.is_empty() {
            return;
        }
        let ui_c = ui_ei.clone();
        let ctx_c = ctx_ei.clone();
        let detail = format!("Установить расширение {repo}? Сторонний код CLI.");
        let repo_c = repo.clone();
        ask_confirm(&ui_ei, "Установить расширение?", &detail, move || {
            meta_page::set_result(&ui_c.borrow().meta, "extensions install…", "");
            run_misc_tool(&ctx_c, "meta", move |c| {
                c.extensions_install(&repo_c, false).map_err(|e| e.to_string())
            });
        });
    });

    let ui_er = ui.clone();
    let ctx_er = ctx.clone();
    ui.borrow().meta.ext_remove_btn.connect_clicked(move |_| {
        let name = { ui_er.borrow().meta.ext_name.text().trim().to_string() };
        if name.is_empty() {
            return;
        }
        let ui_c = ui_er.clone();
        let ctx_c = ctx_er.clone();
        let detail = format!("Удалить расширение {name}?");
        let name_c = name.clone();
        ask_confirm(&ui_er, "Удалить расширение?", &detail, move || {
            meta_page::set_result(&ui_c.borrow().meta, "extensions remove…", "");
            run_misc_tool(&ctx_c, "meta", move |c| {
                c.extensions_remove(&name_c).map_err(|e| e.to_string())
            });
        });
    });
}

fn wire_cache(ui: &Rc<std::cell::RefCell<Ui>>, ctx: &Rc<std::cell::RefCell<AppCtx>>) {
    let ui_l = ui.clone();
    let ctx_l = ctx.clone();
    ui.borrow().cache.cache_ls_btn.connect_clicked(move |_| {
        let (dir, filter, sort, limit, revs) = {
            let w = ui_l.borrow();
            let c = &w.cache;
            let s = c.sort.active_id().map(|x| x.to_string()).unwrap_or_default();
            (
                c.cache_dir.text().trim().to_string(),
                c.filter.text().trim().to_string(),
                if s.is_empty() { None } else { Some(s) },
                c.limit.value().round() as u32,
                c.cache_revisions.is_active(),
            )
        };
        cache_page::set_result(&ui_l.borrow().cache, "cache ls…", "");
        let d = if dir.is_empty() { None } else { Some(dir) };
        let f = if filter.is_empty() { None } else { Some(filter) };
        run_misc_tool(&ctx_l, "cache", move |c| {
            c.cache_ls(d.as_deref(), f.as_deref(), sort.as_deref(), Some(limit), revs)
                .map(json_pretty)
                .map_err(|e| e.to_string())
        });
    });

    let ui_r = ui.clone();
    let ctx_r = ctx.clone();
    ui.borrow().cache.cache_rm_btn.connect_clicked(move |_| {
        let (dir, targets, dry) = {
            let w = ui_r.borrow();
            let c = &w.cache;
            (
                c.cache_dir.text().trim().to_string(),
                split_csv(&c.targets.text()),
                c.dry_run.is_active(),
            )
        };
        if targets.is_empty() {
            cache_page::set_result(&ui_r.borrow().cache, "Укажите targets для rm", "");
            return;
        }
        let ui_c = ui_r.clone();
        let ctx_c = ctx_r.clone();
        let run = move || {
            cache_page::set_result(&ui_c.borrow().cache, "cache rm…", "");
            let d = if dir.is_empty() { None } else { Some(dir.clone()) };
            let targets = targets.clone();
            run_misc_tool(&ctx_c, "cache", move |c| {
                c.cache_rm(&targets, d.as_deref(), dry).map_err(|e| e.to_string())
            });
        };
        if dry {
            run();
        } else {
            ask_confirm(&ui_r, "Удалить из кэша?", "Файлы будут удалены из HF-кэша.", run);
        }
    });

    let ui_p = ui.clone();
    let ctx_p = ctx.clone();
    ui.borrow().cache.cache_prune_btn.connect_clicked(move |_| {
        let (dir, dry) = {
            let w = ui_p.borrow();
            let c = &w.cache;
            (c.cache_dir.text().trim().to_string(), c.dry_run.is_active())
        };
        let ui_c = ui_p.clone();
        let ctx_c = ctx_p.clone();
        let run = move || {
            cache_page::set_result(&ui_c.borrow().cache, "cache prune…", "");
            let d = if dir.is_empty() { None } else { Some(dir.clone()) };
            run_misc_tool(&ctx_c, "cache", move |c| {
                c.cache_prune(d.as_deref(), dry).map_err(|e| e.to_string())
            });
        };
        if dry {
            run();
        } else {
            ask_confirm(&ui_p, "Очистить устаревшие файлы кэша?", "Будет выполнен hf cache prune.", run);
        }
    });

    let ui_v = ui.clone();
    let ctx_v = ctx.clone();
    ui.borrow().cache.cache_verify_btn.connect_clicked(move |_| {
        let (id, kind, revision, local, cache_dir, fm, fe) = {
            let w = ui_v.borrow();
            let c = &w.cache;
            (
                c.verify_repo.text().trim().to_string(),
                RepoType::from_id(
                    c.verify_type
                        .active_id()
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| "model".into())
                        .as_str(),
                ),
                c.revision.text().trim().to_string(),
                c.local_dir.text().trim().to_string(),
                c.cache_dir.text().trim().to_string(),
                c.fail_missing.is_active(),
                c.fail_extra.is_active(),
            )
        };
        if id.is_empty() {
            cache_page::set_result(&ui_v.borrow().cache, "Укажите repo id для verify", "");
            return;
        }
        cache_page::set_result(&ui_v.borrow().cache, "cache verify…", "");
        let rev = if revision.is_empty() { None } else { Some(revision) };
        let loc = if local.is_empty() { None } else { Some(local) };
        let cd = if cache_dir.is_empty() { None } else { Some(cache_dir) };
        run_misc_tool(&ctx_v, "cache", move |c| {
            c.cache_verify(&id, kind, rev.as_deref(), cd.as_deref(), loc.as_deref(), fm, fe)
                .map(json_pretty)
                .map_err(|e| e.to_string())
        });
    });

    let ui_al = ui.clone();
    let ctx_al = ctx.clone();
    ui.borrow().cache.auth_list_btn.connect_clicked(move |_| {
        cache_page::set_result(&ui_al.borrow().cache, "auth list…", "");
        run_misc_tool(&ctx_al, "cache", |c| {
            c.auth_list().map(json_pretty).map_err(|e| e.to_string())
        });
    });

    let ui_lo = ui.clone();
    let ctx_lo = ctx.clone();
    ui.borrow().cache.auth_login_btn.connect_clicked(move |_| {
        let (token, add, force) = {
            let w = ui_lo.borrow();
            let c = &w.cache;
            (
                c.token.text().trim().to_string(),
                c.add_git.is_active(),
                c.force.is_active(),
            )
        };
        if token.is_empty() {
            cache_page::set_result(&ui_lo.borrow().cache, "Введите HF token", "");
            return;
        }
        ui_lo.borrow().cache.token.set_text("");
        cache_page::set_result(&ui_lo.borrow().cache, "auth login…", "");
        run_misc_tool(&ctx_lo, "cache", move |c| {
            c.auth_login(&token, add, force).map_err(|e| e.to_string())
        });
    });

    let ui_ao = ui.clone();
    let ctx_ao = ctx.clone();
    ui.borrow().cache.auth_logout_btn.connect_clicked(move |_| {
        let name = { ui_ao.borrow().cache.token_name.text().trim().to_string() };
        cache_page::set_result(&ui_ao.borrow().cache, "auth logout…", "");
        let n = if name.is_empty() { None } else { Some(name) };
        run_misc_tool(&ctx_ao, "cache", move |c| {
            c.auth_logout(n.as_deref()).map_err(|e| e.to_string())
        });
    });

    let ui_as = ui.clone();
    let ctx_as = ctx.clone();
    ui.borrow().cache.auth_switch_btn.connect_clicked(move |_| {
        let (name, add) = {
            let w = ui_as.borrow();
            let c = &w.cache;
            (
                c.token_name.text().trim().to_string(),
                c.add_git.is_active(),
            )
        };
        if name.is_empty() {
            cache_page::set_result(&ui_as.borrow().cache, "Укажите token name", "");
            return;
        }
        cache_page::set_result(&ui_as.borrow().cache, "auth switch…", "");
        run_misc_tool(&ctx_as, "cache", move |c| {
            c.auth_switch(&name, add).map_err(|e| e.to_string())
        });
    });

    let ui_aw = ui.clone();
    let ctx_aw = ctx.clone();
    ui.borrow().cache.auth_whoami_btn.connect_clicked(move |_| {
        cache_page::set_result(&ui_aw.borrow().cache, "auth whoami…", "");
        run_misc_tool(&ctx_aw, "cache", |c| {
            c.auth_whoami().map(json_pretty).map_err(|e| e.to_string())
        });
    });

    let ui_at = ui.clone();
    let ctx_at = ctx.clone();
    ui.borrow().cache.auth_token_btn.connect_clicked(move |_| {
        cache_page::set_result(&ui_at.borrow().cache, "Токен показан (не передавайте третьим лицам)", "");
        run_misc_tool(&ctx_at, "cache", |c| {
            c.auth_token().map_err(|e| e.to_string())
        });
    });
}

fn wire_repos(ui: &Rc<std::cell::RefCell<Ui>>, ctx: &Rc<std::cell::RefCell<AppCtx>>) {
    let read = |ui: &Rc<std::cell::RefCell<Ui>>| -> (String, RepoType) {
        let w = ui.borrow();
        let r = &w.repos;
        let id = r.repo_id.text().trim().to_string();
        let kind = RepoType::from_id(
            r.repo_type
                .active_id()
                .map(|s| s.to_string())
                .unwrap_or_else(|| "model".into())
                .as_str(),
        );
        (id, kind)
    };

    let ui_cr = ui.clone();
    let ctx_cr = ctx.clone();
    ui.borrow().repos.create_btn.connect_clicked(move |_| {
        let (id, kind) = read(&ui_cr);
        let (sdk, region, private, public, protected, exist_ok) = {
            let w = ui_cr.borrow();
            let r = &w.repos;
            let reg = r.region.active_id().map(|s| s.to_string()).unwrap_or_default();
            (
                r.space_sdk.text().trim().to_string(),
                if reg.is_empty() { None } else { Some(reg) },
                r.private.is_active(),
                r.public.is_active(),
                r.protected.is_active(),
                r.exist_ok.is_active(),
            )
        };
        if id.is_empty() {
            return;
        }
        repos_page::set_result(&ui_cr.borrow().repos, "create…", "");
        let sdk_o = if sdk.is_empty() { None } else { Some(sdk) };
        run_misc_tool(&ctx_cr, "repos", move |c| {
            c.repos_create(&id, kind, sdk_o.as_deref(), private, public, protected, exist_ok, region.as_deref())
                .map_err(|e| e.to_string())
        });
    });

    let ui_dup = ui.clone();
    let ctx_dup = ctx.clone();
    ui.borrow().repos.duplicate_btn.connect_clicked(move |_| {
        let (id, kind) = read(&ui_dup);
        let (to, private, public, protected, exist_ok) = {
            let w = ui_dup.borrow();
            let r = &w.repos;
            (
                r.to_id.text().trim().to_string(),
                r.private.is_active(),
                r.public.is_active(),
                r.protected.is_active(),
                r.exist_ok.is_active(),
            )
        };
        if id.is_empty() {
            return;
        }
        repos_page::set_result(&ui_dup.borrow().repos, "duplicate…", "");
        let to_o = if to.is_empty() { None } else { Some(to) };
        run_misc_tool(&ctx_dup, "repos", move |c| {
            c.repos_duplicate(&id, to_o.as_deref(), kind, private, public, protected, exist_ok)
                .map_err(|e| e.to_string())
        });
    });

    let ui_mv = ui.clone();
    let ctx_mv = ctx.clone();
    ui.borrow().repos.move_btn.connect_clicked(move |_| {
        let (id, kind) = read(&ui_mv);
        let to = { ui_mv.borrow().repos.to_id.text().trim().to_string() };
        if id.is_empty() || to.is_empty() {
            return;
        }
        let ui_c = ui_mv.clone();
        let ctx_c = ctx_mv.clone();
        let detail = format!("Переместить {id} -> {to}?");
        let id_c = id.clone();
        let to_c = to.clone();
        ask_confirm(&ui_mv, "Переместить репозиторий?", &detail, move || {
            repos_page::set_result(&ui_c.borrow().repos, "move…", "");
            run_misc_tool(&ctx_c, "repos", move |c| {
                c.repos_move(&id_c, &to_c, kind).map_err(|e| e.to_string())
            });
        });
    });

    let ui_del = ui.clone();
    let ctx_del = ctx.clone();
    ui.borrow().repos.delete_btn.connect_clicked(move |_| {
        let (id, kind) = read(&ui_del);
        if id.is_empty() {
            return;
        }
        let ui_c = ui_del.clone();
        let ctx_c = ctx_del.clone();
        let detail = format!("Удалить репозиторий {id} ({})?", kind.as_str());
        let id_c = id.clone();
        ask_confirm(&ui_del, "Удалить репозиторий?", &detail, move || {
            repos_page::set_result(&ui_c.borrow().repos, "delete…", "");
            run_misc_tool(&ctx_c, "repos", move |c| {
                c.repos_delete(&id_c, kind).map_err(|e| e.to_string())
            });
        });
    });

    let ui_st = ui.clone();
    let ctx_st = ctx.clone();
    ui.borrow().repos.settings_btn.connect_clicked(move |_| {
        let (id, kind) = read(&ui_st);
        let (gated, private, public, protected) = {
            let w = ui_st.borrow();
            let r = &w.repos;
            let g = r.gated.active_id().map(|s| s.to_string()).unwrap_or_default();
            (
                if g.is_empty() { None } else { Some(g) },
                r.private.is_active(),
                r.public.is_active(),
                r.protected.is_active(),
            )
        };
        if id.is_empty() {
            return;
        }
        repos_page::set_result(&ui_st.borrow().repos, "settings…", "");
        run_misc_tool(&ctx_st, "repos", move |c| {
            c.repos_settings(&id, kind, gated.as_deref(), private, public, protected)
                .map_err(|e| e.to_string())
        });
    });

    let ui_df = ui.clone();
    let ctx_df = ctx.clone();
    ui.borrow().repos.delete_files_btn.connect_clicked(move |_| {
        let (id, kind) = read(&ui_df);
        let (patterns, revision, msg, desc, pr) = {
            let w = ui_df.borrow();
            let r = &w.repos;
            (
                split_csv(&r.patterns.text()),
                r.revision.text().trim().to_string(),
                r.commit_message.text().trim().to_string(),
                r.commit_description.text().trim().to_string(),
                r.create_pr.is_active(),
            )
        };
        if id.is_empty() || patterns.is_empty() {
            return;
        }
        let ui_c = ui_df.clone();
        let ctx_c = ctx_df.clone();
        let detail = format!("Удалить файлы по шаблонам из {id}?");
        let id_c = id.clone();
        ask_confirm(&ui_df, "Удалить файлы?", &detail, move || {
            repos_page::set_result(&ui_c.borrow().repos, "delete-files…", "");
            let rev = if revision.is_empty() { None } else { Some(revision.clone()) };
            let m = if msg.is_empty() { None } else { Some(msg.clone()) };
            let d = if desc.is_empty() { None } else { Some(desc.clone()) };
            let pats = patterns.clone();
            let id_cc = id_c.clone();
            run_misc_tool(&ctx_c, "repos", move |c| {
                c.repos_delete_files(&id_cc, kind, &pats, rev.as_deref(), m.as_deref(), d.as_deref(), pr)
                    .map_err(|e| e.to_string())
            });
        });
    });

    let ui_bc = ui.clone();
    let ctx_bc = ctx.clone();
    ui.borrow().repos.branch_create_btn.connect_clicked(move |_| {
        let (id, kind) = read(&ui_bc);
        let (branch, rev, ok) = {
            let w = ui_bc.borrow();
            let r = &w.repos;
            (
                r.branch.text().trim().to_string(),
                r.revision.text().trim().to_string(),
                r.exist_ok.is_active(),
            )
        };
        if id.is_empty() || branch.is_empty() {
            return;
        }
        repos_page::set_result(&ui_bc.borrow().repos, "branch create…", "");
        let rev_o = if rev.is_empty() { None } else { Some(rev) };
        run_misc_tool(&ctx_bc, "repos", move |c| {
            c.repo_branch_create(&id, kind, &branch, rev_o.as_deref(), ok)
                .map_err(|e| e.to_string())
        });
    });

    let ui_bd = ui.clone();
    let ctx_bd = ctx.clone();
    ui.borrow().repos.branch_delete_btn.connect_clicked(move |_| {
        let (id, kind) = read(&ui_bd);
        let branch = { ui_bd.borrow().repos.branch.text().trim().to_string() };
        if id.is_empty() || branch.is_empty() {
            return;
        }
        let ui_c = ui_bd.clone();
        let ctx_c = ctx_bd.clone();
        let detail = format!("Удалить ветку {branch} в {id}?");
        ask_confirm(&ui_bd, "Удалить ветку?", &detail, move || {
            repos_page::set_result(&ui_c.borrow().repos, "branch delete…", "");
            let id_c = id.clone();
            let branch_c = branch.clone();
            run_misc_tool(&ctx_c, "repos", move |c| {
                c.repo_branch_delete(&id_c, kind, &branch_c).map_err(|e| e.to_string())
            });
        });
    });

    let ui_tc = ui.clone();
    let ctx_tc = ctx.clone();
    ui.borrow().repos.tag_create_btn.connect_clicked(move |_| {
        let (id, kind) = read(&ui_tc);
        let (tag, rev) = {
            let w = ui_tc.borrow();
            let r = &w.repos;
            (r.tag.text().trim().to_string(), r.revision.text().trim().to_string())
        };
        if id.is_empty() || tag.is_empty() {
            return;
        }
        repos_page::set_result(&ui_tc.borrow().repos, "tag create…", "");
        let rev_o = if rev.is_empty() { None } else { Some(rev) };
        run_misc_tool(&ctx_tc, "repos", move |c| {
            c.repo_tag_create(&id, kind, &tag, rev_o.as_deref()).map_err(|e| e.to_string())
        });
    });

    let ui_td = ui.clone();
    let ctx_td = ctx.clone();
    ui.borrow().repos.tag_delete_btn.connect_clicked(move |_| {
        let (id, kind) = read(&ui_td);
        let tag = { ui_td.borrow().repos.tag.text().trim().to_string() };
        if id.is_empty() || tag.is_empty() {
            return;
        }
        let ui_c = ui_td.clone();
        let ctx_c = ctx_td.clone();
        let detail = format!("Удалить тег {tag} в {id}?");
        ask_confirm(&ui_td, "Удалить тег?", &detail, move || {
            repos_page::set_result(&ui_c.borrow().repos, "tag delete…", "");
            let id_c = id.clone();
            let tag_c = tag.clone();
            run_misc_tool(&ctx_c, "repos", move |c| {
                c.repo_tag_delete(&id_c, kind, &tag_c).map_err(|e| e.to_string())
            });
        });
    });

    let ui_tl = ui.clone();
    let ctx_tl = ctx.clone();
    ui.borrow().repos.tag_list_btn.connect_clicked(move |_| {
        let (id, kind) = read(&ui_tl);
        if id.is_empty() {
            return;
        }
        repos_page::set_result(&ui_tl.borrow().repos, "tag list…", "");
        run_misc_tool(&ctx_tl, "repos", move |c| {
            c.repo_tag_list(&id, kind).map(json_pretty).map_err(|e| e.to_string())
        });
    });
}

fn collect_local_files(
    root: &std::path::Path,
    current: &std::path::Path,
    out: &mut Vec<(String, u64, Option<u64>)>,
    depth: usize,
) {
    if depth > 12 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(current) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        let path = entry.path();
        let Ok(meta) = entry.metadata() else { continue };
        if meta.is_dir() {
            collect_local_files(root, &path, out, depth + 1);
        } else if meta.is_file() {
            let rel = path
                .strip_prefix(root)
                .map(|p| p.display().to_string())
                .unwrap_or_else(|_| path.display().to_string());
            let mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs());
            out.push((rel, meta.len(), mtime));
        }
    }
}

fn format_unix_time(secs: Option<u64>) -> String {
    let Some(secs) = secs else { return "-".into() };
    glib::DateTime::from_unix_local(secs as i64)
        .ok()
        .and_then(|d| d.format("%Y-%m-%d %H:%M").ok())
        .map(|s| s.to_string())
        .unwrap_or_else(|| format!("@{secs}"))
}

fn show_local_files_window(parent: &adw::ApplicationWindow, repo_id: &str, path: &str) {
    let root = std::path::Path::new(path);
    let mut files = Vec::new();
    collect_local_files(root, root, &mut files, 0);
    files.sort_by(|a, b| a.0.cmp(&b.0));
    let total: u64 = files.iter().map(|f| f.1).sum();
    let mut text = format!(
        "Каталог: {path}\nФайлов: {}, суммарный размер: {}\n\n",
        files.len(),
        catalog_page::format_size(total)
    );
    for (rel, size, mtime) in &files {
        text.push_str(&format!(
            "{:>12}  {:>16}  {}\n",
            catalog_page::format_size(*size),
            format_unix_time(*mtime),
            rel
        ));
    }
    if files.is_empty() {
        text.push_str("Файлов не найдено\n");
    }
    let window = gtk4::Window::builder()
        .title(format!("Файлы: {repo_id}"))
        .transient_for(parent)
        .default_width(760)
        .default_height(520)
        .resizable(true)
        .build();
    let scrolled = gtk4::ScrolledWindow::new();
    scrolled.set_hexpand(true);
    scrolled.set_vexpand(true);
    let label = gtk4::Label::new(Some(&text));
    label.set_xalign(0.0);
    label.set_yalign(0.0);
    label.set_selectable(true);
    label.add_css_class("monospace");
    scrolled.set_child(Some(&label));
    window.set_child(Some(&scrolled));
    window.present();
}

// ---------- helpers ----------

/// Найти модели в фоновом потоке (дебаунс уже обработан хитой).
fn do_search(ctx: &Rc<std::cell::RefCell<AppCtx>>, ui: &Rc<std::cell::RefCell<Ui>>, stack: &Stack) {
    let (query, filters, kind, sdk) = {
        let w = ui.borrow();
        let query = w.search.entry.text().trim().to_string();
        let kind = RepoType::from_id(
            w.search
                .repo_type
                .active_id()
                .map(|s| s.to_string())
                .unwrap_or_else(|| "model".into())
                .as_str(),
        );
        let author = w.search.author.text().trim().to_string();
        let tags: Vec<String> = w
            .search
            .tags
            .text()
            .split(',')
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .collect();
        let num_parameters = if kind == RepoType::Model {
            w.search.num_params.text().trim().to_string()
        } else {
            String::new()
        };
        let sdk = w.search.sdk.text().trim().to_string();
        let sort_id = w
            .search
            .sort
            .active_id()
            .map(|s| s.to_string())
            .unwrap_or_else(|| "__default__".to_string());
        let sort = if sort_id == "__default__" {
            None
        } else {
            Some(sort_id)
        };
        let filters = SearchFilters {
            query: query.clone(),
            author,
            tags,
            num_parameters,
            sort,
            limit: 20,
        };
        (query, filters, kind, sdk)
    };
    let has_filters = !filters.query.is_empty()
        || !filters.author.is_empty()
        || !filters.tags.is_empty()
        || !filters.num_parameters.is_empty()
        || !sdk.is_empty()
        || filters.sort.is_some();
    if !has_filters {
        return;
    }
    log::op("SEARCH", &format!("kind={:?} filters: {filters:?}", kind));
    *ui.borrow().search_kind.borrow_mut() = kind;
    if !query.is_empty() {
        let mut cfg = ctx.borrow().state.config.clone();
        cfg.last_search_query = Some(query);
        ctx.borrow_mut().state.config = cfg.clone();
        let _ = cfg.save(&Config::config_path());
    }

    let token = ctx.borrow_mut().next_search_id();
    if let Some(c) = ctx.borrow_mut().current_search_cancel.take() {
        c.store(true, Ordering::SeqCst);
    }
    let cancel = Arc::new(AtomicBool::new(false));
    ctx.borrow_mut().current_search_cancel = Some(cancel.clone());

    {
        let w = ui.borrow();
        w.search.spinner.start();
        w.search.status.set_text("Поиск…");
        search_page::clear_list(&w.search);
    }

    let evt_tx = ctx.borrow().evt_tx.clone();
    let client = client_for(ctx);
    std::thread::spawn(move || {
        let result = if kind == RepoType::Space && !filters.query.is_empty() {
            let tag = filters.tags.first().map(|s| s.as_str());
            let sdk_opt = if sdk.is_empty() { None } else { Some(sdk.as_str()) };
            client
                .spaces_search(&filters.query, tag, sdk_opt, filters.limit)
                .map_err(|e| e.to_string())
        } else {
            client
                .search_repos_filtered(kind, &filters, Some(cancel))
                .map_err(|e| e.to_string())
        };
        let _ = evt_tx.send(UiEvent::SearchDone(token, result));
    });
    stack.set_visible_child_name("search");
}

/// Download button in search results / repo rows (default options).
fn on_download_clicked(
    ctx: &Rc<std::cell::RefCell<AppCtx>>,
    ui: &Rc<std::cell::RefCell<Ui>>,
    stack: &Stack,
    repo_id: &str,
) {
    start_download_flow(ctx, ui, stack, repo_id, DownloadOptions::default());
}

/// Full download flow: active check, existing-model dialog, folder dialog.
fn start_download_flow(
    ctx: &Rc<std::cell::RefCell<AppCtx>>,
    ui: &Rc<std::cell::RefCell<Ui>>,
    stack: &Stack,
    repo_id: &str,
    options: DownloadOptions,
) {
    if ctx.borrow().download_manager.has_active(repo_id) {
        let window = ui.borrow().window.clone();
        show_info_dialog(
            &window,
            "Загрузка уже выполняется",
            &format!("Модель «{repo_id}» уже загружается или стоит в очереди."),
        );
        return;
    }
    if let Some(model) = find_local_model(ui, ctx, repo_id) {
        show_existing_model_dialog(ctx, ui, stack, model, options);
        return;
    }
    let cfg = ctx.borrow().state.config.clone();
    if cfg.ask_subdir_on_new_model {
        let root = ctx.borrow().state.effective_storage_dir();
        let default_sub = match options.repo_type.as_str() {
            "dataset" => "datasets",
            "space" => "spaces",
            _ => "",
        };
        let initial = cfg
            .last_subdir
            .clone()
            .unwrap_or_else(|| default_sub.to_string());
        let window = ui.borrow().window.clone();
        let repo = repo_id.to_string();
        let repo_cb = repo.clone();
        let ctx_c = ctx.clone();
        let ui_c = ui.clone();
        let stack_c = stack.clone();
        let initial_options = options.clone();
        subdir_dialog::show(
            &window,
            &repo,
            &root,
            &initial,
            &initial_options,
            move |subdir, new_options| {
                remember_subdir(&ctx_c, &subdir);
                enqueue_download_opts(
                    &ctx_c,
                    &ui_c,
                    &stack_c,
                    &repo_cb,
                    &subdir,
                    new_options,
                );
            },
        );
    } else {
        let subdir = cfg.last_subdir.clone().unwrap_or_default();
        enqueue_download_opts(ctx, ui, stack, repo_id, &subdir, options);
    }
}

fn find_local_model(
    ui: &Rc<std::cell::RefCell<Ui>>,
    ctx: &Rc<std::cell::RefCell<AppCtx>>,
    repo_id: &str,
) -> Option<LocalModel> {
    let ui_ref = ui.borrow();
    let entries = ui_ref.catalog_entries.borrow();
    if let Some(m) = entries.iter().find(|m| m.repo_id == repo_id) {
        return Some(m.clone());
    }
    if !entries.is_empty() {
        return None;
    }
    drop(entries);
    drop(ui_ref);
    let root = ctx.borrow().state.effective_storage_dir();
    crate::storage::find_model(&root, repo_id)
}

fn remember_subdir(ctx: &Rc<std::cell::RefCell<AppCtx>>, subdir: &str) {
    let normalized = crate::storage::normalize_subdir(subdir).unwrap_or_default();
    let mut cfg = ctx.borrow().state.config.clone();
    cfg.last_subdir = if normalized.is_empty() {
        None
    } else {
        Some(normalized)
    };
    ctx.borrow_mut().state.config = cfg.clone();
    let _ = cfg.save(&Config::config_path());
}

fn enqueue_download_opts(
    ctx: &Rc<std::cell::RefCell<AppCtx>>,
    ui: &Rc<std::cell::RefCell<Ui>>,
    stack: &Stack,
    repo_id: &str,
    subdir: &str,
    options: DownloadOptions,
) {
    let result = ctx
        .borrow_mut()
        .download_manager
        .add_with_dest_opts(repo_id.to_string(), subdir.to_string(), options);
    match result {
        Ok(id) => {
            log::op(
                "DOWNLOAD",
                &format!("queued from UI: {repo_id} -> {subdir:?} (id={id})"),
            );
            ui.borrow_mut().downloads_dirty = true;
            stack.set_visible_child_name("downloads");
        }
        Err(e) => {
            log::op("DOWNLOAD", &format!("не удалось поставить задачу: {repo_id} — {e}"));
            let window = ui.borrow().window.clone();
            show_info_dialog(&window, "Не удалось начать загрузку", &e);
        }
    }
}

fn show_info_dialog(window: &adw::ApplicationWindow, title: &str, detail: &str) {
    let dialog = gtk4::AlertDialog::builder()
        .message(title)
        .detail(detail)
        .buttons(["OK"])
        .build();
    dialog.choose(Some(window), None::<&gio::Cancellable>, |_| {});
}

fn show_existing_model_dialog(
    ctx: &Rc<std::cell::RefCell<AppCtx>>,
    ui: &Rc<std::cell::RefCell<Ui>>,
    stack: &Stack,
    model: LocalModel,
    options: DownloadOptions,
) {
    let window = ui.borrow().window.clone();
    let repo_id = model.repo_id.clone();
    let detail = format!(
        "Путь: {}\n\nДокачать/перекачать в этот каталог или выбрать другой подкаталог?",
        model.path.display()
    );
    let dialog = gtk4::AlertDialog::builder()
        .message(format!("Модель «{repo_id}» уже есть локально"))
        .detail(detail)
        .buttons(["Отмена", "Другой каталог", "Скачать сюда"])
        .cancel_button(0)
        .default_button(2)
        .build();
    let ctx_c = ctx.clone();
    let ui_c = ui.clone();
    let stack_c = stack.clone();
    dialog.choose(Some(&window), None::<&gio::Cancellable>, move |result| match result {
        Ok(1) => {
            let root = ctx_c.borrow().state.effective_storage_dir();
            let initial = ctx_c
                .borrow()
                .state
                .config
                .last_subdir
                .clone()
                .unwrap_or_default();
            let window_c = ui_c.borrow().window.clone();
            let repo_param = repo_id.clone();
            let repo_cb = repo_id.clone();
            let ctx_d = ctx_c.clone();
            let ui_d = ui_c.clone();
            let stack_d = stack_c.clone();
            let opts = options.clone();
            subdir_dialog::show(
                &window_c,
                &repo_param,
                &root,
                &initial,
                &opts,
                move |subdir, new_opts| {
                    remember_subdir(&ctx_d, &subdir);
                    enqueue_download_opts(&ctx_d, &ui_d, &stack_d, &repo_cb, &subdir, new_opts);
                },
            );
        }
        Ok(2) => {
            let result = if model.legacy {
                ctx_c.borrow_mut().download_manager.add_at_path_opts(
                    repo_id.clone(),
                    String::new(),
                    model.path.clone(),
                    options.clone(),
                )
            } else {
                ctx_c.borrow_mut().download_manager.add_with_dest_opts(
                    repo_id.clone(),
                    model.subdir.clone(),
                    options.clone(),
                )
            };
            match result {
                Ok(_) => {
                    ui_c.borrow_mut().downloads_dirty = true;
                    stack_c.set_visible_child_name("downloads");
                }
                Err(e) => {
                    let window_c = ui_c.borrow().window.clone();
                    show_info_dialog(&window_c, "Не удалось начать загрузку", &e);
                }
            }
        }
        _ => {}
    });
}

/// Open the repository detail page and load info/files in the background.
fn open_repo_page(
    ctx: &Rc<std::cell::RefCell<AppCtx>>,
    ui: &Rc<std::cell::RefCell<Ui>>,
    repo_type: RepoType,
    repo_id: &str,
) {
    let stack = { ui.borrow().stack.clone() };
    let visible = stack
        .visible_child_name()
        .map(|s| s.to_string())
        .unwrap_or_default();
    if visible != "repo" {
        *ui.borrow().repo_return_page.borrow_mut() = visible;
    }
    *ui.borrow().repo_current.borrow_mut() = repo_id.to_string();
    *ui.borrow().repo_current_type.borrow_mut() = repo_type;
    {
        let w = ui.borrow();
        repo_page::show_loading(&w.repo, repo_type, repo_id);
    }
    stack.set_visible_child_name("repo");
    load_repo_page(ctx, repo_type, repo_id);
}

fn load_repo_page(
    ctx: &Rc<std::cell::RefCell<AppCtx>>,
    repo_type: RepoType,
    repo_id: &str,
) {
    let evt_tx = ctx.borrow().evt_tx.clone();
    let client = client_for(ctx);
    let id = repo_id.to_string();
    log::op("REPO", &format!("запрос: {id} ({})", repo_type.as_str()));
    std::thread::spawn(move || {
        let result = match client.repo_info(repo_type, &id) {
            Ok(info) => match client.list_repo_files_for(repo_type, &id, None) {
                Ok(files) => Ok((info, files)),
                Err(e) => Err(e.to_string()),
            },
            Err(e) => Err(e.to_string()),
        };
        let _ = evt_tx.send(UiEvent::RepoLoaded(id, result));
    });
}

/// Обработать событие из очередей воркеров.
fn handle_ui_event(
    ctx: &Rc<std::cell::RefCell<AppCtx>>,
    ui: &Rc<std::cell::RefCell<Ui>>,
    stack: &Stack,
    ev: UiEvent,
) {
    match ev {
        UiEvent::HfStatusDetected(s) => {
            log::op("DETECT", &format!("результат: {s:?}"));
            ctx.borrow_mut().state.hf_status = s;
        }
        UiEvent::AuthChanged(s) => {
            log::op("DETECT", &format!("авторизация: {s:?}"));
            ctx.borrow_mut().state.auth = s;
        }
        UiEvent::SearchDone(token, result) => {
            // Пометить текущий поиск как завершённый.
            let is_current = {
                let mut c = ctx.borrow_mut();
                if c.search_id == token {
                    c.current_search_cancel = None;
                    true
                } else {
                    false
                }
            };
            if !is_current {
                return; // устаревший ответ
            }
            {
                let w = ui.borrow();
                w.search.spinner.stop();
            }
            match &result {
                Ok(models) => {
                    log::op("SEARCH", &format!("результатов: {}", models.len()));
                    let status = format!("Найдено: {}", models.len());
                    let ctx_c = ctx.clone();
                    let stack_c = stack.clone();
                    let ui_c = ui.clone();
                    let ctx_o = ctx.clone();
                    let window_o = ui.borrow().window.clone();
                    let ctx_d = ctx.clone();
                    let ui_d = ui.clone();
                    let kind = { *ui.borrow().search_kind.borrow() };
                    search_page::render_results(
                        &ui.borrow().search,
                        &status,
                        models,
                        move |repo_id| {
                            let opts = DownloadOptions {
                                repo_type: kind.as_str().to_string(),
                                ..DownloadOptions::default()
                            };
                            start_download_flow(&ctx_c, &ui_c, &stack_c, repo_id, opts);
                        },
                        move |repo_id| {
                            spawn_readme_kind(
                                ctx_o.clone(),
                                &window_o,
                                kind,
                                repo_id.to_string(),
                            );
                        },
                        move |repo_id| {
                            open_repo_page(&ctx_d, &ui_d, kind, repo_id);
                        },
                    );
                }
                Err(e) => {
                    log::op("SEARCH", &format!("ошибка: {e}"));
                    {
                        let w = ui.borrow();
                        search_page::clear_list(&w.search);
                        w.search.status.set_text(&format!("Ошибка: {e}"));
                    }
                }
            }
        }
        UiEvent::CacheListDone(result) => {
            match &result {
                Ok(scan) => {
                    log::op(
                        "CATALOG",
                        &format!(
                            "{} моделей, {} подкаталогов",
                            scan.models.len(),
                            scan.subdirs.len()
                        ),
                    );
                    *ui.borrow_mut().catalog_entries.borrow_mut() = scan.models.clone();
                    *ui.borrow_mut().catalog_subdirs.borrow_mut() = scan.subdirs.clone();
                    let folder_rc = {
                        let w = ui.borrow();
                        w.catalog_folder.clone()
                    };
                    let current = folder_rc.borrow().clone();
                    if !current.is_empty() && !scan.subdirs.iter().any(|d| d == &current) {
                        let w = ui.borrow();
                        w.catalog_folder.borrow_mut().clear();
                    }
                    render_catalog_filtered(ui, ctx);
                    spawn_partial_scan(ctx.clone());
                }
                Err(e) => {
                    log::op("CATALOG", &format!("ошибка: {e}"));
                    // Не терять последний известный список — просто показать ошибку;
                    // строки списка остаются как были.
                    let w = ui.borrow();
                    w.catalog.status.set_text(&format!("Ошибка: {e}"));
                }
            }
        }
        UiEvent::CacheRerender => {
            // Успех удаления: запрашиваем свежий список.
            spawn_catalog_refresh(ctx.clone());
        }
        UiEvent::PartialFound(items) => {
            log::op("DOWNLOAD", &format!("недокачанных моделей: {}", items.len()));
            ctx.borrow_mut().download_manager.set_paused(items);
            ui.borrow_mut().downloads_dirty = true;
        }
        UiEvent::ReadmeLoaded(repo_id, result) => match result {
            Ok(md) => {
                log::op("README", &format!("показан: {repo_id} ({} символов)", md.len()));
                let blocks = crate::md::parse(&md, &repo_id);
                log::op("README", &format!("блоков: {} ({repo_id})", blocks.len()));
                readme_view::set_markdown(&repo_id, &blocks);
            }
            Err(e) => {
                log::op("README", &format!("ошибка: {repo_id} — {e}"));
                readme_view::set_error(&repo_id, &e);
            }
        },
        UiEvent::RepoLoaded(repo_id, result) => {
            let current = {
                let w = ui.borrow();
                let r = w.repo_current.clone();
                r
            };
            let current = current.borrow().clone();
            if current != repo_id {
                return;
            }
            match result {
                Ok((info, files)) => {
                    log::op(
                        "REPO",
                        &format!("загружен: {repo_id} ({} файлов)", files.len()),
                    );
                    let w = ui.borrow();
                    let kind = *w.repo_current_type.borrow();
                    repo_page::show_repo(&w.repo, kind, &info, &files);
                }
                Err(e) => {
                    log::op("REPO", &format!("ошибка: {repo_id} — {e}"));
                    let w = ui.borrow();
                    repo_page::set_error(&w.repo, &e);
                }
            }
        }
        UiEvent::DatasetToolDone(result) => {
            let w = ui.borrow();
            match result {
                Ok(text) => datasets_page::set_result(&w.datasets, "Готово", &text),
                Err(e) => {
                    log::op("DATASET", &format!("ошибка: {e}"));
                    datasets_page::set_result(&w.datasets, "Ошибка", &e);
                }
            }
        }
        UiEvent::SpacesToolDone(result) => {
            let w = ui.borrow();
            match result {
                Ok(text) => spaces_page::set_result(&w.spaces, "Готово", &text),
                Err(e) => {
                    log::op("SPACE", &format!("ошибка: {e}"));
                    spaces_page::set_result(&w.spaces, "Ошибка", &e);
                }
            }
        }
        UiEvent::MiscToolDone(tag, result) => {
            let w = ui.borrow();
            let (ok, err) = match &result {
                Ok(text) => ("Готово".to_string(), text.clone()),
                Err(e) => ("Ошибка".to_string(), e.clone()),
            };
            match tag.as_str() {
                "discussions" => repo_page::set_disc_result(&w.repo, &err),
                "collections" => collections_page::set_result(&w.collections, &ok, &err),
                "webhooks" => webhooks_page::set_result(&w.webhooks, &ok, &err),
                "papers" => papers_page::set_result(&w.papers, &ok, &err),
                "jobs" => jobs_page::set_result(&w.jobs, &ok, &err),
                "endpoints" => endpoints_page::set_result(&w.endpoints, &ok, &err),
                "buckets" => buckets_page::set_result(&w.buckets, &ok, &err),
                "meta" => meta_page::set_result(&w.meta, &ok, &err),
                "cache" => cache_page::set_result(&w.cache, &ok, &err),
                "repos" => repos_page::set_result(&w.repos, &ok, &err),
                _ => {}
            }
        }
        UiEvent::PaperReadDone(key, result) => match result {
            Ok(text) => {
                let blocks = crate::md::parse(&text, "");
                readme_view::set_markdown(&key, &blocks);
            }
            Err(e) => {
                log::op("PAPER", &format!("ошибка чтения: {e}"));
                readme_view::set_error(&key, &e);
            }
        },
        UiEvent::SearchStarted(_, _) => {}
        // События менеджера обрабатываются синхронно в tick — этот arm не используется.
        UiEvent::DownloadEvent(_) => {}
    }
}

/// Требуется токен HF: запросить его в диалоге, если его ещё нет.
fn handle_auth_required(
    ctx: &Rc<std::cell::RefCell<AppCtx>>,
    ui: &Rc<std::cell::RefCell<Ui>>,
    repo_id: &str,
    dest_subdir: &str,
    detail: &str,
    options: DownloadOptions,
) {
    log::op("TOKEN", &format!("требуется токен: {repo_id}"));
    let has_token = ctx.borrow().state.hf_token.is_some();
    // Remember the task (with its destination folder) for retry after saving token.
    {
        let mut c = ctx.borrow_mut();
        if !c
            .failed_auth_tasks
            .iter()
            .any(|(r, d, _)| r == repo_id && d == dest_subdir)
        {
            c.failed_auth_tasks
                .push((repo_id.to_string(), dest_subdir.to_string(), options));
        }
    }
    let window = ui.borrow().window.clone();
    let body = if has_token {
        format!(
            "Загрузка «{repo_id}»: сохранённый токен не дал доступа к репозиторию.\n\nВведите новый токен — он будет сохранён и использоваться для загрузок.\n\n{detail}"
        )
    } else {
        format!(
            "Загрузка «{repo_id}» требует токен доступа к Hugging Face Hub.\n\nВведите токен — он будет сохранён и использоваться для загрузок.\n\n{detail}"
        )
    };
    let ctx_c = ctx.clone();
    let ui_c = ui.clone();
    token_dialog::show(&window, "Требуется токен Hugging Face", &body, move |token| {
        apply_token(&ctx_c, &ui_c, token);
    });
}

/// Сохранить токен, передать его менеджеру загрузок, перезапустить отменённые
/// загрузки с ошибкой авторизации и обновить статус-бар.
fn apply_token(
    ctx: &Rc<std::cell::RefCell<AppCtx>>,
    ui: &Rc<std::cell::RefCell<Ui>>,
    token: &str,
) {
    log::op("TOKEN", "токен сохранён и применён");
    let _ = Secrets::save_hf_token(&Secrets::secrets_path(), Some(token));
    let tasks = {
        let mut c = ctx.borrow_mut();
        c.state.hf_token = Some(token.to_string());
        c.download_manager.set_token(Some(token.to_string()));
        c.upload_manager.set_token(Some(token.to_string()));
        std::mem::take(&mut c.failed_auth_tasks)
    };
    for (repo_id, dest_subdir, options) in tasks {
        if let Err(e) = ctx
            .borrow_mut()
            .download_manager
            .add_with_dest_opts(repo_id.clone(), dest_subdir.clone(), options)
        {
            log::op("DOWNLOAD", &format!("повтор после токена не удался: {repo_id} — {e}"));
        }
    }
    ui.borrow_mut().downloads_dirty = true;
    settings_page::update_token(&ui.borrow().settings, true, None);
    status_bar::refresh(&ctx.borrow(), &ui.borrow().status_labels);
    spawn_hf_detection(ctx.clone());
}

/// Очистить сохранённый токен и перестать передавать HF_TOKEN в hf.
fn clear_token(ctx: &Rc<std::cell::RefCell<AppCtx>>, ui: &Rc<std::cell::RefCell<Ui>>) {
    log::op("TOKEN", "токен очищен");
    let _ = Secrets::save_hf_token(&Secrets::secrets_path(), None);
    {
        let mut c = ctx.borrow_mut();
        c.state.hf_token = None;
        c.download_manager.set_token(None);
        c.upload_manager.set_token(None);
        c.failed_auth_tasks.clear();
    }
    {
        let w = ui.borrow();
        w.settings.token_entry.set_text("");
        settings_page::update_token(&w.settings, false, Some("Токен удалён"));
    }
    status_bar::refresh(&ctx.borrow(), &ui.borrow().status_labels);
    spawn_hf_detection(ctx.clone());
}

/// Главный тик: раздача событий, опрос загрузок, перерисовка.
fn tick(ctx: &Rc<std::cell::RefCell<AppCtx>>, ui: &Rc<std::cell::RefCell<Ui>>, stack: &Stack) {
    // 1. Раздать события воркеров.
    loop {
        let ev = match ctx.borrow().evt_rx.try_recv() {
            Ok(e) => e,
            Err(_) => break,
        };
        handle_ui_event(ctx, ui, stack, ev);
    }

    // 2. Опросить загрузки.
    let mut downloads_changed = false;
    let mut auth_events: Vec<(String, String, String, String, DownloadOptions)> = Vec::new();
    {
        let mut c = ctx.borrow_mut();
        let before = c.download_manager.history().len();
        let (t_tx, t_rx) = std::sync::mpsc::channel::<ManagerEvent>();
        c.download_manager.poll(Some(&t_tx));
        let after = c.download_manager.history().len();
        if after > before {
            c.need_catalog_refresh = true;
            downloads_changed = true;
        }
        while let Ok(ev) = t_rx.try_recv() {
            if let ManagerEvent::AuthRequired(task_id, repo_id, detail) = ev {
                let (dest, opts) = c
                    .download_manager
                    .find_task(&task_id)
                    .map(|t| (t.dest_subdir.clone(), t.options.clone()))
                    .unwrap_or_else(|| (String::new(), DownloadOptions::default()));
                auth_events.push((task_id, repo_id, detail, dest, opts));
            }
        }
    }
    // Show token dialog (or error if token is already set).
    for (_task_id, repo_id, detail, dest, opts) in auth_events {
        handle_auth_required(ctx, ui, &repo_id, &dest, &detail, opts);
    }

    // 3. Статус-бар.
    status_bar::refresh(&ctx.borrow(), &ui.borrow().status_labels);

    // 4. Перерисовать загрузки, если активны или изменены.
    let (running, queued) = {
        let mgr = &ctx.borrow().download_manager;
        (mgr.running_len(), mgr.queued_len())
    };
    let dirty = ui.borrow().downloads_dirty;
    let last_render = {
        let r = ui.borrow();
        let x = r.last_downloads_render.borrow().clone().unwrap_or(Instant::now() - Duration::from_secs(60));
        x
    };
    let should_render = running > 0 || queued > 0 || dirty || downloads_changed;
    if should_render && last_render.elapsed() >= Duration::from_millis(200) {
        render_downloads(ctx, ui);
        {
            let mut r = ui.borrow_mut();
            *r.last_downloads_render.borrow_mut() = Some(Instant::now());
            r.downloads_dirty = false;
        }
    }

    // 5. Poll uploads and re-render the uploads page if active/changed.
    let uploads_changed = { ctx.borrow_mut().upload_manager.poll() };
    if uploads_changed {
        ui.borrow_mut().uploads_dirty = true;
    }
    let upload_active = ctx.borrow().upload_manager.is_active();
    let uploads_dirty = ui.borrow().uploads_dirty;
    let last_upload_render = {
        let r = ui.borrow();
        let x = r
            .last_uploads_render
            .borrow()
            .clone()
            .unwrap_or(Instant::now() - Duration::from_secs(60));
        x
    };
    if (upload_active || uploads_dirty) && last_upload_render.elapsed() >= Duration::from_millis(200) {
        render_uploads(ctx, ui);
        let mut r = ui.borrow_mut();
        *r.last_uploads_render.borrow_mut() = Some(Instant::now());
        r.uploads_dirty = false;
    }

    // 6. Перезапросить каталог (завершение загрузки / удаление).
    if ctx.borrow().need_catalog_refresh {
        ctx.borrow_mut().need_catalog_refresh = false;
        spawn_catalog_refresh(ctx.clone());
    }
}

/// Re-render the catalog view: subfolders first, then models of the current folder.
fn render_catalog_filtered(ui: &Rc<std::cell::RefCell<Ui>>, ctx: &Rc<std::cell::RefCell<AppCtx>>) {
    let w = ui.borrow();
    let filter = w.catalog.filter.text().to_lowercase();
    let current = w.catalog_folder.borrow().clone();
    let subdirs = w.catalog_subdirs.borrow().clone();
    let all = w.catalog_entries.borrow().clone();

    let prefix = if current.is_empty() {
        String::new()
    } else {
        format!("{current}/")
    };
    let mut folders: Vec<catalog_page::CatalogFolder> = Vec::new();
    for dir in &subdirs {
        let rest = if current.is_empty() {
            dir.as_str()
        } else {
            match dir.strip_prefix(&prefix) {
                Some(r) if !r.is_empty() => r,
                _ => continue,
            }
        };
        if rest.contains('/') {
            continue;
        }
        if !filter.is_empty() && !rest.to_lowercase().contains(&filter) {
            continue;
        }
        let path = if current.is_empty() {
            rest.to_string()
        } else {
            format!("{current}/{rest}")
        };
        let model_count = all
            .iter()
            .filter(|m| m.subdir == path || m.subdir.starts_with(&format!("{path}/")))
            .count();
        let folder_count = subdirs
            .iter()
            .filter(|d| {
                d.strip_prefix(&format!("{path}/"))
                    .map(|r| !r.is_empty() && !r.contains('/'))
                    .unwrap_or(false)
            })
            .count();
        folders.push(catalog_page::CatalogFolder {
            name: rest.to_string(),
            path,
            model_count,
            folder_count,
        });
    }
    folders.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));

    let models: Vec<LocalModel> = all
        .iter()
        .filter(|m| m.subdir == current)
        .filter(|m| filter.is_empty() || m.repo_id.to_lowercase().contains(&filter))
        .cloned()
        .collect();

    let total = all.len();
    let status = if total == 0 && folders.is_empty() && models.is_empty() {
        "Каталог пуст".to_string()
    } else if folders.is_empty() && models.is_empty() {
        if filter.is_empty() {
            "В этой папке пусто".to_string()
        } else {
            "Ничего не найдено".to_string()
        }
    } else {
        format!(
            "Папок: {} • моделей: {} (всего локально: {})",
            folders.len(),
            models.len(),
            total
        )
    };
    let breadcrumb = if current.is_empty() {
        "Каталог".to_string()
    } else {
        format!("Каталог / {}", current.replace('/', " / "))
    };
    w.catalog.breadcrumb.set_text(&breadcrumb);
    w.catalog.back_btn.set_sensitive(!current.is_empty());

    let ctx_folder = ctx.clone();
    let ui_folder = ui.clone();
    let on_folder = move |path: &str| {
        *ui_folder.borrow().catalog_folder.borrow_mut() = path.to_string();
        render_catalog_filtered(&ui_folder, &ctx_folder);
    };

    let verify_map: Vec<(String, String, String)> = all
        .iter()
        .map(|m| (m.repo_id.clone(), m.path.display().to_string(), m.repo_type.clone()))
        .collect();
    let ctx_c = ctx.clone();
    let window = w.window.clone();
    let window_o = window.clone();
    let ctx_o = ctx.clone();
    let ctx_d = ctx.clone();
    let ui_d = ui.clone();
    let ctx_v = ctx.clone();
    let ui_v = ui.clone();
    let files_map = verify_map.clone();
    let window_f = window.clone();
    catalog_page::render_view(
        &w.catalog,
        &status,
        &folders,
        &models,
        on_folder,
        move |id: &str| {
            open_repo_page(&ctx_d, &ui_d, RepoType::Model, id);
        },
        move |id: &str| {
            confirm_delete_cache(&ctx_c, &window, id);
        },
        move |id: &str| {
            spawn_readme(ctx_o.clone(), &window_o, id.to_string());
        },
        move |path: &str| {
            let uri = format!("file://{path}");
            let launcher = gtk4::UriLauncher::new(&uri);
            launcher.launch(None::<&gtk4::Window>, None::<&gtk4::gio::Cancellable>, |_| {});
        },
        move |id: &str| {
            let found = verify_map
                .iter()
                .find(|(rid, _, _)| rid == id)
                .cloned();
            let Some((repo_id, path, rtype)) = found else { return };
            let kind = RepoType::from_id(&rtype);
            {
                let w = ui_v.borrow();
                w.stack.set_visible_child_name("cache");
                cache_page::set_result(&w.cache, "Проверка целостности…", "");
            }
            run_misc_tool(&ctx_v, "cache", move |c| {
                c.cache_verify(&repo_id, kind, None, None, Some(&path), false, false)
                    .map(json_pretty)
                    .map_err(|e| e.to_string())
            });
        },
        move |id: &str| {
            if let Some((repo_id, path, _)) = files_map.iter().find(|(rid, _, _)| rid == id) {
                show_local_files_window(&window_f, repo_id, path);
            }
        },
    );
}

/// Отрисовать список загрузок с текущим состоянием.
fn render_downloads(ctx: &Rc<std::cell::RefCell<AppCtx>>, ui: &Rc<std::cell::RefCell<Ui>>) {
    let w = ui.borrow();
    let tasks: Vec<DownloadTask> = {
        let mgr = &ctx.borrow().download_manager;
        let mut t = Vec::new();
        t.extend(mgr.running_tasks().cloned());
        t.extend(mgr.queued_tasks().iter().cloned());
        t.extend(mgr.paused_tasks().iter().cloned());
        t.extend(mgr.history().iter().rev().take(50).cloned());
        t
    };
    let (running, queued, paused, history_len) = {
        let mgr = &ctx.borrow().download_manager;
        (
            mgr.running_len(),
            mgr.queued_len(),
            mgr.paused_len(),
            mgr.history().len(),
        )
    };
    let status = format!(
        "Активных: {} • В очереди: {} • На паузе: {} • Завершено: {}",
        running, queued, paused, history_len
    );
    let ctx_t = ctx.clone();
    let ui_t = ui.clone();
    let ctx_d = ctx.clone();
    let ui_d = ui.clone();
    let ctx_o = ctx.clone();
    let window = w.window.clone();
    let window_o = window.clone();
    downloads_page::render_tasks(
        &w.downloads,
        &status,
        &tasks,
        move |task_id: &str| {
            on_toggle_clicked(&ctx_t, &ui_t, task_id);
        },
        move |task_id: &str| {
            confirm_delete_download(&ctx_d, &window, &ui_d, task_id);
        },
        move |repo_id: &str| {
            spawn_readme(ctx_o.clone(), &window_o, repo_id.to_string());
        },
    );
}

/// Диалог подтверждения удаления модели из кэша.
fn confirm_delete_cache(ctx: &Rc<std::cell::RefCell<AppCtx>>, window: &adw::ApplicationWindow, repo_id: &str) {
    let repo = repo_id.to_string();
    let dialog = gtk4::AlertDialog::builder()
        .message(format!("Удалить «{repo}»?"))
        .detail("Файлы будут удалены из каталога хранения. Операцию нельзя отменить.")
        .buttons(["Отмена", "Удалить"])
        .cancel_button(0)
        .default_button(1)
        .build();
    let ctx_c = ctx.clone();
    log::op("DELETE", &format!("диалог подтверждения: {repo}"));
    dialog.choose(Some(window), None::<&gtk4::gio::Cancellable>, move |result| {
        match result {
            Ok(1) => {
                log::op("DELETE", &format!("подтверждено: {repo}"));
                spawn_cache_rm(ctx_c, repo);
            }
            Ok(_) => log::op("DELETE", &format!("отменено пользователем: {repo}")),
            Err(e) => log::op("DELETE", &format!("диалог отменён: {e}")),
        }
    });
}

/// Кнопка «Запустить»/«Пауза» у задачи загрузки.
///
/// Активная (идёт/в очереди) — приостановить; остановленная — запустить:
/// пауза → из паузы в очередь; завершённая/с ошибкой/отменённая — убрать
/// старую строку и поставить модель в очередь заново.
fn on_toggle_clicked(
    ctx: &Rc<std::cell::RefCell<AppCtx>>,
    ui: &Rc<std::cell::RefCell<Ui>>,
    task_id: &str,
) {
    let (status, repo, dest_subdir, target_dir, options) = {
        let c = ctx.borrow();
        match c.download_manager.find_task(task_id) {
            Some(t) => (
                Some(t.status.clone()),
                t.repo_id.clone(),
                t.dest_subdir.clone(),
                t.target_dir.clone(),
                t.options.clone(),
            ),
            None => (
                None,
                String::new(),
                String::new(),
                PathBuf::new(),
                DownloadOptions::default(),
            ),
        }
    };
    match status {
        Some(crate::downloads::TaskStatus::Running)
        | Some(crate::downloads::TaskStatus::Queued) => {
            let ok = ctx.borrow_mut().download_manager.pause(task_id);
            log::op("DOWNLOAD", &format!("пауза: {task_id} — {ok}"));
        }
        Some(crate::downloads::TaskStatus::Paused) => {
            let ok = ctx.borrow_mut().download_manager.resume_paused(task_id);
            log::op("DOWNLOAD", &format!("запуск из паузы: {task_id} — {ok}"));
        }
        Some(_) => {
            // Completed/failed/cancelled: remove row and re-queue at the same path.
            let removed = ctx.borrow_mut().download_manager.remove_task(task_id);
            if !repo.is_empty() {
                let result = if target_dir.as_os_str().is_empty() {
                    ctx.borrow_mut().download_manager.add_with_dest_opts(
                        repo.clone(),
                        dest_subdir.clone(),
                        options.clone(),
                    )
                } else {
                    ctx.borrow_mut().download_manager.add_at_path_opts(
                        repo.clone(),
                        dest_subdir.clone(),
                        target_dir.clone(),
                        options.clone(),
                    )
                };
                match result {
                    Ok(_) => log::op(
                        "DOWNLOAD",
                        &format!("перезапуск: {repo} (строка убрана: {removed})"),
                    ),
                    Err(e) => log::op("DOWNLOAD", &format!("перезапуск не удался: {repo} — {e}")),
                }
            }
        }
        None => {}
    }
    ui.borrow_mut().downloads_dirty = true;
    render_downloads(ctx, ui);
}

/// Кнопка «Удалить» у задачи: подтверждение, затем модель удаляется из
/// каталога хранения и из списка загрузок.
fn confirm_delete_download(
    ctx: &Rc<std::cell::RefCell<AppCtx>>,
    window: &adw::ApplicationWindow,
    ui: &Rc<std::cell::RefCell<Ui>>,
    task_id: &str,
) {
    let repo = {
        let c = ctx.borrow();
        c.download_manager.find_task(task_id).map(|t| t.repo_id.clone())
    };
    let Some(repo) = repo else {
        return;
    };
    let dialog = gtk4::AlertDialog::builder()
        .message(format!("Удалить модель «{repo}»?"))
        .detail("Модель будет удалена из каталога хранения и из списка загрузок. Операцию нельзя отменить.")
        .buttons(["Отмена", "Удалить"])
        .cancel_button(0)
        .default_button(1)
        .build();
    let ctx_c = ctx.clone();
    let ui_c = ui.clone();
    let repo_c = repo.clone();
    log::op("DELETE", &format!("диалог удаления из загрузок: {repo}"));
    dialog.choose(Some(window), None::<&gtk4::gio::Cancellable>, move |result| {
        match result {
            Ok(1) => {
                log::op("DELETE", &format!("подтверждено удаление модели: {repo_c}"));
                ctx_c.borrow_mut().download_manager.remove_repo_tasks(&repo_c);
                ui_c.borrow_mut().downloads_dirty = true;
                render_downloads(&ctx_c, &ui_c);
                spawn_delete_model(ctx_c, repo_c);
            }
            Ok(_) => log::op("DELETE", &format!("отменено пользователем: {repo_c}")),
            Err(e) => log::op("DELETE", &format!("диалог отменён: {e}")),
        }
    });
}

/// Удалить каталог модели из хранилища и обновить каталог/загрузки.
fn spawn_delete_model(ctx: Rc<std::cell::RefCell<AppCtx>>, repo_id: String) {
    let evt_tx = ctx.borrow().evt_tx.clone();
    let client = client_for(&ctx);
    log::op("DELETE", &format!("удаление модели: {repo_id}"));
    std::thread::spawn(move || {
        let root = client.storage_root();
        match crate::storage::delete(&root, &repo_id) {
            Ok(()) => log::op("DELETE", &format!("удалено: {repo_id}")),
            Err(e) => {
                // Каталога может не быть (загрузка не успела создать файлы) —
                // это не ошибка: строка загрузки всё равно убирается.
                log::op("DELETE", &format!("каталог модели не удалён: {repo_id} — {e}"));
            }
        }
        let _ = evt_tx.send(UiEvent::CacheRerender);
    });
}

// ---------- фоновые задачи ----------

/// Собрать клиент `hf` текущего состояния: путь, каталог кэша, токен.
fn client_for(ctx: &Rc<std::cell::RefCell<AppCtx>>) -> HfClient {
    let c = ctx.borrow();
    HfClient::new(PathBuf::from("hf"))
        .with_storage_dir(Some(c.state.effective_storage_dir()))
        .with_hf_token(c.state.hf_token.clone())
}

/// Определить hf и авторизацию в фоне.
fn spawn_hf_detection(ctx: Rc<std::cell::RefCell<AppCtx>>) {
    let evt_tx = ctx.borrow().evt_tx.clone();
    let client = client_for(&ctx);
    log::op("DETECT", "проверка hf");
    std::thread::spawn(move || {
        let status = match client.version() {
            Ok(v) => {
                match client.whoami() {
                    Ok(Some(user)) => {
                        let _ = evt_tx.send(UiEvent::AuthChanged(AuthState::Authenticated(user)));
                    }
                    Ok(None) => {
                        let _ = evt_tx.send(UiEvent::AuthChanged(AuthState::NotAuthenticated));
                    }
                    Err(_) => {
                        let _ = evt_tx.send(UiEvent::AuthChanged(AuthState::Error(
                            "auth check failed".to_string(),
                        )));
                    }
                }
                HfStatus::Found { version: v }
            }
            Err(HfError::Spawn(_)) => HfStatus::Missing,
            Err(e) => HfStatus::Error(e.to_string()),
        };
        let _ = evt_tx.send(UiEvent::HfStatusDetected(status));
    });
}

/// Open the README window immediately and load its text in the background.
fn spawn_readme(
    ctx: Rc<std::cell::RefCell<AppCtx>>,
    window: &adw::ApplicationWindow,
    repo_id: String,
) {
    spawn_readme_kind(ctx, window, RepoType::Model, repo_id);
}

fn spawn_readme_kind(
    ctx: Rc<std::cell::RefCell<AppCtx>>,
    window: &adw::ApplicationWindow,
    repo_type: RepoType,
    repo_id: String,
) {
    readme_view::show_loading(window, &repo_id);
    let evt_tx = ctx.borrow().evt_tx.clone();
    let client = client_for(&ctx);
    log::op("README", &format!("запрос: {repo_id} ({})", repo_type.as_str()));
    std::thread::spawn(move || {
        let result = client
            .fetch_readme_for(repo_type, &repo_id)
            .map_err(|e| e.to_string());
        let _ = evt_tx.send(UiEvent::ReadmeLoaded(repo_id, result));
    });
}

/// Найти недокачанные модели в каталоге хранения: показать их «паузой»
/// с прогрессом (скачанные байты / суммарный размер файлов репозитория).
fn spawn_partial_scan(ctx: Rc<std::cell::RefCell<AppCtx>>) {
    let evt_tx = ctx.borrow().evt_tx.clone();
    let client = client_for(&ctx);
    let root = ctx.borrow().state.effective_storage_dir();
    std::thread::spawn(move || {
        let partials = crate::storage::scan_incomplete(&root);
        let mut items = Vec::new();
        for p in partials {
            let pct = match client.repo_total_size(&p.repo_id) {
                Ok(total) if total > 0 => {
                    Some(((p.downloaded_bytes as f64 / total as f64) * 100.0).min(100.0))
                }
                _ => None,
            };
            log::op(
                "DOWNLOAD",
                &format!(
                    "недокачано: {} ({} байт, {} файл(ов), прогресс {:?})",
                    p.repo_id, p.downloaded_bytes, p.incomplete_files, pct
                ),
            );
            items.push(PausedTask {
                repo_id: p.repo_id.clone(),
                progress_pct: pct,
                dest_subdir: p.subdir.clone(),
                target_dir: p.path.clone(),
            });
        }
        let _ = evt_tx.send(UiEvent::PartialFound(items));
    });
}

/// Запросить список кэша в фоне.
fn spawn_catalog_refresh(ctx: Rc<std::cell::RefCell<AppCtx>>) {
    let evt_tx = ctx.borrow().evt_tx.clone();
    let client = client_for(&ctx);
    log::op("CATALOG", "запрошен");
    std::thread::spawn(move || {
        let root = client.storage_root();
        let result = crate::storage::scan_catalog(&root).map_err(|e| e.to_string());
        let _ = evt_tx.send(UiEvent::CacheListDone(result));
    });
}

/// Удалить модель из кэша в фоне.
fn spawn_cache_rm(ctx: Rc<std::cell::RefCell<AppCtx>>, repo_id: String) {
    let evt_tx = ctx.borrow().evt_tx.clone();
    let client = client_for(&ctx);
    log::op("DELETE", &format!("удаление: {repo_id}"));
    std::thread::spawn(move || {
        let root = client.storage_root();
        match crate::storage::delete(&root, &repo_id) {
            Ok(()) => {
                log::op("DELETE", &format!("удалено: {repo_id}"));
                let _ = evt_tx.send(UiEvent::CacheRerender);
            }
            Err(e) => {
                log::op("DELETE", &format!("ошибка: {repo_id} — {e}"));
                let _ = evt_tx.send(UiEvent::CacheListDone(Err(format!("ошибка удаления: {e}"))));
            }
        }
    });
}

/// Применить текущую конфигурацию: сохранить, обновить менеджера, статус-бар.
fn apply_config(ui: &Rc<std::cell::RefCell<Ui>>, ctx: &Rc<std::cell::RefCell<AppCtx>>) {
    {
        let cfg = ctx.borrow().state.config.clone();
        let _ = cfg.save(&Config::config_path());
        ctx.borrow_mut().download_manager.set_max_concurrent(cfg.default_concurrent_downloads);
        ctx.borrow_mut().download_manager.set_cache_dir(cfg.cache_dir.clone());
        ctx.borrow_mut().state.cache_dir = cfg.cache_dir.clone();
    }
    status_bar::refresh(&ctx.borrow(), &ui.borrow().status_labels);
}

/// Установить каталог по выбору пользователя, с валидацией.
fn apply_cache_dir(ui: &Rc<std::cell::RefCell<Ui>>, ctx: &Rc<std::cell::RefCell<AppCtx>>, path: PathBuf) {
    log::op("CONFIG", &format!("выбран каталог кэша: {}", path.display()));
    match config::validate_cache_dir(&path) {
        Ok(()) => {
            let mut cfg = ctx.borrow().state.config.clone();
            cfg.cache_dir = Some(path.clone());
            ctx.borrow_mut().state.config = cfg;
            apply_config(ui, ctx);
            {
                let w = ui.borrow();
                settings_page::update_dir(&w.settings, Some(&path), None);
            }
            spawn_catalog_refresh(ctx.clone());
        }
        Err(e) => {
            // Не менять каталог — показать ошибку валидации
            log::op("CONFIG", &format!("недействителен каталог кэша: {e}"));
            let w = ui.borrow();
            w.settings.dir_entry.set_text(&path.to_string_lossy());
            w.settings.dir_info.set_text(&format!("Каталог недействителен: {e}"));
        }
    }
}

/// Заполнить страницу настроек текущими значениями.
fn fill_settings(ui: &Rc<std::cell::RefCell<Ui>>, ctx: &Rc<std::cell::RefCell<AppCtx>>) {
    let w = ui.borrow();
    let cfg = ctx.borrow().state.config.clone();
    settings_page::update_dir(&w.settings, cfg.cache_dir.as_deref(), None);
    let guard = w.spin_programmatic.clone();
    guard.set(true);
    w.settings.concurrency_spin.set_value(cfg.default_concurrent_downloads as f64);
    w.settings.ask_subdir_check.set_active(cfg.ask_subdir_on_new_model);
    guard.set(false);
    let has_token = ctx.borrow().state.hf_token.is_some();
    settings_page::update_token(&w.settings, has_token, None);
}

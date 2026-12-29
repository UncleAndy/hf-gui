//! Repository detail page: overview and files tabs.

use gtk4::prelude::*;
use gtk4::{
    Box, Button, CheckButton, Entry, Label, ListBox, Orientation, Spinner, Stack, StackSwitcher,
};

use crate::cli::models::{ModelInfo, RepoFile, RepoType};
use crate::ui::catalog_page::format_size;

/// Widgets of the repository detail page.
pub struct RepoWidgets {
    pub root: Box,
    pub back_btn: Button,
    pub title: Label,
    pub readme_btn: Button,
    pub refresh_btn: Button,
    pub stack: Stack,
    pub spinner: Spinner,
    pub error_label: Label,
    pub tabs_stack: Stack,
    pub tab_switcher: StackSwitcher,
    pub overview_label: Label,
    pub files_status: Label,
    pub files_list: ListBox,
    pub files_download_btn: Button,
    pub file_checks: std::rc::Rc<std::cell::RefCell<Vec<(String, CheckButton)>>>,
    pub disc_num: Entry,
    pub disc_title: Entry,
    pub disc_body: Entry,
    pub disc_pr: CheckButton,
    pub disc_list_btn: Button,
    pub disc_info_btn: Button,
    pub disc_diff_btn: Button,
    pub disc_create_btn: Button,
    pub disc_comment_btn: Button,
    pub disc_close_btn: Button,
    pub disc_reopen_btn: Button,
    pub disc_rename_btn: Button,
    pub disc_merge_btn: Button,
    pub disc_result: Label,
}

/// Build the repository detail page (initially hidden in the main stack).
pub fn build() -> (Box, RepoWidgets) {
    let root = Box::new(Orientation::Vertical, 8);
    root.set_margin_top(8);
    root.set_margin_bottom(8);
    root.set_margin_start(8);
    root.set_margin_end(8);

    let header = Box::new(Orientation::Horizontal, 8);
    let back_btn = Button::new();
    back_btn.set_label("← Назад");
    header.append(&back_btn);
    let title = Label::new(Some(""));
    title.set_halign(gtk4::Align::Start);
    title.set_hexpand(true);
    title.add_css_class("title-3");
    title.set_wrap(true);
    header.append(&title);
    let readme_btn = Button::new();
    readme_btn.set_label("README");
    header.append(&readme_btn);
    let refresh_btn = Button::new();
    refresh_btn.set_label("Обновить");
    header.append(&refresh_btn);
    root.append(&header);

    // Loading / content / error stack.
    let stack = Stack::new();
    stack.set_hexpand(true);
    stack.set_vexpand(true);

    let loading = Box::new(Orientation::Vertical, 8);
    loading.set_valign(gtk4::Align::Center);
    loading.set_halign(gtk4::Align::Center);
    let spinner = Spinner::new();
    spinner.set_size_request(32, 32);
    loading.append(&spinner);
    let loading_label = Label::new(Some("Загрузка сведений о репозитории…"));
    loading.append(&loading_label);
    stack.add_named(&loading, Some("loading"));

    let error_page = Box::new(Orientation::Vertical, 8);
    error_page.set_valign(gtk4::Align::Center);
    error_page.set_halign(gtk4::Align::Center);
    let error_label = Label::new(Some(""));
    error_label.set_wrap(true);
    error_label.set_max_width_chars(80);
    error_page.append(&error_label);
    stack.add_named(&error_page, Some("error"));

    let content = Box::new(Orientation::Vertical, 8);
    let tabs_stack = Stack::new();
    tabs_stack.set_hexpand(true);
    tabs_stack.set_vexpand(true);
    let tab_switcher = StackSwitcher::new();
    tab_switcher.set_stack(Some(&tabs_stack));
    tab_switcher.set_halign(gtk4::Align::Center);
    content.append(&tab_switcher);

    let overview_scroll = gtk4::ScrolledWindow::new();
    overview_scroll.set_hexpand(true);
    overview_scroll.set_vexpand(true);
    let overview_label = Label::new(Some(""));
    overview_label.set_halign(gtk4::Align::Start);
    overview_label.set_valign(gtk4::Align::Start);
    overview_label.set_wrap(true);
    overview_label.set_selectable(true);
    overview_label.set_margin_top(8);
    overview_label.set_margin_bottom(8);
    overview_label.set_margin_start(8);
    overview_label.set_margin_end(8);
    overview_scroll.set_child(Some(&overview_label));
    tabs_stack.add_titled(&overview_scroll, Some("overview"), "Обзор");

    let files_page = Box::new(Orientation::Vertical, 6);
    let files_top = Box::new(Orientation::Horizontal, 8);
    let files_status = Label::new(Some(""));
    files_status.set_halign(gtk4::Align::Start);
    files_status.set_hexpand(true);
    files_status.add_css_class("hf-gui-row-meta");
    files_status.set_wrap(true);
    files_top.append(&files_status);
    let files_download_btn = Button::new();
    files_download_btn.set_label("Скачать выбранные");
    files_download_btn.add_css_class("suggested-action");
    files_top.append(&files_download_btn);
    files_page.append(&files_top);

    let files_scroll = gtk4::ScrolledWindow::new();
    files_scroll.set_hexpand(true);
    files_scroll.set_vexpand(true);
    let files_list = ListBox::new();
    files_list.set_selection_mode(gtk4::SelectionMode::None);
    files_scroll.set_child(Some(&files_list));
    files_page.append(&files_scroll);
    tabs_stack.add_titled(&files_page, Some("files"), "Файлы");

    // Discussions / pull requests tab.
    let disc_page = Box::new(Orientation::Vertical, 6);
    let disc_row1 = Box::new(Orientation::Horizontal, 6);
    let disc_list_btn = Button::new();
    disc_list_btn.set_label("Список");
    disc_row1.append(&disc_list_btn);
    let disc_num = Entry::new();
    disc_num.set_placeholder_text(Some("№"));
    disc_num.set_width_chars(6);
    disc_row1.append(&disc_num);
    let disc_info_btn = Button::new();
    disc_info_btn.set_label("Инфо");
    disc_row1.append(&disc_info_btn);
    let disc_diff_btn = Button::new();
    disc_diff_btn.set_label("Diff");
    disc_row1.append(&disc_diff_btn);
    let disc_close_btn = Button::new();
    disc_close_btn.set_label("Закрыть");
    disc_row1.append(&disc_close_btn);
    let disc_reopen_btn = Button::new();
    disc_reopen_btn.set_label("Открыть");
    disc_row1.append(&disc_reopen_btn);
    let disc_merge_btn = Button::new();
    disc_merge_btn.set_label("Слить PR");
    disc_row1.append(&disc_merge_btn);
    disc_page.append(&disc_row1);

    let disc_row2 = Box::new(Orientation::Horizontal, 6);
    let disc_title = Entry::new();
    disc_title.set_placeholder_text(Some("Заголовок"));
    disc_title.set_hexpand(true);
    disc_row2.append(&disc_title);
    let disc_body = Entry::new();
    disc_body.set_placeholder_text(Some("Текст / комментарий (Markdown)"));
    disc_body.set_hexpand(true);
    disc_row2.append(&disc_body);
    let disc_pr = CheckButton::with_label("PR");
    disc_row2.append(&disc_pr);
    let disc_create_btn = Button::new();
    disc_create_btn.set_label("Создать");
    disc_row2.append(&disc_create_btn);
    disc_page.append(&disc_row2);

    let disc_row3 = Box::new(Orientation::Horizontal, 6);
    let disc_comment_btn = Button::new();
    disc_comment_btn.set_label("Комментировать");
    disc_row3.append(&disc_comment_btn);
    let disc_rename_btn = Button::new();
    disc_rename_btn.set_label("Переименовать");
    disc_row3.append(&disc_rename_btn);
    disc_page.append(&disc_row3);

    let disc_scroll = gtk4::ScrolledWindow::new();
    disc_scroll.set_hexpand(true);
    disc_scroll.set_vexpand(true);
    let disc_result = Label::new(Some(""));
    disc_result.set_halign(gtk4::Align::Start);
    disc_result.set_valign(gtk4::Align::Start);
    disc_result.set_wrap(true);
    disc_result.set_selectable(true);
    disc_result.add_css_class("hf-gui-row-meta");
    disc_scroll.set_child(Some(&disc_result));
    disc_page.append(&disc_scroll);
    tabs_stack.add_titled(&disc_page, Some("discussions"), "Обсуждения");

    content.append(&tabs_stack);
    stack.add_named(&content, Some("content"));
    root.append(&stack);

    let widget = RepoWidgets {
        root: root.clone(),
        back_btn,
        title,
        readme_btn,
        refresh_btn,
        stack,
        spinner,
        error_label,
        tabs_stack,
        tab_switcher,
        overview_label,
        files_status,
        files_list,
        files_download_btn,
        file_checks: std::rc::Rc::new(std::cell::RefCell::new(Vec::new())),
        disc_num,
        disc_title,
        disc_body,
        disc_pr,
        disc_list_btn,
        disc_info_btn,
        disc_diff_btn,
        disc_create_btn,
        disc_comment_btn,
        disc_close_btn,
        disc_reopen_btn,
        disc_rename_btn,
        disc_merge_btn,
        disc_result,
    };
    (root, widget)
}

/// Set the discussions tab result text.
pub fn set_disc_result(widgets: &RepoWidgets, text: &str) {
    widgets.disc_result.set_text(text);
}

/// Show the loading state for a repository.
pub fn show_loading(widgets: &RepoWidgets, repo_type: RepoType, repo_id: &str) {
    widgets.title.set_text(repo_id);
    widgets.overview_label.set_text("");
    widgets.files_status.set_text("");
    widgets.file_checks.borrow_mut().clear();
    clear_list(&widgets.files_list);
    widgets.files_download_btn.set_sensitive(false);
    widgets.spinner.start();
    widgets.stack.set_visible_child_name("loading");
    widgets.tabs_stack.set_visible_child_name("overview");
}

/// Show an error state.
pub fn set_error(widgets: &RepoWidgets, message: &str) {
    widgets.spinner.stop();
    widgets.error_label.set_text(&format!("Не удалось загрузить репозиторий: {message}"));
    widgets.stack.set_visible_child_name("error");
}

/// Populate overview and files tabs.
pub fn show_repo(
    widgets: &RepoWidgets,
    repo_type: RepoType,
    info: &ModelInfo,
    files: &[RepoFile],
) {
    widgets.spinner.stop();
    widgets.title.set_text(info.id.as_str());
    widgets.overview_label.set_text(&overview_text(repo_type, info));
    populate_files(widgets, files);
    widgets.stack.set_visible_child_name("content");
}

fn populate_files(widgets: &RepoWidgets, files: &[RepoFile]) {
    clear_list(&widgets.files_list);
    widgets.file_checks.borrow_mut().clear();
    let total_bytes: u64 = files.iter().filter_map(|f| f.size).sum();
    widgets.files_status.set_text(&format!(
        "Файлов: {} • размер: {}",
        files.len(),
        format_size(total_bytes)
    ));
    let has_files = files.iter().any(|f| f.size.is_some());
    widgets.files_download_btn.set_sensitive(has_files);

    for f in files {
        let row = Box::new(Orientation::Horizontal, 8);
        row.set_margin_top(2);
        row.set_margin_bottom(2);
        let check = CheckButton::new();
        // Directories (without size) are displayed but not selectable.
        check.set_sensitive(f.size.is_some());
        row.append(&check);

        let texts = Box::new(Orientation::Vertical, 1);
        texts.set_hexpand(true);
        let path = Label::new(Some(&f.path));
        path.set_halign(gtk4::Align::Start);
        path.set_wrap(true);
        path.set_selectable(false);
        texts.append(&path);
        let mut meta = String::new();
        if let Some(size) = f.size {
            meta.push_str(&format_size(size));
        } else {
            meta.push_str("каталог");
        }
        if let Some(c) = &f.last_commit {
            if let Some(date) = &c.date {
                meta.push_str(&format!(" • {}", date));
            }
            if let Some(t) = &c.title {
                meta.push_str(&format!(" • {}", t));
            }
        }
        let meta_label = Label::new(Some(&meta));
        meta_label.set_halign(gtk4::Align::Start);
        meta_label.add_css_class("hf-gui-row-meta");
        meta_label.set_wrap(true);
        texts.append(&meta_label);
        row.append(&texts);

        if f.size.is_some() {
            widgets
                .file_checks
                .borrow_mut()
                .push((f.path.clone(), check));
        }
        widgets.files_list.append(&row);
    }
}

/// Paths of checked files.
pub fn selected_files(widgets: &RepoWidgets) -> Vec<String> {
    widgets
        .file_checks
        .borrow()
        .iter()
        .filter(|(_, c)| c.is_active())
        .map(|(p, _)| p.clone())
        .collect()
}

fn overview_text(repo_type: RepoType, info: &ModelInfo) -> String {
    let mut lines = Vec::new();
    let type_name = match repo_type {
        RepoType::Model => "модель",
        RepoType::Dataset => "датасет",
        RepoType::Space => "пространство",
    };
    lines.push(format!("Тип: {type_name}"));
    lines.push(format!("ID: {}", info.id));
    if let Some(a) = &info.author {
        lines.push(format!("Автор: {a}"));
    }
    let mut stats = String::new();
    if let Some(d) = info.downloads {
        stats.push_str(&format!("скачиваний: {d}"));
    }
    if let Some(l) = info.likes {
        if !stats.is_empty() {
            stats.push_str(" • ");
        }
        stats.push_str(&format!("лайков: {l}"));
    }
    if !stats.is_empty() {
        lines.push(stats);
    }
    if let Some(t) = &info.pipeline_tag {
        lines.push(format!("Pipeline: {t}"));
    }
    if let Some(l) = &info.library_name {
        lines.push(format!("Библиотека: {l}"));
    }
    if let Some(sdk) = &info.sdk {
        lines.push(format!("SDK: {sdk}"));
    }
    if let Some(rt) = &info.runtime {
        if let Some(stage) = rt.get("stage").and_then(|v| v.as_str()) {
            lines.push(format!("Runtime stage: {stage}"));
        }
        if let Some(hw) = rt.get("hardware").and_then(|v| v.as_object()) {
            if let Some(cur) = hw.get("current").and_then(|v| v.as_str()) {
                lines.push(format!("Hardware: {cur}"));
            }
        }
    }
    if let Some(c) = &info.created_at {
        lines.push(format!("Создано: {c}"));
    }
    if let Some(m) = &info.last_modified {
        lines.push(format!("Изменено: {m}"));
    }
    lines.push(format!(
        "Gated: {} • Private: {}",
        if info.gated == Some(true) { "да" } else { "нет" },
        if info.private == Some(true) { "да" } else { "нет" }
    ));
    if let Some(sha) = &info.sha {
        lines.push(format!("SHA: {sha}"));
    }
    if let Some(st) = &info.safetensors {
        if let Some(total) = st.get("total").and_then(|v| v.as_u64()) {
            lines.push(format!("Параметров (safetensors): {}", total));
        }
    }
    if !info.tags.is_empty() {
        lines.push(format!("Теги: {}", info.tags.join(", ")));
    }
    lines.join("\n")
}

fn clear_list(list: &ListBox) {
    while let Some(child) = list.first_child() {
        list.remove(&child);
    }
}

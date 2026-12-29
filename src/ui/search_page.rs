//! Search page: query + model filters. Search execution lives in app.rs.

use gtk4::prelude::*;
use gtk4::{Box, Button, ComboBoxText, Entry, Label, ListBox, Orientation, Spinner};

/// Widgets of the search page.
pub struct SearchWidgets {
    pub entry: Entry,
    pub repo_type: ComboBoxText,
    pub author: Entry,
    pub tags: Entry,
    pub num_params: Entry,
    pub sdk: Entry,
    pub sort: ComboBoxText,
    pub spinner: Spinner,
    pub list: ListBox,
    pub status: Label,
    pub search_btn: Button,
}

/// Build the search page.
pub fn build() -> (Box, SearchWidgets) {
    let root = Box::new(Orientation::Vertical, 8);
    root.set_margin_top(8);
    root.set_margin_bottom(8);
    root.set_margin_start(8);
    root.set_margin_end(8);

    let search_row = Box::new(Orientation::Horizontal, 8);
    let entry = Entry::new();
    entry.set_placeholder_text(Some("Поиск моделей на Hugging Face…"));
    entry.set_hexpand(true);
    search_row.append(&entry);
    let search_btn = Button::new();
    search_btn.set_label("Найти");
    search_btn.add_css_class("suggested-action");
    search_row.append(&search_btn);
    root.append(&search_row);

    let filter_row = Box::new(Orientation::Horizontal, 8);
    let repo_type = ComboBoxText::new();
    repo_type.append(Some("model"), "Модели");
    repo_type.append(Some("dataset"), "Датасеты");
    repo_type.append(Some("space"), "Пространства");
    repo_type.set_active_id(Some("model"));
    filter_row.append(&repo_type);
    let author = Entry::new();
    author.set_placeholder_text(Some("Автор (org)"));
    author.set_width_chars(14);
    filter_row.append(&author);
    let tags = Entry::new();
    tags.set_placeholder_text(Some("Теги через запятую"));
    tags.set_hexpand(true);
    filter_row.append(&tags);
    let num_params = Entry::new();
    num_params.set_placeholder_text(Some("Параметры: min:6B,max:128B"));
    num_params.set_width_chars(20);
    filter_row.append(&num_params);
    let sdk = Entry::new();
    sdk.set_placeholder_text(Some("SDK (space)"));
    sdk.set_width_chars(10);
    filter_row.append(&sdk);
    let sort = ComboBoxText::new();
    sort.append(Some("__default__"), "Без сортировки");
    sort.append(Some("downloads"), "По скачиваниям");
    sort.append(Some("likes"), "По лайкам");
    sort.append(Some("last_modified"), "По обновлению");
    sort.append(Some("created_at"), "По дате создания");
    sort.append(Some("trending_score"), "Тренды");
    sort.set_active_id(Some("__default__"));
    filter_row.append(&sort);
    root.append(&filter_row);

    let status_row = Box::new(Orientation::Horizontal, 8);
    let spinner = Spinner::new();
    spinner.set_size_request(20, 20);
    status_row.append(&spinner);
    let status = Label::new(Some("Введите запрос или выберите фильтры…"));
    status.set_halign(gtk4::Align::Start);
    status.set_hexpand(true);
    status.set_wrap(true);
    status_row.append(&status);
    root.append(&status_row);

    let scrolled = gtk4::ScrolledWindow::new();
    scrolled.set_hexpand(true);
    scrolled.set_vexpand(true);
    let list = ListBox::new();
    list.set_selection_mode(gtk4::SelectionMode::None);
    list.add_css_class("hf-gui-search-list");
    scrolled.set_child(Some(&list));
    root.append(&scrolled);

    (
        root,
        SearchWidgets {
            entry,
            repo_type,
            author,
            tags,
            num_params,
            sdk,
            sort,
            spinner,
            list,
            status,
            search_btn,
        },
    )
}

/// Render search results. `on_download(id)`, `on_open(id)` (README on
/// double-click) and `on_details(id)` ("Открыть" button).
pub fn render_results<F, O, D>(
    widgets: &SearchWidgets,
    status: &str,
    models: &[crate::cli::models::ModelInfo],
    on_download: F,
    on_open: O,
    on_details: D,
) where
    F: Fn(&str) + Clone + 'static,
    O: Fn(&str) + Clone + 'static,
    D: Fn(&str) + Clone + 'static,
{
    clear_list(widgets);
    widgets.status.set_text(status);
    for m in models {
        let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 12);
        row.add_css_class("hf-gui-row");
        row.set_margin_top(4);
        row.set_margin_bottom(4);
        row.set_margin_start(8);
        row.set_margin_end(8);

        let texts = gtk4::Box::new(gtk4::Orientation::Vertical, 2);
        texts.set_hexpand(true);
        let title = Label::new(Some(&m.id));
        title.set_halign(gtk4::Align::Start);
        title.add_css_class("hf-gui-row-title");
        title.set_wrap(true);
        texts.append(&title);
        let mut meta = String::new();
        if let Some(a) = &m.author {
            meta.push_str(a);
        }
        if let Some(tag) = &m.pipeline_tag {
            if !meta.is_empty() {
                meta.push_str(" • ");
            }
            meta.push_str(tag);
        }
        if let Some(d) = m.downloads {
            if !meta.is_empty() {
                meta.push_str(" • ");
            }
            meta.push_str(&format!("⬇ {}", d));
        }
        if let Some(l) = m.likes {
            if !meta.is_empty() {
                meta.push_str(" • ");
            }
            meta.push_str(&format!("♥ {}", l));
        }
        if m.gated == Some(true) {
            if !meta.is_empty() {
                meta.push_str(" • ");
            }
            meta.push_str("gated");
        }
        if m.private == Some(true) {
            if !meta.is_empty() {
                meta.push_str(" • ");
            }
            meta.push_str("private");
        }
        if let Some(t) = &m.last_modified {
            if !meta.is_empty() {
                meta.push_str(" • ");
            }
            meta.push_str(t);
        }
        if !meta.is_empty() {
            let meta_label = Label::new(Some(&meta));
            meta_label.set_halign(gtk4::Align::Start);
            meta_label.add_css_class("hf-gui-row-meta");
            meta_label.set_wrap(true);
            texts.append(&meta_label);
        }
        row.append(&texts);
        // Double-click on the title opens the README window.
        {
            let on_open_row = on_open.clone();
            let open_id = m.id.clone();
            super::on_double_click(&texts, move || on_open_row(&open_id));
        }

        let details = Button::new();
        details.set_label("Открыть");
        details.set_valign(gtk4::Align::Center);
        let on_details_btn = on_details.clone();
        let details_id = m.id.clone();
        details.connect_clicked(move |_| on_details_btn(&details_id));
        row.append(&details);

        let dl = Button::new();
        dl.set_label("Скачать");
        dl.set_valign(gtk4::Align::Center);
        dl.add_css_class("suggested-action");
        let on_download_btn = on_download.clone();
        let repo_id = m.id.clone();
        dl.connect_clicked(move |_| on_download_btn(&repo_id));
        row.append(&dl);

        widgets.list.append(&row);
    }
}

pub fn clear_list(widgets: &SearchWidgets) {
    while let Some(child) = widgets.list.first_child() {
        widgets.list.remove(&child);
    }
}

pub fn set_loading(widgets: &SearchWidgets, loading: bool) {
    if loading {
        widgets.spinner.start();
    } else {
        widgets.spinner.stop();
    }
}

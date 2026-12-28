//! Страница поиска: только виджеты. Логика запуска поиска — в app.rs.

use gtk4::prelude::*;
use gtk4::{Box, Button, Entry, Label, ListBox, Orientation, Spinner};

/// Виджеты страницы поиска, которые отслеживает главный цикл обновления.
pub struct SearchWidgets {
    pub entry: Entry,
    pub spinner: Spinner,
    pub list: ListBox,
    pub status: Label,
    pub search_btn: Button,
}

/// Построить корневую виджет-страницу. Ничего не хранит о ctx.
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

    let status_row = Box::new(Orientation::Horizontal, 8);
    let spinner = Spinner::new();
    spinner.set_size_request(20, 20);
    status_row.append(&spinner);
    let status = Label::new(Some("Введите запрос для поиска…"));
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

    let widgets = SearchWidgets {
        entry: entry.clone(),
        spinner: spinner.clone(),
        list: list.clone(),
        status: status.clone(),
        search_btn: search_btn.clone(),
    };

    (root, widgets)
}

/// Отрисовать результаты поиска. callback(repo_id) — вызывается по клику "Скачать".
pub fn render_results<F, O>(widgets: &SearchWidgets, status: &str, models: &[crate::cli::models::ModelInfo], on_download: F, on_open: O) where F: Fn(&str) + Clone + 'static, O: Fn(&str) + Clone + 'static {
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
        if let Some(a) = &m.author { meta.push_str(a); }
        if let Some(tag) = &m.pipeline_tag {
            if !meta.is_empty() { meta.push_str(" • "); }
            meta.push_str(tag);
        }
        if let Some(d) = m.downloads {
            if !meta.is_empty() { meta.push_str(" • "); }
            meta.push_str(&format!("⬇ {}", d));
        }
        if let Some(l) = m.likes {
            if !meta.is_empty() { meta.push_str(" • "); }
            meta.push_str(&format!("♥ {}", l));
        }
        if m.gated == Some(true) {
            if !meta.is_empty() { meta.push_str(" • "); }
            meta.push_str("gated");
        }
        if !meta.is_empty() {
            let meta_label = Label::new(Some(&meta));
            meta_label.set_halign(gtk4::Align::Start);
            meta_label.add_css_class("hf-gui-row-meta");
            meta_label.set_wrap(true);
            texts.append(&meta_label);
        }
        row.append(&texts);
        // Двойной щелчок по названию — окно с README модели.
        {
            let on_open_row = on_open.clone();
            let open_id = m.id.clone();
            super::on_double_click(&texts, move || on_open_row(&open_id));
        }

        // кнопка «Скачать»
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

/// Очистить список.
pub fn clear_list(widgets: &SearchWidgets) {
    while let Some(child) = widgets.list.first_child() {
        widgets.list.remove(&child);
    }
}

/// Включить/выключить спиннер.
pub fn set_loading(widgets: &SearchWidgets, loading: bool) {
    if loading {
        widgets.spinner.start();
    } else {
        widgets.spinner.stop();
    }
}

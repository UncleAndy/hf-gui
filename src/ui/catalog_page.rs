//! Страница каталога: список локально загруженных моделей.

use gtk4::prelude::*;
use gtk4::{Box, Entry, Label, ListBox, Orientation, Button};

/// Виджеты страницы каталога.
pub struct CatalogWidgets {
    pub filter: Entry,
    pub list: ListBox,
    pub status: Label,
    pub refresh_btn: Button,
}

/// Построить страницу каталога.
pub fn build() -> (Box, CatalogWidgets) {
    let root = Box::new(Orientation::Vertical, 8);
    root.set_margin_top(8);
    root.set_margin_bottom(8);
    root.set_margin_start(8);
    root.set_margin_end(8);

    let row = Box::new(Orientation::Horizontal, 8);
    let filter = Entry::new();
    filter.set_placeholder_text(Some("Фильтр по имени…"));
    filter.set_hexpand(true);
    row.append(&filter);
    let refresh_btn = Button::new();
    refresh_btn.set_label("Обновить");
    refresh_btn.add_css_class("suggested-action");
    row.append(&refresh_btn);
    root.append(&row);

    let status = Label::new(Some(""));
    status.set_halign(gtk4::Align::Start);
    status.set_wrap(true);
    root.append(&status);

    let scrolled = gtk4::ScrolledWindow::new();
    scrolled.set_hexpand(true);
    scrolled.set_vexpand(true);
    let list = ListBox::new();
    list.set_selection_mode(gtk4::SelectionMode::None);
    list.add_css_class("hf-gui-catalog-list");
    scrolled.set_child(Some(&list));
    root.append(&scrolled);

    (root, CatalogWidgets { filter, list, status, refresh_btn })
}

/// Отрисовать записи кэша. callback(id) — удаление.
pub fn render_entries<F, O>(widgets: &CatalogWidgets, status: &str, entries: &[crate::cli::models::CacheEntry], on_delete: F, on_open: O)
where
    F: Fn(&str) + Clone + 'static,
    O: Fn(&str) + Clone + 'static,
{
    clear_list(widgets);
    widgets.status.set_text(status);
    for e in entries {
        let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 12);
        row.add_css_class("hf-gui-row");
        row.set_margin_top(4);
        row.set_margin_bottom(4);
        row.set_margin_start(8);
        row.set_margin_end(8);

        let texts = gtk4::Box::new(gtk4::Orientation::Vertical, 2);
        texts.set_hexpand(true);
        let title = Label::new(Some(&e.id));
        title.set_halign(gtk4::Align::Start);
        title.add_css_class("hf-gui-row-title");
        title.set_wrap(true);
        texts.append(&title);

        let mut meta = String::new();
        if let Some(size) = e.size_bytes {
            meta.push_str(&format!("{}", format_size(size)));
        }
        if !e.refs.is_empty() {
            if !meta.is_empty() { meta.push_str(" • "); }
            meta.push_str(&e.refs.join(","));
        }
        if let Some(t) = &e.last_modified {
            if !meta.is_empty() { meta.push_str(" • "); }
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
        // Двойной щелчок по названию — окно с README модели.
        let on_open_row = on_open.clone();
        let open_id = e.id.clone();
        super::on_double_click(&texts, move || on_open_row(&open_id));

        let del = Button::new();
        del.set_label("Удалить");
        del.add_css_class("destructive-action");
        del.set_valign(gtk4::Align::Center);
        let on_delete_btn = on_delete.clone();
        let entry_id = e.id.clone();
        del.connect_clicked(move |_| on_delete_btn(&entry_id));
        row.append(&del);

        widgets.list.append(&row);
    }
}

pub fn clear_list(widgets: &CatalogWidgets) {
    while let Some(child) = widgets.list.first_child() {
        widgets.list.remove(&child);
    }
}

/// Человекочитаемый размер.
pub fn format_size(bytes: u64) -> String {
    if bytes >= 1_000_000_000_000 {
        format!("{:.1} TB", bytes as f64 / 1_000_000_000_000.0)
    } else if bytes >= 1_000_000_000 {
        format!("{:.1} GB", bytes as f64 / 1_000_000_000.0)
    } else if bytes >= 1_000_000 {
        format!("{:.1} MB", bytes as f64 / 1_000_000.0)
    } else if bytes >= 1_000 {
        format!("{:.1} KB", bytes as f64 / 1_000.0)
    } else {
        format!("{} B", bytes)
    }
}

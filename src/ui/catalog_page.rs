//! Catalog page: folder navigation and locally stored models.

use gtk4::prelude::*;
use gtk4::{Box, Button, Entry, Label, ListBox, Orientation};

use crate::storage::LocalModel;

/// Subdirectory row shown in the catalog list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogFolder {
    pub name: String,
    pub path: String,
    pub model_count: usize,
    pub folder_count: usize,
}

/// Widgets of the catalog page.
pub struct CatalogWidgets {
    pub filter: Entry,
    pub back_btn: Button,
    pub breadcrumb: Label,
    pub list: ListBox,
    pub status: Label,
    pub refresh_btn: Button,
}

/// Build the catalog page.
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

    let nav_row = Box::new(Orientation::Horizontal, 8);
    let back_btn = Button::new();
    back_btn.set_label("Назад");
    back_btn.set_sensitive(false);
    nav_row.append(&back_btn);
    let breadcrumb = Label::new(Some("Каталог"));
    breadcrumb.set_halign(gtk4::Align::Start);
    breadcrumb.set_hexpand(true);
    breadcrumb.add_css_class("hf-gui-row-meta");
    breadcrumb.set_wrap(true);
    nav_row.append(&breadcrumb);
    root.append(&nav_row);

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

    (
        root,
        CatalogWidgets {
            filter,
            back_btn,
            breadcrumb,
            list,
            status,
            refresh_btn,
        },
    )
}

/// Render folders first, then models at the current folder.
/// `on_folder(path)` opens a subdirectory; `on_details(id)` opens repo details;
/// `on_delete(id)` asks to delete; `on_open(id)` opens README;
/// `on_open_folder(path)` opens the model directory in the file manager;
/// `on_verify(id)` runs `hf cache verify` against the local directory;
/// `on_files(id)` shows the local files/sizes/dates of the model.
pub fn render_view<F, P, D, O, OF, V, FL>(
    widgets: &CatalogWidgets,
    status: &str,
    folders: &[CatalogFolder],
    models: &[LocalModel],
    on_folder: F,
    on_details: P,
    on_delete: D,
    on_open: O,
    on_open_folder: OF,
    on_verify: V,
    on_files: FL,
) where
    F: Fn(&str) + Clone + 'static,
    P: Fn(&str) + Clone + 'static,
    D: Fn(&str) + Clone + 'static,
    O: Fn(&str) + Clone + 'static,
    OF: Fn(&str) + Clone + 'static,
    V: Fn(&str) + Clone + 'static,
    FL: Fn(&str) + Clone + 'static,
{
    clear_list(widgets);
    widgets.status.set_text(status);

    for folder in folders {
        let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 12);
        row.add_css_class("hf-gui-row");
        row.set_margin_top(4);
        row.set_margin_bottom(4);
        row.set_margin_start(8);
        row.set_margin_end(8);

        let texts = gtk4::Box::new(gtk4::Orientation::Vertical, 2);
        texts.set_hexpand(true);
        let title = Label::new(Some(&format!("📁 {}", folder.name)));
        title.set_halign(gtk4::Align::Start);
        title.add_css_class("hf-gui-row-title");
        title.set_wrap(true);
        texts.append(&title);

        let mut meta = "папка".to_string();
        meta.push_str(&format!(
            " • моделей: {} • вложенных папок: {}",
            folder.model_count, folder.folder_count
        ));
        let meta_label = Label::new(Some(&meta));
        meta_label.set_halign(gtk4::Align::Start);
        meta_label.add_css_class("hf-gui-row-meta");
        meta_label.set_wrap(true);
        texts.append(&meta_label);
        row.append(&texts);

        // Single click on the row opens the folder.
        {
            let cb = on_folder.clone();
            let path = folder.path.clone();
            let gesture = gtk4::GestureClick::new();
            gesture.set_button(1);
            gesture.connect_pressed(move |_, n_press, _, _| {
                if n_press >= 1 {
                    cb(&path);
                }
            });
            texts.add_controller(gesture);
        }

        let open_btn = Button::new();
        open_btn.set_label("Открыть");
        open_btn.set_valign(gtk4::Align::Center);
        let cb = on_folder.clone();
        let path = folder.path.clone();
        open_btn.connect_clicked(move |_| cb(&path));
        row.append(&open_btn);

        widgets.list.append(&row);
    }

    for e in models {
        let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 12);
        row.add_css_class("hf-gui-row");
        row.set_margin_top(4);
        row.set_margin_bottom(4);
        row.set_margin_start(8);
        row.set_margin_end(8);

        let texts = gtk4::Box::new(gtk4::Orientation::Vertical, 2);
        texts.set_hexpand(true);
        let title = Label::new(Some(&e.repo_id));
        title.set_halign(gtk4::Align::Start);
        title.add_css_class("hf-gui-row-title");
        title.set_wrap(true);
        texts.append(&title);

        let mut meta = String::new();
        if let Some(size) = e.size_bytes {
            meta.push_str(&format_size(size));
        }
        let location = if e.legacy {
            "legacy".to_string()
        } else if e.subdir.is_empty() {
            "корень".to_string()
        } else {
            e.subdir.clone()
        };
        if !meta.is_empty() {
            meta.push_str(" • ");
        }
        meta.push_str(&format!("папка: {location}"));
        if e.incomplete {
            meta.push_str(" • недокачано");
        }
        if let Some(t) = &e.last_modified {
            meta.push_str(" • ");
            meta.push_str(t);
        }
        let meta_label = Label::new(Some(&meta));
        meta_label.set_halign(gtk4::Align::Start);
        meta_label.add_css_class("hf-gui-row-meta");
        meta_label.set_wrap(true);
        meta_label.set_tooltip_text(Some(&e.path.display().to_string()));
        texts.append(&meta_label);
        row.append(&texts);

        // Double click opens the model README.
        let on_open_row = on_open.clone();
        let open_id = e.repo_id.clone();
        super::on_double_click(&texts, move || on_open_row(&open_id));

        let files_btn = Button::new();
        files_btn.set_label("Файлы");
        files_btn.set_valign(gtk4::Align::Center);
        let on_files_btn = on_files.clone();
        let files_id = e.repo_id.clone();
        files_btn.connect_clicked(move |_| on_files_btn(&files_id));
        row.append(&files_btn);

        let folder_btn = Button::new();
        folder_btn.set_label("Папка");
        folder_btn.set_valign(gtk4::Align::Center);
        let on_folder_btn = on_open_folder.clone();
        let folder_path = e.path.display().to_string();
        folder_btn.connect_clicked(move |_| on_folder_btn(&folder_path));
        row.append(&folder_btn);

        let verify_btn = Button::new();
        verify_btn.set_label("Проверить");
        verify_btn.set_valign(gtk4::Align::Center);
        let on_verify_btn = on_verify.clone();
        let verify_id = e.repo_id.clone();
        verify_btn.connect_clicked(move |_| on_verify_btn(&verify_id));
        row.append(&verify_btn);

        let details = Button::new();
        details.set_label("Открыть");
        details.set_valign(gtk4::Align::Center);
        let on_details_btn = on_details.clone();
        let details_id = e.repo_id.clone();
        details.connect_clicked(move |_| on_details_btn(&details_id));
        row.append(&details);

        let del = Button::new();
        del.set_label("Удалить");
        del.add_css_class("destructive-action");
        del.set_valign(gtk4::Align::Center);
        let on_delete_btn = on_delete.clone();
        let entry_id = e.repo_id.clone();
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

/// Human-readable byte size.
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

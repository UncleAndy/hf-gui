//! Modal dialog for choosing a local download subdirectory.

use gtk4::prelude::*;
use gtk4::{Box, Button, ComboBoxText, Entry, Label, Orientation, Window};
use libadwaita as adw;
use std::path::Path;

use crate::storage;

/// Show the "choose download folder" dialog.
/// `on_confirm` receives the normalized relative subdirectory ("" = root).
pub fn show<F>(
    parent: &adw::ApplicationWindow,
    repo_id: &str,
    root: &Path,
    initial_subdir: &str,
    on_confirm: F,
) where
    F: Fn(String) + 'static,
{
    let existing = storage::list_subdirs(root);

    let window = Window::builder()
        .title("Куда скачать модель")
        .transient_for(parent)
        .modal(true)
        .default_width(560)
        .default_height(360)
        .resizable(true)
        .build();

    let content = Box::new(Orientation::Vertical, 10);
    content.set_margin_top(16);
    content.set_margin_bottom(16);
    content.set_margin_start(16);
    content.set_margin_end(16);

    let title = Label::new(Some(&format!("Модель: {repo_id}")));
    title.set_halign(gtk4::Align::Start);
    title.add_css_class("heading");
    title.set_wrap(true);
    content.append(&title);

    let root_label = Label::new(Some(&format!("Каталог хранения: {}", root.display())));
    root_label.set_halign(gtk4::Align::Start);
    root_label.add_css_class("hf-gui-row-meta");
    root_label.set_wrap(true);
    content.append(&root_label);

    let combo_label = Label::new(Some("Существующий подкаталог:"));
    combo_label.set_halign(gtk4::Align::Start);
    content.append(&combo_label);

    let combo = ComboBoxText::new();
    combo.set_hexpand(true);
    combo.append(Some("__root__"), "Корень (без подкаталога)");
    for dir in &existing {
        combo.append(Some(dir.as_str()), dir.as_str());
    }
    content.append(&combo);

    let entry_label = Label::new(Some(
        "Подкаталог (можно несколько уровней, например LLM/Qwen):",
    ));
    entry_label.set_halign(gtk4::Align::Start);
    content.append(&entry_label);

    let entry = Entry::new();
    entry.set_placeholder_text(Some("LLM/Qwen"));
    entry.set_hexpand(true);
    entry.set_text(initial_subdir.trim());
    content.append(&entry);

    let new_btn_row = Box::new(Orientation::Horizontal, 8);
    let new_btn = Button::new();
    new_btn.set_label("Новая папка…");
    new_btn_row.append(&new_btn);
    content.append(&new_btn_row);

    let preview = Label::new(Some(""));
    preview.set_halign(gtk4::Align::Start);
    preview.add_css_class("hf-gui-row-meta");
    preview.set_wrap(true);
    content.append(&preview);

    let error = Label::new(Some(""));
    error.set_halign(gtk4::Align::Start);
    error.add_css_class("hf-gui-row-meta");
    error.set_wrap(true);
    content.append(&error);

    let buttons = Box::new(Orientation::Horizontal, 8);
    buttons.set_halign(gtk4::Align::End);
    buttons.set_margin_top(4);
    let cancel = Button::new();
    cancel.set_label("Отмена");
    let download = Button::new();
    download.set_label("Скачать сюда");
    download.add_css_class("suggested-action");
    buttons.append(&cancel);
    buttons.append(&download);
    content.append(&buttons);

    // Set initial dropdown selection without overwriting an initial non-empty
    // subdirectory that does not exist yet.
    if initial_subdir.trim().is_empty() {
        combo.set_active_id(Some("__root__"));
    } else if existing.iter().any(|d| d == initial_subdir.trim()) {
        combo.set_active_id(Some(initial_subdir.trim()));
    }

    {
        let entry_c = entry.clone();
        combo.connect_changed(move |c| {
            if let Some(id) = c.active_id() {
                let text = if id == "__root__" {
                    String::new()
                } else {
                    id.to_string()
                };
                entry_c.set_text(&text);
            }
        });
    }

    {
        let entry_c = entry.clone();
        new_btn.connect_clicked(move |_| {
            let cur = entry_c.text().trim().trim_end_matches('/').to_string();
            if cur.is_empty() {
                entry_c.set_text("");
            } else {
                entry_c.set_text(&format!("{cur}/"));
            }
            entry_c.grab_focus();
            entry_c.set_position(-1);
        });
    }

    let root_buf = root.to_path_buf();
    let repo_buf = repo_id.to_string();
    {
        let entry_c = entry.clone();
        let preview_c = preview.clone();
        let error_c = error.clone();
        let root_c = root_buf.clone();
        let repo_c = repo_buf.clone();
        entry.connect_changed(move |_| {
            refresh_preview(&entry_c, &preview_c, &error_c, &root_c, &repo_c);
        });
    }
    refresh_preview(&entry, &preview, &error, &root_buf, &repo_buf);

    {
        let win = window.clone();
        cancel.connect_clicked(move |_| {
            win.close();
        });
    }

    {
        let win = window.clone();
        let entry_c = entry.clone();
        let error_c = error.clone();
        let root_c = root_buf.clone();
        let repo_c = repo_buf.clone();
        download.connect_clicked(move |_| {
            let raw = entry_c.text();
            let subdir = match storage::normalize_subdir(&raw) {
                Ok(s) => s,
                Err(e) => {
                    error_c.set_text(&e);
                    return;
                }
            };
            let target = match storage::model_path(&root_c, &repo_c, &subdir) {
                Ok(p) => p,
                Err(e) => {
                    error_c.set_text(&e);
                    return;
                }
            };
            if let Err(e) = storage::check_target_collision(&target, &repo_c) {
                error_c.set_text(&e);
                return;
            }
            let chosen = subdir.clone();
            win.close();
            on_confirm(chosen);
        });
    }

    window.set_child(Some(&content));
    window.present();
    entry.grab_focus();
}

fn refresh_preview(
    entry: &Entry,
    preview: &Label,
    error: &Label,
    root: &Path,
    repo_id: &str,
) {
    let raw = entry.text();
    match storage::normalize_subdir(&raw)
        .and_then(|sub| storage::model_path(root, repo_id, &sub).map(|p| (sub, p)))
    {
        Ok((_, path)) => {
            preview.set_text(&format!("Будет загружено в: {}", path.display()));
            error.set_text("");
        }
        Err(e) => {
            preview.set_text("");
            error.set_text(&format!("Ошибка пути: {e}"));
        }
    }
}

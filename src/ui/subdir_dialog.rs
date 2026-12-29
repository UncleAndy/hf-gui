//! Modal dialog for choosing a local download subdirectory.

use gtk4::prelude::*;
use crate::ui::select::Select;
use gtk4::{Box, Button, CheckButton, Entry, Label, Orientation, Window};
use libadwaita as adw;
use std::path::Path;

use crate::cli::hf::DownloadOptions;
use crate::storage;

/// Show the "choose download folder" dialog with advanced download options.
/// `on_confirm` receives the normalized relative subdirectory ("" = root) and
/// the edited options (repo_type/force/dry-run/max-workers/revision/includes).
pub fn show<F>(
    parent: &adw::ApplicationWindow,
    repo_id: &str,
    root: &Path,
    initial_subdir: &str,
    initial_options: &DownloadOptions,
    on_confirm: F,
) where
    F: Fn(String, DownloadOptions) + 'static,
{
    let existing = storage::list_subdirs(root);

    let window = Window::builder()
        .title("Choose download folder")
        .transient_for(parent)
        .modal(true)
        .default_width(600)
        .default_height(480)
        .resizable(true)
        .build();

    let content = Box::new(Orientation::Vertical, 10);
    content.set_margin_top(16);
    content.set_margin_bottom(16);
    content.set_margin_start(16);
    content.set_margin_end(16);

    let title = Label::new(Some(&format!("Model: {repo_id}")));
    title.set_halign(gtk4::Align::Start);
    title.add_css_class("heading");
    title.set_wrap(true);
    content.append(&title);

    let root_label = Label::new(Some(&format!("Storage directory: {}", root.display())));
    root_label.set_halign(gtk4::Align::Start);
    root_label.add_css_class("hf-gui-row-meta");
    root_label.set_wrap(true);
    content.append(&root_label);

    let combo_label = Label::new(Some("Existing subdirectory:"));
    combo_label.set_halign(gtk4::Align::Start);
    content.append(&combo_label);

    let combo = Select::new();
    combo.widget().set_hexpand(true);
    combo.append(Some("__root__"), "Root (no subdirectory)");
    for dir in &existing {
        combo.append(Some(dir.as_str()), dir.as_str());
    }
    content.append(combo.widget());

    let entry_label = Label::new(Some(
        "Subdirectory (multiple levels allowed, e.g. LLM/Qwen):",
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
    new_btn.set_label("New folder…");
    new_btn_row.append(&new_btn);
    content.append(&new_btn_row);

    let preview = Label::new(Some(""));
    preview.set_halign(gtk4::Align::Start);
    preview.add_css_class("hf-gui-row-meta");
    preview.set_wrap(true);
    content.append(&preview);

    let opt_label = Label::new(Some("Download options (optional):"));
    opt_label.set_halign(gtk4::Align::Start);
    opt_label.add_css_class("heading");
    content.append(&opt_label);

    let opt_row1 = Box::new(Orientation::Horizontal, 8);
    let revision = Entry::new();
    revision.set_placeholder_text(Some("revision (branch/tag/commit)"));
    revision.set_hexpand(true);
    revision.set_text(initial_options.revision.as_deref().unwrap_or(""));
    opt_row1.append(&revision);
    let include = Entry::new();
    include.set_placeholder_text(Some("include: *.json, README.md"));
    include.set_hexpand(true);
    include.set_text(&initial_options.include.join(", "));
    opt_row1.append(&include);
    let exclude = Entry::new();
    exclude.set_placeholder_text(Some("exclude: *.bin"));
    exclude.set_hexpand(true);
    exclude.set_text(&initial_options.exclude.join(", "));
    opt_row1.append(&exclude);
    content.append(&opt_row1);

    let opt_row2 = Box::new(Orientation::Horizontal, 8);
    let max_workers = Entry::new();
    max_workers.set_placeholder_text(Some("max-workers"));
    max_workers.set_width_chars(10);
    max_workers.set_text(
        &initial_options
            .max_workers
            .map(|n| n.to_string())
            .unwrap_or_default(),
    );
    opt_row2.append(&max_workers);
    let force = CheckButton::with_label("force-download");
    force.set_active(initial_options.force_download);
    opt_row2.append(&force);
    let dry_run = CheckButton::with_label("dry-run (preview only)");
    dry_run.set_active(initial_options.dry_run);
    opt_row2.append(&dry_run);
    content.append(&opt_row2);

    let error = Label::new(Some(""));
    error.set_halign(gtk4::Align::Start);
    error.add_css_class("hf-gui-row-meta");
    error.set_wrap(true);
    content.append(&error);

    let buttons = Box::new(Orientation::Horizontal, 8);
    buttons.set_halign(gtk4::Align::End);
    buttons.set_margin_top(4);
    let cancel = Button::new();
    cancel.set_label("Cancel");
    let download = Button::new();
    download.set_label("Download here");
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

    let base_options = initial_options.clone();
    {
        let win = window.clone();
        let entry_c = entry.clone();
        let error_c = error.clone();
        let root_c = root_buf.clone();
        let repo_c = repo_buf.clone();
        let base_options = base_options.clone();
        let revision_c = revision.clone();
        let include_c = include.clone();
        let exclude_c = exclude.clone();
        let max_workers_c = max_workers.clone();
        let force_c = force.clone();
        let dry_run_c = dry_run.clone();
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
            let parsed_workers = {
                let raw = max_workers_c.text();
                let raw = raw.trim();
                if raw.is_empty() {
                    None
                } else {
                    match raw.parse::<u32>() {
                        Ok(v) if v > 0 => Some(v),
                        _ => {
                            error_c.set_text("max-workers must be a positive number");
                            return;
                        }
                    }
                }
            };
            let mut opts = base_options.clone();
            opts.revision = {
                let r = revision_c.text();
                let r = r.trim();
                if r.is_empty() { None } else { Some(r.to_string()) }
            };
            opts.include = include_c
                .text()
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            opts.exclude = exclude_c
                .text()
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            opts.max_workers = parsed_workers;
            opts.force_download = force_c.is_active();
            opts.dry_run = dry_run_c.is_active();
            let chosen = subdir.clone();
            win.close();
            on_confirm(chosen, opts);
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
            preview.set_text(&format!("Will be downloaded to: {}", path.display()));
            error.set_text("");
        }
        Err(e) => {
            preview.set_text("");
            error.set_text(&format!("Path error: {e}"));
        }
    }
}

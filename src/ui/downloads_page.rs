//! Страница менеджера загрузок: очередь, прогресс, отмена.

use gtk4::prelude::*;
use gtk4::{Box, Label, ListBox, Orientation, Button};
use crate::downloads::{TaskStatus, DownloadTask};

/// Виджеты страницы загрузок.
pub struct DownloadsWidgets {
    pub list: ListBox,
    pub status: Label,
    pub clear_btn: Button,
}

/// Построить страницу загрузок.
pub fn build() -> (Box, DownloadsWidgets) {
    let root = Box::new(Orientation::Vertical, 8);
    root.set_margin_top(8);
    root.set_margin_bottom(8);
    root.set_margin_start(8);
    root.set_margin_end(8);

    let row = Box::new(Orientation::Horizontal, 8);
    let status = Label::new(Some(""));
    status.set_halign(gtk4::Align::Start);
    status.set_hexpand(true);
    row.append(&status);
    let clear_btn = Button::new();
    clear_btn.set_label("Очистить завершённые");
    row.append(&clear_btn);
    root.append(&row);

    let scrolled = gtk4::ScrolledWindow::new();
    scrolled.set_hexpand(true);
    scrolled.set_vexpand(true);
    let list = ListBox::new();
    list.set_selection_mode(gtk4::SelectionMode::None);
    list.add_css_class("hf-gui-downloads-list");
    scrolled.set_child(Some(&list));
    root.append(&scrolled);

    (root, DownloadsWidgets { list, status, clear_btn })
}

/// Отрисовать все задачи. callback(task_id) — отмена.
pub fn render_tasks<F>(widgets: &DownloadsWidgets, status: &str, tasks: &[DownloadTask], on_cancel: F)
where
    F: Fn(&str) + Clone + 'static,
{
    clear_list(widgets);
    widgets.status.set_text(status);
    for t in tasks {
        let row = gtk4::Box::new(gtk4::Orientation::Vertical, 4);
        row.add_css_class("hf-gui-row");
        row.set_margin_start(8);
        row.set_margin_end(8);
        row.set_margin_top(4);
        row.set_margin_bottom(4);

        let texts = gtk4::Box::new(Orientation::Horizontal, 12);
        let title = Label::new(Some(&t.repo_id));
        title.set_halign(gtk4::Align::Start);
        title.add_css_class("hf-gui-row-title");
        title.set_hexpand(true);
        texts.append(&title);

        match &t.status {
            TaskStatus::Queued => {
                let s = Label::new(Some("в очереди"));
                s.add_css_class("hf-gui-tag-queued");
                texts.append(&s);
            }
            TaskStatus::Running => {
                let pct = t.progress_pct.map(|p| format!("{:.0}%", p)).unwrap_or_else(|| "…".to_string());
                let s = Label::new(Some(&format!("⬇ {}", pct)));
                s.add_css_class("hf-gui-tag-running");
                texts.append(&s);
            }
            TaskStatus::Completed => {
                let s = Label::new(Some("✓ завершено"));
                s.add_css_class("hf-gui-tag-done");
                texts.append(&s);
            }
            TaskStatus::Failed(e) => {
                let s = Label::new(Some(&format!("✗ {}", e)));
                s.add_css_class("hf-gui-tag-failed");
                texts.append(&s);
            }
            TaskStatus::Cancelled => {
                let s = Label::new(Some("⊘ отменено"));
                s.add_css_class("hf-gui-tag-cancelled");
                texts.append(&s);
            }
        }
        row.append(&texts);

        if let Some(line) = &t.progress_line {
            let line_label = Label::new(Some(line));
            line_label.set_halign(gtk4::Align::Start);
            line_label.add_css_class("hf-gui-row-meta");
            line_label.set_wrap(true);
            row.append(&line_label);
        }
        if let Some(err) = &t.error {
            let err_label = Label::new(Some(err));
            err_label.set_halign(gtk4::Align::Start);
            err_label.add_css_class("hf-gui-row-meta");
            err_label.set_wrap(true);
            row.append(&err_label);
        }

        let cancel_btn = Button::new();
        cancel_btn.set_label("Отменить");
        cancel_btn.add_css_class("destructive-action");
        cancel_btn.set_hexpand(false);
        let on_cancel_btn = on_cancel.clone();
        let id = t.id.clone();
        cancel_btn.connect_clicked(move |_| on_cancel_btn(&id));
        if matches!(t.status, TaskStatus::Completed | TaskStatus::Failed(_) | TaskStatus::Cancelled) {
            cancel_btn.set_sensitive(false);
        } else {
            cancel_btn.set_sensitive(true);
        }
        row.append(&cancel_btn);

        widgets.list.append(&row);
    }
}

pub fn clear_list(widgets: &DownloadsWidgets) {
    while let Some(child) = widgets.list.first_child() {
        widgets.list.remove(&child);
    }
}

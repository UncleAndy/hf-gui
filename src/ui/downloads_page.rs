//! Страница менеджера загрузок: очередь, прогресс, отмена.

use gtk4::prelude::*;
use gtk4::{Box, Label, ListBox, Orientation, Button, ProgressBar};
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

/// Отрисовать все задачи. on_cancel(task_id) — отмена, on_resume(task_id) —
/// продолжить задачу-«паузу» (недокачанную модель).
pub fn render_tasks<F, R>(
    widgets: &DownloadsWidgets,
    status: &str,
    tasks: &[DownloadTask],
    on_cancel: F,
    on_resume: R,
) where
    F: Fn(&str) + Clone + 'static,
    R: Fn(&str) + Clone + 'static,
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
            TaskStatus::Paused => {
                let pct = t.progress_pct.map(|p| format!("{:.0}%", p)).unwrap_or_else(|| "…".to_string());
                let s = Label::new(Some(&format!("⏸ пауза {}", pct)));
                s.add_css_class("hf-gui-tag-paused");
                texts.append(&s);
            }
            TaskStatus::Cancelled => {
                let s = Label::new(Some("⊘ отменено"));
                s.add_css_class("hf-gui-tag-cancelled");
                texts.append(&s);
            }
        }
        row.append(&texts);

        // Полоска прогресса для активных и приостановленных загрузок.
        if matches!(t.status, TaskStatus::Running | TaskStatus::Paused) {
            let bar = ProgressBar::new();
            bar.set_hexpand(true);
            bar.set_show_text(true);
            match t.progress_pct {
                Some(p) => {
                    bar.set_fraction((p / 100.0).clamp(0.0, 1.0));
                    bar.set_text(Some(&format!("{:.0}%", p)));
                }
                None => {
                    bar.pulse();
                    bar.set_text(Some("…"));
                }
            }
            row.append(&bar);
        }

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

        let btn = Button::new();
        btn.set_hexpand(false);
        let id = t.id.clone();
        if matches!(t.status, TaskStatus::Paused) {
            btn.set_label("Продолжить");
            btn.add_css_class("suggested-action");
            let on_resume_btn = on_resume.clone();
            btn.connect_clicked(move |_| on_resume_btn(&id));
        } else {
            btn.set_label("Отменить");
            btn.add_css_class("destructive-action");
            let on_cancel_btn = on_cancel.clone();
            btn.connect_clicked(move |_| on_cancel_btn(&id));
            if matches!(t.status, TaskStatus::Completed | TaskStatus::Failed(_) | TaskStatus::Cancelled) {
                btn.set_sensitive(false);
            }
        }
        row.append(&btn);

        widgets.list.append(&row);
    }
}

pub fn clear_list(widgets: &DownloadsWidgets) {
    while let Some(child) = widgets.list.first_child() {
        widgets.list.remove(&child);
    }
}

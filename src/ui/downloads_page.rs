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

/// Отрисовать все задачи. on_toggle(task_id) — кнопка «Запустить»/«Пауза»,
/// on_delete(task_id) — кнопка «Удалить» (подтверждение — в приложении).
pub fn render_tasks<T, D, O>(
    widgets: &DownloadsWidgets,
    status: &str,
    tasks: &[DownloadTask],
    on_toggle: T,
    on_delete: D,
    on_open: O,
) where
    T: Fn(&str) + Clone + 'static,
    D: Fn(&str) + Clone + 'static,
    O: Fn(&str) + Clone + 'static,
{
    clear_list(widgets);
    widgets.status.set_text(status);
    for t in tasks {
        let outer = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        outer.add_css_class("hf-gui-row");
        outer.set_margin_start(8);
        outer.set_margin_end(8);
        outer.set_margin_top(4);
        outer.set_margin_bottom(4);

        // Основное содержимое строки (слева).
        let content = gtk4::Box::new(gtk4::Orientation::Vertical, 4);
        content.set_hexpand(true);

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
        content.append(&texts);

        if !t.target_dir.as_os_str().is_empty() {
            let path_label = Label::new(Some(&format!("Папка: {}", t.target_dir.display())));
            path_label.set_halign(gtk4::Align::Start);
            path_label.add_css_class("hf-gui-row-meta");
            path_label.set_wrap(true);
            content.append(&path_label);
        }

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
            content.append(&bar);
        }

        if let Some(line) = &t.progress_line {
            let line_label = Label::new(Some(line));
            line_label.set_halign(gtk4::Align::Start);
            line_label.add_css_class("hf-gui-row-meta");
            line_label.set_wrap(true);
            content.append(&line_label);
        }
        if let Some(err) = &t.error {
            let err_label = Label::new(Some(err));
            err_label.set_halign(gtk4::Align::Start);
            err_label.add_css_class("hf-gui-row-meta");
            err_label.set_wrap(true);
            content.append(&err_label);
        }
        // Двойной щелчок по содержимому строки — окно с README модели.
        {
            let on_open_row = on_open.clone();
            let open_id = t.repo_id.clone();
            super::on_double_click(&content, move || on_open_row(&open_id));
        }
        outer.append(&content);

        // Кнопки справа: «Пауза» для активной, «Запустить» для остановленной; «Удалить».
        let buttons = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
        buttons.set_valign(gtk4::Align::Center);

        let active = matches!(t.status, TaskStatus::Running | TaskStatus::Queued);
        let toggle = Button::new();
        toggle.set_label(if active { "Пауза" } else { "Запустить" });
        toggle.add_css_class(if active { "destructive-action" } else { "suggested-action" });
        let on_toggle_btn = on_toggle.clone();
        let id = t.id.clone();
        toggle.connect_clicked(move |_| on_toggle_btn(&id));
        buttons.append(&toggle);

        let delete = Button::new();
        delete.set_label("Удалить");
        delete.add_css_class("destructive-action");
        let on_delete_btn = on_delete.clone();
        let id2 = t.id.clone();
        delete.connect_clicked(move |_| on_delete_btn(&id2));
        buttons.append(&delete);

        outer.append(&buttons);
        widgets.list.append(&outer);
    }
}

pub fn clear_list(widgets: &DownloadsWidgets) {
    while let Some(child) = widgets.list.first_child() {
        widgets.list.remove(&child);
    }
}

//! Страница менеджера загрузок: очередь, прогресс, отмена.

use std::cell::Cell;

use gtk4::prelude::*;
use gtk4::{Box, Button, Label, ListBox, Orientation, ProgressBar};
use crate::downloads::{TaskStatus, DownloadTask};

/// Виджеты страницы загрузок.
pub struct DownloadsWidgets {
    pub list: ListBox,
    pub status: Label,
    pub clear_btn: Button,
}

/// Построить страницу загрузок.
pub fn build() -> (Box, DownloadsWidgets) {
    install_css();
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
    clear_btn.set_label("Clear completed");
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
        let outer = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
        outer.add_css_class("hf-gui-download-card");
        outer.set_hexpand(true);

        // Основное содержимое строки (слева).
        let content = gtk4::Box::new(gtk4::Orientation::Vertical, 4);
        content.set_hexpand(true);

        let texts = gtk4::Box::new(Orientation::Horizontal, 12);
        let title = Label::new(Some(&t.repo_id));
        title.set_halign(gtk4::Align::Start);
        title.add_css_class("hf-gui-row-title");
        title.set_hexpand(true);
        title.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        title.set_tooltip_text(Some(&t.repo_id));
        texts.append(&title);

        match &t.status {
            TaskStatus::Queued => {
                let s = Label::new(Some("queued"));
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
                let s = Label::new(Some("✓ completed"));
                s.add_css_class("hf-gui-tag-done");
                texts.append(&s);
            }
            TaskStatus::Failed(_) => {
                let s = Label::new(Some("✗ failed"));
                s.add_css_class("hf-gui-tag-failed");
                texts.append(&s);
            }
            TaskStatus::Paused => {
                let pct = t.progress_pct.map(|p| format!("{:.0}%", p)).unwrap_or_else(|| "…".to_string());
                let s = Label::new(Some(&format!("⏸ paused {}", pct)));
                s.add_css_class("hf-gui-tag-paused");
                texts.append(&s);
            }
            TaskStatus::Cancelled => {
                let s = Label::new(Some("⊘ cancelled"));
                s.add_css_class("hf-gui-tag-cancelled");
                texts.append(&s);
            }
        }
        content.append(&texts);

        if !t.target_dir.as_os_str().is_empty() {
            let path_label = Label::new(Some(&format!("Folder: {}", t.target_dir.display())));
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
            err_label.add_css_class("hf-gui-error-text");
            err_label.set_wrap(true);
            err_label.set_selectable(true);
            content.append(&err_label);
        }
        // Двойной щелчок по содержимому строки — окно с README модели.
        {
            let on_open_row = on_open.clone();
            let open_id = t.repo_id.clone();
            super::on_double_click(&content, move || on_open_row(&open_id));
        }
        outer.append(&content);

        // Actions on the right; always visible regardless of error text length.
        let buttons = gtk4::Box::new(gtk4::Orientation::Vertical, 6);
        buttons.set_valign(gtk4::Align::Start);

        let (toggle_label, toggle_class, toggle_tip, destructive) = match &t.status {
            TaskStatus::Running | TaskStatus::Queued => (
                "Pause",
                "destructive-action",
                "Pause download",
                true,
            ),
            TaskStatus::Paused => (
                "Continue",
                "suggested-action",
                "Resume paused download",
                false,
            ),
            TaskStatus::Failed(_) => (
                "Continue",
                "suggested-action",
                "Retry failed download",
                false,
            ),
            TaskStatus::Cancelled => (
                "Continue",
                "suggested-action",
                "Retry cancelled download",
                false,
            ),
            TaskStatus::Completed => (
                "Download again",
                "suggested-action",
                "Download the model again",
                false,
            ),
        };
        let toggle = Button::new();
        toggle.set_label(toggle_label);
        toggle.add_css_class(toggle_class);
        toggle.set_tooltip_text(Some(toggle_tip));
        let _ = destructive;
        let on_toggle_btn = on_toggle.clone();
        let id = t.id.clone();
        toggle.connect_clicked(move |_| on_toggle_btn(&id));
        buttons.append(&toggle);

        let delete = Button::new();
        delete.set_label("Delete");
        delete.add_css_class("destructive-action");
        delete.set_tooltip_text(Some("Delete model and remove from the list"));
        let on_delete_btn = on_delete.clone();
        let id2 = t.id.clone();
        delete.connect_clicked(move |_| on_delete_btn(&id2));
        buttons.append(&delete);

        outer.append(&buttons);

        let list_row = gtk4::ListBoxRow::new();
        list_row.set_activatable(false);
        list_row.set_selectable(false);
        list_row.add_css_class("hf-gui-download-row");
        list_row.set_child(Some(&outer));
        widgets.list.append(&list_row);
    }
}

fn install_css() {
    thread_local! {
        static INSTALLED: Cell<bool> = const { Cell::new(false) };
    }
    INSTALLED.with(|installed| {
        if installed.get() {
            return;
        }
        let Some(display) = gtk4::gdk::Display::default() else {
            return;
        };
        let provider = gtk4::CssProvider::new();
        provider.load_from_data(DOWNLOADS_CSS);
        gtk4::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
        installed.set(true);
    });
}

const DOWNLOADS_CSS: &str = r#"
.hf-gui-downloads-list {
  padding: 4px 6px 8px 6px;
}
.hf-gui-download-row {
  margin: 6px 0;
  padding: 0;
  background: none;
  border: none;
  box-shadow: none;
}
.hf-gui-download-card {
  border: 1px solid rgba(127, 127, 127, 0.35);
  border-radius: 10px;
  padding: 10px 12px;
  background-color: rgba(127, 127, 127, 0.07);
}
.hf-gui-tag-failed {
  color: #e01b24;
  font-weight: 600;
}
.hf-gui-tag-running {
  color: #3584e4;
  font-weight: 600;
}
.hf-gui-tag-done {
  color: #26a269;
  font-weight: 600;
}
.hf-gui-tag-paused {
  color: #e5a50a;
  font-weight: 600;
}
.hf-gui-tag-cancelled,
.hf-gui-tag-queued {
  color: rgba(127, 127, 127, 0.95);
  font-weight: 600;
}
.hf-gui-error-text {
  color: #e01b24;
}
"#;
pub fn clear_list(widgets: &DownloadsWidgets) {
    while let Some(child) = widgets.list.first_child() {
        widgets.list.remove(&child);
    }
}

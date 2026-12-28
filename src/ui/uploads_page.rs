//! Uploads page: upload form, queue and progress.

use gtk4::prelude::*;
use gtk4::{Box, Button, CheckButton, ComboBoxText, Entry, Label, ListBox, Orientation, SpinButton};

use crate::uploads::{UploadMode, UploadStatus, UploadTask};

pub struct UploadsWidgets {
    pub repo_id: Entry,
    pub repo_type: ComboBoxText,
    pub mode: ComboBoxText,
    pub local_path: Entry,
    pub pick_file_btn: Button,
    pub pick_folder_btn: Button,
    pub path_in_repo: Entry,
    pub revision: Entry,
    pub include: Entry,
    pub exclude: Entry,
    pub delete: Entry,
    pub commit_message: Entry,
    pub commit_description: Entry,
    pub private_check: CheckButton,
    pub create_pr_check: CheckButton,
    pub workers_spin: SpinButton,
    pub upload_btn: Button,
    pub status: Label,
    pub list: ListBox,
}

pub fn build() -> (Box, UploadsWidgets) {
    let root = Box::new(Orientation::Vertical, 8);
    root.set_margin_top(8);
    root.set_margin_bottom(8);
    root.set_margin_start(8);
    root.set_margin_end(8);

    let row1 = Box::new(Orientation::Horizontal, 8);
    let repo_id = Entry::new();
    repo_id.set_placeholder_text(Some("Репозиторий: user/name"));
    repo_id.set_hexpand(true);
    row1.append(&repo_id);
    let repo_type = ComboBoxText::new();
    repo_type.append(Some("model"), "Модель");
    repo_type.append(Some("dataset"), "Датасет");
    repo_type.append(Some("space"), "Пространство");
    repo_type.set_active_id(Some("model"));
    row1.append(&repo_type);
    let mode = ComboBoxText::new();
    mode.append(Some("single"), "Один коммит");
    mode.append(Some("large"), "Большая папка (resumable)");
    mode.set_active_id(Some("single"));
    row1.append(&mode);
    root.append(&row1);

    let row2 = Box::new(Orientation::Horizontal, 8);
    let local_path = Entry::new();
    local_path.set_placeholder_text(Some("Локальный файл или папка"));
    local_path.set_hexpand(true);
    row2.append(&local_path);
    let pick_file_btn = Button::new();
    pick_file_btn.set_label("Файл…");
    row2.append(&pick_file_btn);
    let pick_folder_btn = Button::new();
    pick_folder_btn.set_label("Папка…");
    row2.append(&pick_folder_btn);
    root.append(&row2);

    let row3 = Box::new(Orientation::Horizontal, 8);
    let path_in_repo = Entry::new();
    path_in_repo.set_placeholder_text(Some("Путь в репозитории (необязательно)"));
    path_in_repo.set_hexpand(true);
    row3.append(&path_in_repo);
    let revision = Entry::new();
    revision.set_placeholder_text(Some("Ревизия (main)"));
    revision.set_width_chars(14);
    row3.append(&revision);
    let workers_spin = SpinButton::new(
        Some(&gtk4::Adjustment::new(0.0, 0.0, 32.0, 1.0, 1.0, 0.0)),
        1.0,
        0,
    );
    workers_spin.set_tooltip_text(Some("Число workers (0 — по умолчанию)"));
    row3.append(&workers_spin);
    root.append(&row3);

    let row4 = Box::new(Orientation::Horizontal, 8);
    let include = Entry::new();
    include.set_placeholder_text(Some("include: *.json,*.txt"));
    include.set_hexpand(true);
    row4.append(&include);
    let exclude = Entry::new();
    exclude.set_placeholder_text(Some("exclude: *.bin"));
    exclude.set_hexpand(true);
    row4.append(&exclude);
    let delete = Entry::new();
    delete.set_placeholder_text(Some("delete: old/*"));
    delete.set_hexpand(true);
    row4.append(&delete);
    root.append(&row4);

    let row5 = Box::new(Orientation::Horizontal, 8);
    let commit_message = Entry::new();
    commit_message.set_placeholder_text(Some("Сообщение коммита"));
    commit_message.set_hexpand(true);
    row5.append(&commit_message);
    let commit_description = Entry::new();
    commit_description.set_placeholder_text(Some("Описание коммита"));
    commit_description.set_hexpand(true);
    row5.append(&commit_description);
    let private_check = CheckButton::with_label("Приватный");
    row5.append(&private_check);
    let create_pr_check = CheckButton::with_label("PR");
    row5.append(&create_pr_check);
    root.append(&row5);

    let row6 = Box::new(Orientation::Horizontal, 8);
    let upload_btn = Button::new();
    upload_btn.set_label("Выгрузить");
    upload_btn.add_css_class("suggested-action");
    row6.append(&upload_btn);
    let status = Label::new(Some(""));
    status.set_halign(gtk4::Align::Start);
    status.add_css_class("hf-gui-row-meta");
    status.set_wrap(true);
    status.set_hexpand(true);
    row6.append(&status);
    root.append(&row6);

    let scrolled = gtk4::ScrolledWindow::new();
    scrolled.set_hexpand(true);
    scrolled.set_vexpand(true);
    let list = ListBox::new();
    list.set_selection_mode(gtk4::SelectionMode::None);
    scrolled.set_child(Some(&list));
    root.append(&scrolled);

    (
        root,
        UploadsWidgets {
            repo_id,
            repo_type,
            mode,
            local_path,
            pick_file_btn,
            pick_folder_btn,
            path_in_repo,
            revision,
            include,
            exclude,
            delete,
            commit_message,
            commit_description,
            private_check,
            create_pr_check,
            workers_spin,
            upload_btn,
            status,
            list,
        },
    )
}

pub fn render_tasks<C>(
    widgets: &UploadsWidgets,
    status: &str,
    tasks: &[UploadTask],
    on_cancel: C,
) where
    C: Fn(&str) + Clone + 'static,
{
    while let Some(child) = widgets.list.first_child() {
        widgets.list.remove(&child);
    }
    widgets.status.set_text(status);
    for t in tasks {
        let row = Box::new(Orientation::Horizontal, 8);
        row.set_margin_top(4);
        row.set_margin_bottom(4);
        row.set_margin_start(8);
        row.set_margin_end(8);

        let content = Box::new(Orientation::Vertical, 2);
        content.set_hexpand(true);
        let title = Row::title(t);
        let title_label = Label::new(Some(&title));
        title_label.set_halign(gtk4::Align::Start);
        title_label.add_css_class("hf-gui-row-title");
        title_label.set_wrap(true);
        content.append(&title_label);

        let mut meta = format!(
            "{:?} • {}",
            t.mode,
            if t.repo_type.is_empty() { "model" } else { &t.repo_type }
        );
        meta.push_str(&format!(" • {}", t.local_path.display()));
        if let Some(p) = &t.path_in_repo {
            if !p.is_empty() {
                meta.push_str(&format!(" → {p}"));
            }
        }
        let meta_label = Label::new(Some(&meta));
        meta_label.set_halign(gtk4::Align::Start);
        meta_label.add_css_class("hf-gui-row-meta");
        meta_label.set_wrap(true);
        content.append(&meta_label);

        if let Some(line) = &t.progress_line {
            let l = Label::new(Some(line));
            l.set_halign(gtk4::Align::Start);
            l.add_css_class("hf-gui-row-meta");
            l.set_wrap(true);
            content.append(&l);
        }
        if let Some(err) = &t.error {
            let l = Label::new(Some(err));
            l.set_halign(gtk4::Align::Start);
            l.add_css_class("hf-gui-row-meta");
            l.set_wrap(true);
            content.append(&l);
        }
        row.append(&content);

        let st = match &t.status {
            UploadStatus::Queued => "в очереди".to_string(),
            UploadStatus::Running => "выгружается…".to_string(),
            UploadStatus::Completed => "✓ завершено".to_string(),
            UploadStatus::Failed(_) => "✗ ошибка".to_string(),
            UploadStatus::Cancelled => "⊘ отменено".to_string(),
        };
        let status_label = Label::new(Some(&st));
        status_label.set_valign(gtk4::Align::Center);
        row.append(&status_label);

        if matches!(t.status, UploadStatus::Queued | UploadStatus::Running) {
            let cancel = Button::new();
            cancel.set_label("Отмена");
            cancel.add_css_class("destructive-action");
            cancel.set_valign(gtk4::Align::Center);
            let cb = on_cancel.clone();
            let id = t.id.clone();
            cancel.connect_clicked(move |_| cb(&id));
            row.append(&cancel);
        }

        widgets.list.append(&row);
    }
}

struct Row;
impl Row {
    fn title(t: &UploadTask) -> String {
        t.repo_id.clone()
    }
}

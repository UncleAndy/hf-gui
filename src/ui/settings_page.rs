//! Страница настроек: каталог хранения, параллельные загрузки.

use gtk4::prelude::*;
use gtk4::{Box, Label, Entry, Button, CheckButton, Orientation, SpinButton};

/// Виджеты страницы настроек.
pub struct SettingsWidgets {
    pub dir_entry: Entry,
    pub dir_info: Label,
    pub concurrency_spin: SpinButton,
    pub choose_btn: Button,
    pub reset_btn: Button,
    pub token_entry: Entry,
    pub token_save_btn: Button,
    pub token_clear_btn: Button,
    pub token_info: Label,
    pub ask_subdir_check: CheckButton,
}

/// Построить страницу настроек.
pub fn build() -> (Box, SettingsWidgets) {
    let root = Box::new(Orientation::Vertical, 12);
    root.set_margin_top(16);
    root.set_margin_bottom(16);
    root.set_margin_start(16);
    root.set_margin_end(16);

    let heading = Label::new(Some("Настройки"));
    heading.set_halign(gtk4::Align::Start);
    heading.add_css_class("title-1");
    root.append(&heading);

    // Каталог
    let dir_heading = Label::new(Some("Каталог хранения загрузок"));
    dir_heading.set_halign(gtk4::Align::Start);
    dir_heading.add_css_class("heading");
    root.append(&dir_heading);

    let dir_row = Box::new(Orientation::Horizontal, 8);
    let dir_entry = Entry::new();
    dir_entry.set_placeholder_text(Some("(~/models)"));
    dir_entry.set_hexpand(true);
    dir_entry.set_editable(false);
    dir_row.append(&dir_entry);
    root.append(&dir_row);

    let btn_row = Box::new(Orientation::Horizontal, 8);
    let choose_btn = Button::new();
    choose_btn.set_label("Выбрать…");
    choose_btn.add_css_class("suggested-action");
    btn_row.append(&choose_btn);
    let reset_btn = Button::new();
    reset_btn.set_label("Сбросить к ~/models");
    btn_row.append(&reset_btn);
    root.append(&btn_row);

    let dir_info = Label::new(Some(""));
    dir_info.set_halign(gtk4::Align::Start);
    dir_info.add_css_class("hf-gui-row-meta");
    dir_info.set_wrap(true);
    root.append(&dir_info);

    // Токен Hugging Face (HF_TOKEN)
    let tok_heading = Label::new(Some("Токен Hugging Face (HF_TOKEN)"));
    tok_heading.set_halign(gtk4::Align::Start);
    tok_heading.add_css_class("heading");
    root.append(&tok_heading);

    let tok_row = Box::new(Orientation::Horizontal, 8);
    let token_entry = Entry::new();
    token_entry.set_placeholder_text(Some("hf_…"));
    token_entry.set_visibility(false);
    token_entry.set_input_purpose(gtk4::InputPurpose::Password);
    token_entry.set_hexpand(true);
    tok_row.append(&token_entry);
    let token_save_btn = Button::new();
    token_save_btn.set_label("Сохранить");
    token_save_btn.add_css_class("suggested-action");
    tok_row.append(&token_save_btn);
    let token_clear_btn = Button::new();
    token_clear_btn.set_label("Очистить");
    tok_row.append(&token_clear_btn);
    root.append(&tok_row);

    let token_info = Label::new(Some(""));
    token_info.set_halign(gtk4::Align::Start);
    token_info.add_css_class("hf-gui-row-meta");
    token_info.set_wrap(true);
    root.append(&token_info);

    // Параллельные загрузки
    let conc_heading = Label::new(Some("Параллельные загрузки"));
    conc_heading.set_halign(gtk4::Align::Start);
    conc_heading.add_css_class("heading");
    root.append(&conc_heading);

    let conc_row = Box::new(Orientation::Horizontal, 8);
    let adj = gtk4::Adjustment::new(1.0, 1.0, 3.0, 1.0, 1.0, 0.0);
    let spin = SpinButton::new(Some(&adj), 1.0, 0);
    spin.set_hexpand(false);
    conc_row.append(&spin);
    let conc_label = Label::new(Some(" (1–3)"));
    conc_label.set_halign(gtk4::Align::Start);
    conc_row.append(&conc_label);
    root.append(&conc_row);

    // Ask for a download subdirectory on new models.
    let subdir_heading = Label::new(Some("Подкаталоги каталога хранения"));
    subdir_heading.set_halign(gtk4::Align::Start);
    subdir_heading.add_css_class("heading");
    root.append(&subdir_heading);

    let ask_subdir_check =
        CheckButton::with_label("Спрашивать подкаталог при загрузке новой модели");
    ask_subdir_check.set_active(true);
    ask_subdir_check.set_halign(gtk4::Align::Start);
    root.append(&ask_subdir_check);

    // Spacer
    let spacer = gtk4::Box::new(Orientation::Vertical, 0);
    spacer.set_vexpand(true);
    root.append(&spacer);

    (
        root,
        SettingsWidgets {
            dir_entry,
            dir_info,
            concurrency_spin: spin,
            choose_btn,
            reset_btn,
            token_entry,
            token_save_btn,
            token_clear_btn,
            token_info,
            ask_subdir_check,
        },
    )
}

/// Установить текущее значение каталога (пустая строка = стандартный).
pub fn update_dir(widgets: &SettingsWidgets, dir: Option<&std::path::Path>, validation: Option<&str>) {
    match dir {
        Some(p) => widgets.dir_entry.set_text(&p.to_string_lossy()),
        None => widgets.dir_entry.set_text(""),
    }
    if let Some(v) = validation {
        widgets.dir_info.set_text(v);
    } else if dir.is_some() {
        widgets.dir_info.set_text("Используется каталог по выбору");
    } else {
        widgets.dir_info.set_text("Пусто — используется ~/models");
    }
}

/// Показать состояние токена (без вывода самого значения).
pub fn update_token(widgets: &SettingsWidgets, has_token: bool, message: Option<&str>) {
    if let Some(m) = message {
        widgets.token_info.set_text(m);
    } else if has_token {
        widgets.token_info.set_text("Токен сохранён и используется для вызовов hf (HF_TOKEN)");
    } else {
        widgets.token_info.set_text("Токен не задан — вызовы hf без авторизации");
    }
}

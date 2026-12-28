//! Страница настроек: каталог хранения, параллельные загрузки.

use gtk4::prelude::*;
use gtk4::{Box, Label, Entry, Button, Orientation, SpinButton};

/// Виджеты страницы настроек.
pub struct SettingsWidgets {
    pub dir_entry: Entry,
    pub dir_info: Label,
    pub concurrency_spin: SpinButton,
    pub choose_btn: Button,
    pub reset_btn: Button,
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
    dir_entry.set_placeholder_text(Some("(стандартный каталог hf)"));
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
    reset_btn.set_label("Сбросить к стандартному");
    btn_row.append(&reset_btn);
    root.append(&btn_row);

    let dir_info = Label::new(Some(""));
    dir_info.set_halign(gtk4::Align::Start);
    dir_info.add_css_class("hf-gui-row-meta");
    dir_info.set_wrap(true);
    root.append(&dir_info);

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
        widgets.dir_info.set_text("Пусто — используется стандартный кэш hf");
    }
}

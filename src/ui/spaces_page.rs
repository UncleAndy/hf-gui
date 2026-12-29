//! Spaces tools page: logs, lifecycle actions, settings, hot-reload and
//! secrets/variables/volumes management.

use gtk4::prelude::*;
use gtk4::{
    Box, Button, CheckButton, ComboBoxText, Entry, Label, Orientation, SpinButton,
};

pub struct SpacesWidgets {
    pub id: Entry,
    pub build_check: CheckButton,
    pub tail_spin: SpinButton,
    pub logs_btn: Button,
    pub pause_btn: Button,
    pub restart_btn: Button,
    pub factory_restart_btn: Button,
    pub dev_stop_btn: Button,
    pub hardware_btn: Button,
    pub sleep_entry: Entry,
    pub hardware_entry: Entry,
    pub settings_btn: Button,
    pub reload_remote: Entry,
    pub reload_local: Entry,
    pub reload_pick_btn: Button,
    pub reload_btn: Button,
    pub cred_kind: ComboBoxText,
    pub cred_key: Entry,
    pub cred_value: Entry,
    pub cred_add_btn: Button,
    pub cred_delete_btn: Button,
    pub cred_list_btn: Button,
    pub status: Label,
    pub result: Label,
}

pub fn build() -> (Box, SpacesWidgets) {
    let root = Box::new(Orientation::Vertical, 8);
    root.set_margin_top(8);
    root.set_margin_bottom(8);
    root.set_margin_start(8);
    root.set_margin_end(8);

    let heading = Label::new(Some("Пространства"));
    heading.set_halign(gtk4::Align::Start);
    heading.add_css_class("title-3");
    root.append(&heading);

    let row1 = Box::new(Orientation::Horizontal, 8);
    let id = Entry::new();
    id.set_placeholder_text(Some("ID пространства: user/name"));
    id.set_hexpand(true);
    row1.append(&id);
    let build_check = CheckButton::with_label("build");
    row1.append(&build_check);
    let tail_spin = SpinButton::new(
        Some(&gtk4::Adjustment::new(100.0, 0.0, 10000.0, 50.0, 100.0, 0.0)),
        50.0,
        0,
    );
    tail_spin.set_tooltip_text(Some("Строк с конца (0 — не задавать)"));
    row1.append(&tail_spin);
    let logs_btn = Button::new();
    logs_btn.set_label("Логи");
    row1.append(&logs_btn);
    root.append(&row1);

    let row2 = Box::new(Orientation::Horizontal, 8);
    let pause_btn = Button::new();
    pause_btn.set_label("Пауза");
    row2.append(&pause_btn);
    let restart_btn = Button::new();
    restart_btn.set_label("Перезапуск");
    row2.append(&restart_btn);
    let factory_restart_btn = Button::new();
    factory_restart_btn.set_label("Перезапуск с пересборкой");
    row2.append(&factory_restart_btn);
    let dev_stop_btn = Button::new();
    dev_stop_btn.set_label("Dev-mode стоп");
    row2.append(&dev_stop_btn);
    let hardware_btn = Button::new();
    hardware_btn.set_label("Hardware");
    row2.append(&hardware_btn);
    root.append(&row2);

    let row3 = Box::new(Orientation::Horizontal, 8);
    let sleep_entry = Entry::new();
    sleep_entry.set_placeholder_text(Some("sleep-time, сек"));
    sleep_entry.set_width_chars(12);
    row3.append(&sleep_entry);
    let hardware_entry = Entry::new();
    hardware_entry.set_placeholder_text(Some("hardware (cpu-basic, …)"));
    hardware_entry.set_hexpand(true);
    row3.append(&hardware_entry);
    let settings_btn = Button::new();
    settings_btn.set_label("Применить настройки");
    row3.append(&settings_btn);
    root.append(&row3);

    let row4 = Box::new(Orientation::Horizontal, 8);
    let reload_remote = Entry::new();
    reload_remote.set_placeholder_text(Some("remote файл (app.py)"));
    reload_remote.set_width_chars(16);
    row4.append(&reload_remote);
    let reload_local = Entry::new();
    reload_local.set_placeholder_text(Some("локальный файл для -f"));
    reload_local.set_hexpand(true);
    row4.append(&reload_local);
    let reload_pick_btn = Button::new();
    reload_pick_btn.set_label("Файл…");
    row4.append(&reload_pick_btn);
    let reload_btn = Button::new();
    reload_btn.set_label("Hot reload");
    row4.append(&reload_btn);
    root.append(&row4);

    let row5 = Box::new(Orientation::Horizontal, 8);
    let cred_kind = ComboBoxText::new();
    cred_kind.append(Some("secret"), "secret");
    cred_kind.append(Some("variable"), "variable");
    cred_kind.append(Some("volume"), "volume");
    cred_kind.set_active_id(Some("secret"));
    row5.append(&cred_kind);
    let cred_key = Entry::new();
    cred_key.set_placeholder_text(Some("KEY"));
    cred_key.set_width_chars(14);
    row5.append(&cred_key);
    let cred_value = Entry::new();
    cred_value.set_placeholder_text(Some("value / volume spec"));
    cred_value.set_hexpand(true);
    cred_value.set_visibility(false);
    cred_value.set_input_purpose(gtk4::InputPurpose::Password);
    row5.append(&cred_value);
    let cred_add_btn = Button::new();
    cred_add_btn.set_label("Добавить");
    row5.append(&cred_add_btn);
    let cred_delete_btn = Button::new();
    cred_delete_btn.set_label("Удалить");
    row5.append(&cred_delete_btn);
    let cred_list_btn = Button::new();
    cred_list_btn.set_label("Список");
    row5.append(&cred_list_btn);
    root.append(&row5);

    let status = Label::new(Some(""));
    status.set_halign(gtk4::Align::Start);
    status.add_css_class("hf-gui-row-meta");
    status.set_wrap(true);
    root.append(&status);

    let scrolled = gtk4::ScrolledWindow::new();
    scrolled.set_hexpand(true);
    scrolled.set_vexpand(true);
    let result = Label::new(Some(""));
    result.set_halign(gtk4::Align::Start);
    result.set_valign(gtk4::Align::Start);
    result.set_wrap(true);
    result.set_selectable(true);
    result.add_css_class("hf-gui-row-meta");
    scrolled.set_child(Some(&result));
    root.append(&scrolled);

    (
        root,
        SpacesWidgets {
            id,
            build_check,
            tail_spin,
            logs_btn,
            pause_btn,
            restart_btn,
            factory_restart_btn,
            dev_stop_btn,
            hardware_btn,
            sleep_entry,
            hardware_entry,
            settings_btn,
            reload_remote,
            reload_local,
            reload_pick_btn,
            reload_btn,
            cred_kind,
            cred_key,
            cred_value,
            cred_add_btn,
            cred_delete_btn,
            cred_list_btn,
            status,
            result,
        },
    )
}

pub fn set_result(widgets: &SpacesWidgets, status: &str, text: &str) {
    widgets.status.set_text(status);
    widgets.result.set_text(text);
}

//! Диалог ввода токена Hugging Face.

use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::AdwDialogExt;

/// Показать диалог ввода токена доступа. `on_save(токен)` вызывается с токеном,
/// если поле не пустое; если пользователь нажал «Отмена» — ничего не происходит.
pub fn show(parent: &adw::ApplicationWindow, title: &str, body: &str, on_save: impl Fn(&str) + 'static) {
    let dialog = adw::Dialog::new();
    dialog.set_title(title);
    dialog.set_can_close(false);

    let container = gtk4::Box::new(gtk4::Orientation::Vertical, 12);
    container.set_hexpand(true);
    container.set_halign(gtk4::Align::Fill);

    let explainer = gtk4::Label::new(Some(body));
    explainer.set_wrap(true);
    explainer.set_halign(gtk4::Align::Start);
    explainer.set_valign(gtk4::Align::Start);
    container.append(&explainer);

    let entry = adw::PasswordEntryRow::builder()
        .title("HF_TOKEN")
        .build();
    entry.set_halign(gtk4::Align::Fill);
    container.append(&entry);

    let buttons = gtk4::Box::new(gtk4::Orientation::Horizontal, 12);
    buttons.set_halign(gtk4::Align::End);
    let cancel = gtk4::Button::with_label("Отмена");
    let save = gtk4::Button::with_label("Сохранить");
    save.add_css_class("suggested-action");
    buttons.append(&cancel);
    buttons.append(&save);
    container.append(&buttons);

    dialog.set_child(Some(&container));
    dialog.set_default_widget(Some(&save));

    let entry_for_save = entry.clone();
    let dialog_for_save = dialog.clone();
    save.connect_clicked(move |_| {
        let token = entry_for_save.text().to_string().trim().to_string();
        if token.is_empty() {
            return; // пустое поле — не сохраняем
        }
        dialog_for_save.close();
        on_save(&token);
    });

    let dialog_for_cancel = dialog.clone();
    cancel.connect_clicked(move |_| {
        dialog_for_cancel.close();
    });

    dialog.present(Some(parent));
}

//! Боковая навигация: страницы приложения.

use gtk4::prelude::*;
use gtk4::{Box, Button, Orientation, Stack};

/// Построить sidebar из кнопок страниц. Каждая кнопка переключает stack.
pub fn build(stack: &Stack) -> Box {
    let bar = Box::new(Orientation::Vertical, 6);
    bar.set_size_request(150, -1);
    bar.add_css_class("sidebar");

    let title = gtk4::Label::new(Some("HF GUI"));
    title.set_halign(gtk4::Align::Start);
    title.set_margin_top(10);
    title.set_margin_start(12);
    title.add_css_class("sidebar-title");
    bar.append(&title);

    let items: [(&str, &str); 4] = [
        ("Каталог", "catalog"),
        ("Поиск", "search"),
        ("Загрузки", "downloads"),
        ("Настройки", "settings"),
    ];

    for (title_text, page_name) in items {
        let btn = Button::new();
        btn.set_label(title_text);
        btn.set_halign(gtk4::Align::Fill);
        btn.set_hexpand(true);
        btn.add_css_class("sidebar-button");
        let stack = stack.downgrade();
        let page_name = page_name.to_string();
        btn.connect_clicked(move |_| {
            if let Some(stack) = stack.upgrade() {
                stack.set_visible_child_name(&page_name);
            }
        });
        bar.append(&btn);
    }

    bar
}

//! Боковая навигация: страницы приложения.

use std::cell::Cell;

use gtk4::prelude::*;
use gtk4::{Box, Button, Orientation, Stack};

/// Построить sidebar из кнопок страниц. Каждая кнопка переключает stack.
pub fn build(stack: &Stack) -> Box {
    install_css();
    let bar = Box::new(Orientation::Vertical, 6);
    bar.set_size_request(100, -1);
    bar.add_css_class("sidebar");

    let title = gtk4::Label::new(Some("HF GUI"));
    title.set_halign(gtk4::Align::Start);
    title.set_margin_top(10);
    title.set_margin_start(12);
    title.add_css_class("sidebar-title");
    bar.append(&title);

    let items: [(&str, &str); 16] = [
        ("Каталог", "catalog"),
        ("Поиск", "search"),
        ("Датасеты", "datasets"),
        ("Пространства", "spaces"),
        ("Коллекции", "collections"),
        ("Вебхуки", "webhooks"),
        ("Статьи", "papers"),
        ("Jobs", "jobs"),
        ("Endpoints", "endpoints"),
        ("Бакеты", "buckets"),
        ("Кэш", "cache"),
        ("Репозитории", "repos"),
        ("Загрузки", "downloads"),
        ("Выгрузки", "uploads"),
        ("CLI", "meta"),
        ("Настройки", "settings"),
    ];

    for (title_text, page_name) in items {
        let btn = Button::new();
        btn.set_label(title_text);
        btn.set_halign(gtk4::Align::Fill);
        btn.set_hexpand(true);
        btn.add_css_class("sidebar-button");
        if let Some(child) = btn.child() {
            if let Some(label) = child.downcast_ref::<gtk4::Label>() {
                label.set_xalign(0.0);
                label.set_hexpand(true);
            }
        }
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
        provider.load_from_data(SIDEBAR_CSS);
        gtk4::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
        installed.set(true);
    });
}

const SIDEBAR_CSS: &str = r#"
.sidebar {
  padding: 8px 6px;
}
.sidebar-title {
  font-weight: bold;
  font-size: 1.05em;
}
.sidebar-button {
  background: none;
  border: none;
  box-shadow: none;
  outline: none;
  min-height: 0;
  padding: 7px 12px;
  border-radius: 8px;
  font-weight: normal;
}
.sidebar-button:hover {
  background-color: rgba(127, 127, 127, 0.14);
}
.sidebar-button:active {
  background-color: rgba(127, 127, 127, 0.24);
}
paned.sidebar-paned > separator {
  min-width: 5px;
  background-color: rgba(127, 127, 127, 0.22);
}
paned.sidebar-paned > separator:hover {
  background-color: rgba(127, 127, 127, 0.45);
}
"#;

//! Papers page: list/search/info/read.

use gtk4::prelude::*;
use gtk4::{Box, Button, ComboBoxText, Entry, Label, Orientation, SpinButton};

pub struct PapersWidgets {
    pub query: Entry,
    pub paper_id: Entry,
    pub date: Entry,
    pub week: Entry,
    pub month: Entry,
    pub submitter: Entry,
    pub sort: ComboBoxText,
    pub limit: SpinButton,
    pub list_btn: Button,
    pub search_btn: Button,
    pub info_btn: Button,
    pub read_btn: Button,
    pub status: Label,
    pub result: Label,
}

pub fn build() -> (Box, PapersWidgets) {
    let root = Box::new(Orientation::Vertical, 8);
    root.set_margin_top(8);
    root.set_margin_bottom(8);
    root.set_margin_start(8);
    root.set_margin_end(8);

    let heading = Label::new(Some("Статьи"));
    heading.set_halign(gtk4::Align::Start);
    heading.add_css_class("title-3");
    root.append(&heading);

    let row1 = Box::new(Orientation::Horizontal, 8);
    let query = Entry::new();
    query.set_placeholder_text(Some("Поисковый запрос по статьям"));
    query.set_hexpand(true);
    row1.append(&query);
    let search_btn = Button::new();
    search_btn.set_label("Найти");
    row1.append(&search_btn);
    let paper_id = Entry::new();
    paper_id.set_placeholder_text(Some("arXiv id, например 2502.08025"));
    paper_id.set_width_chars(20);
    row1.append(&paper_id);
    let info_btn = Button::new();
    info_btn.set_label("Инфо");
    row1.append(&info_btn);
    let read_btn = Button::new();
    read_btn.set_label("Читать");
    row1.append(&read_btn);
    root.append(&row1);

    let row2 = Box::new(Orientation::Horizontal, 8);
    let date = Entry::new();
    date.set_placeholder_text(Some("date (YYYY-MM-DD)"));
    row2.append(&date);
    let week = Entry::new();
    week.set_placeholder_text(Some("week (2025-W09)"));
    row2.append(&week);
    let month = Entry::new();
    month.set_placeholder_text(Some("month (YYYY-MM)"));
    row2.append(&month);
    let submitter = Entry::new();
    submitter.set_placeholder_text(Some("submitter"));
    row2.append(&submitter);
    let sort = ComboBoxText::new();
    sort.append(Some(""), "Без сортировки");
    sort.append(Some("publishedAt"), "publishedAt");
    sort.append(Some("trending"), "trending");
    sort.set_active_id(Some(""));
    row2.append(&sort);
    let limit = SpinButton::new(
        Some(&gtk4::Adjustment::new(20.0, 1.0, 100.0, 1.0, 5.0, 0.0)),
        1.0,
        0,
    );
    row2.append(&limit);
    let list_btn = Button::new();
    list_btn.set_label("Список");
    row2.append(&list_btn);
    root.append(&row2);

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
        PapersWidgets {
            query,
            paper_id,
            date,
            week,
            month,
            submitter,
            sort,
            limit,
            list_btn,
            search_btn,
            info_btn,
            read_btn,
            status,
            result,
        },
    )
}

pub fn set_result(widgets: &PapersWidgets, status: &str, text: &str) {
    widgets.status.set_text(status);
    widgets.result.set_text(text);
}

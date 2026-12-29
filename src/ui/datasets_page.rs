//! Datasets tools page: leaderboard, parquet URLs and SQL query.

use gtk4::prelude::*;
use gtk4::{Box, Button, Entry, Label, Orientation, SpinButton};

pub struct DatasetsWidgets {
    pub id: Entry,
    pub leaderboard_limit: SpinButton,
    pub leaderboard_btn: Button,
    pub subset: Entry,
    pub split: Entry,
    pub parquet_btn: Button,
    pub sql: Entry,
    pub sql_btn: Button,
    pub status: Label,
    pub result: Label,
}

pub fn build() -> (Box, DatasetsWidgets) {
    let root = Box::new(Orientation::Vertical, 8);
    root.set_margin_top(8);
    root.set_margin_bottom(8);
    root.set_margin_start(8);
    root.set_margin_end(8);

    let heading = Label::new(Some("Датасеты"));
    heading.set_halign(gtk4::Align::Start);
    heading.add_css_class("title-3");
    root.append(&heading);

    let row1 = Box::new(Orientation::Horizontal, 8);
    let id = Entry::new();
    id.set_placeholder_text(Some("ID датасета: user/name"));
    id.set_hexpand(true);
    row1.append(&id);
    let leaderboard_limit = SpinButton::new(
        Some(&gtk4::Adjustment::new(20.0, 1.0, 100.0, 1.0, 5.0, 0.0)),
        1.0,
        0,
    );
    leaderboard_limit.set_tooltip_text(Some("Лимит leaderboard"));
    row1.append(&leaderboard_limit);
    let leaderboard_btn = Button::new();
    leaderboard_btn.set_label("Leaderboard");
    row1.append(&leaderboard_btn);
    root.append(&row1);

    let row2 = Box::new(Orientation::Horizontal, 8);
    let subset = Entry::new();
    subset.set_placeholder_text(Some("subset (необязательно)"));
    row2.append(&subset);
    let split = Entry::new();
    split.set_placeholder_text(Some("split (необязательно)"));
    row2.append(&split);
    let parquet_btn = Button::new();
    parquet_btn.set_label("Parquet URL");
    row2.append(&parquet_btn);
    root.append(&row2);

    let row3 = Box::new(Orientation::Horizontal, 8);
    let sql = Entry::new();
    sql.set_placeholder_text(Some("SQL (DuckDB), например: SELECT * FROM 'hf://datasets/...' LIMIT 10"));
    sql.set_hexpand(true);
    row3.append(&sql);
    let sql_btn = Button::new();
    sql_btn.set_label("Выполнить SQL");
    row3.append(&sql_btn);
    root.append(&row3);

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
        DatasetsWidgets {
            id,
            leaderboard_limit,
            leaderboard_btn,
            subset,
            split,
            parquet_btn,
            sql,
            sql_btn,
            status,
            result,
        },
    )
}

pub fn set_result(widgets: &DatasetsWidgets, status: &str, text: &str) {
    widgets.status.set_text(status);
    widgets.result.set_text(text);
}

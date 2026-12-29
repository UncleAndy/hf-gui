//! Collections management page.

use gtk4::prelude::*;
use gtk4::{Box, Button, CheckButton, ComboBoxText, Entry, Label, ListBox, Orientation, SpinButton};

pub struct CollectionsWidgets {
    pub slug: Entry,
    pub title: Entry,
    pub description: Entry,
    pub owner: Entry,
    pub sort: ComboBoxText,
    pub limit: SpinButton,
    pub private_check: CheckButton,
    pub item_id: Entry,
    pub item_type: ComboBoxText,
    pub item_object_id: Entry,
    pub note: Entry,
    pub position: Entry,
    pub list_btn: Button,
    pub info_btn: Button,
    pub create_btn: Button,
    pub update_btn: Button,
    pub delete_btn: Button,
    pub add_item_btn: Button,
    pub delete_item_btn: Button,
    pub update_item_btn: Button,
    pub status: Label,
    pub result: Label,
    pub _list: ListBox,
}

pub fn build() -> (Box, CollectionsWidgets) {
    let root = Box::new(Orientation::Vertical, 8);
    root.set_margin_top(8);
    root.set_margin_bottom(8);
    root.set_margin_start(8);
    root.set_margin_end(8);

    let heading = Label::new(Some("Коллекции"));
    heading.set_halign(gtk4::Align::Start);
    heading.add_css_class("title-3");
    root.append(&heading);

    // List filters
    let row1 = Box::new(Orientation::Horizontal, 8);
    let owner = Entry::new();
    owner.set_placeholder_text(Some("owner (необязательно)"));
    owner.set_hexpand(true);
    row1.append(&owner);
    let sort = ComboBoxText::new();
    sort.append(Some(""), "Без сортировки");
    sort.append(Some("lastModified"), "lastModified");
    sort.append(Some("trending"), "trending");
    sort.append(Some("upvotes"), "upvotes");
    sort.set_active_id(Some(""));
    row1.append(&sort);
    let limit = SpinButton::new(
        Some(&gtk4::Adjustment::new(10.0, 1.0, 100.0, 1.0, 5.0, 0.0)),
        1.0,
        0,
    );
    row1.append(&limit);
    let list_btn = Button::new();
    list_btn.set_label("Список");
    row1.append(&list_btn);
    root.append(&row1);

    // Collection create/update
    let row2 = Box::new(Orientation::Horizontal, 8);
    let slug = Entry::new();
    slug.set_placeholder_text(Some("slug: user/collection-slug"));
    slug.set_hexpand(true);
    row2.append(&slug);
    let title = Entry::new();
    title.set_placeholder_text(Some("название"));
    title.set_hexpand(true);
    row2.append(&title);
    let description = Entry::new();
    description.set_placeholder_text(Some("описание"));
    description.set_hexpand(true);
    row2.append(&description);
    let private_check = CheckButton::with_label("private");
    row2.append(&private_check);
    root.append(&row2);
    let row2b = Box::new(Orientation::Horizontal, 8);
    let info_btn = Button::new();
    info_btn.set_label("Инфо");
    row2b.append(&info_btn);
    let create_btn = Button::new();
    create_btn.set_label("Создать");
    row2b.append(&create_btn);
    let update_btn = Button::new();
    update_btn.set_label("Обновить");
    row2b.append(&update_btn);
    let delete_btn = Button::new();
    delete_btn.set_label("Удалить");
    delete_btn.add_css_class("destructive-action");
    row2b.append(&delete_btn);
    root.append(&row2b);

    // Items
    let row3 = Box::new(Orientation::Horizontal, 8);
    let item_id = Entry::new();
    item_id.set_placeholder_text(Some("item id (repo id / paper id)"));
    item_id.set_hexpand(true);
    row3.append(&item_id);
    let item_type = ComboBoxText::new();
    for t in ["model", "dataset", "space", "paper"] {
        item_type.append(Some(t), t);
    }
    item_type.set_active_id(Some("model"));
    row3.append(&item_type);
    let item_object_id = Entry::new();
    item_object_id.set_placeholder_text(Some("item_object_id"));
    item_object_id.set_hexpand(true);
    row3.append(&item_object_id);
    root.append(&row3);
    let row3b = Box::new(Orientation::Horizontal, 8);
    let note = Entry::new();
    note.set_placeholder_text(Some("note"));
    note.set_hexpand(true);
    row3b.append(&note);
    let position = Entry::new();
    position.set_placeholder_text(Some("position"));
    position.set_width_chars(8);
    row3b.append(&position);
    let add_item_btn = Button::new();
    add_item_btn.set_label("Добавить item");
    row3b.append(&add_item_btn);
    let update_item_btn = Button::new();
    update_item_btn.set_label("Обновить item");
    row3b.append(&update_item_btn);
    let delete_item_btn = Button::new();
    delete_item_btn.set_label("Удалить item");
    delete_item_btn.add_css_class("destructive-action");
    row3b.append(&delete_item_btn);
    root.append(&row3b);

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
        CollectionsWidgets {
            slug,
            title,
            description,
            owner,
            sort,
            limit,
            private_check,
            item_id,
            item_type,
            item_object_id,
            note,
            position,
            list_btn,
            info_btn,
            create_btn,
            update_btn,
            delete_btn,
            add_item_btn,
            delete_item_btn,
            update_item_btn,
            status,
            result,
            _list: ListBox::new(),
        },
    )
}

pub fn set_result(widgets: &CollectionsWidgets, status: &str, text: &str) {
    widgets.status.set_text(status);
    widgets.result.set_text(text);
}

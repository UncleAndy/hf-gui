//! Webhooks management page.

use gtk4::prelude::*;
use crate::ui::select::Select;
use gtk4::{Box, Button, Entry, Label, Orientation};

pub struct WebhooksWidgets {
    pub id: Entry,
    pub url: Entry,
    pub watch: Entry,
    pub domain: Select,
    pub secret: Entry,
    pub list_btn: Button,
    pub info_btn: Button,
    pub create_btn: Button,
    pub update_btn: Button,
    pub delete_btn: Button,
    pub enable_btn: Button,
    pub disable_btn: Button,
    pub status: Label,
    pub result: Label,
}

pub fn build() -> (Box, WebhooksWidgets) {
    let root = Box::new(Orientation::Vertical, 8);
    root.set_margin_top(8);
    root.set_margin_bottom(8);
    root.set_margin_start(8);
    root.set_margin_end(8);

    let heading = Label::new(Some("Webhooks"));
    heading.set_halign(gtk4::Align::Start);
    heading.add_css_class("title-3");
    root.append(&heading);

    let row1 = Box::new(Orientation::Horizontal, 8);
    let id = Entry::new();
    id.set_placeholder_text(Some("webhook id"));
    id.set_width_chars(18);
    row1.append(&id);
    let list_btn = Button::new();
    list_btn.set_label("List");
    row1.append(&list_btn);
    let info_btn = Button::new();
    info_btn.set_label("Info");
    row1.append(&info_btn);
    let enable_btn = Button::new();
    enable_btn.set_label("Enable");
    row1.append(&enable_btn);
    let disable_btn = Button::new();
    disable_btn.set_label("Disable");
    row1.append(&disable_btn);
    let delete_btn = Button::new();
    delete_btn.set_label("Delete");
    delete_btn.add_css_class("destructive-action");
    row1.append(&delete_btn);
    root.append(&row1);

    let row2 = Box::new(Orientation::Horizontal, 8);
    let url = Entry::new();
    url.set_placeholder_text(Some("Webhook URL"));
    url.set_hexpand(true);
    row2.append(&url);
    let watch = Entry::new();
    watch.set_placeholder_text(Some("watch: model:user/name (comma-separated)"));
    watch.set_hexpand(true);
    row2.append(&watch);
    let domain = Select::new();
    domain.append(Some("repo"), "repo");
    domain.append(Some("discussions"), "discussions");
    domain.set_active_id(Some("repo"));
    row2.append(domain.widget());
    let secret = Entry::new();
    secret.set_placeholder_text(Some("secret"));
    secret.set_visibility(false);
    secret.set_input_purpose(gtk4::InputPurpose::Password);
    row2.append(&secret);
    root.append(&row2);

    let row3 = Box::new(Orientation::Horizontal, 8);
    let create_btn = Button::new();
    create_btn.set_label("Create");
    row3.append(&create_btn);
    let update_btn = Button::new();
    update_btn.set_label("Refresh");
    row3.append(&update_btn);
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
        WebhooksWidgets {
            id,
            url,
            watch,
            domain,
            secret,
            list_btn,
            info_btn,
            create_btn,
            update_btn,
            delete_btn,
            enable_btn,
            disable_btn,
            status,
            result,
        },
    )
}

pub fn set_result(widgets: &WebhooksWidgets, status: &str, text: &str) {
    widgets.status.set_text(status);
    widgets.result.set_text(text);
}

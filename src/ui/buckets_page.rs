//! Buckets and sync page.

use gtk4::prelude::*;
use crate::ui::select::Select;
use gtk4::{Box, Button, CheckButton, Entry, Label, Orientation};

pub struct BucketsWidgets {
    pub bucket_id: Entry,
    pub from_id: Entry,
    pub to_id: Entry,
    pub source: Entry,
    pub dest: Entry,
    pub include: Entry,
    pub exclude: Entry,
    pub filter_from: Entry,
    pub plan: Entry,
    pub apply: Entry,
    pub region: Select,
    pub private_check: CheckButton,
    pub delete_check: CheckButton,
    pub ignore_times_check: CheckButton,
    pub ignore_sizes_check: CheckButton,
    pub dry_run_check: CheckButton,
    pub existing_check: CheckButton,
    pub ignore_existing_check: CheckButton,
    pub verbose_check: CheckButton,
    pub list_btn: Button,
    pub info_btn: Button,
    pub create_btn: Button,
    pub delete_btn: Button,
    pub move_btn: Button,
    pub cp_btn: Button,
    pub rm_btn: Button,
    pub sync_btn: Button,
    pub hf_sync_btn: Button,
    pub status: Label,
    pub result: Label,
}

pub fn build() -> (Box, BucketsWidgets) {
    let root = Box::new(Orientation::Vertical, 8);
    root.set_margin_top(8);
    root.set_margin_bottom(8);
    root.set_margin_start(8);
    root.set_margin_end(8);

    let heading = Label::new(Some("Buckets & sync"));
    heading.set_halign(gtk4::Align::Start);
    heading.add_css_class("title-3");
    root.append(&heading);

    let row1 = Box::new(Orientation::Horizontal, 8);
    let bucket_id = Entry::new();
    bucket_id.set_placeholder_text(Some("bucket id: namespace/name"));
    bucket_id.set_hexpand(true);
    row1.append(&bucket_id);
    let region = Select::new();
    region.append(Some(""), "region");
    region.append(Some("us"), "us");
    region.append(Some("eu"), "eu");
    region.set_active_id(Some(""));
    row1.append(region.widget());
    let private_check = CheckButton::with_label("private");
    row1.append(&private_check);
    let list_btn = Button::new();
    list_btn.set_label("list");
    row1.append(&list_btn);
    let info_btn = Button::new();
    info_btn.set_label("info");
    row1.append(&info_btn);
    let create_btn = Button::new();
    create_btn.set_label("create");
    row1.append(&create_btn);
    let delete_btn = Button::new();
    delete_btn.set_label("delete");
    delete_btn.add_css_class("destructive-action");
    row1.append(&delete_btn);
    root.append(&row1);

    let row2 = Box::new(Orientation::Horizontal, 8);
    let from_id = Entry::new();
    from_id.set_placeholder_text(Some("from bucket id"));
    from_id.set_hexpand(true);
    row2.append(&from_id);
    let to_id = Entry::new();
    to_id.set_placeholder_text(Some("to bucket id"));
    to_id.set_hexpand(true);
    row2.append(&to_id);
    let move_btn = Button::new();
    move_btn.set_label("move");
    row2.append(&move_btn);
    root.append(&row2);

    let row3 = Box::new(Orientation::Horizontal, 8);
    let source = Entry::new();
    source.set_placeholder_text(Some("source (local dir or hf://bucket/...)"));
    source.set_hexpand(true);
    row3.append(&source);
    let dest = Entry::new();
    dest.set_placeholder_text(Some("dest"));
    dest.set_hexpand(true);
    row3.append(&dest);
    let cp_btn = Button::new();
    cp_btn.set_label("cp");
    row3.append(&cp_btn);
    let rm_btn = Button::new();
    rm_btn.set_label("rm");
    rm_btn.add_css_class("destructive-action");
    row3.append(&rm_btn);
    root.append(&row3);

    let row4 = Box::new(Orientation::Horizontal, 8);
    let include = Entry::new();
    include.set_placeholder_text(Some("include: *.json"));
    include.set_hexpand(true);
    row4.append(&include);
    let exclude = Entry::new();
    exclude.set_placeholder_text(Some("exclude: *.bin"));
    exclude.set_hexpand(true);
    row4.append(&exclude);
    let filter_from = Entry::new();
    filter_from.set_placeholder_text(Some("filter-from file"));
    filter_from.set_width_chars(12);
    row4.append(&filter_from);
    let plan = Entry::new();
    plan.set_placeholder_text(Some("plan file"));
    plan.set_width_chars(10);
    row4.append(&plan);
    let apply = Entry::new();
    apply.set_placeholder_text(Some("apply file"));
    apply.set_width_chars(10);
    row4.append(&apply);
    root.append(&row4);

    let row5 = Box::new(Orientation::Horizontal, 8);
    let delete_check = CheckButton::with_label("--delete");
    row5.append(&delete_check);
    let ignore_times_check = CheckButton::with_label("--ignore-times");
    row5.append(&ignore_times_check);
    let ignore_sizes_check = CheckButton::with_label("--ignore-sizes");
    row5.append(&ignore_sizes_check);
    let dry_run_check = CheckButton::with_label("--dry-run");
    dry_run_check.set_active(true);
    row5.append(&dry_run_check);
    let existing_check = CheckButton::with_label("--existing");
    row5.append(&existing_check);
    let ignore_existing_check = CheckButton::with_label("--ignore-existing");
    row5.append(&ignore_existing_check);
    let verbose_check = CheckButton::with_label("-v");
    row5.append(&verbose_check);
    let sync_btn = Button::new();
    sync_btn.set_label("buckets sync");
    sync_btn.add_css_class("suggested-action");
    row5.append(&sync_btn);
    let hf_sync_btn = Button::new();
    hf_sync_btn.set_label("hf sync");
    row5.append(&hf_sync_btn);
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
        BucketsWidgets {
            bucket_id,
            from_id,
            to_id,
            source,
            dest,
            include,
            exclude,
            filter_from,
            plan,
            apply,
            region,
            private_check,
            delete_check,
            ignore_times_check,
            ignore_sizes_check,
            dry_run_check,
            existing_check,
            ignore_existing_check,
            verbose_check,
            list_btn,
            info_btn,
            create_btn,
            delete_btn,
            move_btn,
            cp_btn,
            rm_btn,
            sync_btn,
            hf_sync_btn,
            status,
            result,
        },
    )
}

pub fn set_result(widgets: &BucketsWidgets, status: &str, text: &str) {
    widgets.status.set_text(status);
    widgets.result.set_text(text);
}

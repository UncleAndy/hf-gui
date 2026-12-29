//! Repo management page: create/delete/settings/files/branches/tags.

use gtk4::prelude::*;
use crate::ui::select::Select;
use gtk4::{Box, Button, CheckButton, Entry, Label, Orientation};

pub struct ReposWidgets {
    pub repo_id: Entry,
    pub to_id: Entry,
    pub repo_type: Select,
    pub space_sdk: Entry,
    pub region: Select,
    pub private: CheckButton,
    pub public: CheckButton,
    pub protected: CheckButton,
    pub exist_ok: CheckButton,
    pub gated: Select,
    pub patterns: Entry,
    pub revision: Entry,
    pub commit_message: Entry,
    pub commit_description: Entry,
    pub create_pr: CheckButton,
    pub branch: Entry,
    pub tag: Entry,
    pub create_btn: Button,
    pub duplicate_btn: Button,
    pub move_btn: Button,
    pub delete_btn: Button,
    pub settings_btn: Button,
    pub delete_files_btn: Button,
    pub branch_create_btn: Button,
    pub branch_delete_btn: Button,
    pub tag_create_btn: Button,
    pub tag_delete_btn: Button,
    pub tag_list_btn: Button,
    pub status: Label,
    pub result: Label,
}

pub fn build() -> (Box, ReposWidgets) {
    let root = Box::new(Orientation::Vertical, 8);
    root.set_margin_top(8);
    root.set_margin_bottom(8);
    root.set_margin_start(8);
    root.set_margin_end(8);

    let heading = Label::new(Some("Repositories"));
    heading.set_halign(gtk4::Align::Start);
    heading.add_css_class("title-3");
    root.append(&heading);

    let row1 = Box::new(Orientation::Horizontal, 8);
    let repo_id = Entry::new();
    repo_id.set_placeholder_text(Some("repo id: user/name"));
    repo_id.set_hexpand(true);
    row1.append(&repo_id);
    let repo_type = Select::new();
    for t in ["model", "dataset", "space"] {
        repo_type.append(Some(t), t);
    }
    repo_type.set_active_id(Some("model"));
    row1.append(repo_type.widget());
    let create_btn = Button::new();
    create_btn.set_label("create");
    row1.append(&create_btn);
    let delete_btn = Button::new();
    delete_btn.set_label("delete");
    delete_btn.add_css_class("destructive-action");
    row1.append(&delete_btn);
    let settings_btn = Button::new();
    settings_btn.set_label("settings");
    row1.append(&settings_btn);
    root.append(&row1);

    let row1b = Box::new(Orientation::Horizontal, 8);
    let to_id = Entry::new();
    to_id.set_placeholder_text(Some("to id (for duplicate/move): user/name"));
    to_id.set_hexpand(true);
    row1b.append(&to_id);
    let duplicate_btn = Button::new();
    duplicate_btn.set_label("duplicate");
    row1b.append(&duplicate_btn);
    let move_btn = Button::new();
    move_btn.set_label("move");
    move_btn.add_css_class("destructive-action");
    row1b.append(&move_btn);
    root.append(&row1b);

    let row2 = Box::new(Orientation::Horizontal, 8);
    let space_sdk = Entry::new();
    space_sdk.set_placeholder_text(Some("space-sdk (gradio/docker/...)"));
    row2.append(&space_sdk);
    let region = Select::new();
    region.append(Some(""), "region");
    region.append(Some("us"), "us");
    region.append(Some("eu"), "eu");
    region.set_active_id(Some(""));
    row2.append(region.widget());
    let private = CheckButton::with_label("private");
    row2.append(&private);
    let public = CheckButton::with_label("public");
    row2.append(&public);
    let protected = CheckButton::with_label("protected");
    row2.append(&protected);
    let exist_ok = CheckButton::with_label("exist-ok");
    row2.append(&exist_ok);
    let gated = Select::new();
    gated.append(Some(""), "gated");
    for v in ["auto", "manual", "false"] {
        gated.append(Some(v), v);
    }
    gated.set_active_id(Some(""));
    row2.append(gated.widget());
    root.append(&row2);

    let row3 = Box::new(Orientation::Horizontal, 8);
    let patterns = Entry::new();
    patterns.set_placeholder_text(Some("delete-files patterns (comma-separated)"));
    patterns.set_hexpand(true);
    row3.append(&patterns);
    let revision = Entry::new();
    revision.set_placeholder_text(Some("revision"));
    revision.set_width_chars(10);
    row3.append(&revision);
    let commit_message = Entry::new();
    commit_message.set_placeholder_text(Some("commit message"));
    row3.append(&commit_message);
    let commit_description = Entry::new();
    commit_description.set_placeholder_text(Some("commit description"));
    row3.append(&commit_description);
    let create_pr = CheckButton::with_label("create-pr");
    row3.append(&create_pr);
    let delete_files_btn = Button::new();
    delete_files_btn.set_label("delete-files");
    delete_files_btn.add_css_class("destructive-action");
    row3.append(&delete_files_btn);
    root.append(&row3);

    let row4 = Box::new(Orientation::Horizontal, 8);
    let branch = Entry::new();
    branch.set_placeholder_text(Some("branch name"));
    branch.set_hexpand(true);
    row4.append(&branch);
    let branch_create_btn = Button::new();
    branch_create_btn.set_label("branch create");
    row4.append(&branch_create_btn);
    let branch_delete_btn = Button::new();
    branch_delete_btn.set_label("branch delete");
    branch_delete_btn.add_css_class("destructive-action");
    row4.append(&branch_delete_btn);
    let tag = Entry::new();
    tag.set_placeholder_text(Some("tag name"));
    tag.set_hexpand(true);
    row4.append(&tag);
    let tag_create_btn = Button::new();
    tag_create_btn.set_label("tag create");
    row4.append(&tag_create_btn);
    let tag_delete_btn = Button::new();
    tag_delete_btn.set_label("tag delete");
    tag_delete_btn.add_css_class("destructive-action");
    row4.append(&tag_delete_btn);
    let tag_list_btn = Button::new();
    tag_list_btn.set_label("tag list");
    row4.append(&tag_list_btn);
    root.append(&row4);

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
        ReposWidgets {
            repo_id,
            to_id,
            repo_type,
            space_sdk,
            region,
            private,
            public,
            protected,
            exist_ok,
            gated,
            patterns,
            revision,
            commit_message,
            commit_description,
            create_pr,
            branch,
            tag,
            create_btn,
            duplicate_btn,
            move_btn,
            delete_btn,
            settings_btn,
            delete_files_btn,
            branch_create_btn,
            branch_delete_btn,
            tag_create_btn,
            tag_delete_btn,
            tag_list_btn,
            status,
            result,
        },
    )
}

pub fn set_result(widgets: &ReposWidgets, status: &str, text: &str) {
    widgets.status.set_text(status);
    widgets.result.set_text(text);
}

//! HF Cache and Auth page.

use gtk4::prelude::*;
use gtk4::{Box, Button, CheckButton, ComboBoxText, Entry, Label, Orientation, SpinButton};

pub struct CacheWidgets {
    pub cache_dir: Entry,
    pub filter: Entry,
    pub sort: ComboBoxText,
    pub limit: SpinButton,
    pub targets: Entry,
    pub dry_run: CheckButton,
    pub cache_revisions: CheckButton,
    pub cache_prune_btn: Button,
    pub verify_repo: Entry,
    pub verify_type: ComboBoxText,
    pub revision: Entry,
    pub local_dir: Entry,
    pub fail_missing: CheckButton,
    pub fail_extra: CheckButton,
    pub cache_ls_btn: Button,
    pub cache_rm_btn: Button,
    pub cache_verify_btn: Button,
    pub token_name: Entry,
    pub token: Entry,
    pub add_git: CheckButton,
    pub force: CheckButton,
    pub auth_list_btn: Button,
    pub auth_login_btn: Button,
    pub auth_logout_btn: Button,
    pub auth_switch_btn: Button,
    pub auth_whoami_btn: Button,
    pub auth_token_btn: Button,
    pub status: Label,
    pub result: Label,
}

pub fn build() -> (Box, CacheWidgets) {
    let root = Box::new(Orientation::Vertical, 8);
    root.set_margin_top(8);
    root.set_margin_bottom(8);
    root.set_margin_start(8);
    root.set_margin_end(8);

    let heading = Label::new(Some("Кэш HF и авторизация"));
    heading.set_halign(gtk4::Align::Start);
    heading.add_css_class("title-3");
    root.append(&heading);

    let row1 = Box::new(Orientation::Horizontal, 8);
    let cache_dir = Entry::new();
    cache_dir.set_placeholder_text(Some("cache-dir (необязательно)"));
    cache_dir.set_hexpand(true);
    row1.append(&cache_dir);
    let filter = Entry::new();
    filter.set_placeholder_text(Some("filter: size>1GB"));
    row1.append(&filter);
    let sort = ComboBoxText::new();
    sort.append(Some(""), "sort");
    for v in ["size", "name", "accessed", "modified", "size:desc", "name:desc"] {
        sort.append(Some(v), v);
    }
    sort.set_active_id(Some(""));
    row1.append(&sort);
    let limit = SpinButton::new(
        Some(&gtk4::Adjustment::new(30.0, 1.0, 500.0, 10.0, 50.0, 0.0)),
        1.0,
        0,
    );
    row1.append(&limit);
    let cache_ls_btn = Button::new();
    cache_ls_btn.set_label("cache ls");
    row1.append(&cache_ls_btn);
    root.append(&row1);

    let row2 = Box::new(Orientation::Horizontal, 8);
    let targets = Entry::new();
    targets.set_placeholder_text(Some("targets для rm (через запятую)"));
    targets.set_hexpand(true);
    row2.append(&targets);
    let dry_run = CheckButton::with_label("dry-run");
    dry_run.set_active(true);
    row2.append(&dry_run);
    let cache_revisions = CheckButton::with_label("--revisions");
    row2.append(&cache_revisions);
    let cache_rm_btn = Button::new();
    cache_rm_btn.set_label("cache rm");
    cache_rm_btn.add_css_class("destructive-action");
    row2.append(&cache_rm_btn);
    let cache_prune_btn = Button::new();
    cache_prune_btn.set_label("cache prune");
    cache_prune_btn.add_css_class("destructive-action");
    row2.append(&cache_prune_btn);
    root.append(&row2);

    let row3 = Box::new(Orientation::Horizontal, 8);
    let verify_repo = Entry::new();
    verify_repo.set_placeholder_text(Some("verify repo id"));
    verify_repo.set_hexpand(true);
    row3.append(&verify_repo);
    let verify_type = ComboBoxText::new();
    for t in ["model", "dataset", "space"] {
        verify_type.append(Some(t), t);
    }
    verify_type.set_active_id(Some("model"));
    row3.append(&verify_type);
    let revision = Entry::new();
    revision.set_placeholder_text(Some("revision"));
    revision.set_width_chars(10);
    row3.append(&revision);
    let local_dir = Entry::new();
    local_dir.set_placeholder_text(Some("local-dir"));
    row3.append(&local_dir);
    let cache_verify_btn = Button::new();
    cache_verify_btn.set_label("cache verify");
    row3.append(&cache_verify_btn);
    root.append(&row3);
    let row3b = Box::new(Orientation::Horizontal, 8);
    let fail_missing = CheckButton::with_label("fail-on-missing");
    row3b.append(&fail_missing);
    let fail_extra = CheckButton::with_label("fail-on-extra");
    row3b.append(&fail_extra);
    root.append(&row3b);

    let row4 = Box::new(Orientation::Horizontal, 8);
    let token_name = Entry::new();
    token_name.set_placeholder_text(Some("token name"));
    row4.append(&token_name);
    let token = Entry::new();
    token.set_placeholder_text(Some("HF token (для login)"));
    token.set_visibility(false);
    token.set_input_purpose(gtk4::InputPurpose::Password);
    token.set_hexpand(true);
    row4.append(&token);
    let add_git = CheckButton::with_label("add-to-git");
    row4.append(&add_git);
    let force = CheckButton::with_label("force");
    row4.append(&force);
    let auth_list_btn = Button::new();
    auth_list_btn.set_label("auth list");
    row4.append(&auth_list_btn);
    root.append(&row4);
    let row4b = Box::new(Orientation::Horizontal, 8);
    let auth_login_btn = Button::new();
    auth_login_btn.set_label("login");
    row4b.append(&auth_login_btn);
    let auth_logout_btn = Button::new();
    auth_logout_btn.set_label("logout");
    row4b.append(&auth_logout_btn);
    let auth_switch_btn = Button::new();
    auth_switch_btn.set_label("switch");
    row4b.append(&auth_switch_btn);
    let auth_whoami_btn = Button::new();
    auth_whoami_btn.set_label("whoami");
    row4b.append(&auth_whoami_btn);
    let auth_token_btn = Button::new();
    auth_token_btn.set_label("Показать токен");
    row4b.append(&auth_token_btn);
    root.append(&row4b);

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
        CacheWidgets {
            cache_dir,
            filter,
            sort,
            limit,
            targets,
            dry_run,
            cache_revisions,
            cache_prune_btn,
            verify_repo,
            verify_type,
            revision,
            local_dir,
            fail_missing,
            fail_extra,
            cache_ls_btn,
            cache_rm_btn,
            cache_verify_btn,
            token_name,
            token,
            add_git,
            force,
            auth_list_btn,
            auth_login_btn,
            auth_logout_btn,
            auth_switch_btn,
            auth_whoami_btn,
            auth_token_btn,
            status,
            result,
        },
    )
}

pub fn set_result(widgets: &CacheWidgets, status: &str, text: &str) {
    widgets.status.set_text(status);
    widgets.result.set_text(text);
}

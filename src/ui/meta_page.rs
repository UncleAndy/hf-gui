//! CLI meta page: diagnostics, update, skills and extensions.

use gtk4::prelude::*;
use gtk4::{Box, Button, CheckButton, Entry, Label, Orientation};

pub struct MetaWidgets {
    pub skill_name: Entry,
    pub skill_dest: Entry,
    pub skill_claude: CheckButton,
    pub skill_global: CheckButton,
    pub skill_force: CheckButton,
    pub ext_repo: Entry,
    pub ext_name: Entry,
    pub ext_query: Entry,
    pub env_btn: Button,
    pub version_btn: Button,
    pub update_btn: Button,
    pub skills_list_btn: Button,
    pub skills_add_btn: Button,
    pub skills_update_btn: Button,
    pub skills_preview_btn: Button,
    pub ext_list_btn: Button,
    pub ext_search_btn: Button,
    pub ext_install_btn: Button,
    pub ext_remove_btn: Button,
    pub status: Label,
    pub result: Label,
}

pub fn build() -> (Box, MetaWidgets) {
    let root = Box::new(Orientation::Vertical, 8);
    root.set_margin_top(8);
    root.set_margin_bottom(8);
    root.set_margin_start(8);
    root.set_margin_end(8);

    let heading = Label::new(Some("CLI: диагностика, skills, расширения"));
    heading.set_halign(gtk4::Align::Start);
    heading.add_css_class("title-3");
    root.append(&heading);

    let row1 = Box::new(Orientation::Horizontal, 8);
    let env_btn = Button::new();
    env_btn.set_label("hf env");
    row1.append(&env_btn);
    let version_btn = Button::new();
    version_btn.set_label("Версия");
    row1.append(&version_btn);
    let update_btn = Button::new();
    update_btn.set_label("Обновить CLI");
    row1.append(&update_btn);
    root.append(&row1);

    let row2 = Box::new(Orientation::Horizontal, 8);
    let skill_name = Entry::new();
    skill_name.set_placeholder_text(Some("skill name (необязательно)"));
    skill_name.set_hexpand(true);
    row2.append(&skill_name);
    let skill_dest = Entry::new();
    skill_dest.set_placeholder_text(Some("--dest"));
    skill_dest.set_width_chars(14);
    row2.append(&skill_dest);
    let skill_claude = CheckButton::with_label("--claude");
    row2.append(&skill_claude);
    let skill_global = CheckButton::with_label("--global");
    row2.append(&skill_global);
    let skill_force = CheckButton::with_label("--force");
    row2.append(&skill_force);
    root.append(&row2);
    let row2b = Box::new(Orientation::Horizontal, 8);
    let skills_list_btn = Button::new();
    skills_list_btn.set_label("skills list");
    row2b.append(&skills_list_btn);
    let skills_add_btn = Button::new();
    skills_add_btn.set_label("skills add");
    row2b.append(&skills_add_btn);
    let skills_update_btn = Button::new();
    skills_update_btn.set_label("skills update");
    row2b.append(&skills_update_btn);
    let skills_preview_btn = Button::new();
    skills_preview_btn.set_label("skills preview");
    row2b.append(&skills_preview_btn);
    root.append(&row2b);

    let row3 = Box::new(Orientation::Horizontal, 8);
    let ext_repo = Entry::new();
    ext_repo.set_placeholder_text(Some("extensions repo: OWNER/hf-name"));
    ext_repo.set_hexpand(true);
    row3.append(&ext_repo);
    let ext_name = Entry::new();
    ext_name.set_placeholder_text(Some("extension name"));
    ext_name.set_width_chars(16);
    row3.append(&ext_name);
    let ext_query = Entry::new();
    ext_query.set_placeholder_text(Some("поиск расширений"));
    ext_query.set_width_chars(16);
    row3.append(&ext_query);
    root.append(&row3);
    let row3b = Box::new(Orientation::Horizontal, 8);
    let ext_list_btn = Button::new();
    ext_list_btn.set_label("extensions list");
    row3b.append(&ext_list_btn);
    let ext_search_btn = Button::new();
    ext_search_btn.set_label("extensions search");
    row3b.append(&ext_search_btn);
    let ext_install_btn = Button::new();
    ext_install_btn.set_label("install");
    row3b.append(&ext_install_btn);
    let ext_remove_btn = Button::new();
    ext_remove_btn.set_label("remove");
    ext_remove_btn.add_css_class("destructive-action");
    row3b.append(&ext_remove_btn);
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
        MetaWidgets {
            skill_name,
            skill_dest,
            skill_claude,
            skill_global,
            skill_force,
            ext_repo,
            ext_name,
            ext_query,
            env_btn,
            version_btn,
            update_btn,
            skills_list_btn,
            skills_add_btn,
            skills_update_btn,
            skills_preview_btn,
            ext_list_btn,
            ext_search_btn,
            ext_install_btn,
            ext_remove_btn,
            status,
            result,
        },
    )
}

pub fn set_result(widgets: &MetaWidgets, status: &str, text: &str) {
    widgets.status.set_text(status);
    widgets.result.set_text(text);
}

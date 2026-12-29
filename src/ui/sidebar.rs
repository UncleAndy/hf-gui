//! Sidebar navigation: app pages grouped by purpose with tooltips.

use std::cell::Cell;

use gtk4::prelude::*;
use gtk4::{Box, Button, Orientation, ScrolledWindow, Stack};

/// (label, page name, tooltip)
fn top_item(page: &str) -> (&'static str, &'static str, &'static str) {
    match page {
        "catalog" => (
            "Catalog",
            "catalog",
            "Local library: browse storage folders, downloaded models and their files.",
        ),
        "search" => (
            "Search",
            "search",
            "Search Hugging Face models, datasets and spaces with filters.",
        ),
        "downloads" => (
            "Downloads",
            "downloads",
            "Download queue and history: progress, pause, resume and cancel.",
        ),
        "uploads" => (
            "Uploads",
            "uploads",
            "Upload files or large folders to a repository (commit or resumable).",
        ),
        _ => ("", "", ""),
    }
}

fn grouped_items(group: &str) -> Vec<(&'static str, &'static str, &'static str)> {
    match group {
        "HUB" => vec![
            (
                "Datasets",
                "datasets",
                "Dataset tools: leaderboard, parquet files and DuckDB SQL queries.",
            ),
            (
                "Spaces",
                "spaces",
                "Space tools: logs, pause/restart, settings, hot-reload, secrets and volumes.",
            ),
            (
                "Collections",
                "collections",
                "Create and curate collections of models, datasets, spaces and papers.",
            ),
            (
                "Webhooks",
                "webhooks",
                "Manage webhook subscriptions for repository and discussion events.",
            ),
            (
                "Papers",
                "papers",
                "Browse, search and read Hugging Face daily papers.",
            ),
        ],
        "INFRASTRUCTURE" => vec![
            (
                "Jobs",
                "jobs",
                "HF Jobs: run jobs and UV scripts, inspect logs, schedule and cancel.",
            ),
            (
                "Endpoints",
                "endpoints",
                "Manage Inference Endpoints: deploy, update, pause, resume and delete.",
            ),
            (
                "Buckets",
                "buckets",
                "Bucket storage operations and local/bucket synchronization.",
            ),
        ],
        "LOCAL & ACCOUNT" => vec![
            (
                "Cache",
                "cache",
                "HF cache browser (list, remove, prune, verify) and account tokens.",
            ),
            (
                "Repositories",
                "repos",
                "Repository administration: create, delete, settings, branches and tags.",
            ),
        ],
        "SYSTEM" => vec![(
            "CLI",
            "meta",
            "CLI diagnostics, version/update, skills and extensions.",
        )],
        _ => Vec::new(),
    }
}

/// Build sidebar navigation. Each button switches the stack page.
pub fn build(stack: &Stack) -> Box {
    install_css();
    let bar = Box::new(Orientation::Vertical, 6);
    bar.set_size_request(120, -1);
    bar.add_css_class("sidebar");

    let title = gtk4::Label::new(Some("HF GUI"));
    title.set_halign(gtk4::Align::Start);
    title.set_margin_top(10);
    title.set_margin_start(12);
    title.add_css_class("sidebar-title");
    bar.append(&title);

    let list = Box::new(Orientation::Vertical, 2);
    list.set_margin_start(0);
    list.set_margin_end(0);

    // Top-level workspace items first.
    for page in ["catalog", "search", "downloads", "uploads"] {
        let (label, page_name, tip) = top_item(page);
        append_item(&list, stack, label, page_name, tip);
    }

    for group in ["HUB", "INFRASTRUCTURE", "LOCAL & ACCOUNT", "SYSTEM"] {
        let header = gtk4::Label::new(Some(group));
        header.set_halign(gtk4::Align::Start);
        header.set_margin_top(8);
        header.set_margin_start(12);
        header.add_css_class("sidebar-section");
        list.append(&header);
        for (label, page_name, tip) in grouped_items(group) {
            append_item(&list, stack, label, page_name, tip);
        }
    }

    // Settings stays last.
    append_item(
        &list,
        stack,
        "Settings",
        "settings",
        "Application settings: storage directory, token, concurrency and subdirectory behavior.",
    );

    let scrolled = ScrolledWindow::new();
    scrolled.set_hexpand(true);
    scrolled.set_vexpand(true);
    scrolled.set_policy(gtk4::PolicyType::Never, gtk4::PolicyType::Automatic);
    scrolled.set_child(Some(&list));
    bar.append(&scrolled);

    bar
}

fn append_item(list: &Box, stack: &Stack, label: &str, page_name: &str, tip: &str) {
    let btn = Button::new();
    btn.set_label(label);
    btn.set_halign(gtk4::Align::Fill);
    btn.set_hexpand(true);
    btn.add_css_class("sidebar-button");
    btn.set_tooltip_text(Some(tip));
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
    list.append(&btn);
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
.sidebar-section {
  font-size: 0.78em;
  font-weight: 600;
  opacity: 0.6;
  letter-spacing: 0.04em;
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

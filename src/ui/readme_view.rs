//! Окно с README модели: полноценный HTML в WebKitGTK, изменяемый размер.

use gtk4::gio;
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use webkit6::prelude::*;

/// Показать README в отдельном изменяемом окне. `repo_id` — `org/model`,
/// `html` — самодостаточный HTML-документ из `crate::md::markdown_to_html`.
pub fn show(parent: &adw::ApplicationWindow, repo_id: &str, html: &str) {
    let base_uri = format!("https://huggingface.co/{repo_id}/resolve/main/");

    let window = adw::Window::builder()
        .title(format!("README — {repo_id}"))
        .default_width(900)
        .default_height(720)
        .build();
    window.set_resizable(true);
    window.set_size_request(360, 260);
    window.set_transient_for(Some(parent));
    window.set_application(parent.application().as_ref());

    let header = adw::HeaderBar::new();
    let title_widget = adw::WindowTitle::new(&format!("README — {repo_id}"), "");
    header.set_title_widget(Some(&title_widget));

    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&header);

    let webview = webkit6::WebView::new();
    if let Some(settings) = webkit6::prelude::WebViewExt::settings(&webview) {
        settings.set_enable_javascript(false);
        settings.set_enable_javascript_markup(false);
        settings.set_enable_developer_extras(false);
        settings.set_allow_file_access_from_file_urls(false);
        settings.set_allow_universal_access_from_file_urls(false);
        settings.set_enable_write_console_messages_to_stdout(false);
    }
    webview.set_hexpand(true);
    webview.set_vexpand(true);

    // Тёмная тема: class="dark" на <html> переключает CSS-переменные.
    let html_owned;
    let html_ref = if adw::StyleManager::default().is_dark() {
        html_owned = html.replacen("<html", "<html class=\"dark\"", 1);
        html_owned.as_str()
    } else {
        html
    };

    // Клики по ссылкам — во внешний браузер; якоря внутри документа остаются.
    let window_for_nav = window.clone();
    let base_for_nav = base_uri.clone();
    webview.connect_decide_policy(move |_view, decision, decision_type| {
        if decision_type != webkit6::PolicyDecisionType::NavigationAction {
            return false;
        }
        let Some(nav) = decision.downcast_ref::<webkit6::NavigationPolicyDecision>() else {
            return false;
        };
        let Some(action) = nav.navigation_action() else {
            return false;
        };
        if action.navigation_type() != webkit6::NavigationType::LinkClicked {
            return false;
        }
        let Some(uri) = action.request().and_then(|r| r.uri()).map(|u| u.to_string()) else {
            return false;
        };
        if is_in_page_anchor(&base_for_nav, &uri) {
            return false;
        }
        decision.ignore();
        if uri.starts_with("http://") || uri.starts_with("https://") || uri.starts_with("mailto:") {
            let launcher = gtk4::UriLauncher::new(&uri);
            launcher.launch(Some(&window_for_nav), None::<&gio::Cancellable>, |_| {});
        }
        true
    });

    webview.load_html(html_ref, Some(&base_uri));

    toolbar.set_content(Some(&webview));
    window.set_content(Some(&toolbar));
    window.present();
}

fn is_in_page_anchor(base_uri: &str, uri: &str) -> bool {
    match uri.split_once('#') {
        Some((prefix, _)) => prefix == base_uri || prefix == base_uri.trim_end_matches('/'),
        None => false,
    }
}

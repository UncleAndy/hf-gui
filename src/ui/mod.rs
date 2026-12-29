//! Страницы и виджеты интерфейса.

pub mod catalog_page;
pub mod downloads_page;
pub mod search_page;
pub mod readme_view;
pub mod repo_page;
pub mod settings_page;
pub mod sidebar;
pub mod status_bar;
pub mod subdir_dialog;
pub mod token_dialog;
pub mod uploads_page;

use gtk4::prelude::*;

/// Навесить на виджет обработчик двойного щелчка левой кнопкой мыши.
pub fn on_double_click<W: IsA<gtk4::Widget>, F: Fn() + 'static>(widget: &W, action: F) {
    let gesture = gtk4::GestureClick::new();
    gesture.set_button(1);
    gesture.connect_pressed(move |_, n_press, _, _| {
        if n_press == 2 {
            action();
        }
    });
    widget.add_controller(gesture);
}
pub mod datasets_page;
pub mod spaces_page;
pub mod collections_page;
pub mod webhooks_page;
pub mod papers_page;
pub mod jobs_page;
pub mod endpoints_page;
pub mod buckets_page;
pub mod meta_page;
pub mod cache_page;
pub mod repos_page;
pub mod widgets;
pub mod select;

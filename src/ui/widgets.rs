//! Small shared UI helpers used across pages.

use gtk4::prelude::*;

/// Ask for confirmation in a modal AlertDialog.
/// `on_yes` runs only when the user presses the affirmative button.
pub fn confirm_dialog<F, W>(parent: &W, title: &str, detail: &str, on_yes: F)
where
    F: FnOnce() + 'static,
    W: IsA<gtk4::Window>,
{
    let dialog = gtk4::AlertDialog::builder()
        .message(title)
        .detail(detail)
        .buttons(["Cancel", "Yes"])
        .cancel_button(0)
        .default_button(1)
        .build();
    dialog.choose(Some(parent), None::<&gtk4::gio::Cancellable>, move |res| {
        if let Ok(1) = res {
            on_yes();
        }
    });
}

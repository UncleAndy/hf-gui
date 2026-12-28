//! Статус-бар: версия hf, авторизация, каталог, активные загрузки.

use gtk4::prelude::*;
use gtk4::{Box, Label};
use std::cell::RefCell;
use std::rc::Rc;

use crate::state::{AppCtx, AuthState, HfStatus};

// Строится один раз; переопределяется каждые ~200 мс.
// AppCtx сохраняет ссылки на Label-ы для обновления.

pub fn build() -> (Box, Rc<RefCell<Labels>>) {
    let bar = Box::new(gtk4::Orientation::Horizontal, 12);
    bar.add_css_class("hf-gui-statusbar");
    bar.set_size_request(-1, 34);

    let left = Label::new(Some("hf: проверяется…"));
    left.set_halign(gtk4::Align::Start);

    let right = Label::new(Some(""));
    right.set_halign(gtk4::Align::End);
    right.set_hexpand(true);
    right.set_wrap(true);

    bar.append(&left);
    bar.append(&right);

    let labels = Rc::new(RefCell::new(Labels { left, right }));

    (bar, labels)
}

pub struct Labels {
    pub left: Label,
    pub right: Label,
}

/// Обновить статус-бар по текущему состоянию (вызывается каждые ~200 мс).
pub fn refresh(ctx: &AppCtx, labels: &Rc<RefCell<Labels>>) {
    let l = labels.borrow();
    let hf_text = match &ctx.state.hf_status {
        HfStatus::Unknown => "hf: проверяется…".to_string(),
        HfStatus::Missing => "hf: не найден".to_string(),
        HfStatus::Found { version } => format!("hf: {}", version),
        HfStatus::Error(e) => format!("hf: {}", e),
    };
    let auth_text = match &ctx.state.auth {
        AuthState::Unknown => "auth: проверяется…".to_string(),
        AuthState::Authenticated(u) => format!("auth: {}", u),
        AuthState::NotAuthenticated => "auth: не авторизован".to_string(),
        AuthState::Error(_) => "auth: ошибка проверки".to_string(),
    };
    let dir = ctx
        .state
        .effective_cache_dir()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|| "стандартный".to_string());
    let inflight = ctx.download_manager.running_len() + ctx.download_manager.queued_len();

    l.left.set_text(&hf_text);
    l.right.set_text(&format!("{} • кэш: {} • загрузки: {}  ", auth_text, dir, inflight));
}

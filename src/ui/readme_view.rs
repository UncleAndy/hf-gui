//! Окно с README модели: нативная отрисовка Markdown GTK-виджетами.
//!
//! Окно открывается сразу после щелчка: пока README скачивается, по центру
//! показывается крутилка; затем блоки рисуются порциями (окно не блокируется).
//! Картинки скачиваются в фоновом потоке (`ureq`) и масштабируются по ширине.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::io::Read;
use std::rc::Rc;
use std::sync::mpsc;
use std::time::Duration;

use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;

use crate::md::{Alert, Alignment, Block, Inline, Style};

thread_local! {
    static WINDOWS: RefCell<HashMap<String, Rc<ReadmeWindow>>> = RefCell::new(HashMap::new());
}

struct ReadmeWindow {
    window: adw::Window,
    stack: gtk4::Stack,
    content: gtk4::Box,
    error_page: adw::StatusPage,
    spinner: gtk4::Spinner,
    ctx: ImageCtx,
    queue: RefCell<VecDeque<Block>>,
    generation: Cell<u64>,
}

/// Открыть окно README сразу (с крутилкой) — содержимое придёт позже.
pub fn show_loading(parent: &adw::ApplicationWindow, repo_id: &str) {
    if let Some(handle) = lookup(repo_id) {
        handle.window.present();
        handle.stack.set_visible_child_name("loading");
        handle.spinner.start();
        return;
    }
    install_css();

    let title = format!("README — {repo_id}");
    let window = adw::Window::builder()
        .title(&title)
        .default_width(900)
        .default_height(720)
        .build();
    window.set_resizable(true);
    window.set_size_request(360, 260);
    window.set_transient_for(Some(parent));
    window.set_application(parent.application().as_ref());

    let header = adw::HeaderBar::new();
    header.set_title_widget(Some(&adw::WindowTitle::new(&title, "")));
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&header);

    let stack = gtk4::Stack::new();
    stack.set_transition_type(gtk4::StackTransitionType::Crossfade);

    let loading = gtk4::Box::new(gtk4::Orientation::Vertical, 12);
    loading.set_halign(gtk4::Align::Center);
    loading.set_valign(gtk4::Align::Center);
    loading.set_hexpand(true);
    loading.set_vexpand(true);
    let spinner = gtk4::Spinner::new();
    spinner.set_size_request(32, 32);
    spinner.start();
    let loading_label = gtk4::Label::new(Some("Загрузка README…"));
    loading_label.add_css_class("dim-label");
    loading.append(&spinner);
    loading.append(&loading_label);
    stack.add_named(&loading, Some("loading"));

    let content = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    content.add_css_class("md-content");
    content.set_halign(gtk4::Align::Fill);
    let scrolled = gtk4::ScrolledWindow::new();
    scrolled.set_hexpand(true);
    scrolled.set_vexpand(true);
    scrolled.set_hscrollbar_policy(gtk4::PolicyType::Never);
    content.set_hexpand(true);
    scrolled.set_child(Some(&content));
    stack.add_named(&scrolled, Some("content"));

    let error_page = adw::StatusPage::builder()
        .icon_name("dialog-error-symbolic")
        .title("README недоступен")
        .build();
    error_page.set_vexpand(true);
    stack.add_named(&error_page, Some("error"));

    let (tx, rx) = mpsc::channel::<ImageMsg>();
    let ctx = ImageCtx {
        tx,
        slots: Rc::new(RefCell::new(HashMap::new())),
        next_id: Rc::new(Cell::new(0)),
        content: content.clone(),
    };

    let handle = Rc::new(ReadmeWindow {
        window: window.clone(),
        stack: stack.clone(),
        content,
        error_page,
        spinner,
        ctx,
        queue: RefCell::new(VecDeque::new()),
        generation: Cell::new(0),
    });
    WINDOWS.with(|windows| {
        windows.borrow_mut().insert(repo_id.to_string(), handle.clone());
    });

    // Крестик окна: убираем окно из реестра ДО destroy, иначе сильная
    // ссылка ReadmeWindow на окно не даёт ему финализироваться и закрыться.
    let key_close = repo_id.to_string();
    window.connect_close_request(move |_| {
        let _ = WINDOWS.try_with(|windows| {
            windows.borrow_mut().remove(&key_close);
        });
        gtk4::glib::Propagation::Proceed
    });

    let key = repo_id.to_string();
    window.connect_destroy(move |_| {
        // При выходе приложения TLS-реестр уже может быть разрушен —
        // обращение к нему в этот момент паникует, поэтому try_with.
        let _ = WINDOWS.try_with(|windows| {
            windows.borrow_mut().remove(&key);
        });
    });

    // Масштаб отображения README: Ctrl+Plus / Ctrl+Minus / Ctrl+0.
    apply_zoom(&handle.content, DEFAULT_ZOOM);
    let zoom_state = Rc::new(Cell::new(DEFAULT_ZOOM));
    let zoom_content = handle.content.clone();
    let key_controller = gtk4::EventControllerKey::new();
    key_controller.set_propagation_phase(gtk4::PropagationPhase::Capture);
    key_controller.connect_key_pressed(move |_, keyval, _, state| {
        if !state.contains(gtk4::gdk::ModifierType::CONTROL_MASK) {
            return gtk4::glib::Propagation::Proceed;
        }
        let current = zoom_state.get();
        let next = match keyval {
            gtk4::gdk::Key::plus | gtk4::gdk::Key::equal | gtk4::gdk::Key::KP_Add => {
                Some((current + 1).min(MAX_ZOOM))
            }
            gtk4::gdk::Key::minus | gtk4::gdk::Key::KP_Subtract => {
                Some(current.saturating_sub(1))
            }
            gtk4::gdk::Key::_0 => Some(DEFAULT_ZOOM),
            _ => None,
        };
        match next {
            Some(next) => {
                if next != current {
                    zoom_state.set(next);
                    apply_zoom(&zoom_content, next);
                }
                gtk4::glib::Propagation::Stop
            }
            None => gtk4::glib::Propagation::Proceed,
        }
    });
    window.add_controller(key_controller);

    // При изменении ширины зоны текста пересчитываем размеры крупных картинок.
    let slots_for_notify = handle.ctx.slots.clone();
    let content_for_notify = handle.content.clone();
    handle.content.connect_notify_local(Some("width"), move |_, _| {
        rescale_all(&slots_for_notify, content_for_notify.width());
    });

    // Подставляем скачанные картинки в GTK-потоке.
    let slots = handle.ctx.slots.clone();
    let ctx_for_images = handle.ctx.clone();
    let window_weak = window.downgrade();
    gtk4::glib::timeout_add_local(Duration::from_millis(120), move || {
        if window_weak.upgrade().is_none() {
            return gtk4::glib::ControlFlow::Break;
        }
        loop {
            match rx.try_recv() {
                Ok(msg) => apply_image(msg, &slots, &ctx_for_images),
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    return gtk4::glib::ControlFlow::Break;
                }
            }
        }
        gtk4::glib::ControlFlow::Continue
    });

    attach_content_margins(&window, &handle.content);

    stack.set_visible_child_name("loading");
    toolbar.set_content(Some(&stack));
    window.set_content(Some(&toolbar));
    window.present();
}

/// Ширина зоны контента README = 95% ширины окна (по 2.5% с боков),
/// пересчитывается при изменении размера окна (notify::width у GdkSurface).
fn attach_content_margins(window: &adw::Window, content: &gtk4::Box) {
    let content = content.clone();
    let attached = Rc::new(Cell::new(false));
    window.connect_map(move |window| {
        if attached.get() {
            return;
        }
        let Some(surface) = window.surface() else {
            return;
        };
        attached.set(true);
        let content = content.clone();
        apply_content_margins(&content, surface.width());
        surface.connect_notify_local(Some("width"), move |surface, _| {
            apply_content_margins(&content, surface.width());
        });
    });
}

fn apply_content_margins(content: &gtk4::Box, window_width: i32) {
    let margin = ((window_width.max(1) as f32) * 0.025).round() as i32;
    content.set_margin_start(margin);
    content.set_margin_end(margin);
}

const DEFAULT_ZOOM: usize = 3;
const MAX_ZOOM: usize = 7;

fn apply_zoom(content: &gtk4::Box, level: usize) {
    for i in 0..=MAX_ZOOM {
        content.remove_css_class(&format!("md-zoom-{i}"));
    }
    content.add_css_class(&format!("md-zoom-{level}"));
}

/// Показать разобранный README в уже открытом окне (блоки рисуются порциями).
pub fn set_markdown(repo_id: &str, blocks: &[Block]) {
    let Some(handle) = lookup(repo_id) else {
        return;
    };
    handle.spinner.stop();
    while let Some(child) = handle.content.first_child() {
        handle.content.remove(&child);
    }
    handle.generation.set(handle.generation.get() + 1);
    let generation = handle.generation.get();
    {
        let mut queue = handle.queue.borrow_mut();
        queue.clear();
        queue.extend(blocks.iter().cloned());
    }
    handle.stack.set_visible_child_name("content");

    // Первая порция — сразу, остальное — порциями по таймеру.
    render_chunk(&handle, 8);
    // После раскладки уточняем ширину зоны текста (до неё width() == 0).
    let weak_layout = Rc::downgrade(&handle);
    gtk4::glib::timeout_add_local_once(Duration::from_millis(60), move || {
        if let Some(handle) = weak_layout.upgrade() {
            rescale_all(&handle.ctx.slots, handle.content.width());
        }
    });
    if handle.queue.borrow().is_empty() {
        return;
    }
    let weak = Rc::downgrade(&handle);
    gtk4::glib::timeout_add_local(Duration::from_millis(16), move || {
        let Some(handle) = weak.upgrade() else {
            return gtk4::glib::ControlFlow::Break;
        };
        if handle.generation.get() != generation {
            return gtk4::glib::ControlFlow::Break;
        }
        render_chunk(&handle, 8);
        if handle.queue.borrow().is_empty() {
            gtk4::glib::ControlFlow::Break
        } else {
            gtk4::glib::ControlFlow::Continue
        }
    });
}

/// Показать ошибку загрузки в уже открытом окне.
pub fn set_error(repo_id: &str, message: &str) {
    let Some(handle) = lookup(repo_id) else {
        return;
    };
    handle.spinner.stop();
    handle.error_page.set_description(Some(message));
    handle.stack.set_visible_child_name("error");
}

fn lookup(repo_id: &str) -> Option<Rc<ReadmeWindow>> {
    WINDOWS
        .try_with(|windows| windows.borrow().get(repo_id).cloned())
        .ok()
        .flatten()
}

fn render_chunk(handle: &ReadmeWindow, limit: usize) {
    for _ in 0..limit {
        let block = handle.queue.borrow_mut().pop_front();
        let Some(block) = block else { break };
        let widget = render_block(&block, &handle.ctx, 0);
        handle.content.append(&widget);
    }
}

fn render_blocks(container: &gtk4::Box, blocks: &[Block], ctx: &ImageCtx, depth: u32) {
    for block in blocks {
        let widget = render_block(block, ctx, depth);
        container.append(&widget);
    }
}

fn render_block(block: &Block, ctx: &ImageCtx, depth: u32) -> gtk4::Widget {
    match block {
        Block::Heading { level, runs } => heading_widget(*level, runs),
        Block::Paragraph(runs) => paragraph_widget(runs, ctx),
        Block::Code { text, .. } => code_widget(text),
        Block::Quote { alert, blocks } => quote_widget(*alert, blocks, ctx, depth),
        Block::List {
            ordered,
            start,
            items,
        } => list_widget(*ordered, *start, items, ctx, depth),
        Block::Table {
            alignments,
            header,
            rows,
        } => table_widget(alignments, header, rows),
        Block::Rule => rule_widget(),
    }
}

fn text_label(markup: &str) -> gtk4::Label {
    let label = gtk4::Label::new(None);
    label.set_markup(markup);
    label.set_wrap(true);
    label.set_wrap_mode(gtk4::pango::WrapMode::WordChar);
    label.set_xalign(0.0);
    label.set_yalign(0.0);
    label.set_selectable(true);
    label.connect_activate_link(|_, uri| {
        open_uri(uri);
        gtk4::glib::Propagation::Stop
    });
    label
}

fn link_label(markup: &str) -> gtk4::Label {
    let label = text_label(markup);
    label.set_selectable(false);
    label
}

fn heading_widget(level: u8, runs: &[Inline]) -> gtk4::Widget {
    let label = text_label(&inline_markup(runs));
    let class = match level {
        1 => "md-h1",
        2 => "md-h2",
        3 => "md-h3",
        4 => "md-h4",
        5 => "md-h5",
        _ => "md-h6",
    };
    label.add_css_class(class);
    label.set_margin_top(if level <= 2 { 18 } else { 12 });
    label.set_margin_bottom(6);
    label.upcast()
}

fn paragraph_widget(runs: &[Inline], ctx: &ImageCtx) -> gtk4::Widget {
    if let Some(images) = image_only(runs) {
        if images.len() == 1 {
            let (alt, url) = images[0];
            let wrapper = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
            wrapper.set_hexpand(true);
            wrapper.set_margin_bottom(10);
            wrapper.append(&image_widget(alt, url, ctx, ImagePlacement::Standalone));
            return wrapper.upcast();
        }
        // Много картинок: каждая начинает отдельной строкой; мелкие
        // собираются в общий ряд (FlowBox), крупные остаются на всю ширину.
        let wrapper = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        wrapper.set_hexpand(true);
        wrapper.set_margin_bottom(10);
        let group = Rc::new(ImageGroup {
            column: wrapper.clone(),
            flow: RefCell::new(None),
        });
        for (alt, url) in images {
            let _ = image_widget(alt, url, ctx, ImagePlacement::Grouped(group.clone()));
        }
        return wrapper.upcast();
    }

    let has_image = runs.iter().any(|run| matches!(run, Inline::Image { .. }));
    if !has_image {
        let label = label_widget(runs);
        return label.upcast();
    }

    // Смешанный абзац: текст и картинки. Каждая картинка — отдельной
    // строкой; крупные растягиваются по ширине текста, мелкие — натурально.
    let column = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    column.set_hexpand(true);
    column.set_margin_bottom(10);
    let mut text_runs: Vec<Inline> = Vec::new();
    for run in runs {
        match run {
            Inline::Image { alt, url } => {
                flush_text(&column, &mut text_runs);
                column.append(&image_widget(alt, url, ctx, ImagePlacement::Standalone));
            }
            other => text_runs.push(other.clone()),
        }
    }
    flush_text(&column, &mut text_runs);
    column.upcast()
}

fn flush_text(column: &gtk4::Box, runs: &mut Vec<Inline>) {
    if runs.is_empty() {
        return;
    }
    let markup = inline_markup(runs);
    runs.clear();
    if markup.trim().is_empty() {
        return;
    }
    let label = text_label(&markup);
    label.set_margin_bottom(6);
    column.append(&label);
}

fn label_widget(runs: &[Inline]) -> gtk4::Label {
    let label = text_label(&inline_markup(runs));
    label.set_margin_bottom(10);
    label
}

fn code_widget(text: &str) -> gtk4::Widget {
    let label = text_label(&format!("<tt>{}</tt>", escape(text)));
    label.add_css_class("md-code");
    label.set_margin_bottom(12);
    label.upcast()
}

fn quote_widget(
    alert: Option<Alert>,
    blocks: &[Block],
    ctx: &ImageCtx,
    depth: u32,
) -> gtk4::Widget {
    let quote = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    quote.add_css_class("md-quote");
    quote.set_margin_bottom(10);
    if let Some(alert) = alert {
        let label = text_label(&format!(
            "<span weight=\"bold\">{}</span>",
            alert_title(alert)
        ));
        label.set_margin_bottom(4);
        quote.append(&label);
    }
    render_blocks(&quote, blocks, ctx, depth);
    quote.upcast()
}

fn alert_title(alert: Alert) -> &'static str {
    match alert {
        Alert::Note => "Примечание",
        Alert::Tip => "Совет",
        Alert::Important => "Важно",
        Alert::Warning => "Внимание",
        Alert::Caution => "Осторожно",
    }
}

fn list_widget(
    ordered: bool,
    start: u64,
    items: &[Vec<Block>],
    ctx: &ImageCtx,
    depth: u32,
) -> gtk4::Widget {
    let list = gtk4::Box::new(gtk4::Orientation::Vertical, 4);
    list.set_margin_bottom(10);
    if depth > 0 {
        list.set_margin_start(16);
    }
    for (index, item) in items.iter().enumerate() {
        let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        let marker = gtk4::Label::new(None);
        if ordered {
            marker.set_text(&format!("{}.", start + index as u64));
        } else {
            marker.set_text("•");
        }
        marker.set_xalign(1.0);
        marker.set_yalign(0.0);
        marker.set_width_chars(3);
        marker.add_css_class("md-marker");

        let body = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        body.set_hexpand(true);
        render_blocks(&body, item, ctx, depth + 1);

        row.append(&marker);
        row.append(&body);
        list.append(&row);
    }
    list.upcast()
}

fn table_widget(
    alignments: &[Alignment],
    header: &[Vec<Inline>],
    rows: &[Vec<Vec<Inline>>],
) -> gtk4::Widget {
    let grid = gtk4::Grid::new();
    grid.set_column_spacing(0);
    grid.set_row_spacing(0);
    grid.set_column_homogeneous(false);
    grid.set_hexpand(true);

    for (column, cell) in header.iter().enumerate() {
        let label = table_cell(cell, alignments.get(column), true);
        grid.attach(&label, column as i32, 0, 1, 1);
    }
    for (row_index, row) in rows.iter().enumerate() {
        for (column, cell) in row.iter().enumerate() {
            let label = table_cell(cell, alignments.get(column), false);
            grid.attach(&label, column as i32, row_index as i32 + 1, 1, 1);
        }
    }

    // Широкая таблица прокручивается по горизонтали, а не сжимает колонки.
    let scrolled = gtk4::ScrolledWindow::new();
    scrolled.set_policy(gtk4::PolicyType::Automatic, gtk4::PolicyType::Never);
    scrolled.set_propagate_natural_height(true);
    scrolled.set_hexpand(true);
    scrolled.set_child(Some(&grid));

    let wrapper = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    wrapper.set_margin_bottom(12);
    wrapper.append(&scrolled);
    wrapper.upcast()
}

fn table_cell(runs: &[Inline], alignment: Option<&Alignment>, head: bool) -> gtk4::Label {
    let label = text_label(&inline_markup(runs));
    label.set_wrap(false);
    label.set_hexpand(true);
    label.set_valign(gtk4::Align::Start);
    label.set_xalign(match alignment {
        Some(Alignment::Center) => 0.5,
        Some(Alignment::Right) => 1.0,
        _ => 0.0,
    });
    label.add_css_class("md-cell");
    if head {
        label.add_css_class("md-cell-head");
    }
    label
}

fn rule_widget() -> gtk4::Widget {
    let line = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    line.add_css_class("md-rule");
    line.set_height_request(1);
    line.set_margin_top(12);
    line.set_margin_bottom(12);
    line.upcast()
}

fn inline_markup(runs: &[Inline]) -> String {
    let mut out = String::new();
    for run in runs {
        match run {
            Inline::Text { text, style } => out.push_str(&styled_text(text, style)),
            Inline::Link { runs, url } => out.push_str(&format!(
                "<a href=\"{}\">{}</a>",
                escape_attr(url),
                inline_markup(runs)
            )),
            Inline::Image { alt, url } => {
                let alt = if alt.trim().is_empty() {
                    "картинка"
                } else {
                    alt.trim()
                };
                out.push_str(&format!(
                    "<a href=\"{}\">[{}]</a>",
                    escape_attr(url),
                    escape(alt)
                ));
            }
            Inline::Task(done) => out.push_str(if *done { "☑ " } else { "☐ " }),
            Inline::SoftBreak => out.push(' '),
            Inline::HardBreak => out.push('\n'),
        }
    }
    out
}

fn styled_text(text: &str, style: &Style) -> String {
    let escaped = escape(text);
    if style.code {
        return format!("<tt>{escaped}</tt>");
    }
    let mut out = escaped;
    if style.bold {
        out = format!("<b>{out}</b>");
    }
    if style.italic {
        out = format!("<i>{out}</i>");
    }
    if style.strike {
        out = format!("<s>{out}</s>");
    }
    out
}

fn image_only(runs: &[Inline]) -> Option<Vec<(&str, &str)>> {
    let mut images = Vec::new();
    for run in runs {
        match run {
            Inline::Image { alt, url } => images.push((alt.as_str(), url.as_str())),
            Inline::Text { text, .. } if text.trim().is_empty() => {}
            Inline::SoftBreak | Inline::HardBreak => {}
            _ => return None,
        }
    }
    if images.is_empty() {
        None
    } else {
        Some(images)
    }
}

#[derive(Clone)]
struct ImageCtx {
    tx: mpsc::Sender<ImageMsg>,
    slots: Rc<RefCell<HashMap<u64, ImageSlot>>>,
    next_id: Rc<Cell<u64>>,
    content: gtk4::Box,
}

struct ImageSlot {
    stack: gtk4::Stack,
    aspect: gtk4::AspectFrame,
    picture: gtk4::Picture,
    group: Option<Rc<ImageGroup>>,
    row: Option<gtk4::Box>,
    ratio: Cell<f32>,
    large: Cell<bool>,
}

struct ImageGroup {
    column: gtk4::Box,
    flow: RefCell<Option<gtk4::FlowBox>>,
}

enum ImagePlacement {
    /// Одиночная картинка/в смешанном абзаце — отдельной строкой.
    Standalone,
    /// Картинка в группе: крупная остаётся строкой, мелкая уезжает в ряд.
    Grouped(Rc<ImageGroup>),
}

enum ImageData {
    /// Готовый файл (PNG/GIF/JPEG/...): декодируется GTK.
    Encoded(Vec<u8>),
    /// SVG, растрированный в RGBA (premultiplied): GTK не умеет SVG сам.
    Rgba {
        width: i32,
        height: i32,
        stride: usize,
        bytes: Vec<u8>,
    },
}

struct ImageMsg {
    id: u64,
    url: String,
    data: Result<ImageData, String>,
}

fn image_widget(
    alt: &str,
    url: &str,
    ctx: &ImageCtx,
    placement: ImagePlacement,
) -> gtk4::Widget {
    let stack = gtk4::Stack::new();
    stack.set_transition_type(gtk4::StackTransitionType::Crossfade);
    stack.set_hexpand(false);
    stack.set_halign(gtk4::Align::Start);

    let alt = if alt.trim().is_empty() {
        "картинка"
    } else {
        alt.trim()
    };
    let placeholder = link_label(&format!(
        "<a href=\"{}\">[{}]</a>",
        escape_attr(url),
        escape(alt)
    ));
    stack.add_named(&placeholder, Some("loading"));

    let picture = gtk4::Picture::new();
    picture.set_can_shrink(true);
    picture.set_content_fit(gtk4::ContentFit::Contain);
    picture.set_hexpand(true);
    picture.set_halign(gtk4::Align::Fill);
    picture.set_valign(gtk4::Align::Fill);

    // AspectFrame держит пропорции при масштабировании по ширине.
    let aspect = gtk4::AspectFrame::new(0.5, 0.5, 1.0, false);
    aspect.set_child(Some(&picture));
    aspect.set_hexpand(false);
    aspect.set_halign(gtk4::Align::Start);
    aspect.set_valign(gtk4::Align::Start);
    stack.add_named(&aspect, Some("image"));
    stack.set_visible_child_name("loading");

    let mut group = None;
    let mut row = None;
    let widget: gtk4::Widget = match placement {
        ImagePlacement::Standalone => stack.clone().upcast(),
        ImagePlacement::Grouped(handle) => {
            let line = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
            line.set_hexpand(true);
            line.append(&stack);
            handle.column.append(&line);
            group = Some(handle);
            row = Some(line.clone());
            line.upcast()
        }
    };

    let id = ctx.next_id.get();
    ctx.next_id.set(id + 1);
    ctx.slots.borrow_mut().insert(
        id,
        ImageSlot {
            stack: stack.clone(),
            aspect: aspect.clone(),
            picture: picture.clone(),
            group,
            row,
            ratio: Cell::new(1.0),
            large: Cell::new(false),
        },
    );

    let tx = ctx.tx.clone();
    let url_owned = url.to_string();
    std::thread::spawn(move || {
        let data = fetch_image(&url_owned);
        let _ = tx.send(ImageMsg {
            id,
            url: url_owned,
            data,
        });
    });

    widget
}

fn apply_image(msg: ImageMsg, slots: &RefCell<HashMap<u64, ImageSlot>>, ctx: &ImageCtx) {
    let slots = slots.borrow();
    let Some(slot) = slots.get(&msg.id) else {
        return;
    };
    match msg.data {
        Ok(ImageData::Encoded(bytes)) => {
            let bytes = gtk4::glib::Bytes::from(&bytes[..]);
            match gtk4::gdk::Texture::from_bytes(&bytes) {
                Ok(texture) => show_texture(slot, texture.upcast_ref(), ctx),
                Err(err) => {
                    crate::log::op(
                        "README",
                        &format!("картинка не декодирована {}: {err}", msg.url),
                    );
                }
            }
        }
        Ok(ImageData::Rgba {
            width,
            height,
            stride,
            bytes,
        }) => {
            let bytes = gtk4::glib::Bytes::from(&bytes[..]);
            let texture = gtk4::gdk::MemoryTexture::new(
                width,
                height,
                gtk4::gdk::MemoryFormat::R8g8b8a8Premultiplied,
                &bytes,
                stride,
            );
            show_texture(slot, texture.upcast_ref(), ctx);
        }
        Err(err) => {
            crate::log::op("README", &format!("картинка не загружена {}: {err}", msg.url));
        }
    }
}

fn show_texture(slot: &ImageSlot, texture: &gtk4::gdk::Texture, ctx: &ImageCtx) {
    let width = texture.width().max(1) as f32;
    let height = texture.height().max(1) as f32;
    // Всё, что больше 100x100, занимает отдельную строку и тянется по
    // ширине зоны отрисовки текста; мелкие иконки — в натуральную величину.
    let large = width > 100.0 && height > 100.0;
    slot.ratio.set(width / height);
    slot.large.set(large);
    slot.aspect.set_ratio(width / height);
    slot.aspect.set_hexpand(large);
    slot.aspect.set_halign(if large {
        gtk4::Align::Fill
    } else {
        gtk4::Align::Start
    });
    slot.stack.set_hexpand(large);
    slot.stack.set_halign(if large {
        gtk4::Align::Fill
    } else {
        gtk4::Align::Start
    });
    apply_image_size(slot, ctx.content.width());
    slot.picture.set_paintable(Some(texture));
    if !large {
        place_small(slot);
    }
    slot.stack.set_visible_child_name("image");
    // Раскладка может ещё поменять ширину зоны (скроллбар/переход) —
    // уточняем размер чуть позже.
    let ctx_after = ctx.clone();
    gtk4::glib::timeout_add_local_once(Duration::from_millis(120), move || {
        rescale_all(&ctx_after.slots, ctx_after.content.width());
    });
    crate::log::op(
        "README",
        &format!(
            "картинка {}x{} — {}",
            texture.width(),
            texture.height(),
            if large { "по ширине текста" } else { "натурально" }
        ),
    );
}

/// Задать размер картинки: крупная — ровно по ширине зоны текста,
/// мелкая — натуральный.
fn apply_image_size(slot: &ImageSlot, content_width: i32) {
    if slot.large.get() && content_width > 40 {
        let width = content_width;
        let height = (content_width as f32 / slot.ratio.get().max(0.01)).round() as i32;
        slot.picture.set_size_request(width, height.max(1));
    } else {
        slot.picture.set_size_request(-1, -1);
    }
}

fn rescale_all(slots: &Rc<RefCell<HashMap<u64, ImageSlot>>>, content_width: i32) {
    for slot in slots.borrow().values() {
        apply_image_size(slot, content_width);
    }
}

/// Мелкую картинку из группы переставить в общий ряд (FlowBox).
fn place_small(slot: &ImageSlot) {
    let (Some(group), Some(row)) = (slot.group.as_ref(), slot.row.as_ref()) else {
        return;
    };
    let mut flow_slot = group.flow.borrow_mut();
    if flow_slot.is_none() {
        let flow = gtk4::FlowBox::new();
        flow.set_selection_mode(gtk4::SelectionMode::None);
        flow.set_column_spacing(8);
        flow.set_row_spacing(8);
        flow.set_max_children_per_line(12);
        flow.set_halign(gtk4::Align::Start);
        group.column.insert_child_after(&flow, Some(row));
        *flow_slot = Some(flow);
    }
    let Some(flow) = flow_slot.as_ref() else {
        return;
    };
    row.remove(&slot.stack);
    flow.insert(&slot.stack, -1);
    group.column.remove(row);
}

fn fetch_image(url: &str) -> Result<ImageData, String> {
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err("не http(s)-URL".to_string());
    }
    let response = ureq::get(url)
        .timeout(Duration::from_secs(20))
        .call()
        .map_err(|err| err.to_string())?;
    let mut reader = response.into_reader().take(20 * 1024 * 1024);
    let mut data = Vec::new();
    reader
        .read_to_end(&mut data)
        .map_err(|err| err.to_string())?;
    if looks_like_svg(&data) {
        return rasterize_svg(&data).map_err(|err| format!("SVG: {err}"));
    }
    Ok(ImageData::Encoded(data))
}

fn looks_like_svg(data: &[u8]) -> bool {
    let head = &data[..data.len().min(512)];
    let text = String::from_utf8_lossy(head);
    let text = text.trim_start_matches('\u{feff}').trim_start();
    text.starts_with("<svg") || (text.starts_with("<?xml") && text.contains("<svg"))
}

fn svg_resolver() -> &'static resvg::usvg::FontdbResolver {
    static RESOLVER: std::sync::OnceLock<resvg::usvg::FontdbResolver> = std::sync::OnceLock::new();
    RESOLVER.get_or_init(resvg::usvg::FontdbResolver::system)
}

fn rasterize_svg(data: &[u8]) -> Result<ImageData, String> {
    let resolver = svg_resolver();
    let resolvers = resvg::usvg::Resolvers {
        font: resolver,
        ..Default::default()
    };
    let tree = resvg::usvg::Tree::from_data(data, &resvg::usvg::Options::default(), &resolvers)
        .map_err(|err| err.to_string())?;
    let size = tree.size();
    let width = size.width().ceil().max(1.0) as u32;
    let height = size.height().ceil().max(1.0) as u32;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(width, height).ok_or("пустой SVG")?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::identity(),
        &mut pixmap.as_mut(),
    );
    Ok(ImageData::Rgba {
        width: width as i32,
        height: height as i32,
        stride: width as usize * 4,
        bytes: pixmap.data().to_vec(),
    })
}

fn open_uri(uri: &str) {
    if uri.starts_with("http://") || uri.starts_with("https://") || uri.starts_with("mailto:") {
        let launcher = gtk4::UriLauncher::new(uri);
        launcher.launch(None::<&gtk4::Window>, None::<&gtk4::gio::Cancellable>, |_| {});
    }
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(ch),
        }
    }
    out
}

fn escape_attr(text: &str) -> String {
    escape(text).replace('"', "&quot;")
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
        provider.load_from_data(CSS);
        gtk4::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
        installed.set(true);
    });
}

const CSS: &str = r#"
.md-content { padding: 18px 0 44px; }
.md-h1 { font-size: 2em; font-weight: 800; }
.md-h2 { font-size: 1.5em; font-weight: 700; }
.md-h3 { font-size: 1.25em; font-weight: 700; }
.md-h4 { font-size: 1.05em; font-weight: 700; }
.md-h5 { font-size: .95em; font-weight: 600; }
.md-h6 { font-size: .9em; font-weight: 600; }
.md-zoom-0 { font-size: 10px; }
.md-zoom-1 { font-size: 12px; }
.md-zoom-2 { font-size: 13px; }
.md-zoom-3 { font-size: 15px; }
.md-zoom-4 { font-size: 17px; }
.md-zoom-5 { font-size: 20px; }
.md-zoom-6 { font-size: 23px; }
.md-zoom-7 { font-size: 27px; }
.md-code {
  background-color: rgba(127, 127, 127, 0.12);
  border-radius: 6px;
  padding: 10px 12px;
}
.md-quote {
  border-left: 3px solid rgba(127, 127, 127, 0.35);
  padding-left: 12px;
}
.md-rule { background-color: rgba(127, 127, 127, 0.25); }
.md-cell {
  border: 1px solid rgba(127, 127, 127, 0.3);
  padding: 5px 9px;
}
.md-cell-head {
  font-weight: bold;
  background-color: rgba(127, 127, 127, 0.10);
}
.md-marker { opacity: 0.65; }
"#;

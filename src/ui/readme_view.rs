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
    let clamp = adw::Clamp::new();
    clamp.set_maximum_size(920);
    clamp.set_tightening_threshold(700);
    clamp.set_child(Some(&content));
    scrolled.set_child(Some(&clamp));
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

    let key = repo_id.to_string();
    window.connect_destroy(move |_| {
        WINDOWS.with(|windows| {
            windows.borrow_mut().remove(&key);
        });
    });

    // Подставляем скачанные картинки в GTK-потоке.
    let slots = handle.ctx.slots.clone();
    let window_weak = window.downgrade();
    gtk4::glib::timeout_add_local(Duration::from_millis(120), move || {
        if window_weak.upgrade().is_none() {
            return gtk4::glib::ControlFlow::Break;
        }
        loop {
            match rx.try_recv() {
                Ok(msg) => apply_image(msg, &slots),
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    return gtk4::glib::ControlFlow::Break;
                }
            }
        }
        gtk4::glib::ControlFlow::Continue
    });

    stack.set_visible_child_name("loading");
    toolbar.set_content(Some(&stack));
    window.set_content(Some(&toolbar));
    window.present();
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
    WINDOWS.with(|windows| windows.borrow().get(repo_id).cloned())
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
    let size = match level {
        1 => "xx-large",
        2 => "x-large",
        3 => "large",
        4 => "medium",
        _ => "small",
    };
    let label = text_label(&format!(
        "<span size=\"{size}\" weight=\"bold\">{}</span>",
        inline_markup(runs)
    ));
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
            wrapper.append(&image_widget(alt, url, ctx, true));
            return wrapper.upcast();
        }
        let row = gtk4::FlowBox::new();
        row.set_selection_mode(gtk4::SelectionMode::None);
        row.set_column_spacing(8);
        row.set_row_spacing(8);
        row.set_max_children_per_line(12);
        row.set_halign(gtk4::Align::Start);
        row.set_margin_bottom(10);
        for (alt, url) in images {
            let widget = image_widget(alt, url, ctx, false);
            row.insert(&widget, -1);
        }
        return row.upcast();
    }
    let label = text_label(&inline_markup(runs));
    label.set_margin_bottom(10);
    label.upcast()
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

    let wrapper = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    wrapper.set_margin_bottom(12);
    wrapper.append(&grid);
    wrapper.upcast()
}

fn table_cell(runs: &[Inline], alignment: Option<&Alignment>, head: bool) -> gtk4::Label {
    let label = text_label(&inline_markup(runs));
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

struct ImageCtx {
    tx: mpsc::Sender<ImageMsg>,
    slots: Rc<RefCell<HashMap<u64, ImageSlot>>>,
    next_id: Rc<Cell<u64>>,
}

struct ImageSlot {
    stack: gtk4::Stack,
    aspect: gtk4::AspectFrame,
    picture: gtk4::Picture,
    expand: bool,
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

fn image_widget(alt: &str, url: &str, ctx: &ImageCtx, expand: bool) -> gtk4::Widget {
    let stack = gtk4::Stack::new();
    stack.set_transition_type(gtk4::StackTransitionType::Crossfade);
    stack.set_hexpand(expand);
    stack.set_halign(if expand {
        gtk4::Align::Fill
    } else {
        gtk4::Align::Start
    });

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
    picture.set_vexpand(true);
    picture.set_halign(gtk4::Align::Fill);
    picture.set_valign(gtk4::Align::Fill);

    // AspectFrame удерживает пропорции при любой ширине окна.
    let aspect = gtk4::AspectFrame::new(0.5, 0.5, 1.0, false);
    aspect.set_child(Some(&picture));
    aspect.set_hexpand(expand);
    aspect.set_halign(if expand {
        gtk4::Align::Fill
    } else {
        gtk4::Align::Start
    });
    aspect.set_valign(gtk4::Align::Start);
    stack.add_named(&aspect, Some("image"));
    stack.set_visible_child_name("loading");

    let id = ctx.next_id.get();
    ctx.next_id.set(id + 1);
    ctx.slots.borrow_mut().insert(
        id,
        ImageSlot {
            stack: stack.clone(),
            aspect: aspect.clone(),
            picture: picture.clone(),
            expand,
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

    stack.upcast()
}

fn apply_image(msg: ImageMsg, slots: &RefCell<HashMap<u64, ImageSlot>>) {
    let slots = slots.borrow();
    let Some(slot) = slots.get(&msg.id) else {
        return;
    };
    match msg.data {
        Ok(ImageData::Encoded(bytes)) => {
            let bytes = gtk4::glib::Bytes::from(&bytes[..]);
            match gtk4::gdk::Texture::from_bytes(&bytes) {
                Ok(texture) => show_texture(slot, texture.upcast_ref()),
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
            show_texture(slot, texture.upcast_ref());
        }
        Err(err) => {
            crate::log::op("README", &format!("картинка не загружена {}: {err}", msg.url));
        }
    }
}

fn show_texture(slot: &ImageSlot, texture: &gtk4::gdk::Texture) {
    let width = texture.width().max(1) as f32;
    let height = texture.height().max(1) as f32;
    // Крупные картинки масштабируем по ширине области, мелкие (иконки,
    // бейджи) оставляем в натуральном размере.
    let expand = slot.expand && width >= 240.0;
    slot.aspect.set_ratio(width / height);
    slot.aspect.set_hexpand(expand);
    slot.aspect.set_halign(if expand {
        gtk4::Align::Fill
    } else {
        gtk4::Align::Start
    });
    slot.stack.set_hexpand(expand);
    slot.stack.set_halign(if expand {
        gtk4::Align::Fill
    } else {
        gtk4::Align::Start
    });
    slot.picture.set_paintable(Some(texture));
    slot.stack.set_visible_child_name("image");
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
.md-content { padding: 18px 26px 44px; }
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

//! Разбор Markdown для README моделей: Markdown → дерево блоков, которое
//! рисуется нативными GTK-виджетами (HTML-движок не нужен).
//!
//! Парсер — `pulldown-cmark` (CommonMark + GFM: таблицы, списки задач,
//! зачёркивание, GFM-алерты, сноски, «умная» пунктуация). Относительные ссылки
//! и картинки переписываются на huggingface.co (`blob/main` и `resolve/main`),
//! YAML front matter отбрасывается. Raw HTML не исполняется: из него берутся
//! только картинки (`<img>`), переносы (`<br>`) и текст.

use pulldown_cmark::{BlockQuoteKind, CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};

pub use pulldown_cmark::Alignment;

const HF_BASE: &str = "https://huggingface.co";

/// Блок документа.
#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    Heading {
        level: u8,
        runs: Vec<Inline>,
    },
    Paragraph(Vec<Inline>),
    Code {
        lang: Option<String>,
        text: String,
    },
    Quote {
        alert: Option<Alert>,
        blocks: Vec<Block>,
    },
    List {
        ordered: bool,
        start: u64,
        items: Vec<Vec<Block>>,
    },
    Table {
        alignments: Vec<Alignment>,
        header: Vec<Vec<Inline>>,
        rows: Vec<Vec<Vec<Inline>>>,
    },
    Rule,
}

/// Вид GFM-цитаты (`> [!NOTE]` и т. п.).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Alert {
    Note,
    Tip,
    Important,
    Warning,
    Caution,
}

/// Инлайн-элемент.
#[derive(Debug, Clone, PartialEq)]
pub enum Inline {
    Text { text: String, style: Style },
    Link { runs: Vec<Inline>, url: String },
    Image { alt: String, url: String },
    /// Отметка чекбокса в списке задач.
    Task(bool),
    SoftBreak,
    HardBreak,
}

/// Начертание участка текста.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
}

/// Разобрать Markdown в блоки. `repo_id` — `org/model`, нужен для
/// переписывания относительных ссылок и картинок.
pub fn parse(md: &str, repo_id: &str) -> Vec<Block> {
    let normalized = md.replace("\r\n", "\n").replace('\r', "\n");
    let mut lines: Vec<&str> = normalized.lines().collect();

    // YAML front matter в начале — не показываем.
    if lines.first().map(|l| l.trim() == "---").unwrap_or(false) {
        if let Some(end) = lines.iter().skip(1).position(|l| l.trim() == "---") {
            lines.drain(..end + 2);
        }
    }
    let body = lines.join("\n");

    let mut opts = Options::empty();
    opts.insert(Options::ENABLE_TABLES);
    opts.insert(Options::ENABLE_FOOTNOTES);
    opts.insert(Options::ENABLE_STRIKETHROUGH);
    opts.insert(Options::ENABLE_TASKLISTS);
    opts.insert(Options::ENABLE_SMART_PUNCTUATION);
    opts.insert(Options::ENABLE_GFM);

    let events: Vec<Event<'_>> = Parser::new_ext(&body, opts).collect();
    let mut cursor = Cursor {
        events,
        pos: 0,
        repo_id: repo_id.to_string(),
    };
    cursor.blocks(None)
}

enum InlineStop {
    Tag(TagEnd),
    Block,
}

struct Cursor<'a> {
    events: Vec<Event<'a>>,
    pos: usize,
    repo_id: String,
}

impl<'a> Cursor<'a> {
    fn next(&mut self) -> Option<Event<'a>> {
        let ev = self.events.get(self.pos).cloned();
        if ev.is_some() {
            self.pos += 1;
        }
        ev
    }

    fn blocks(&mut self, stop: Option<TagEnd>) -> Vec<Block> {
        let mut out = Vec::new();
        loop {
            let Some(ev) = self.next() else { break };
            match ev {
                Event::End(end) => {
                    if stop == Some(end) {
                        break;
                    }
                }
                Event::Start(Tag::Paragraph) => {
                    let runs = self.inlines(InlineStop::Tag(TagEnd::Paragraph), Style::default());
                    out.push(Block::Paragraph(runs));
                }
                Event::Start(Tag::Heading { level, .. }) => {
                    let runs = self.inlines(InlineStop::Tag(TagEnd::Heading(level)), Style::default());
                    out.push(Block::Heading {
                        level: heading_level(level),
                        runs,
                    });
                }
                Event::Start(Tag::CodeBlock(kind)) => {
                    out.push(self.code_block(kind));
                }
                Event::Start(Tag::BlockQuote(kind)) => {
                    let inner = self.blocks(Some(TagEnd::BlockQuote(kind)));
                    out.push(Block::Quote {
                        alert: kind.map(alert_from),
                        blocks: inner,
                    });
                }
                Event::Start(Tag::List(start)) => {
                    out.push(self.list(start));
                }
                Event::Start(Tag::Table(alignments)) => {
                    out.push(self.table(alignments));
                }
                Event::Start(Tag::HtmlBlock) => {
                    let html = self.raw_html_block();
                    let runs = html_to_inlines(&html, &self.repo_id);
                    if !runs.is_empty() {
                        out.push(Block::Paragraph(runs));
                    }
                }
                Event::Html(html) => {
                    let runs = html_to_inlines(&html, &self.repo_id);
                    if !runs.is_empty() {
                        out.push(Block::Paragraph(runs));
                    }
                }
                Event::Rule => out.push(Block::Rule),
                Event::Start(Tag::FootnoteDefinition(_)) => {
                    let _ = self.blocks(Some(TagEnd::FootnoteDefinition));
                }
                Event::Start(Tag::Emphasis)
                | Event::Start(Tag::Strong)
                | Event::Start(Tag::Strikethrough)
                | Event::Start(Tag::Link { .. })
                | Event::Start(Tag::Image { .. })
                | Event::Text(_)
                | Event::Code(_)
                | Event::TaskListMarker(_)
                | Event::SoftBreak
                | Event::HardBreak
                | Event::FootnoteReference(_)
                | Event::InlineHtml(_) => {
                    // Содержимое «плотного» элемента списка приходит без
                    // Paragraph — собираем его в абзац до границы блока.
                    self.pos -= 1;
                    let runs = self.inlines(InlineStop::Block, Style::default());
                    if !runs.is_empty() {
                        out.push(Block::Paragraph(runs));
                    }
                }
                _ => {}
            }
        }
        out
    }

    fn code_block(&mut self, kind: CodeBlockKind<'_>) -> Block {
        let lang = match kind {
            CodeBlockKind::Fenced(info) => {
                let info = info.trim();
                if info.is_empty() {
                    None
                } else {
                    Some(info.split_whitespace().next().unwrap_or(info).to_string())
                }
            }
            CodeBlockKind::Indented => None,
        };
        let mut text = String::new();
        loop {
            match self.next() {
                Some(Event::Text(t)) | Some(Event::Code(t)) => text.push_str(&t),
                Some(Event::End(TagEnd::CodeBlock)) | None => break,
                _ => {}
            }
        }
        Block::Code { lang, text }
    }

    fn list(&mut self, start: Option<u64>) -> Block {
        let mut items = Vec::new();
        loop {
            match self.next() {
                Some(Event::Start(Tag::Item)) => items.push(self.blocks(Some(TagEnd::Item))),
                Some(Event::End(TagEnd::List(_))) | None => break,
                _ => {}
            }
        }
        Block::List {
            ordered: start.is_some(),
            start: start.unwrap_or(1),
            items,
        }
    }

    fn table(&mut self, alignments: Vec<Alignment>) -> Block {
        let mut header: Vec<Vec<Inline>> = Vec::new();
        let mut rows: Vec<Vec<Vec<Inline>>> = Vec::new();
        loop {
            match self.next() {
                Some(Event::Start(Tag::TableHead)) => {
                    header = self.table_cells(TagEnd::TableHead)
                }
                Some(Event::Start(Tag::TableRow)) => rows.push(self.table_row()),
                Some(Event::End(TagEnd::Table)) | None => break,
                _ => {}
            }
        }
        Block::Table {
            alignments,
            header,
            rows,
        }
    }

    fn table_row(&mut self) -> Vec<Vec<Inline>> {
        self.table_cells(TagEnd::TableRow)
    }

    fn table_cells(&mut self, stop: TagEnd) -> Vec<Vec<Inline>> {
        let mut cells = Vec::new();
        loop {
            match self.next() {
                Some(Event::Start(Tag::TableCell)) => {
                    cells.push(self.inlines(InlineStop::Tag(TagEnd::TableCell), Style::default()));
                }
                Some(Event::End(end)) if end == stop => break,
                Some(_) => {}
                None => break,
            }
        }
        cells
    }

    fn raw_html_block(&mut self) -> String {
        let mut html = String::new();
        loop {
            match self.next() {
                Some(Event::Html(h)) | Some(Event::InlineHtml(h)) => html.push_str(&h),
                Some(Event::End(TagEnd::HtmlBlock)) | None => break,
                _ => {}
            }
        }
        html
    }

    fn inlines(&mut self, stop: InlineStop, style: Style) -> Vec<Inline> {
        let mut runs = Vec::new();
        loop {
            if self.at_inline_stop(&stop) {
                break;
            }
            let Some(ev) = self.next() else { break };
            match ev {
                Event::End(end) => {
                    if let InlineStop::Tag(tag) = stop {
                        if end == tag {
                            break;
                        }
                    }
                }
                Event::Text(text) => runs.push(Inline::Text {
                    text: text.into_string(),
                    style,
                }),
                Event::Code(code) => runs.push(Inline::Text {
                    text: code.into_string(),
                    style: Style { code: true, ..style },
                }),
                Event::SoftBreak => runs.push(Inline::SoftBreak),
                Event::HardBreak => runs.push(Inline::HardBreak),
                Event::TaskListMarker(done) => runs.push(Inline::Task(done)),
                Event::FootnoteReference(name) => runs.push(Inline::Text {
                    text: format!("[^{name}]"),
                    style,
                }),
                Event::InlineHtml(html) | Event::Html(html) => {
                    let extra = html_to_inlines(&html, &self.repo_id);
                    runs.extend(extra);
                }
                Event::Start(Tag::Strong) => {
                    let inner = self.inlines(
                        InlineStop::Tag(TagEnd::Strong),
                        Style { bold: true, ..style },
                    );
                    runs.extend(inner);
                }
                Event::Start(Tag::Emphasis) => {
                    let inner = self.inlines(
                        InlineStop::Tag(TagEnd::Emphasis),
                        Style { italic: true, ..style },
                    );
                    runs.extend(inner);
                }
                Event::Start(Tag::Strikethrough) => {
                    let inner = self.inlines(
                        InlineStop::Tag(TagEnd::Strikethrough),
                        Style { strike: true, ..style },
                    );
                    runs.extend(inner);
                }
                Event::Start(Tag::Link { dest_url, .. }) => {
                    let url = rewrite_link(&self.repo_id, &dest_url);
                    let inner = self.inlines(InlineStop::Tag(TagEnd::Link), style);
                    runs.push(Inline::Link { runs: inner, url });
                }
                Event::Start(Tag::Image { dest_url, .. }) => {
                    let url = rewrite_image(&self.repo_id, &dest_url);
                    let alt = self.collect_text(TagEnd::Image);
                    runs.push(Inline::Image { alt, url });
                }
                Event::Start(tag) => {
                    // Неизвестный контейнер: содержимое сохраняем как есть.
                    let inner = self.inlines(InlineStop::Tag(tag.to_end()), style);
                    runs.extend(inner);
                }
                _ => {}
            }
        }
        runs
    }

    fn at_inline_stop(&self, stop: &InlineStop) -> bool {
        match self.events.get(self.pos) {
            None => true,
            Some(Event::End(end)) => match stop {
                InlineStop::Tag(tag) => end == tag,
                InlineStop::Block => true,
            },
            Some(Event::Start(tag)) => matches!(stop, InlineStop::Block) && is_block_tag(tag),
            _ => false,
        }
    }

    fn collect_text(&mut self, stop: TagEnd) -> String {
        let mut text = String::new();
        loop {
            match self.next() {
                Some(Event::Text(t)) | Some(Event::Code(t)) => text.push_str(&t),
                Some(Event::SoftBreak) | Some(Event::HardBreak) => text.push(' '),
                Some(Event::End(end)) if end == stop => break,
                Some(_) => {}
                None => break,
            }
        }
        text.trim().to_string()
    }
}

fn is_block_tag(tag: &Tag<'_>) -> bool {
    matches!(
        tag,
        Tag::Paragraph
            | Tag::Heading { .. }
            | Tag::CodeBlock(_)
            | Tag::BlockQuote(_)
            | Tag::List(_)
            | Tag::Table(_)
            | Tag::HtmlBlock
            | Tag::FootnoteDefinition(_)
    )
}

fn heading_level(level: HeadingLevel) -> u8 {
    match level {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}

fn alert_from(kind: BlockQuoteKind) -> Alert {
    match kind {
        BlockQuoteKind::Note => Alert::Note,
        BlockQuoteKind::Tip => Alert::Tip,
        BlockQuoteKind::Important => Alert::Important,
        BlockQuoteKind::Warning => Alert::Warning,
        BlockQuoteKind::Caution => Alert::Caution,
    }
}

fn is_absolute_url(url: &str) -> bool {
    let u = url.trim();
    u.starts_with('#')
        || u.starts_with("//")
        || u.contains("://")
        || u.starts_with("mailto:")
        || u.starts_with("data:")
}

fn resolve_url(repo_id: &str, path: &str) -> String {
    let p = path.trim().trim_start_matches("./").trim_start_matches('/');
    format!("{HF_BASE}/{repo_id}/resolve/main/{p}")
}

fn blob_url(repo_id: &str, path: &str) -> String {
    let p = path.trim().trim_start_matches("./").trim_start_matches('/');
    format!("{HF_BASE}/{repo_id}/blob/main/{p}")
}

fn rewrite_image(repo_id: &str, url: &str) -> String {
    if is_absolute_url(url) {
        url.trim().to_string()
    } else {
        resolve_url(repo_id, url)
    }
}

fn rewrite_link(repo_id: &str, url: &str) -> String {
    if is_absolute_url(url) {
        url.trim().to_string()
    } else {
        blob_url(repo_id, url)
    }
}

/// Текст и картинки из raw HTML: теги форматирования и ссылки сохраняются,
/// `<img>` превращается в картинку, `<br>` — в перенос.
fn html_to_inlines(html: &str, repo_id: &str) -> Vec<Inline> {
    let cleaned = strip_script_style(html);
    let mut out: Vec<Inline> = Vec::new();
    let mut text = String::new();
    let mut style_stack: Vec<Style> = vec![Style::default()];
    let mut link_stack: Vec<(usize, String)> = Vec::new();
    let mut rest = cleaned.as_str();
    while let Some(lt) = rest.find('<') {
        text.push_str(&rest[..lt]);
        let after = &rest[lt..];
        if after.starts_with("<!--") {
            match after.find("-->") {
                Some(end) => {
                    rest = &after[end + 3..];
                    continue;
                }
                None => break,
            }
        }
        let Some(gt) = find_tag_end(after) else {
            text.push_str(after);
            rest = "";
            break;
        };
        let tag = &after[..=gt];
        let name = tag_name(tag);
        let closing = tag
            .strip_prefix('<')
            .map(|t| t.trim_start().starts_with('/'))
            .unwrap_or(false);
        let style = *style_stack.last().unwrap();
        match name.as_str() {
            "img" => {
                push_text(&mut out, &mut text, style);
                if let Some(src) = attr_value(tag, "src") {
                    let src = src.trim().to_string();
                    if !src.is_empty() {
                        out.push(Inline::Image {
                            alt: attr_value(tag, "alt").unwrap_or_default(),
                            url: rewrite_image(repo_id, &src),
                        });
                    }
                }
            }
            "br" => {
                push_text(&mut out, &mut text, style);
                out.push(Inline::HardBreak);
            }
            "b" | "strong" | "i" | "em" | "code" | "s" | "del" => {
                if closing {
                    push_text(&mut out, &mut text, style);
                    if style_stack.len() > 1 {
                        style_stack.pop();
                    }
                } else {
                    push_text(&mut out, &mut text, style);
                    let mut next = style;
                    match name.as_str() {
                        "b" | "strong" => next.bold = true,
                        "i" | "em" => next.italic = true,
                        "code" => next.code = true,
                        _ => next.strike = true,
                    }
                    style_stack.push(next);
                }
            }
            "a" => {
                if closing {
                    push_text(&mut out, &mut text, style);
                    if let Some((start, href)) = link_stack.pop() {
                        if start <= out.len() {
                            let runs = out.split_off(start);
                            match runs.as_slice() {
                                [Inline::Image { .. }] => {
                                    // <a><img></a> — оставляем картинку,
                                    // чтобы она рисовалась, а не ссылкой.
                                    out.extend(runs);
                                }
                                [] => {}
                                _ => out.push(Inline::Link {
                                    runs,
                                    url: rewrite_link(repo_id, &href),
                                }),
                            }
                        }
                    }
                } else if let Some(href) = attr_value(tag, "href") {
                    push_text(&mut out, &mut text, style);
                    link_stack.push((out.len(), href));
                }
            }
            "p" | "div" if closing => {
                push_text(&mut out, &mut text, style);
                if !out.is_empty() && !matches!(out.last(), Some(Inline::HardBreak)) {
                    out.push(Inline::HardBreak);
                }
            }
            _ => {}
        }
        rest = &after[gt + 1..];
    }
    text.push_str(rest);
    let style = *style_stack.last().unwrap();
    push_text(&mut out, &mut text, style);
    while matches!(out.last(), Some(Inline::HardBreak)) {
        out.pop();
    }
    out
}

fn push_text(out: &mut Vec<Inline>, text: &mut String, style: Style) {
    let decoded = decode_entities(text);
    text.clear();
    let collapsed = decoded.split_whitespace().collect::<Vec<_>>().join(" ");
    if !collapsed.is_empty() {
        out.push(Inline::Text {
            text: collapsed,
            style,
        });
    }
}

/// Вырезать `<script>…</script>` и `<style>…</style>` вместе с содержимым.
fn strip_script_style(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut i = 0usize;
    while i < html.len() {
        let script = find_ci(&html[i..], "<script").map(|j| (i + j, "<script"));
        let style = find_ci(&html[i..], "<style").map(|j| (i + j, "<style"));
        let next = match (script, style) {
            (Some(a), Some(b)) => Some(if a.0 <= b.0 { a } else { b }),
            (a, b) => a.or(b),
        };
        match next {
            Some((j, needle)) => {
                out.push_str(&html[i..j]);
                let close = if needle == "<script" {
                    "</script>"
                } else {
                    "</style>"
                };
                match find_ci(&html[j..], close) {
                    Some(k) => i = j + k + close.len(),
                    None => i = html.len(),
                }
            }
            None => {
                out.push_str(&html[i..]);
                break;
            }
        }
    }
    out
}

/// Найти ASCII-подстроку без учёта регистра; возвращает байтовый индекс.
fn find_ci(haystack: &str, needle: &str) -> Option<usize> {
    let hay = haystack.as_bytes();
    let need = needle.as_bytes();
    if need.is_empty() || hay.len() < need.len() {
        return None;
    }
    (0..=hay.len() - need.len()).find(|&i| hay[i..i + need.len()].eq_ignore_ascii_case(need))
}

fn find_tag_end(s: &str) -> Option<usize> {
    let mut quote: Option<char> = None;
    for (i, c) in s.char_indices().skip(1) {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c == '>' => return Some(i),
            None => {}
        }
    }
    None
}

fn tag_name(tag: &str) -> String {
    let inner = tag.strip_prefix('<').unwrap_or(tag).trim_start();
    let inner = inner.strip_prefix('/').unwrap_or(inner);
    inner
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect::<String>()
        .to_ascii_lowercase()
}

fn parse_attrs(tag: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let Some(inner) = tag.strip_prefix('<').and_then(|t| t.strip_suffix('>')) else {
        return out;
    };
    let trimmed = inner.trim();
    if trimmed.is_empty()
        || trimmed.starts_with('/')
        || trimmed.starts_with('!')
        || trimmed.starts_with('?')
    {
        return out;
    }
    let name_end = trimmed.find(char::is_whitespace).unwrap_or(trimmed.len());
    let attrs = trimmed[name_end..].trim();
    let bytes = attrs.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        while i < bytes.len() && (bytes[i] as char).is_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let start = i;
        while i < bytes.len() && !(bytes[i] as char).is_whitespace() && bytes[i] != b'=' {
            i += 1;
        }
        let name = attrs[start..i].to_ascii_lowercase();
        while i < bytes.len() && (bytes[i] as char).is_whitespace() {
            i += 1;
        }
        let mut value = String::new();
        if i < bytes.len() && bytes[i] == b'=' {
            i += 1;
            while i < bytes.len() && (bytes[i] as char).is_whitespace() {
                i += 1;
            }
            if i < bytes.len() && (bytes[i] == b'"' || bytes[i] == b'\'') {
                let quote = bytes[i];
                i += 1;
                let vstart = i;
                while i < bytes.len() && bytes[i] != quote {
                    i += 1;
                }
                value = attrs[vstart..i].to_string();
                if i < bytes.len() {
                    i += 1;
                }
            } else {
                let vstart = i;
                while i < bytes.len() && !(bytes[i] as char).is_whitespace() {
                    i += 1;
                }
                value = attrs[vstart..i].to_string();
            }
        }
        if !name.is_empty() {
            out.push((name, decode_entities(&value)));
        }
    }
    out
}

fn attr_value(tag: &str, wanted: &str) -> Option<String> {
    parse_attrs(tag)
        .into_iter()
        .find(|(name, _)| name == wanted)
        .map(|(_, value)| value)
}

fn decode_entities(s: &str) -> String {
    s.replace("&nbsp;", " ")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text_of(runs: &[Inline]) -> String {
        let mut out = String::new();
        for run in runs {
            match run {
                Inline::Text { text, .. } => out.push_str(text),
                Inline::Link { runs, .. } => out.push_str(&text_of(runs)),
                Inline::Image { alt, .. } => out.push_str(alt),
                Inline::Task(done) => out.push_str(if *done { "[x]" } else { "[ ]" }),
                Inline::SoftBreak => out.push(' '),
                Inline::HardBreak => out.push('\n'),
            }
        }
        out
    }

    fn paragraph_runs(blocks: &[Block]) -> &[Inline] {
        match &blocks[0] {
            Block::Paragraph(runs) => runs,
            other => panic!("ожидался абзац, получено {other:?}"),
        }
    }

    #[test]
    fn strips_front_matter_and_parses_heading() {
        let md = "---\nlanguage: en\ntags:\n- exbert\n---\n\n# GPT-2\n\nHello **world**.\n";
        let blocks = parse(md, "org/gpt2");
        match &blocks[0] {
            Block::Heading { level, runs } => {
                assert_eq!(*level, 1);
                assert_eq!(text_of(runs), "GPT-2");
            }
            other => panic!("{other:?}"),
        }
        let runs = paragraph_runs(&blocks[1..]);
        assert!(runs
            .iter()
            .any(|r| matches!(r, Inline::Text { text, style } if text == "world" && style.bold)));
    }

    #[test]
    fn parses_inline_styles_and_links() {
        let md = "Text **bold** *it* `code` ~~old~~ [link](https://x.y/z) and [doc](docs/a.md).\n";
        let blocks = parse(md, "org/model");
        let runs = paragraph_runs(&blocks);
        assert!(runs.iter().any(|r| matches!(r, Inline::Text { text, style } if text == "bold" && style.bold)));
        assert!(runs.iter().any(|r| matches!(r, Inline::Text { text, style } if text == "it" && style.italic)));
        assert!(runs.iter().any(|r| matches!(r, Inline::Text { text, style } if text == "code" && style.code)));
        assert!(runs.iter().any(|r| matches!(r, Inline::Text { text, style } if text == "old" && style.strike)));
        assert!(runs.iter().any(|r| matches!(r, Inline::Link { url, .. } if url == "https://x.y/z")));
        assert!(runs.iter().any(|r| matches!(r, Inline::Link { url, .. }
            if url == "https://huggingface.co/org/model/blob/main/docs/a.md")));
    }

    #[test]
    fn rewrites_relative_images() {
        let md = "![alt](images/a.png)\n\n![abs](https://e.x/y.png)\n\n![anchor](#sec)\n";
        let blocks = parse(md, "org/model");
        let urls: Vec<String> = blocks
            .iter()
            .filter_map(|b| match b {
                Block::Paragraph(runs) => runs.iter().find_map(|r| match r {
                    Inline::Image { url, .. } => Some(url.clone()),
                    _ => None,
                }),
                _ => None,
            })
            .collect();
        assert_eq!(
            urls,
            vec![
                "https://huggingface.co/org/model/resolve/main/images/a.png".to_string(),
                "https://e.x/y.png".to_string(),
                "#sec".to_string(),
            ]
        );
    }

    #[test]
    fn parses_code_block_with_language() {
        let md = "```python\nx = 1 < 2\n```\n";
        let blocks = parse(md, "org/model");
        match &blocks[0] {
            Block::Code { lang, text } => {
                assert_eq!(lang.as_deref(), Some("python"));
                assert_eq!(text, "x = 1 < 2\n");
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn parses_lists_tasks_and_nesting() {
        let md = "- one\n- two\n  - nested\n\n1. first\n\n- [x] done\n- [ ] todo\n";
        let blocks = parse(md, "org/model");
        match &blocks[0] {
            Block::List {
                ordered: false,
                items,
                ..
            } => {
                assert_eq!(items.len(), 2);
                assert!(items[1]
                    .iter()
                    .any(|b| matches!(b, Block::List { items, .. } if items.len() == 1)));
            }
            other => panic!("{other:?}"),
        }
        match &blocks[1] {
            Block::List {
                ordered: true,
                start,
                items,
            } => {
                assert_eq!(*start, 1);
                assert_eq!(items.len(), 1);
            }
            other => panic!("{other:?}"),
        }
        match &blocks[2] {
            Block::List { items, .. } => {
                let first = match &items[0][0] {
                    Block::Paragraph(runs) => runs,
                    other => panic!("{other:?}"),
                };
                assert!(matches!(first[0], Inline::Task(true)));
                let second = match &items[1][0] {
                    Block::Paragraph(runs) => runs,
                    other => panic!("{other:?}"),
                };
                assert!(matches!(second[0], Inline::Task(false)));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn parses_table() {
        let md = "| a | b |\n|:--|--:|\n| 1 | 2 |\n";
        let blocks = parse(md, "org/model");
        match &blocks[0] {
            Block::Table {
                alignments,
                header,
                rows,
            } => {
                assert_eq!(
                    *alignments,
                    vec![Alignment::Left, Alignment::Right]
                );
                assert_eq!(text_of(&header[0]), "a");
                assert_eq!(rows.len(), 1);
                assert_eq!(text_of(&rows[0][1]), "2");
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn parses_quote_and_alert() {
        let md = "> Note\n\n> [!WARNING]\n> Beware.\n";
        let blocks = parse(md, "org/model");
        assert!(matches!(&blocks[0], Block::Quote { alert: None, .. }));
        match &blocks[1] {
            Block::Quote { alert, blocks } => {
                assert_eq!(*alert, Some(Alert::Warning));
                assert!(!blocks.is_empty());
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn keeps_links_and_formatting_from_raw_html() {
        let html = "<p align=\"center\"><a href=\"https://example.com/paper\"><b>Paper</b> link</a></p>";
        let blocks = parse(html, "org/model");
        let runs = paragraph_runs(&blocks);
        let link = runs
            .iter()
            .find_map(|r| match r {
                Inline::Link { runs, url } => Some((runs, url)),
                _ => None,
            })
            .expect("ссылка из HTML");
        assert_eq!(link.1, "https://example.com/paper");
        assert!(link.0.iter().any(|r| matches!(r, Inline::Text { text, style } if text == "Paper" && style.bold)));
    }

    #[test]
    fn extracts_images_from_raw_html_without_scripts() {
        let md = "<div align=\"center\">\n<img src=\"logo.png\" alt=\"Logo\">\n</div>\n\n<script>alert(1)</script>\n";
        let blocks = parse(md, "org/model");
        let runs = paragraph_runs(&blocks);
        assert!(runs.iter().any(|r| matches!(r, Inline::Image { alt, url }
            if alt == "Logo" && url == "https://huggingface.co/org/model/resolve/main/logo.png")));
        let all = format!("{blocks:?}");
        assert!(!all.contains("alert(1)"), "{all}");
    }
}

//! Минимальный конвертер Markdown → Pango markup для README моделей.
//!
//! Поддерживается: заголовки, абзацы, списки (маркированные/нумерованные),
//! цитаты, горизонтальные линии, блоки кода ```, инлайн-код, **жирный**,
//! *курсив*, ссылки [текст](url), картинки ![alt](url), таблицы (моноширинно).
//! YAML front matter (`--- ... ---`) в начале отбрасывается.

/// Конвертировать Markdown в строку Pango markup.
pub fn markdown_to_pango(md: &str) -> String {
    let normalized = md.replace("\r\n", "\n").replace('\r', "\n");
    let mut lines: Vec<&str> = normalized.lines().collect();

    // YAML front matter в начале — не показываем.
    if lines.first().map(|l| l.trim() == "---").unwrap_or(false) {
        if let Some(end) = lines.iter().skip(1).position(|l| l.trim() == "---") {
            lines.drain(..end + 2);
        }
    }

    let mut out = String::new();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim_start();

        // Блок кода ```
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            let fence = &trimmed[..3];
            i += 1;
            let mut code = String::new();
            while i < lines.len() && !lines[i].trim_start().starts_with(fence) {
                code.push_str(lines[i]);
                code.push('\n');
                i += 1;
            }
            if i < lines.len() {
                i += 1;
            }
            out.push_str("<tt>");
            out.push_str(&esc(&code));
            out.push_str("</tt>\n\n");
            continue;
        }

        if trimmed.is_empty() {
            out.push('\n');
            i += 1;
            continue;
        }

        // Заголовок
        if let Some((level, text)) = parse_heading(trimmed) {
            let size = match level {
                1 => "xx-large",
                2 => "x-large",
                3 => "large",
                4 => "medium",
                _ => "small",
            };
            out.push_str(&format!(
                "<span size=\"{}\" weight=\"bold\">{}</span>\n\n",
                size,
                inline(text)
            ));
            i += 1;
            continue;
        }

        // Горизонтальная линия
        if is_hr(trimmed) {
            out.push_str("────────────────\n\n");
            i += 1;
            continue;
        }

        // Цитата
        if let Some(rest) = trimmed.strip_prefix('>') {
            let rest = rest.strip_prefix(' ').unwrap_or(rest);
            out.push_str("│ ");
            out.push_str(&inline(rest));
            out.push('\n');
            i += 1;
            continue;
        }

        // Строка таблицы — моноширинно как есть.
        if trimmed.starts_with('|') {
            out.push_str("<tt>");
            out.push_str(&esc(trimmed));
            out.push_str("</tt>\n");
            i += 1;
            continue;
        }

        // Элемент списка
        if let Some((indent, marker, rest)) = parse_list_item(line) {
            let level = indent / 2;
            for _ in 0..level {
                out.push_str("  ");
            }
            out.push_str(&marker);
            out.push_str(&inline(rest));
            out.push('\n');
            i += 1;
            continue;
        }

        // Абзац: собираем подряд идущие «обычные» строки.
        let mut para: Vec<&str> = vec![trimmed];
        i += 1;
        while i < lines.len() {
            let l = lines[i];
            let t = l.trim_start();
            if t.is_empty()
                || t.starts_with("```")
                || t.starts_with("~~~")
                || parse_heading(t).is_some()
                || is_hr(t)
                || t.starts_with('>')
                || t.starts_with('|')
                || parse_list_item(l).is_some()
            {
                break;
            }
            para.push(t);
            i += 1;
        }
        out.push_str(&inline(&para.join(" ")));
        out.push_str("\n\n");
    }

    out.trim_end().to_string()
}

fn parse_heading(s: &str) -> Option<(usize, &str)> {
    let hashes = s.chars().take_while(|c| *c == '#').count();
    if hashes == 0 || hashes > 6 {
        return None;
    }
    let rest = s[hashes..].strip_prefix(' ')?;
    let text = rest.trim_end().trim_end_matches('#').trim();
    Some((hashes, text))
}

fn is_hr(s: &str) -> bool {
    let t = s.trim();
    if t.len() < 3 {
        return false;
    }
    let first = t.chars().next().unwrap();
    if first != '-' && first != '*' && first != '_' {
        return false;
    }
    t.chars().all(|c| c == first || c == ' ')
}

fn parse_list_item(line: &str) -> Option<(usize, String, &str)> {
    let indent = line.bytes().take_while(|b| *b == b' ' || *b == b'\t').count();
    let rest = &line[indent..];
    for p in ["- ", "* ", "+ "] {
        if let Some(t) = rest.strip_prefix(p) {
            return Some((indent, "• ".to_string(), t));
        }
    }
    let digits = rest.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits > 0 && rest[digits..].starts_with(". ") {
        let num = &rest[..digits];
        return Some((indent, format!("{}. ", num), &rest[digits + 2..]));
    }
    None
}

fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(c),
        }
    }
    out
}

fn esc_attr(s: &str) -> String {
    esc(s).replace('"', "&quot;")
}

/// Разобрать `[текст](url)` начиная с позиции 0 (строка начинается с `[`).
/// Возвращает (текст, url, сколько символов занято).
fn parse_link(s: &str) -> Option<(String, String, usize)> {
    if !s.starts_with('[') {
        return None;
    }
    let close = s.find(']')?;
    let text = s[1..close].to_string();
    let rest = &s[close + 1..];
    if !rest.starts_with('(') {
        return None;
    }
    let end = rest.find(')')?;
    let url = rest[1..end].trim().to_string();
    Some((text, url, close + 1 + end + 1))
}

/// Инлайн-разметка внутри строки.
fn inline(s: &str) -> String {
    let mut out = String::new();
    let mut i = 0;
    while i < s.len() {
        let rest = &s[i..];

        if rest.starts_with("![") {
            if let Some((alt, url, consumed)) = parse_link(&rest[1..]) {
                out.push_str(&format!(
                    "<a href=\"{}\">[картинка: {}]</a>",
                    esc_attr(&url),
                    esc(&alt)
                ));
                i += 1 + consumed;
                continue;
            }
        }
        if rest.starts_with('[') {
            if let Some((text, url, consumed)) = parse_link(rest) {
                out.push_str(&format!(
                    "<a href=\"{}\">{}</a>",
                    esc_attr(&url),
                    inline(&text)
                ));
                i += consumed;
                continue;
            }
        }
        if rest.starts_with('`') {
            if let Some(end) = rest[1..].find('`') {
                let code = &rest[1..1 + end];
                out.push_str("<tt>");
                out.push_str(&esc(code.trim()));
                out.push_str("</tt>");
                i += 1 + end + 1;
                continue;
            }
        }
        if rest.starts_with("**") || rest.starts_with("__") {
            let delim = &rest[..2];
            if let Some(pos) = rest[2..].find(delim) {
                let inner = &rest[2..2 + pos];
                if !inner.is_empty() {
                    out.push_str("<b>");
                    out.push_str(&inline(inner));
                    out.push_str("</b>");
                    i += 2 + pos + 2;
                    continue;
                }
            }
        }
        if rest.starts_with('*') || rest.starts_with('_') {
            let after = &rest[1..];
            let starts_word = after
                .chars()
                .next()
                .map(|c| !c.is_whitespace())
                .unwrap_or(false);
            if starts_word {
                if let Some(pos) = after.find(&rest[..1]) {
                    let inner = &after[..pos];
                    let ends_word = inner
                        .chars()
                        .last()
                        .map(|c| !c.is_whitespace())
                        .unwrap_or(false);
                    if !inner.is_empty() && ends_word {
                        out.push_str("<i>");
                        out.push_str(&inline(inner));
                        out.push_str("</i>");
                        i += 1 + pos + 1;
                        continue;
                    }
                }
            }
        }

        let ch = rest.chars().next().unwrap();
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(ch),
        }
        i += ch.len_utf8();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_front_matter_and_renders_heading() {
        let md = "---\nlanguage: en\ntags:\n- exbert\n---\n\n# GPT-2\n\nHello world.\n";
        let out = markdown_to_pango(md);
        assert!(!out.contains("language: en"), "{out}");
        assert!(out.contains("<span size=\"xx-large\" weight=\"bold\">GPT-2</span>"), "{out}");
        assert!(out.contains("Hello world."), "{out}");
    }

    #[test]
    fn renders_inline_markup_and_links() {
        let out = markdown_to_pango("Text **bold** and *it* and `code` and [link](https://x.y/z).\n");
        assert!(out.contains("<b>bold</b>"), "{out}");
        assert!(out.contains("<i>it</i>"), "{out}");
        assert!(out.contains("<tt>code</tt>"), "{out}");
        assert!(out.contains("<a href=\"https://x.y/z\">link</a>"), "{out}");
    }

    #[test]
    fn renders_lists_and_code_block() {
        let md = "- one\n- two\n  - nested\n\n1. first\n\n```python\nx = 1 < 2\n```\n";
        let out = markdown_to_pango(md);
        assert!(out.contains("• one"), "{out}");
        assert!(out.contains("  • nested"), "{out}");
        assert!(out.contains("1. first"), "{out}");
        assert!(out.contains("<tt>x = 1 &lt; 2\n</tt>"), "{out}");
    }

    #[test]
    fn escapes_html_like_text() {
        let out = markdown_to_pango("a <script>alert</script> & b\n");
        assert!(out.contains("a &lt;script&gt;alert&lt;/script&gt; &amp; b"), "{out}");
    }

    #[test]
    fn renders_image_and_table_and_hr() {
        let md = "![alt](https://img/x.png)\n\n---\n\n| a | b |\n| - | - |\n";
        let out = markdown_to_pango(md);
        assert!(out.contains("[картинка: alt]"), "{out}");
        assert!(out.contains("────"), "{out}");
        assert!(out.contains("<tt>| a | b |</tt>"), "{out}");
    }
}

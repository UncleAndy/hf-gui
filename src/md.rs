//! Конвертер Markdown → HTML-документ для README моделей.
//!
//! Полный CommonMark + GFM через `pulldown-cmark`: заголовки, абзацы, списки,
//! таблицы, блоки кода, цитаты (включая GFM-алерты), сноски, зачёркивание,
//! списки задач, картинки, ссылки, инлайн-разметка. Документ оформляется CSS
//! (светлая/тёмная тема) и показывается в WebKitGTK (`ui::readme_view`).
//!
//! Относительные картинки переписываются на `resolve/main/`, относительные
//! ссылки — на `blob/main/` репозитория на huggingface.co. YAML front matter
//! отбрасывается. Опасные raw-HTML-теги (script/style/iframe/...) вырезаются,
//! атрибуты `on*=` и `javascript:`-URL удаляются.

use pulldown_cmark::{html, Event, Options, Parser, Tag};

const HF_BASE: &str = "https://huggingface.co";

/// Абсолютный URL (со схемой, протокол-относительный или якорь) не трогаем.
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

/// Конвертировать Markdown в самодостаточный HTML-документ.
///
/// `repo_id` нужен для переписывания относительных ссылок и картинок
/// (`org/model`).
pub fn markdown_to_html(md: &str, repo_id: &str) -> String {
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

    let events = Parser::new_ext(&body, opts).map(|ev| match ev {
        Event::Start(Tag::Image {
            link_type,
            dest_url,
            title,
            id,
        }) => {
            let url = if is_absolute_url(&dest_url) {
                dest_url.into_string()
            } else {
                resolve_url(repo_id, &dest_url)
            };
            Event::Start(Tag::Image {
                link_type,
                dest_url: url.into(),
                title,
                id,
            })
        }
        Event::Start(Tag::Link {
            link_type,
            dest_url,
            title,
            id,
        }) => {
            let url = if is_absolute_url(&dest_url) {
                dest_url.into_string()
            } else {
                blob_url(repo_id, &dest_url)
            };
            Event::Start(Tag::Link {
                link_type,
                dest_url: url.into(),
                title,
                id,
            })
        }
        Event::Html(h) => Event::Html(sanitize_raw_html(&h).into()),
        Event::InlineHtml(h) => Event::InlineHtml(sanitize_raw_html(&h).into()),
        other => other,
    });

    let mut body_html = String::new();
    html::push_html(&mut body_html, events);

    format!(
        "<!DOCTYPE html>\n<html lang=\"ru\">\n<head>\n<meta charset=\"utf-8\">\n\
<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
<style>{CSS}</style>\n</head>\n<body><main class=\"markdown-body\">{body_html}</main></body>\n</html>\n"
    )
}

/// Удалить комментарии и опасные теги, вычистить `on*=` и `javascript:`.
fn sanitize_raw_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(lt) = rest.find('<') {
        out.push_str(&rest[..lt]);
        let after = &rest[lt..];
        if after.starts_with("<!--") {
            match after.find("-->") {
                Some(end) => {
                    rest = &after[end + 3..];
                    continue;
                }
                None => return out,
            }
        }
        let Some(gt) = find_tag_end(after) else {
            out.push_str(after);
            return out;
        };
        let tag = &after[..=gt];
        if !is_blocked_tag(tag) {
            out.push_str(&strip_unsafe_attrs(tag));
        }
        rest = &after[gt + 1..];
    }
    out.push_str(rest);
    out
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

fn is_blocked_tag(tag: &str) -> bool {
    matches!(
        tag_name(tag).as_str(),
        "script"
            | "style"
            | "iframe"
            | "object"
            | "embed"
            | "link"
            | "meta"
            | "base"
            | "form"
            | "noscript"
            | "template"
    )
}

fn strip_unsafe_attrs(tag: &str) -> String {
    let Some(inner) = tag.strip_prefix('<').and_then(|t| t.strip_suffix('>')) else {
        return tag.to_string();
    };
    let trimmed = inner.trim();
    if trimmed.is_empty()
        || trimmed.starts_with('/')
        || trimmed.starts_with('!')
        || trimmed.starts_with('?')
    {
        return tag.to_string();
    }
    let name_end = trimmed.find(char::is_whitespace).unwrap_or(trimmed.len());
    let name = &trimmed[..name_end];
    let mut attrs = trimmed[name_end..].trim();
    let self_closing = attrs.ends_with('/');
    if self_closing {
        attrs = attrs[..attrs.len() - 1].trim_end();
    }

    let mut out = String::new();
    out.push('<');
    out.push_str(name);
    let bytes = attrs.as_bytes();
    let mut i = 0;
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
        let attr_name = attrs[start..i].to_ascii_lowercase();
        while i < bytes.len() && (bytes[i] as char).is_whitespace() {
            i += 1;
        }
        let mut value: Option<String> = None;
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
                value = Some(attrs[vstart..i].to_string());
                if i < bytes.len() {
                    i += 1;
                }
            } else {
                let vstart = i;
                while i < bytes.len() && !(bytes[i] as char).is_whitespace() {
                    i += 1;
                }
                value = Some(attrs[vstart..i].to_string());
            }
        }
        let end = i;
        let bad_name = attr_name.starts_with("on");
        let bad_value = value
            .as_deref()
            .map(|v| {
                let v = v.trim().to_ascii_lowercase();
                v.starts_with("javascript:")
                    || v.starts_with("vbscript:")
                    || v.starts_with("data:text/html")
            })
            .unwrap_or(false);
        if !attr_name.is_empty() && !bad_name && !bad_value {
            out.push(' ');
            out.push_str(&attrs[start..end]);
        }
    }
    if self_closing {
        out.push_str(" /");
    }
    out.push('>');
    out
}

const CSS: &str = r#"
:root {
  --bg: #ffffff;
  --fg: #1f2328;
  --muted: #59636e;
  --border: #d1d9e0;
  --code-bg: #f6f8fa;
  --link: #0969da;
  --table-alt: #f6f8fa;
}
html.dark {
  --bg: #1e1e1e;
  --fg: #e6e6e6;
  --muted: #a0a0a0;
  --border: #3a3a3a;
  --code-bg: #2a2a2a;
  --link: #6cb4ff;
  --table-alt: #252525;
}
* { box-sizing: border-box; }
html, body { margin: 0; padding: 0; background: var(--bg); color: var(--fg); }
body {
  font-family: system-ui, "Adwaita Sans", "Cantarell", "Noto Sans", sans-serif;
  font-size: 15px;
  line-height: 1.55;
}
main { max-width: 920px; margin: 0 auto; padding: 18px 28px 48px; overflow-wrap: break-word; }
h1, h2, h3, h4, h5, h6 { margin: 1.4em 0 .6em; font-weight: 700; line-height: 1.25; }
h1 { font-size: 2em; padding-bottom: .3em; border-bottom: 1px solid var(--border); }
h2 { font-size: 1.5em; padding-bottom: .3em; border-bottom: 1px solid var(--border); }
h3 { font-size: 1.25em; }
h4 { font-size: 1.05em; }
h5, h6 { font-size: .95em; color: var(--muted); }
h1:first-child, h2:first-child, h3:first-child { margin-top: .3em; }
p, ul, ol, blockquote, pre, table, dl { margin: 0 0 1em; }
a { color: var(--link); text-decoration: none; }
a:hover { text-decoration: underline; }
code, kbd, samp {
  font-family: ui-monospace, "Adwaita Mono", "DejaVu Sans Mono", monospace;
  font-size: .9em;
  background: var(--code-bg);
  padding: .15em .35em;
  border-radius: 5px;
}
pre {
  background: var(--code-bg);
  border: 1px solid var(--border);
  border-radius: 8px;
  padding: 12px 14px;
  overflow-x: auto;
}
pre code { background: transparent; padding: 0; font-size: .88em; white-space: pre; }
blockquote {
  margin-left: 0;
  padding: .2em 1em;
  color: var(--muted);
  border-left: 4px solid var(--border);
}
blockquote.markdown-alert {
  background: var(--code-bg);
  border-radius: 6px;
  padding: .6em 1em;
}
ul, ol { padding-left: 1.8em; }
li + li { margin-top: .2em; }
li > input[type=checkbox] { margin: 0 .4em 0 -1.4em; vertical-align: middle; }
img { max-width: 100%; height: auto; }
table {
  border-collapse: collapse;
  display: block;
  width: max-content;
  max-width: 100%;
  overflow-x: auto;
}
th, td { border: 1px solid var(--border); padding: 6px 12px; }
th { background: var(--code-bg); font-weight: 600; }
tr:nth-child(2n) td { background: var(--table-alt); }
hr { border: 0; border-top: 1px solid var(--border); margin: 1.6em 0; }
del { color: var(--muted); }
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_front_matter_and_renders_heading() {
        let md = "---\nlanguage: en\ntags:\n- exbert\n---\n\n# GPT-2\n\nHello world.\n";
        let out = markdown_to_html(md, "org/gpt2");
        assert!(!out.contains("language: en"), "{out}");
        assert!(out.contains("<h1>GPT-2</h1>"), "{out}");
        assert!(out.contains("<p>Hello world.</p>"), "{out}");
    }

    #[test]
    fn renders_inline_markup_and_links() {
        let out = markdown_to_html(
            "Text **bold** and *it* and `code` and [link](https://x.y/z) and ~~old~~.\n",
            "org/model",
        );
        assert!(out.contains("<strong>bold</strong>"), "{out}");
        assert!(out.contains("<em>it</em>"), "{out}");
        assert!(out.contains("<code>code</code>"), "{out}");
        assert!(out.contains("<a href=\"https://x.y/z\">link</a>"), "{out}");
        assert!(out.contains("<del>old</del>"), "{out}");
    }

    #[test]
    fn renders_lists_code_and_tasks() {
        let md = "- one\n- two\n  - nested\n\n1. first\n\n- [x] done\n- [ ] todo\n\n```python\nx = 1 < 2\n```\n";
        let out = markdown_to_html(md, "org/model");
        assert!(out.contains("<li>one</li>"), "{out}");
        assert!(out.contains("<li>nested</li>"), "{out}");
        assert!(out.contains("<ol>"), "{out}");
        assert!(out.contains("type=\"checkbox\""), "{out}");
        assert!(
            out.contains("<pre><code class=\"language-python\">x = 1 &lt; 2\n</code></pre>"),
            "{out}"
        );
    }

    #[test]
    fn renders_table_and_quote() {
        let md = "| a | b |\n|---|---|\n| 1 | 2 |\n\n> Note\n";
        let out = markdown_to_html(md, "org/model");
        assert!(out.contains("<table>"), "{out}");
        assert!(out.contains("<th>a</th>"), "{out}");
        assert!(out.contains("<td>1</td>"), "{out}");
        assert!(out.contains("<blockquote>"), "{out}");
    }

    #[test]
    fn rewrites_relative_images_and_links() {
        let md = "![alt](images/a.png)\n\n[doc](docs/a.md)\n\n[abs](https://e.x/y)\n\n[anchor](#sec)\n";
        let out = markdown_to_html(md, "org/model");
        assert!(
            out.contains("src=\"https://huggingface.co/org/model/resolve/main/images/a.png\""),
            "{out}"
        );
        assert!(
            out.contains("href=\"https://huggingface.co/org/model/blob/main/docs/a.md\""),
            "{out}"
        );
        assert!(out.contains("href=\"https://e.x/y\""), "{out}");
        assert!(out.contains("href=\"#sec\""), "{out}");
    }

    #[test]
    fn strips_scripts_and_event_handlers_from_raw_html() {
        let out = markdown_to_html(
            "a <script>alert(1)</script> & b\n\n<div align=\"center\" onclick=\"x()\"><img src=\"x.png\"></div>\n",
            "org/model",
        );
        assert!(out.contains("a ") && out.contains(" &amp; b"), "{out}");
        assert!(!out.contains("<script"), "{out}");
        assert!(!out.contains("onclick"), "{out}");
        assert!(out.contains("<div align=\"center\">"), "{out}");
    }
}

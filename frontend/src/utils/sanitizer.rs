use ammonia::Builder;
use pulldown_cmark::{html, CodeBlockKind, CowStr, Event, Options, Parser, Tag, TagEnd};

/// Escapes HTML special characters for safe embedding inside `<pre><code>` and labels.
#[must_use]
pub fn escape_html(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#x27;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Renders Markdown using `pulldown-cmark`, wraps fenced/indented code blocks in
/// horizontally scrollable containers with a copy button, and strictly sanitizes
/// the resulting HTML using `ammonia` to eliminate XSS vectors.
#[must_use]
pub fn render_safe_markdown(markdown: &str) -> String {
    if markdown.trim().is_empty() {
        return String::new();
    }

    let options = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS;

    let parser = Parser::new_ext(markdown, options);
    let mut transformed: Vec<Event<'_>> = Vec::new();
    let mut in_code_block = false;
    let mut code_lang = String::from("text");
    let mut code_buf = String::new();

    for event in parser {
        match event {
            Event::Start(Tag::CodeBlock(kind)) => {
                in_code_block = true;
                code_buf.clear();
                code_lang = match kind {
                    CodeBlockKind::Fenced(lang) => {
                        let first = lang.split_whitespace().next().unwrap_or("");
                        if first.is_empty() {
                            String::from("text")
                        } else {
                            first.to_string()
                        }
                    }
                    CodeBlockKind::Indented => String::from("text"),
                };
            }
            Event::End(TagEnd::CodeBlock) => {
                in_code_block = false;
                let safe_lang = escape_html(&code_lang);
                let safe_code = escape_html(&code_buf);
                let block_html = format!(
                    "<div class=\"code-block-wrapper\">\
                     <div class=\"code-block-header\">\
                     <span>{safe_lang}</span>\
                     <button type=\"button\" class=\"code-copy-btn\" data-copy-code=\"1\">Copy</button>\
                     </div>\
                     <div class=\"code-block-scroll\"><pre><code class=\"language-{safe_lang}\">{safe_code}</code></pre></div>\
                     </div>"
                );
                transformed.push(Event::Html(CowStr::from(block_html)));
                code_buf.clear();
            }
            Event::Text(text) if in_code_block => {
                code_buf.push_str(&text);
            }
            Event::Code(code) if in_code_block => {
                code_buf.push_str(&code);
            }
            Event::SoftBreak | Event::HardBreak if in_code_block => {
                code_buf.push('\n');
            }
            other => {
                if !in_code_block {
                    transformed.push(other);
                }
            }
        }
    }

    // Handle unclosed fenced code blocks gracefully while streaming.
    if in_code_block {
        let safe_lang = escape_html(&code_lang);
        let safe_code = escape_html(&code_buf);
        let block_html = format!(
            "<div class=\"code-block-wrapper\">\
             <div class=\"code-block-header\">\
             <span>{safe_lang}</span>\
             <button type=\"button\" class=\"code-copy-btn\" data-copy-code=\"1\">Copy</button>\
             </div>\
             <div class=\"code-block-scroll\"><pre><code class=\"language-{safe_lang}\">{safe_code}</code></pre></div>\
             </div>"
        );
        transformed.push(Event::Html(CowStr::from(block_html)));
    }

    let mut raw_html = String::new();
    html::push_html(&mut raw_html, transformed.into_iter());

    sanitize_html(&raw_html)
}

/// Strips dangerous tags (`<script>`, `<iframe>`, `<object>`), event attributes (`on*`),
/// and unsafe URL schemes (`javascript:`) via `ammonia`.
#[must_use]
pub fn sanitize_html(raw_html: &str) -> String {
    let mut builder = Builder::default();
    builder.add_tags(["div", "span", "button"]);
    builder.add_tag_attributes("div", ["class"]);
    builder.add_tag_attributes("span", ["class"]);
    builder.add_tag_attributes("button", ["class", "type", "data-copy-code"]);
    builder.add_tag_attributes("pre", ["class"]);
    builder.add_tag_attributes("code", ["class"]);
    builder.clean(raw_html).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_xss_vectors() {
        let input = "Hello <script>alert('xss')</script><iframe src=\"https://evil.com\"></iframe><object data=\"x\"></object><a href=\"javascript:alert(1)\" onclick=\"evil()\">click</a><img src=x onerror=\"alert(1)\">";
        let output = render_safe_markdown(input);
        assert!(!output.contains("<script"));
        assert!(!output.contains("<iframe"));
        assert!(!output.contains("<object"));
        assert!(!output.contains("javascript:"));
        assert!(!output.contains("onclick"));
        assert!(!output.contains("onerror"));
    }

    #[test]
    fn renders_scrollable_code_blocks_with_copy_button() {
        let input = "```rust\nfn main() { println!(\"<ok>\"); }\n```";
        let output = render_safe_markdown(input);
        assert!(output.contains("code-block-wrapper"));
        assert!(output.contains("code-block-scroll"));
        assert!(output.contains("code-copy-btn"));
        assert!(output.contains("language-rust"));
        assert!(output.contains("&lt;ok&gt;"));
    }
}

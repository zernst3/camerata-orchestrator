//! Shared markdown-to-HTML renderer. Used by the chat bubble and the docs view.
//!
//! GFM tables + strikethrough enabled so rule tables and doc tables render as
//! actual HTML tables rather than pipe-delimited text.

use pulldown_cmark::{html, CowStr, Event, LinkType, Options, Parser, Tag, TagEnd};

/// Render `src` (Markdown) to an HTML string, safe for `dangerous_inner_html` whoever wrote it:
///
/// * HTML in the text is shown as text. Only the elements this renderer makes are built.
/// * A link keeps its address when that is `http`, `https`, `mailto` or a place on the page.
///   Any other link is its words.
/// * An image is a link to it, so showing a text makes no request.
pub fn md_to_html(src: &str) -> String {
    to_html(src, true)
}

/// [`md_to_html`] with nothing to press: a link or an image is its words with the address behind
/// them, as text.
pub fn md_to_html_without_links(src: &str) -> String {
    to_html(src, false)
}

fn to_html(src: &str, links: bool) -> String {
    let mut opts = Options::empty();
    opts.insert(Options::ENABLE_TABLES);
    opts.insert(Options::ENABLE_STRIKETHROUGH);
    // For each open link or image, whether it became a link (links do not nest).
    let mut open: Vec<bool> = Vec::new();
    // Without links, the address to write behind each open one.
    let mut addresses: Vec<String> = Vec::new();
    let events = Parser::new_ext(src, opts).filter_map(|event| match event {
        Event::Html(text) | Event::InlineHtml(text) => Some(Event::Text(text)),
        Event::Start(Tag::HtmlBlock) => Some(Event::Start(Tag::Paragraph)),
        Event::End(TagEnd::HtmlBlock) => Some(Event::End(TagEnd::Paragraph)),
        Event::Start(
            Tag::Link {
                link_type,
                dest_url,
                title,
                ..
            }
            | Tag::Image {
                link_type,
                dest_url,
                title,
                ..
            },
        ) => {
            if !links {
                addresses.push(dest_url.to_string());
                return None;
            }
            let keep = !open.contains(&true)
                && (link_type == LinkType::Email || opens_as_a_page(&dest_url));
            open.push(keep);
            keep.then_some(Event::Start(Tag::Link {
                link_type,
                dest_url,
                title,
                id: CowStr::Borrowed(""),
            }))
        }
        Event::End(TagEnd::Link | TagEnd::Image) => {
            if !links {
                let address = addresses.pop().unwrap_or_default();
                return Some(Event::Text(format!(" ({address})").into()));
            }
            (open.pop() == Some(true)).then_some(Event::End(TagEnd::Link))
        }
        other => Some(other),
    });
    let mut out = String::new();
    html::push_html(&mut out, events);
    out
}

/// Whether `url` names a web page, a mail address or a place on the page it is on.
fn opens_as_a_page(url: &str) -> bool {
    url.starts_with('#')
        || url.split_once(':').is_some_and(|(scheme, _)| {
            ["http", "https", "mailto"]
                .iter()
                .any(|known| scheme.eq_ignore_ascii_case(known))
        })
}

#[cfg(test)]
mod tests {
    use super::{md_to_html, md_to_html_without_links};

    #[test]
    fn without_links_an_address_is_shown_and_cannot_be_pressed() {
        for src in [
            "[a](https://example.com/x)",
            "<https://example.com/x>",
            "![a](https://example.com/x)",
            "[![a](https://example.com/x)](https://example.com/y)",
            "[a][r]\n\n[r]: https://example.com/x",
        ] {
            let html = md_to_html_without_links(src);
            assert!(!html.contains("<a") && !html.contains("<img"), "{html}");
            assert!(html.contains("https://example.com/x"), "{html}");
        }
        assert!(md_to_html_without_links("**b** `c`").contains("<strong>b</strong>"));
    }

    #[test]
    fn empty_input_yields_empty_output() {
        assert_eq!(md_to_html(""), "");
    }

    #[test]
    fn paragraph_wraps_in_p_tags() {
        assert_eq!(md_to_html("hello"), "<p>hello</p>\n");
    }

    #[test]
    fn emphasis_renders_as_em() {
        assert!(md_to_html("*hi*").contains("<em>hi</em>"));
    }

    #[test]
    fn gfm_table_renders_as_html_table() {
        // GFM tables are explicitly enabled; a pipe table must become a real <table>,
        // not pass through as literal pipe text.
        let src = "| a | b |\n|---|---|\n| 1 | 2 |";
        let html = md_to_html(src);
        assert!(
            html.contains("<table>"),
            "expected a table element, got: {html}"
        );
        assert!(
            html.contains("<th>a</th>") || html.contains("<th>a"),
            "header cell missing"
        );
    }

    /// The text can come from an issue comment, a repository or a model, and the window it is shown
    /// in is the app itself. HTML in it is shown as text.
    #[test]
    fn html_in_the_text_is_shown_and_not_built() {
        for src in [
            "<img src=x onerror=\"go()\">",
            "before <img src=x onerror=\"go()\"> after",
            "<script>go()</script>",
            "| a |\n|---|\n| <iframe src=\"https://example.com\"></iframe> |",
            "<div\nonclick=\"go()\">\n\ntext\n\n</div>",
            "- <svg onload=go()>\n- two",
        ] {
            let html = md_to_html(src).to_lowercase();
            for tag in ["<img", "<script", "<iframe", "<div", "<svg"] {
                assert!(!html.contains(tag), "{src:?} became {html}");
            }
            assert!(html.contains("&lt;"), "{src:?} is not shown: {html}");
        }
    }

    #[test]
    fn a_link_keeps_only_an_address_a_browser_opens_as_a_page() {
        for src in [
            "[a](javascript:go())",
            "[a](JavaScript:go())",
            "[a](java&#115;cript:go())",
            "[a](data:text/html,x)",
            "[a](file:///etc/hosts)",
            "[a](vbscript:x)",
            "[a](//example.com)",
            "[a][r]\n\n[r]: javascript:go()",
            "<javascript:go()>",
        ] {
            let html = md_to_html(src);
            assert!(!html.contains("href"), "{src:?} became {html}");
        }
        for (src, href) in [
            (
                "[a](https://example.com/x?y=1)",
                "https://example.com/x?y=1",
            ),
            ("[a](HTTP://example.com)", "HTTP://example.com"),
            ("<https://example.com>", "https://example.com"),
            ("[a](mailto:a@example.com)", "mailto:a@example.com"),
            ("[a](#setup)", "#setup"),
        ] {
            let html = md_to_html(src);
            assert!(
                html.contains(&format!("href=\"{href}\"")),
                "{src:?} became {html}"
            );
        }
    }

    /// Showing a text never makes a request: an image is a link to it, with its own words.
    #[test]
    fn an_image_is_a_link_and_is_not_loaded() {
        let html = md_to_html("![a chart](https://example.com/a.png?x=1)");
        assert!(!html.contains("<img"), "{html}");
        assert!(
            html.contains("<a href=\"https://example.com/a.png?x=1\">a chart</a>"),
            "{html}"
        );
        let html = md_to_html("![a chart](data:image/svg+xml,x)");
        assert!(
            html.contains("a chart") && !html.contains("data:"),
            "{html}"
        );
        // Inside a link there is no second link: the words stay in the outer one.
        let html = md_to_html("[![build](https://example.com/b.svg)](https://example.com/ci)");
        assert_eq!(
            html,
            "<p><a href=\"https://example.com/ci\">build</a></p>\n"
        );
    }

    #[test]
    fn strikethrough_extension_is_enabled() {
        // ENABLE_STRIKETHROUGH means `~~x~~` becomes <del>; without it, it stays literal.
        assert!(md_to_html("~~gone~~").contains("<del>gone</del>"));
    }
}

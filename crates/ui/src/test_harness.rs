//! The one server-side-rendering helper for the cockpit's views (review spec section 1, rule 3).
//!
//! `render_props` renders any props-only component to a complete HTML document carrying the app's
//! real stylesheet (`style::GLOBAL_CSS`) and the bundled fonts' `@font-face` rules, so the same function serves a unit
//! test (assert on the markup) and the gallery subcommand (write a page an agent can screenshot).
//! Older per-file `VirtualDom` helpers keep working; new screens use this one.

use dioxus::prelude::*;

use crate::style::GLOBAL_CSS;

/// What a static page needs that the app window does not: the app clips its window to the viewport
/// and scrolls inside panes, so a page that rendered a whole screen would show only its first
/// screenful. These rules let the page grow and scroll as a document, and change nothing else.
pub const PAGE_OVERRIDES: &str = "html, body { height: auto; overflow: auto; } \
.app-root { height: auto; min-height: 100vh; overflow: visible; justify-content: flex-start; }";

/// Render `component` with `props` to the markup it draws, with no document around it.
pub fn render_fragment<P: Clone + 'static>(component: fn(P) -> Element, props: P) -> String {
    let mut vdom = VirtualDom::new_with_props(component, props);
    vdom.rebuild_in_place();
    dioxus_ssr::render(&vdom)
}

/// Render `component` with `props` to a full HTML document: doctype, the fonts link, the global
/// stylesheet inlined, and the component's markup inside the app root.
pub fn render_props<P: Clone + 'static>(component: fn(P) -> Element, props: P) -> String {
    document("Camerata gallery", &render_fragment(component, props))
}

/// Where a gallery page finds the bundled fonts: the gallery writes them once into `fonts/` at its
/// root (`gallery::write_gallery`), and every page sits one folder below it, next to its screen's
/// other states. The page names the files relative to itself, so it needs no server and no network.
pub const GALLERY_FONTS_PREFIX: &str = "../fonts/";

/// Wrap already-rendered `body` markup in the same document shell `render_props` uses, for a page
/// one folder below the gallery's root.
pub fn document(title: &str, body: &str) -> String {
    document_with_fonts(title, body, GALLERY_FONTS_PREFIX)
}

/// [`document`] for a page whose bundled fonts are found under `fonts_prefix` (the gallery's own
/// index sits at the root, one level up).
pub fn document_with_fonts(title: &str, body: &str, fonts_prefix: &str) -> String {
    let font_faces = camerata_ui::fonts::font_face_css(fonts_prefix);
    format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
         <title>{title}</title>\n<style>{font_faces}</style>\n<style>{GLOBAL_CSS}</style>\n\
         <style>{PAGE_OVERRIDES}</style>\n</head>\n\
         <body>\n<div class=\"app-root\">{body}</div>\n</body>\n</html>\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, PartialEq, Props)]
    struct Hello {
        who: String,
    }

    #[component]
    fn Greeting(props: Hello) -> Element {
        rsx! { p { class: "greeting", "hello {props.who}" } }
    }

    #[test]
    fn render_props_draws_the_component_with_its_props() {
        let html = render_props(
            Greeting,
            Hello {
                who: "gallery".into(),
            },
        );
        assert!(html.contains("hello gallery"), "{html}");
    }

    #[test]
    fn render_props_returns_a_full_document_with_the_real_css_and_fonts() {
        let html = render_props(Greeting, Hello { who: "x".into() });
        assert!(html.starts_with("<!DOCTYPE html>"));
        assert!(
            html.contains(GLOBAL_CSS),
            "the global stylesheet is inlined whole"
        );
        assert!(
            html.contains("@font-face") && html.contains("url(\"../fonts/Inter-Regular.ttf\")"),
            "the bundled fonts are linked relative to the page"
        );
        assert!(
            !html.contains("http://") && !html.contains("https://"),
            "no font (or anything else) is fetched from the network"
        );
        assert!(html.contains("<meta name=\"viewport\""));
    }

    #[test]
    fn render_fragment_has_no_document_around_it() {
        let html = render_fragment(Greeting, Hello { who: "x".into() });
        assert!(!html.contains("<html"));
        assert!(html.contains("greeting"));
    }
}

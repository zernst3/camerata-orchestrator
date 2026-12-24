//! Astro (<https://docs.astro.build/en/guides/endpoints/>): `src/pages/api/clean.ts` answers
//! `/api/clean` with the methods it exports, and `ALL` takes the rest. Without `output: "server"` or
//! `prerender = false` the answer is made while the app is built.

use super::super::form::Why;
use super::nuxt::without_index;
use super::{folders, is_code, lists, Found, Project};
use crate::client_server::server::pattern::Pattern;
use crate::client_server::syntax::is_ecma;

/// Settings that change what an address does.
const CHANGES: [&str; 5] = ["base:", "i18n", "redirects", "srcDir", "trailingSlash"];

pub(super) fn read(project: &Project<'_>) -> Found {
    let config = project.find(|p| p.starts_with("astro.config."));
    if let Some(file) = config.filter(|c| CHANGES.iter().any(|w| c.text.contains(w))) {
        return Found::not_read(file);
    }
    let mut found = Found::default();
    found.files_of(project, "public/");
    // An integration may bring routes of its own.
    if let Some(file) = config.filter(|c| lists(c.text, "integrations:")) {
        found.open(Pattern::default(), Why::PartNotRead, file);
    }
    let squeezed = |text: &str| text.replace([' ', '\''], "").replace('"', "");
    let is_server = config.is_some_and(|c| squeezed(c.text).contains("output:server"));
    for file in &project.files {
        if is_code(file.inner, "src/middleware") {
            found.front(file);
        }
        let Some(inner) = file.inner.strip_prefix("src/pages/") else {
            continue;
        };
        let Some((stem, ending)) = inner.rsplit_once('.') else {
            continue;
        };
        let is_page = matches!(ending, "astro" | "md" | "mdx" | "html");
        if !is_page && !is_ecma(inner) {
            continue;
        }
        let own = squeezed(file.text);
        let is_live = own.contains("prerender=false") || (is_server && !own.contains("prerender="));
        match folders(without_index(stem), false) {
            Err(start) => found.open(start, Why::PartNotRead, file),
            // Only the addresses it lists are there.
            Ok(pattern) if own.contains("getStaticPaths") => {
                found.open(pattern, Why::PartNotRead, file);
            }
            Ok(pattern) if is_page => found.page(pattern, file),
            Ok(pattern) if !is_live => found.open(pattern, Why::MadeInBuild, file),
            Ok(pattern) => found.route(pattern, project.exported(file, "ALL"), file),
        }
    }
    found
}

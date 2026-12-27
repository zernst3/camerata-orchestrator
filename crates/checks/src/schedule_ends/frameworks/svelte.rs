//! SvelteKit (<https://svelte.dev/docs/kit/routing>): `src/routes/api/clean/+server.ts` answers
//! `/api/clean` with the methods it exports, `+page.svelte` is a page, and `src/hooks.server.ts`
//! sees every request first.

use super::super::form::{Ending, Why};
use super::{folders, is_code, Found, Project};
use crate::client_server::server::Methods;
use crate::extract::resolver::directory_of;

pub(super) fn read(project: &Project<'_>) -> Found {
    let changes = |inner: &str, text: &str| {
        (is_code(inner, "svelte.config") && ["paths", "files"].iter().any(|w| text.contains(w)))
            || (is_code(inner, "src/hooks") && text.contains("reroute"))
    };
    if let Some(file) = project.files.iter().find(|f| changes(f.inner, f.text)) {
        return Found::not_read(file);
    }
    let mut found = Found::default();
    let mut servers = Vec::new();
    found.files_of(project, "static/");
    for file in &project.files {
        if is_code(file.inner, "src/hooks.server") {
            found.front(file);
        }
        let Some(inner) = file.inner.strip_prefix("src/routes/") else {
            continue;
        };
        if file.text.contains("trailingSlash") {
            found.ending = Ending::NotShown;
        }
        let name = inner.rsplit('/').next().unwrap_or(inner);
        let is_server = is_code(name, "+server");
        // `+page@shop.svelte` takes another layout.
        let is_page = name.starts_with("+page") && name.ends_with(".svelte");
        if !is_server && !is_page {
            continue;
        }
        match folders(directory_of(inner), true) {
            Err(start) => found.open(start, Why::PartNotRead, file),
            Ok(pattern) if is_page => found.page(pattern, file),
            Ok(pattern) if built(file.text) => {
                servers.push(pattern.clone());
                found.open(pattern, Why::MadeInBuild, file);
            }
            Ok(pattern) => {
                servers.push(pattern.clone());
                let methods: Methods = project.exported(file, "fallback");
                found.route(pattern, methods, file);
            }
        }
    }
    // `GET` goes to the page only when the caller asks for HTML first
    // (<https://svelte.dev/docs/kit/routing>, content negotiation).
    for page in &mut found.routes {
        page.only_html = page.place.file.ends_with(".svelte") && servers.contains(&page.pattern);
    }
    found
}

/// Whether the answer of an endpoint is made once, while the app is built.
fn built(text: &str) -> bool {
    text.contains("prerender") && !text.contains("prerender = false")
}

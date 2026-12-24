//! Nuxt (<https://nuxt.com/docs/4.x/directory-structure/server>): `server/api/clean.get.ts` answers
//! `GET /api/clean`, without a method in its name every one; `server/routes` does the same from the
//! top, `pages` holds pages, and `server/middleware` sees every request first.

use super::super::form::Why;
use super::{folders, lists, File, Found, Project};
use crate::client_server::server::pattern::{Part, Pattern};
use crate::client_server::server::Methods;
use crate::client_server::syntax::is_ecma;
use crate::extract::resolver::directory_of;

/// Settings that move a folder or change what an address does.
const CHANGES: [&str; 13] = [
    "apiBaseURL",
    "apiDir",
    "baseURL",
    "devHandlers",
    "dir:",
    "extends",
    "handlers",
    "routeRules",
    "routesDir",
    "scanDirs",
    "serverDir",
    "serverHandlers",
    "srcDir",
];

pub(super) fn read(project: &Project<'_>) -> Found {
    let config = project.find(|p| p.starts_with("nuxt.config."));
    let changed = config.filter(|c| CHANGES.iter().any(|w| c.text.contains(w)));
    let other = || project.find(|p| p.starts_with("nitro.config.") || p.starts_with("layers/"));
    if let Some(file) = changed.or_else(other) {
        return Found::not_read(file);
    }
    let mut found = Found::default();
    found.files_of(project, "public/");
    // A module or a plugin may bring routes of its own.
    let brings = |f: &&File<'_>| {
        f.inner.starts_with("modules/")
            || f.inner.starts_with("server/plugins/")
            || (f.inner.starts_with("nuxt.config.")
                && (lists(f.text, "modules:") || f.text.contains("hooks")))
    };
    if let Some(file) = project.files.iter().find(brings) {
        found.open(Pattern::default(), Why::PartNotRead, file);
    }
    for file in &project.files {
        if file.inner.starts_with("server/middleware/") && is_ecma(file.inner) {
            found.front(file);
        } else if let Some(inner) = file.inner.strip_prefix("server/api/") {
            handler(&mut found, file, inner, &["api"]);
        } else if let Some(inner) = file.inner.strip_prefix("server/routes/") {
            handler(&mut found, file, inner, &[]);
        } else {
            page(&mut found, file);
        }
    }
    found
}

fn handler(found: &mut Found, file: &File<'_>, inner: &str, above: &[&str]) {
    let Some((stem, _)) = inner.rsplit_once('.').filter(|_| is_ecma(inner)) else {
        return;
    };
    let below = |mut pattern: Pattern| {
        let above = above.iter().map(|s| Part::Text((*s).to_string()));
        pattern.0.splice(0..0, above);
        pattern
    };
    let (stem, last) = match stem.rsplit_once('.') {
        Some((stem, last)) if !last.contains('/') => (stem, Some(last)),
        _ => (stem, None),
    };
    let (stem, methods) = match last {
        Some("get" | "post" | "put" | "patch" | "delete" | "head" | "options") => {
            let method = last.unwrap_or_default().to_ascii_uppercase();
            (stem.to_string(), Methods::of([method.as_str()]))
        }
        // Only in one kind of build.
        Some("dev" | "prod" | "prerender") => {
            found.open(below(Pattern::default()), Why::PartNotRead, file);
            return;
        }
        // `feed.xml.ts`, and a handler that may ask for the method itself.
        _ => {
            let asks = ["assertMethod", "isMethod", "getMethod", ".method"]
                .iter()
                .any(|w| file.text.contains(w));
            let all = if asks {
                Methods::NotShown
            } else {
                Methods::Any
            };
            (
                last.map_or(stem.to_string(), |l| format!("{stem}.{l}")),
                all,
            )
        }
    };
    // Whether a folder in round brackets is left out depends on the version.
    let read = if stem.contains('(') {
        Err(Pattern::default())
    } else {
        folders(without_index(&stem), false)
    };
    match read {
        Ok(pattern) => found.route(below(pattern), methods, file),
        Err(start) => found.open(below(start), Why::PartNotRead, file),
    }
}

fn page(found: &mut Found, file: &File<'_>) {
    if matches!(file.inner, "app.vue" | "app/app.vue") {
        found.page(Pattern::default(), file);
        return;
    }
    let inner = file.inner.strip_prefix("app/").unwrap_or(file.inner);
    let Some(stem) = inner
        .strip_prefix("pages/")
        .and_then(|i| i.strip_suffix(".vue"))
    else {
        return;
    };
    let moves = file.text.contains("definePageMeta")
        && (file.text.contains("path:") || file.text.contains("alias"));
    match folders(without_index(stem), true) {
        Ok(pattern) if !moves => found.page(pattern, file),
        Ok(_) => found.open(Pattern::default(), Why::PartNotRead, file),
        Err(start) => found.open(start, Why::PartNotRead, file),
    }
}

/// `a/index` stands for `a`.
pub(super) fn without_index(stem: &str) -> &str {
    if stem == "index" || stem.ends_with("/index") {
        directory_of(stem)
    } else {
        stem
    }
}

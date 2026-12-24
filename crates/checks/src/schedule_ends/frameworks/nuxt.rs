//! Nuxt (<https://nuxt.com/docs/4.x/directory-structure/server>): `server/api/clean.get.ts` answers
//! `GET /api/clean`, without a method in its name every one; `server/routes` does the same from the
//! top, `pages` holds pages, and `server/middleware` sees every request first.

use super::super::form::Why;
use super::{folders, lists, File, Found, Project};
use crate::client_server::server::pattern::{Part, Pattern};
use crate::client_server::server::Methods;
use crate::client_server::syntax::{is_ecma, At, Value};
use crate::extract::resolver::directory_of;

const PLAIN: &str = "defineEventHandler";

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

/// Folders whose code no handler hands a request to.
pub(super) const NO_HELPERS: [&str; 8] = [
    "app/",
    "components/",
    "composables/",
    "pages/",
    "plugins/",
    "server/middleware/",
    "server/plugins/",
    "stores/",
];

/// Folders in which each file is a handler. One that gives out more is a helper as well.
pub(super) const HANDLERS: [&str; 2] = ["server/api/", "server/routes/"];

/// Functions of h3 that get the request and only read or answer. One that is missing here only
/// leaves the method open.
pub(super) const READS: [&str; 22] = [
    "deleteCookie",
    "getCookie",
    "getHeader",
    "getHeaders",
    "getQuery",
    "getRequestHeader",
    "getRequestHeaders",
    "getRequestIP",
    "getRequestURL",
    "getRouterParam",
    "getRouterParams",
    "getValidatedQuery",
    "parseCookies",
    "readBody",
    "readValidatedBody",
    "sendNoContent",
    "sendRedirect",
    "setCookie",
    "setHeader",
    "setResponseHeader",
    "setResponseStatus",
    "useRuntimeConfig",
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
            handler(project, &mut found, file, inner, &["api"]);
        } else if let Some(inner) = file.inner.strip_prefix("server/routes/") {
            handler(project, &mut found, file, inner, &[]);
        } else {
            page(&mut found, file);
        }
    }
    found
}

/// The methods of a file without one in its name. Only the plain `defineEventHandler` is known to
/// take every request; a helper of the app may refuse some.
fn methods(project: &Project<'_>, file: &File<'_>) -> Methods {
    let program = &project.program;
    let Some(id) = project.file(file) else {
        return Methods::NotShown;
    };
    let Value::Code(call) = program.exported(id, "default") else {
        return Methods::NotShown;
    };
    let Some(module) = program.module(call.file) else {
        return Methods::NotShown;
    };
    let here = |node| At {
        file: call.file,
        node,
    };
    let is_call = module.tree.is(call.node, "call_expression");
    let callee = module.tree.child(call.node, "function");
    let is_plain = match callee.filter(|_| is_call).map(|f| program.value(here(f))) {
        Some(Value::Global(path)) => path == [PLAIN] && !project.is_own(PLAIN),
        Some(Value::Outside(o)) => {
            matches!(o.specifier, "h3" | "#imports") && o.members() == [PLAIN]
        }
        _ => false,
    };
    match module.arguments(call.node).as_slice() {
        [handler] if is_plain => project.of_every(program.value(here(*handler))),
        _ => Methods::NotShown,
    }
}

fn handler(project: &Project<'_>, found: &mut Found, file: &File<'_>, inner: &str, above: &[&str]) {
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
        _ => (
            last.map_or(stem.to_string(), |l| format!("{stem}.{l}")),
            methods(project, file),
        ),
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

//! Where a piece of JavaScript runs: on a server, only in the browser, or not shown.

use tree_sitter::{Node, Tree};

use crate::dead_code_checker::manifests::Packages;
use crate::extract::ecma_walk::{function_name, import_bindings, is_function_like, text};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Place {
    Server,
    Browser,
    Unknown,
}

/// Folders whose code runs on a server.
const SERVER_FOLDERS: &[&str] = &["server", "backend", "emails", "email"];

/// Modules that only server code loads.
const SERVER_MODULES: &[&str] = &[
    "express",
    "fastify",
    "hono",
    "koa",
    "nodemailer",
    "resend",
    "pdfkit",
    "server-only",
    "next/headers",
    "next/server",
    "firebase-admin",
    "firebase-functions",
    "fs",
    "fs/promises",
];

/// Dependencies of a package that is a server.
const SERVER_FRAMEWORKS: &[&str] = &["express", "fastify", "hono", "koa", "@nestjs/core"];

/// Dependencies of a package that draws screens.
const UI_LIBRARIES: &[&str] = &[
    "react",
    "vue",
    "svelte",
    "@angular/core",
    "solid-js",
    "preact",
];

/// Frameworks that render a component on the server first.
const RENDERING_FRAMEWORKS: &[&str] = &[
    "next",
    "nuxt",
    "gatsby",
    "astro",
    "vike",
    "@sveltejs/kit",
    "@solidjs/start",
    "@angular/ssr",
    "@react-router/node",
    "@react-router/serve",
    "@tanstack/react-start",
];

/// Tools that build an app that runs only on the viewer's device.
const CLIENT_TOOLS: &[&str] = &[
    "vite",
    "react-scripts",
    "parcel",
    "@vue/cli-service",
    "@angular/cli",
    "react-native",
    "expo",
    "electron",
];

/// Next.js files that are server components unless they say otherwise.
const NEXT_SERVER_FILES: &[&str] = &["page", "layout", "template", "loading", "not-found"];

/// The hooks whose callback runs in the browser, after loading.
const EFFECT_HOOKS: &[&str] = &["useEffect", "useLayoutEffect", "onMounted", "onMount"];

fn has_directive(source: &str, directive: &str) -> bool {
    source
        .lines()
        .take(20)
        .any(|l| l.trim().trim_end_matches(';').trim_matches(['"', '\'']) == directive)
}

/// Whether the file opts into the browser with `'use client'`. The server may still render it
/// first.
pub(crate) fn is_client_component(source: &str) -> bool {
    has_directive(source, "use client")
}

pub(crate) fn of_file(path: &str, source: &str, tree: &Tree, packages: &Packages) -> Place {
    let package = packages.nearest(path);
    let depends = |names: &[&str]| package.is_some_and(|p| p.depends_on(|d| names.contains(&d)));
    let segments: Vec<&str> = path.split('/').collect();
    let (base, folders) = segments.split_last().unwrap_or((&"", &[]));
    let stem = base.split('.').next().unwrap_or(base);
    if folders.contains(&"public") {
        return Place::Browser;
    }
    let is_next_api = folders.windows(2).any(|w| w == ["pages", "api"])
        || (stem == "route" && folders.contains(&"app"));
    let is_function = folders
        .windows(2)
        .any(|w| matches!(w, ["supabase" | "netlify", "functions"]));
    let imports_server_code = || {
        import_bindings(tree, source).values().any(|b| {
            SERVER_MODULES.contains(&b.specifier.as_str())
                || b.specifier.starts_with("node:")
                || b.specifier.starts_with("@react-email/")
        })
    };
    if !is_client_component(source)
        && (is_next_api
            || is_function
            || has_directive(source, "use server")
            || base.contains(".server.")
            || folders.iter().any(|f| SERVER_FOLDERS.contains(f))
            || imports_server_code()
            || (depends(&["next"])
                && folders.contains(&"app")
                && NEXT_SERVER_FILES.contains(&stem))
            || (depends(SERVER_FRAMEWORKS) && !depends(UI_LIBRARIES)))
    {
        return Place::Server;
    }
    let renders_on_a_server = package.is_some_and(|p| {
        p.depends_on(|d| {
            RENDERING_FRAMEWORKS.contains(&d)
                || SERVER_FRAMEWORKS.contains(&d)
                || d.starts_with("@remix-run/")
        })
    });
    if depends(CLIENT_TOOLS) && !renders_on_a_server {
        return Place::Browser;
    }
    Place::Unknown
}

/// Where one call runs. In a component that the server may render first, an effect, an event
/// handler and a branch that waits for the browser still run only there.
pub(super) fn of_call(call: Node<'_>, source: &str, file: Place) -> Place {
    if file == Place::Unknown && runs_after_loading(call, source) {
        Place::Browser
    } else {
        file
    }
}

fn runs_after_loading(call: Node<'_>, source: &str) -> bool {
    let mut child = call;
    while let Some(parent) = child.parent() {
        let waits = match parent.kind() {
            "ternary_expression" => parent
                .child_by_field_name("condition")
                .filter(|c| c.id() != child.id()),
            "binary_expression" => parent
                .child_by_field_name("left")
                .filter(|l| l.id() != child.id()),
            "if_statement" => parent
                .child_by_field_name("condition")
                .filter(|c| c.id() != child.id()),
            _ => None,
        }
        .is_some_and(|condition| asks_for_the_browser(text(condition, source)));
        if waits || (is_function_like(child) && is_browser_callback(child, parent, source)) {
            return true;
        }
        child = parent;
    }
    false
}

fn asks_for_the_browser(condition: &str) -> bool {
    let lower = condition.to_ascii_lowercase();
    [
        "mounted",
        "hydrated",
        "isclient",
        "isbrowser",
        "typeof window",
    ]
    .iter()
    .any(|w| lower.contains(w))
}

/// Whether `function`, held by `parent`, is the callback of an effect or handles an event.
fn is_browser_callback(function: Node<'_>, parent: Node<'_>, source: &str) -> bool {
    let is_handler_name = |name: &str| {
        ["on", "handle"].iter().any(|p| {
            name.strip_prefix(p)
                .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_uppercase()))
        })
    };
    if function_name(function, source).is_some_and(is_handler_name) {
        return true;
    }
    let Some(holder) = parent.parent() else {
        return false;
    };
    match holder.kind() {
        "call_expression" => holder.child_by_field_name("function").is_some_and(|f| {
            let name = text(f, source);
            EFFECT_HOOKS.contains(&name.rsplit('.').next().unwrap_or(name))
        }),
        "jsx_attribute" => holder
            .named_child(0)
            .is_some_and(|n| is_handler_name(text(n, source))),
        _ => false,
    }
}

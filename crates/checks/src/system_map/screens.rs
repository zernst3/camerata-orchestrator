//! The screens a framework makes from the folders: the Next.js app router (`app/**/page.tsx`) and
//! pages router (`pages/**`). Frameworks that name their screens another way are said to be not
//! read ([`FRAMEWORKS`]), so an app built with one never looks like an app with no screens.

use std::collections::HashSet;

use camerata_api_types::system_map::{CodeSpot, NotDeterminedReason, PartId, PartKind};

use super::build::{Builder, Found, Gap};
use super::services::{Manifest, Services};
use crate::model_calls::skipped;

/// Frameworks whose screens or server addresses are not read yet: the package, the name a person
/// knows it by and what is missing.
const FRAMEWORKS: &[(&str, &str, PartKind)] = &[
    ("nuxt", "Nuxt", PartKind::Screen),
    ("@sveltejs/kit", "SvelteKit", PartKind::Screen),
    ("astro", "Astro", PartKind::Screen),
    ("gatsby", "Gatsby", PartKind::Screen),
    ("@remix-run/react", "Remix", PartKind::Screen),
    ("@react-router/dev", "React Router", PartKind::Screen),
    ("react-router", "React Router", PartKind::Screen),
    ("react-router-dom", "React Router", PartKind::Screen),
    (
        "@tanstack/react-router",
        "TanStack Router",
        PartKind::Screen,
    ),
    ("vue-router", "Vue Router", PartKind::Screen),
    ("@angular/router", "Angular", PartKind::Screen),
    ("expo-router", "Expo Router", PartKind::Screen),
    (
        "@react-navigation/native",
        "React Navigation",
        PartKind::Screen,
    ),
    ("wouter", "Wouter", PartKind::Screen),
    ("express", "Express", PartKind::Endpoint),
    ("fastify", "Fastify", PartKind::Endpoint),
    ("koa", "Koa", PartKind::Endpoint),
    ("hono", "Hono", PartKind::Endpoint),
    ("@nestjs/core", "NestJS", PartKind::Endpoint),
    ("@hapi/hapi", "hapi", PartKind::Endpoint),
    (
        "firebase-functions",
        "Firebase Functions",
        PartKind::Endpoint,
    ),
    ("fastapi", "FastAPI", PartKind::Endpoint),
    ("flask", "Flask", PartKind::Endpoint),
    ("django", "Django", PartKind::Endpoint),
    ("starlette", "Starlette", PartKind::Endpoint),
    ("aiohttp", "aiohttp", PartKind::Endpoint),
    ("tornado", "Tornado", PartKind::Endpoint),
    ("streamlit", "Streamlit", PartKind::Screen),
    ("gradio", "Gradio", PartKind::Screen),
];

/// Servers that the reader of #1640 reads. One is only said to be not read when the package names
/// it and its code was not found.
const SERVERS_READ: &[&str] = &["Express", "Fastify", "Hono"];

/// A page with the files that hold its code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Screen {
    pub part: PartId,
    pub path: String,
    /// The layouts around it.
    pub frames: Vec<String>,
}

pub(super) fn read(
    files: &[(String, String)],
    services: &Services,
    map: &mut Builder,
) -> Vec<Screen> {
    let mut screens = Vec::new();
    let around: HashSet<&str> = files
        .iter()
        .map(|(path, _)| path.as_str())
        .filter(|path| is_frame(path))
        .collect();
    for (path, _) in files {
        map.work.add(1);
        if skipped(path) {
            continue;
        }
        let package = services.js_package_of(path);
        // With no package file at all the folder names are the only sign, and they are enough.
        if package.is_some_and(|(_, m)| !m.has("next")) {
            continue;
        }
        let root = package.map_or("", |(root, _)| root);
        if let Some(name) = next_screen(inside(path, root)) {
            let part = map.part(Found {
                kind: PartKind::Screen,
                name: &name,
                home: services.folder_of(path),
                system: None,
                at: CodeSpot::new(path, 1),
                made: true,
                told_apart: None,
                seen_in: services.of(path),
            });
            screens.extend(part.map(|part| Screen {
                part,
                path: path.clone(),
                frames: frames(path, root, &around),
            }));
        }
    }
    for manifest in services.manifests() {
        frameworks(manifest, services, map, |name, kind| {
            *kind == PartKind::Endpoint && SERVERS_READ.contains(&name)
        });
    }
    screens
}

/// The servers of [`SERVERS_READ`] that a package names and `is_read` does not know.
pub(super) fn servers_not_read(
    services: &Services,
    map: &mut Builder,
    is_read: impl Fn(&str, &str) -> bool,
) {
    for manifest in services.manifests() {
        let folder = manifest.path.rsplit_once('/').map_or("", |(f, _)| f);
        frameworks(manifest, services, map, |name, _| {
            !SERVERS_READ.contains(&name) || is_read(folder, name)
        });
    }
}

fn is_frame(path: &str) -> bool {
    let file = path.rsplit('/').next().unwrap_or(path);
    matches!(
        file.rsplit_once('.'),
        Some(("layout" | "template" | "_app", "tsx" | "jsx" | "ts" | "js"))
    )
}

/// The layouts that a page of the app router is shown in, or the `_app` of the pages router.
fn frames(path: &str, root: &str, around: &HashSet<&str>) -> Vec<String> {
    let above = path.len() - inside(path, root).len();
    let mut folder = path.rsplit_once('/').map_or("", |(folder, _)| folder);
    let mut out = Vec::new();
    while folder.len() > above {
        for name in ["layout", "template", "_app"] {
            for extension in ["tsx", "jsx", "ts", "js"] {
                let file = format!("{folder}/{name}.{extension}");
                if around.contains(file.as_str()) {
                    out.push(file);
                }
            }
        }
        folder = folder.rsplit_once('/').map_or("", |(above, _)| above);
    }
    out
}

fn frameworks(
    manifest: &Manifest,
    services: &Services,
    map: &mut Builder,
    left_out: impl Fn(&str, &PartKind) -> bool,
) {
    let mut said: Vec<&str> = Vec::new();
    for (package, name, kind) in FRAMEWORKS {
        let Some(line) = manifest.depends_on.get(*package) else {
            continue;
        };
        if said.contains(name) || left_out(name, kind) {
            continue;
        }
        said.push(name);
        map.gap(Gap {
            service: services.of(&manifest.path),
            part_kind: Some(kind.clone()),
            subject: Some((*name).into()),
            at: Some(CodeSpot::new(&manifest.path, *line)),
            ..Gap::new(NotDeterminedReason::FrameworkNotRead)
        });
    }
}

fn inside<'p>(path: &'p str, root: &str) -> &'p str {
    let rest = path.strip_prefix(root).unwrap_or(path);
    let rest = rest.strip_prefix('/').unwrap_or(rest);
    rest.strip_prefix("src/").unwrap_or(rest)
}

/// The address of the page a file is, as the folders write it (`/orders/[id]`).
fn next_screen(path: &str) -> Option<String> {
    let (stem, extension) = path.rsplit_once('.')?;
    if !matches!(extension, "tsx" | "jsx" | "ts" | "js") {
        return None;
    }
    let mut segments: Vec<&str> = stem.split('/').collect();
    let file = segments.pop()?;
    let (router, folders) = segments.split_first()?;
    match *router {
        "app" if file == "page" => app_route(folders),
        "pages" => {
            let first = folders.first().copied().unwrap_or(file);
            let is_page = first != "api" && !matches!(file, "_app" | "_document" | "_error");
            let last = (file != "index").then_some(file);
            is_page.then(|| joined(folders.iter().copied().chain(last)))
        }
        _ => None,
    }
}

/// The address of a folder below `app`: groups and slots are left out, a private folder has none
/// and an intercepted route is the page it stands for.
fn app_route(folders: &[&str]) -> Option<String> {
    let mut route: Vec<&str> = Vec::new();
    for folder in folders {
        if folder.starts_with('_') {
            return None;
        }
        if folder.starts_with('@') {
            continue;
        }
        let mut rest = *folder;
        if let Some(name) = rest.strip_prefix("(...)") {
            route.clear();
            rest = name;
        }
        while let Some(name) = rest.strip_prefix("(..)") {
            route.pop();
            rest = name;
        }
        rest = rest.strip_prefix("(.)").unwrap_or(rest);
        let is_group = rest.starts_with('(') && rest.ends_with(')');
        if !rest.is_empty() && !is_group {
            route.push(rest);
        }
    }
    Some(joined(route))
}

fn joined<'a>(segments: impl IntoIterator<Item = &'a str>) -> String {
    let path: String = segments.into_iter().flat_map(|s| ["/", s]).collect();
    if path.is_empty() {
        "/".to_string()
    } else {
        path
    }
}

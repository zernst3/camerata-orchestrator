//! The screens a framework makes from the folders: the Next.js app router (`app/**/page.tsx`) and
//! pages router (`pages/**`). Frameworks that name their screens another way are said to be not
//! read ([`FRAMEWORKS`]), so an app built with one never looks like an app with no screens.

use std::collections::BTreeSet;

use camerata_api_types::system_map::{CodeSpot, NotDeterminedReason, PartKind};

use super::build::{Builder, Found, Gap};
use super::services::{Manifest, Services};
use crate::model_calls::skipped;

/// Frameworks whose screens or server addresses are not read yet: the package, the name a person
/// knows it by and what is missing.
pub(super) const FRAMEWORKS: &[(&str, &str, PartKind)] = &[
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
    ("next", "Next.js", PartKind::Endpoint),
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

/// Folders of code. An `app` or a `pages` folder below one is no router.
const OF_CODE: &[&str] = &[
    "app",
    "components",
    "features",
    "hooks",
    "lib",
    "libs",
    "modules",
    "pages",
    "shared",
    "src",
    "stories",
    "templates",
    "ui",
    "utils",
];

/// Packages that build the pages of a folder themselves. The Next.js of the package file above is
/// then for another app.
const BUILDS_ITSELF: &[&str] = &[
    "vite",
    "astro",
    "gatsby",
    "nuxt",
    "expo",
    "react-scripts",
    "@sveltejs/kit",
    "@remix-run/react",
    "@react-router/dev",
    "@angular/core",
];

pub(super) fn read(files: &[(String, String)], services: &Services, map: &mut Builder) {
    // The `pages` folders that are routers, for the ones that stand below a package.
    let routers: BTreeSet<&str> = files
        .iter()
        .filter_map(|(path, _)| path.rsplit_once('/'))
        .filter(|(_, file)| matches!(file.split('.').next(), Some("index" | "_app" | "_document")))
        .map(|(folder, _)| folder)
        .filter(|folder| last(folder) == "pages")
        .collect();
    // The folders of the apps whose screens were found.
    let mut found: BTreeSet<&str> = BTreeSet::new();
    for (path, text) in files {
        map.work.add(1);
        if skipped(path) {
            continue;
        }
        if last(path).starts_with("next.config.") {
            page_names(path, text, services, map);
        }
        let Some((app, name)) = screen(path, services, &routers) else {
            continue;
        };
        found.insert(app);
        // Two apps under one package file may both have `/orders`.
        let package = services.folder_of(path);
        let home = if app.len() > package.len() {
            app
        } else {
            package
        };
        map.part(Found {
            kind: PartKind::Screen,
            name: &name,
            home,
            system: None,
            apart: None,
            at: CodeSpot::new(path, 1),
            made: true,
            seen_in: services.of(path),
        });
    }
    for manifest in services.manifests() {
        frameworks(manifest, services, map);
        let folder = manifest.path.rsplit_once('/').map_or("", |(f, _)| f);
        let below = format!("{folder}/");
        let first_below = found.range(below.as_str()..).next();
        let has_screen = found.contains(folder)
            || (folder.is_empty() && !found.is_empty())
            || first_below.is_some_and(|app| app.starts_with(&below));
        if let (Some(line), false) = (manifest.depends_on.get("next"), has_screen) {
            not_read(CodeSpot::new(&manifest.path, *line), services, map);
        }
    }
}

/// The app and the address of the page that `path` is.
fn screen<'p>(
    path: &'p str,
    services: &Services,
    routers: &BTreeSet<&str>,
) -> Option<(&'p str, String)> {
    let mut root = Some("");
    for (i, (folder, manifest)) in services.js_packages_of(path).enumerate() {
        root = manifest.has("next").then(|| &path[..folder.len()]);
        let ends = i == 0 && BUILDS_ITSELF.iter().any(|p| manifest.has(p));
        if root.is_some() || ends {
            break;
        }
    }
    // With no package file at all the folder names are the only sign, and they are enough.
    let root = root?;
    let rest = inside(path, root)?;
    if let Some(name) = next_screen(rest.strip_prefix("src/").unwrap_or(rest)) {
        return Some((root, name));
    }
    // One package file for several apps: `apps/web/app/page.tsx`.
    let start = path.len() - rest.len();
    let mut at = start;
    for folder in rest.split('/') {
        if matches!(folder, "app" | "pages") && at > start {
            let app = path[..at].trim_end_matches('/');
            let app = app.strip_suffix("/src").unwrap_or(app);
            let of_code = |f: &str| OF_CODE.contains(&f.to_lowercase().as_str());
            let is_router = folder == "app" || routers.contains(&path[..at + folder.len()]);
            let above = app.get(start..).unwrap_or_default();
            if above.split('/').any(of_code) || !is_router {
                return None;
            }
            return next_screen(&path[at..]).map(|name| (app, name));
        }
        at += folder.len() + 1;
    }
    None
}

/// `pageExtensions: ["page.tsx"]` gives the pages other names than the folders do.
fn page_names(path: &str, text: &str, services: &Services, map: &mut Builder) {
    let line = text.lines().position(|l| l.contains("pageExtensions"));
    if let (Some(line), true) = (line, text.contains("page.")) {
        let line = u32::try_from(line + 1).unwrap_or(u32::MAX);
        not_read(CodeSpot::new(path, line), services, map);
    }
}

fn not_read(at: CodeSpot, services: &Services, map: &mut Builder) {
    map.gap(Gap {
        service: services.of(&at.path),
        part_kind: Some(PartKind::Screen),
        subject: Some("Next.js"),
        at: Some(at),
        ..Gap::new(NotDeterminedReason::FrameworkNotRead)
    });
}

fn last(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn frameworks(manifest: &Manifest, services: &Services, map: &mut Builder) {
    let mut said: Vec<&str> = Vec::new();
    for (package, name, kind) in FRAMEWORKS {
        let Some(line) = manifest.depends_on.get(*package) else {
            continue;
        };
        if said.contains(name) {
            continue;
        }
        said.push(name);
        map.gap(Gap {
            service: services.of(&manifest.path),
            part_kind: Some(kind.clone()),
            subject: Some(name),
            at: Some(CodeSpot::new(&manifest.path, *line)),
            ..Gap::new(NotDeterminedReason::FrameworkNotRead)
        });
    }
}

/// The path below `root`.
fn inside<'p>(path: &'p str, root: &str) -> Option<&'p str> {
    let rest = path.strip_prefix(root)?;
    match rest.strip_prefix('/') {
        Some(rest) => Some(rest),
        None => (root.is_empty() || rest.is_empty()).then_some(rest),
    }
}

/// The address of the page a file is, as the folders write it (`/orders/[id]`).
fn next_screen(path: &str) -> Option<String> {
    let (stem, extension) = path.rsplit_once('.')?;
    // Next.js reads pages in Markdown as well.
    if !matches!(extension, "tsx" | "jsx" | "ts" | "js" | "mdx") {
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

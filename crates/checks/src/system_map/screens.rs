//! The screens a framework makes from the folders: the Next.js app router (`app/**/page.tsx`) and
//! pages router (`pages/**`). Frameworks that name their screens another way are said to be not
//! read ([`FRAMEWORKS`]), so an app built with one never looks like an app with no screens.

use std::collections::{BTreeSet, HashSet};

use camerata_api_types::system_map::{CodeSpot, NotDeterminedReason, PartId, PartKind};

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
pub(super) const SERVERS_READ: &[&str] = &["Express", "Fastify", "Hono"];

/// A page with the files that hold its code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Screen {
    pub part: PartId,
    pub path: String,
    /// The layouts around it.
    pub frames: Vec<String>,
}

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
        let part = map.part(Found {
            kind: PartKind::Screen,
            name: &name,
            home,
            system: None,
            apart: None,
            at: CodeSpot::new(path, 1),
            made: true,
            told_apart: None,
            seen_in: services.of(path),
        });
        screens.extend(part.map(|part| Screen {
            part,
            path: path.clone(),
            frames: frames(path, app, &around),
        }));
    }
    for manifest in services.manifests() {
        frameworks(manifest, services, map, |name, kind| {
            *kind == PartKind::Endpoint && SERVERS_READ.contains(&name)
        });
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
    screens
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
        subject: Some("Next.js".into()),
        at: Some(at),
        ..Gap::new(NotDeterminedReason::FrameworkNotRead)
    });
}

fn last(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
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
    let below = inside(path, root).unwrap_or(path);
    let below = below.strip_prefix("src/").unwrap_or(below);
    let above = path.len() - below.len();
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

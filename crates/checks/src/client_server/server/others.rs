//! Servers that are recognized and not read. While one is there, a call that is not proven to go
//! to a server that is read is not compared, with this server's name as the reason.

use std::collections::BTreeSet;

use super::packages::Packages;

/// A server the map cannot read.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct OtherServer {
    pub name: &'static str,
    /// The file that shows it.
    pub file: String,
}

/// Every server that is recognized and not read, one entry a name.
pub(crate) fn read(
    files: &[(String, String)],
    packages: &Packages,
    skipped: impl Fn(&str) -> bool,
) -> Vec<OtherServer> {
    let mut found: BTreeSet<OtherServer> = BTreeSet::new();
    let mut seen: BTreeSet<&'static str> = BTreeSet::new();
    let mut add = |name: &'static str, file: &str| {
        if seen.insert(name) {
            found.insert(OtherServer {
                name,
                file: file.to_string(),
            });
        }
    };
    for package in packages.all() {
        let manifest = if package.folder.is_empty() {
            "package.json".to_string()
        } else {
            format!("{}/package.json", package.folder)
        };
        for (dependency, name) in [
            ("koa", "Koa"),
            ("@hapi/hapi", "hapi"),
            ("h3", "h3"),
            ("nitropack", "Nitro"),
            ("elysia", "Elysia"),
            ("@adonisjs/core", "AdonisJS"),
            ("@strapi/strapi", "Strapi"),
            ("firebase-functions", "Firebase functions"),
        ] {
            if package.uses.contains(dependency) {
                add(name, &manifest);
            }
        }
    }
    for (path, text) in files.iter().filter(|(p, _)| !skipped(p)) {
        let file = path.rsplit('/').next().unwrap_or(path);
        let extension = file.rsplit('.').next().unwrap_or_default();
        let in_folder =
            |folder: &str| path.starts_with(folder) || path.contains(&format!("/{folder}"));
        match extension {
            "go" if text.contains("\"net/http\"")
                || [
                    "gin-gonic/gin",
                    "labstack/echo",
                    "gofiber/fiber",
                    "go-chi/chi",
                ]
                .iter()
                .any(|f| text.contains(f)) =>
            {
                add("a server in Go", path);
            }
            "java" | "kt"
                if text.contains("@RestController") || text.contains("@RequestMapping") =>
            {
                add("Spring", path);
            }
            "cs" if text.contains("[ApiController]") || text.contains(".MapGet(") => {
                add("ASP.NET", path);
            }
            "php" if text.contains("Route::") || text.contains("$app->get(") => {
                add("a server in PHP", path);
            }
            "rb" if file == "routes.rb" || text.contains("Sinatra") => {
                add("a server in Ruby", path)
            }
            "rs" if ["axum::", "actix_web::", "rocket::", "warp::"]
                .iter()
                .any(|f| text.contains(f)) =>
            {
                add("a server in Rust", path);
            }
            "py" => {
                if text.contains("from flask import") || text.contains("import flask") {
                    add("Flask", path);
                }
                if file == "urls.py" && text.contains("django") {
                    add("Django", path);
                }
                if text.contains("from starlette.applications import") {
                    add("Starlette", path);
                }
            }
            "ts" | "js" | "mjs" | "mts" => {
                if file.starts_with("+server.") {
                    add("SvelteKit", path);
                }
                if in_folder("netlify/functions/") {
                    add("Netlify functions", path);
                }
                if path.starts_with("api/")
                    && files.iter().any(|(p, _)| p == "vercel.json")
                    && text.contains("export ")
                {
                    add("Vercel functions", path);
                }
                if (in_folder("src/pages/") || path.starts_with("pages/"))
                    && packages.of(path).is_some_and(|p| p.uses.contains("astro"))
                {
                    add("Astro", path);
                }
                if (in_folder("server/api/") || in_folder("server/routes/"))
                    && packages.of(path).is_some_and(|p| p.uses.contains("nuxt"))
                {
                    add("Nuxt", path);
                }
            }
            "tsx" => {}
            "toml" | "jsonc" if file.starts_with("wrangler.") => {
                add("Cloudflare Workers", path);
            }
            _ => {}
        }
        let is_remix_route = matches!(extension, "ts" | "tsx" | "js" | "jsx")
            && in_folder("app/routes/")
            && packages.of(path).is_some_and(|p| {
                p.uses
                    .iter()
                    .any(|u| u.starts_with("@remix-run/") || u.starts_with("@react-router/"))
            })
            && (text.contains("function loader")
                || text.contains("function action")
                || text.contains("const loader")
                || text.contains("const action"));
        if is_remix_route {
            add("Remix or React Router", path);
        }
    }
    found.into_iter().collect()
}

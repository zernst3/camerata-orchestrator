//! What the third review asked for (#1808): code in front is a note beside an agreement, and four
//! more frameworks whose addresses follow from the places of their files.

use super::{compared, cron, lines, next, GET, POST, SILENT};
use crate::schedule_ends::form::Comparison;

const BEHIND: &str = "agrees: /api/a: code in front of the routes may answer the address first";
const FRONT: &str = "code in front of the routes may answer the address first";

/// An app that uses `package`, with one schedule that calls `path`.
fn app(package: &str, path: &str, more: &[(&str, &str)]) -> Comparison {
    let json = format!(r#"{{"dependencies":{{"{package}":"1"}}}}"#);
    let cron = cron(path);
    let mut files = vec![
        ("package.json", json.as_str()),
        ("vercel.json", cron.as_str()),
    ];
    files.extend_from_slice(more);
    let found = compared(&files);
    assert_eq!(found.calls, 1);
    found
}

fn beside(found: &Comparison) -> Vec<&str> {
    found.beside.iter().map(|n| n.why.words()).collect()
}

/// `app` as SvelteKit, Nuxt, Astro and plain functions, in lines.
fn kit(path: &str, more: &[(&str, &str)]) -> Vec<String> {
    lines(&app("@sveltejs/kit", path, more))
}
fn nuxt(path: &str, more: &[(&str, &str)]) -> Vec<String> {
    lines(&app("nuxt", path, more))
}
fn astro(path: &str, more: &[(&str, &str)]) -> Vec<String> {
    let mut files = vec![(
        "astro.config.mjs",
        "export default defineConfig({ output: 'server' });",
    )];
    files.extend_from_slice(more);
    lines(&app("astro", path, &files))
}
fn plain(path: &str, more: &[(&str, &str)]) -> Vec<String> {
    lines(&app("left-pad", path, more))
}

fn open(path: &str, why: &str) -> Vec<String> {
    vec![format!("not compared: {path}: {why}")]
}
const UNREAD: &str = "a part of the server that may answer the address is not read";
const FRAMEWORK: &str = "the framework is set up in a way that is not read";
const BUILT: &str = "the answer may be made when the app is built, so a schedule starts nothing";

#[test]
fn code_in_front_is_a_note_beside_the_agreement() {
    let clerk =
        "import { clerkMiddleware } from '@clerk/nextjs/server'; export default clerkMiddleware();";
    let found = app(
        "next",
        "/api/a",
        &[("app/api/a/route.ts", GET), ("middleware.ts", clerk)],
    );
    assert_eq!((lines(&found), found.agree), (vec![BEHIND.to_string()], 1));
    assert_eq!(beside(&found), [FRONT]);
    assert_eq!(
        found.beside[0].because_of.as_ref().unwrap().file,
        "middleware.ts"
    );
    assert_eq!(found.notes().len(), 1);
    // A missing route is one with or without it.
    let files = [("app/api/b/route.ts", GET), ("middleware.ts", clerk)];
    assert_eq!(
        next("/api/a", &files),
        ["no route: /api/a @ vercel.json:3 and app/api/b/route.ts:1"]
    );
}

#[test]
fn a_file_of_sveltekit_is_a_route() {
    let server = ("src/routes/api/a/+server.ts", GET);
    assert_eq!(kit("/api/a", &[server]), SILENT);
    assert_eq!(
        kit("/api/b", &[server]),
        ["no route: /api/b @ vercel.json:3 and src/routes/api/a/+server.ts:1"]
    );
    assert_eq!(
        kit("/api/a", &[("src/routes/api/a/+server.js", POST)]),
        ["takes only POST: /api/a @ vercel.json:3 and src/routes/api/a/+server.js:1"]
    );
    assert_eq!(
        kit(
            "/api/a",
            &[(
                "src/routes/api/a/+server.js",
                "export const fallback = () => {};"
            )]
        ),
        SILENT
    );
    for (path, file) in [
        ("/api/a", "src/routes/(jobs)/api/a/+server.ts"),
        ("/api/7", "src/routes/api/[id]/+server.ts"),
        ("/api", "src/routes/api/[[id]]/+server.ts"),
    ] {
        assert_eq!(kit(path, &[(file, GET)]), SILENT, "{file}");
    }
    assert_eq!(
        kit("/shop", &[("src/routes/shop/+page.svelte", "<p/>")]),
        SILENT
    );
    assert_eq!(kit("/warm", &[("static/warm", "ok"), server]), SILENT);
}

#[test]
fn what_sveltekit_files_do_not_show_stays_open() {
    let server = ("src/routes/api/a/+server.ts", GET);
    for more in [
        // The code of these may answer or change any address.
        ("src/hooks.server.ts", "export const handle = x;"),
        ("src/hooks.server/index.ts", "export const handle = x;"),
    ] {
        assert_eq!(
            kit("/api/b", &[server, more]),
            open("/api/b", UNREAD),
            "{more:?}"
        );
        let found = app("@sveltejs/kit", "/api/a", &[server, more]);
        assert_eq!((found.agree, beside(&found)), (1, vec![FRONT]));
    }
    for config in [
        "export default { kit: { paths: { base: '/x' } } };",
        "export default { kit: { files: { routes: 'r' } } };",
    ] {
        assert_eq!(
            kit("/api/a", &[server, ("svelte.config.js", config)]),
            open("/api/a", FRAMEWORK)
        );
    }
    let reroute = ("src/hooks.ts", "export const reroute = () => '/x';");
    assert_eq!(kit("/api/a", &[server, reroute]), open("/api/a", FRAMEWORK));
    for file in [
        "src/routes/api/[id=int]/+server.ts",
        "src/routes/api/a-[id]/+server.ts",
    ] {
        assert_eq!(
            kit("/api/a-7", &[(file, GET)]),
            open("/api/a-7", UNREAD),
            "{file}"
        );
    }
    let built = format!("export const prerender = true;\n{GET}");
    assert_eq!(
        kit("/api/a", &[("src/routes/api/a/+server.ts", &built)]),
        open("/api/a", BUILT)
    );
    let ending = "the code doesn't show whether an address ends with a slash";
    assert_eq!(kit("/api/a/", &[server]), open("/api/a/", ending));
    let always = (
        "src/routes/+layout.ts",
        "export const trailingSlash = 'always';",
    );
    assert_eq!(kit("/api/a", &[server, always]), open("/api/a", ending));
}

#[test]
fn a_file_of_nuxt_is_a_route() {
    let handler = "export default defineEventHandler(() => 'ok');";
    let get = ("server/api/a.get.ts", handler);
    assert_eq!(nuxt("/api/a", &[get]), SILENT);
    assert_eq!(
        nuxt("/api/b", &[get]),
        ["no route: /api/b @ vercel.json:3 and server/api/a.get.ts:1"]
    );
    assert_eq!(
        nuxt("/api/a", &[("server/api/a.post.ts", handler)]),
        ["takes only POST: /api/a @ vercel.json:3 and server/api/a.post.ts:1"]
    );
    for (path, file) in [
        ("/api/a", "server/api/a.ts"),
        ("/api/a", "server/api/a/index.get.ts"),
        ("/api/7", "server/api/[id].ts"),
        ("/feed.xml", "server/routes/feed.xml.get.ts"),
        ("/about", "pages/about.vue"),
        ("/about", "app/pages/about/index.vue"),
        ("/warm", "public/warm"),
    ] {
        assert_eq!(nuxt(path, &[(file, handler)]), SILENT, "{file}");
    }
    let asks = "export default defineEventHandler((e) => { assertMethod(e, 'POST'); });";
    assert_eq!(
        nuxt("/api/a", &[("server/api/a.ts", asks)]),
        open("/api/a", "the route doesn't show which methods it takes")
    );
    // A module may bring routes of its own.
    let modules = (
        "nuxt.config.ts",
        "export default defineNuxtConfig({ modules: ['@x/y'] });",
    );
    assert_eq!(nuxt("/api/a", &[get, modules]), SILENT);
    assert_eq!(nuxt("/api/b", &[get, modules]), open("/api/b", UNREAD));
    for config in [
        "srcDir: 'x'",
        "routeRules: {}",
        "app: { baseURL: '/x' }",
        "extends: ['../base']",
    ] {
        let config = format!("export default defineNuxtConfig({{ {config} }});");
        assert_eq!(
            nuxt("/api/a", &[get, ("nuxt.config.ts", &config)]),
            open("/api/a", FRAMEWORK)
        );
    }
    let found = app(
        "nuxt",
        "/api/a",
        &[get, ("server/middleware/auth.ts", handler)],
    );
    assert_eq!((found.agree, beside(&found)), (1, vec![FRONT]));
}

#[test]
fn a_file_of_astro_is_a_route() {
    let all = "export const ALL: APIRoute = () => new Response();";
    let get = ("src/pages/api/a.ts", GET);
    assert_eq!(astro("/api/a", &[get]), SILENT);
    assert_eq!(
        astro("/api/b", &[get]),
        ["no route: /api/b @ vercel.json:3 and src/pages/api/a.ts:1"]
    );
    assert_eq!(
        astro("/api/a", &[("src/pages/api/a.ts", POST)]),
        ["takes only POST: /api/a @ vercel.json:3 and src/pages/api/a.ts:1"]
    );
    for (path, file) in [
        ("/api/a", "src/pages/api/a/index.ts"),
        ("/api/7", "src/pages/api/[id].ts"),
        ("/feed.xml", "src/pages/feed.xml.ts"),
        ("/about", "src/pages/about.astro"),
        ("/", "src/pages/index.md"),
    ] {
        assert_eq!(astro(path, &[(file, all)]), SILENT, "{file}");
    }
    // Without a server the answer is a file that was made when the app was built.
    assert_eq!(
        lines(&app("astro", "/api/a", &[get])),
        open("/api/a", BUILT)
    );
    let live = format!("export const prerender = false;\n{GET}");
    assert_eq!(
        lines(&app("astro", "/api/a", &[("src/pages/api/a.ts", &live)])),
        SILENT
    );
    let with = |config: &str, path: &str| {
        let config = format!("export default defineConfig({{ output: 'server', {config} }});");
        lines(&app("astro", path, &[get, ("astro.config.mjs", &config)]))
    };
    assert_eq!(with("integrations: [react()]", "/api/a"), SILENT);
    assert_eq!(
        with("integrations: [react()]", "/api/b"),
        open("/api/b", UNREAD)
    );
    assert_eq!(with("base: '/x'", "/api/a"), open("/api/a", FRAMEWORK));
    let found = app(
        "astro",
        "/api/a",
        &[
            ("src/pages/api/a.ts", &live),
            ("src/middleware.ts", "export const onRequest = x;"),
        ],
    );
    assert_eq!((found.agree, beside(&found)), (1, vec![FRONT]));
}

#[test]
fn a_file_in_api_is_a_function_of_vercel() {
    let any = "export default function handler(req, res) { res.end('ok'); }";
    let only = "export default function handler(req, res) { if (req.method !== 'POST') return res.status(405).end(); run(); res.end(); }";
    let file = ("api/a.ts", any);
    assert_eq!(plain("/api/a", &[file]), SILENT);
    assert_eq!(
        plain("/api/b", &[file]),
        ["no route: /api/b @ vercel.json:3 and api/a.ts:1"]
    );
    assert_eq!(
        plain("/api/a", &[("api/a.ts", only)]),
        ["takes only POST: /api/a @ vercel.json:3 and api/a.ts:1"]
    );
    assert_eq!(plain("/api/a", &[("api/a.ts", GET)]), SILENT);
    assert_eq!(
        plain(
            "/api/a",
            &[(
                "api/a/index.js",
                "module.exports = (req, res) => res.end('ok');"
            )]
        ),
        SILENT
    );
    assert_eq!(plain("/api/7", &[("api/[id].js", any)]), SILENT);
    // Something else that is built beside the functions may answer it.
    let built = compared(&[
        ("package.json", r#"{"scripts":{"build":"x build"}}"#),
        ("vercel.json", &cron("/api/b")),
        file,
    ]);
    assert_eq!(lines(&built), open("/api/b", UNREAD));
    // Outside of `api` a file of the site may.
    assert_eq!(plain("/warm", &[file]), open("/warm", UNREAD));
    let python = ("api/b.py", "from http.server import BaseHTTPRequestHandler");
    assert_eq!(
        plain("/api/b", &[file, python]),
        open("/api/b", "the app holds another server that is not read")
    );
    assert_eq!(
        plain("/api/a", &[("api/a.ts", "export default wrap(run);")]),
        open("/api/a", "the route doesn't show which methods it takes")
    );
}

#[test]
fn notes_are_one_line_for_each_cause() {
    let json = r#"{"crons":[{"path":"/api/a"},{"path":"/api/b"},{"path":"/api/c"}]}"#;
    let found = compared(&[
        ("package.json", r#"{"dependencies":{"@sveltejs/kit":"2"}}"#),
        (
            "svelte.config.js",
            "export default { kit: { paths: { base } } };",
        ),
        ("vercel.json", json),
        ("src/routes/api/a/+server.ts", GET),
    ]);
    let notes = found.notes();
    let [note] = notes.as_slice() else {
        panic!("{notes:#?}");
    };
    assert_eq!((note.cause, note.count), (FRAMEWORK, 3));
    let files: Vec<&str> = note.places.iter().map(|p| p.file.as_str()).collect();
    assert_eq!(files[..2], ["vercel.json", "svelte.config.js"]);
}

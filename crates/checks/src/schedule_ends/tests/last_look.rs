//! What the last look found (#1808): each way in which a schedule agrees has an app with a fault
//! here, because each of them had made one silent.

use super::{compared, cron, lines, GET, POST, SILENT};

const BEHIND: &str = "agrees: /api/a: code in front of the routes may answer the address first";
const METHOD: &str = "not compared: /api/a: the route doesn't show which methods it takes";
const REFUSE: &str = "export default function middleware(r) { if (!r.headers.get('cookie')) return new Response('no', { status: 401 }); }";
const FUNCTION: (&str, &str) = ("api/a.ts", "export default (req, res) => res.end('ok');");

/// An app that uses `package`, with a schedule that calls `path`.
fn app(package: &str, path: &str, more: &[(&str, &str)]) -> Vec<String> {
    let json = format!(r#"{{"dependencies":{{"{package}":"1"}}}}"#);
    let cron = cron(path);
    let mut files = vec![("package.json", json.as_str())];
    if !more.iter().any(|(p, _)| *p == "vercel.json") {
        files.push(("vercel.json", cron.as_str()));
    }
    files.extend_from_slice(more);
    lines(&compared(&files))
}

#[test]
fn a_handler_of_nuxt_takes_every_method_only_when_it_is_a_plain_one() {
    let helper = ("server/utils/post.ts", "export const onlyPost = (fn) => defineEventHandler((e) => { assertMethod(e, 'POST'); return fn(e); });");
    let guard = ("server/utils/guard.ts", "export function needPost(e) { if (e.method !== 'POST') throw createError({ statusCode: 405 }); }");
    let through = (
        "server/utils/more.ts",
        "export const check = (e) => { needPost(e); };",
    );
    let with = |code: &str| {
        app(
            "nuxt",
            "/api/a",
            &[("server/api/a.ts", code), helper, guard, through],
        )
    };
    for code in [
        "export default defineEventHandler(() => 'ok');",
        "export default defineEventHandler(async (event) => ({ n: await count(getQuery(event)) }));",
        "import { defineEventHandler } from 'h3'; export default defineEventHandler(function () { return 1; });",
        "const run = () => 'ok'; export default defineEventHandler(run);",
    ] {
        assert_eq!(with(code), SILENT, "{code}");
    }
    for code in [
        "export default onlyPost(() => 'ok');",
        "import { onlyPost } from '../utils/post'; export default onlyPost(() => 'ok');",
        "export default defineEventHandler((e) => { needPost(e); return 'ok'; });",
        "export default defineEventHandler((e) => { check(e); return 'ok'; });",
        "import { defineEventHandler } from '../../lib/own'; export default defineEventHandler(() => 'ok');",
        "import { run } from 'elsewhere'; export default defineEventHandler(run);",
        "export default defineEventHandler({ onRequest: [post], handler: () => 'ok' });",
        "export default defineCachedEventHandler(() => 'ok');",
    ] {
        assert_eq!(with(code), [METHOD], "{code}");
    }
    let own = (
        "server/utils/own.ts",
        "export const defineEventHandler = (fn) => post(fn);",
    );
    let plain = (
        "server/api/a.ts",
        "export default defineEventHandler(() => 'ok');",
    );
    assert_eq!(app("nuxt", "/api/a", &[plain, own]), [METHOD]);
}

#[test]
fn an_export_that_takes_the_rest_may_ask_for_the_method_itself() {
    let kit = |code: &str| {
        app(
            "@sveltejs/kit",
            "/api/a",
            &[("src/routes/api/a/+server.ts", code)],
        )
    };
    assert_eq!(kit("export const fallback = () => new Response();"), SILENT);
    for code in [
        "export const fallback = ({ request }) => new Response(null, { status: request.method === 'POST' ? 200 : 405 });",
        "export const fallback = onlyPost(run);",
    ] {
        assert_eq!(kit(code), [METHOD], "{code}");
    }
    let config = ("astro.config.mjs", "export default { output: 'server' };");
    let all = "export const ALL = ({ request }) => request.method === 'POST' ? run() : no();";
    assert_eq!(
        app("astro", "/api/a", &[config, ("src/pages/api/a.ts", all)]),
        [METHOD]
    );
}

#[test]
fn the_middleware_of_vercel_stands_in_front_of_every_app() {
    let kit = ("src/routes/api/a/+server.ts", GET);
    let express = ("src/index.ts", "import express from 'express'; const app = express(); app.get('/api/a', (q, r) => r.end()); export default app;");
    for (package, file) in [
        ("x", FUNCTION),
        ("@sveltejs/kit", kit),
        ("express", express),
    ] {
        assert_eq!(app(package, "/api/a", &[file]), SILENT, "{package}");
        for name in ["middleware.ts", "middleware.js"] {
            assert_eq!(
                app(package, "/api/a", &[file, (name, REFUSE)]),
                [BEHIND],
                "{package}"
            );
        }
    }
    // It may answer an address that no file has.
    let missing =
        "not compared: /api/b: a part of the server that may answer the address is not read";
    assert_eq!(
        app("x", "/api/b", &[FUNCTION, ("middleware.ts", REFUSE)]),
        [missing]
    );
    // Somewhere else, or without an answer of its own, it does nothing.
    for (path, code) in [
        ("lib/middleware.ts", REFUSE),
        ("middleware.ts", "export default (r) => { log(r.url); };"),
    ] {
        assert_eq!(
            app("x", "/api/a", &[FUNCTION, (path, code)]),
            SILENT,
            "{path}"
        );
    }
}

#[test]
fn a_matcher_that_leaves_the_address_out_takes_the_note_away() {
    let with = |matcher: &str, path: &str| {
        let code = format!("export const config = {{ matcher: {matcher} }};\n{REFUSE}");
        app("x", path, &[FUNCTION, ("middleware.ts", &code)])
    };
    for matcher in [
        "'/account/:path*'",
        "['/shop', '/account/:path*']",
        "'/((?!api/).*)'",
    ] {
        assert_eq!(with(matcher, "/api/a"), SILENT, "{matcher}");
        assert_eq!(
            with(matcher, "/api/b"),
            ["no route: /api/b @ vercel.json:3 and api/a.ts:1"],
            "{matcher}"
        );
    }
    for matcher in ["'/api/:path*'", "['/shop', '/api/a']", "paths()"] {
        assert_eq!(with(matcher, "/api/a"), [BEHIND], "{matcher}");
    }
}

#[test]
fn the_proxy_that_the_host_is_told_of_stands_in_front_too() {
    let with = |package: &str, proxy: &str, more: &[(&str, &str)]| {
        let json = format!(r#"{{"crons":[{{"path":"/api/a"}}],"proxy":{proxy}}}"#);
        let mut files = vec![("vercel.json", json.as_str())];
        files.extend_from_slice(more);
        app(package, "/api/a", &files)
    };
    let gate = ("lib/gate.ts", REFUSE);
    let next = ("app/api/a/route.ts", GET);
    for (package, file) in [("x", FUNCTION), ("next", next)] {
        for entry in ["lib/gate.ts", "./lib/gate.ts"] {
            let proxy = format!(r#"{{"entrypoint":"{entry}"}}"#);
            assert_eq!(with(package, &proxy, &[file, gate]), [BEHIND], "{package}");
        }
        for (matcher, expected) in [
            (r#""/api/:path*""#, vec![BEHIND]),
            (r#"["/shop","/api/a"]"#, vec![BEHIND]),
            (r#"[{"source":"/api/a"}]"#, vec![BEHIND]),
            ("7", vec![BEHIND]),
            (r#""/shop""#, vec![]),
            (r#"["/shop","/((?!api/).*)"]"#, vec![]),
        ] {
            let proxy = format!(r#"{{"entrypoint":"lib/gate.ts","matcher":{matcher}}}"#);
            assert_eq!(
                with(package, &proxy, &[file, gate]),
                expected,
                "{package} {matcher}"
            );
        }
    }
    // The file at the top gets only what the host is told, when it is the one.
    let shop = r#"{"entrypoint":"middleware.ts","matcher":"/shop"}"#;
    assert_eq!(
        with("x", shop, &[FUNCTION, ("middleware.ts", REFUSE)]),
        SILENT
    );
    // The file is not there, so what it does is not known.
    assert_eq!(
        with("x", r#"{"entrypoint":"dist/gate.js"}"#, &[FUNCTION]),
        [BEHIND]
    );
    let quiet = ("lib/gate.ts", "export default (r) => { log(r.url); };");
    assert_eq!(
        with("x", r#"{"entrypoint":"lib/gate.ts"}"#, &[FUNCTION, quiet]),
        SILENT
    );
}

#[test]
fn a_page_beside_a_server_file_is_no_agreement() {
    let page = ("src/routes/api/a/+page.svelte", "<p/>");
    let kit = |more: &[(&str, &str)]| app("@sveltejs/kit", "/api/a", more);
    assert_eq!(kit(&[page]), SILENT);
    let server = ("src/routes/api/a/+server.ts", POST);
    assert_eq!(
        kit(&[page, server]),
        ["only a page: /api/a @ vercel.json:3 and src/routes/api/a/+server.ts:1"]
    );
    let grouped = ("src/routes/(jobs)/api/a/+server.ts", POST);
    assert_eq!(kit(&[page, grouped]).len(), 1);
    // With `GET` in the server file it depends on how the schedule asks.
    let get = ("src/routes/api/a/+server.ts", GET);
    assert_eq!(
        kit(&[page, get]),
        ["agrees: /api/a: a page at the same address answers whoever asks for HTML"]
    );
    let hidden = ("src/routes/api/a/+server.ts", "export * from './all';");
    assert_eq!(kit(&[page, hidden]), [METHOD]);
    let built = format!("export const prerender = true;\n{GET}");
    let made = "not compared: /api/a: the answer may be made when the app is built, so a schedule starts nothing";
    assert_eq!(
        kit(&[page, ("src/routes/api/a/+server.ts", &built)]),
        [made]
    );

    let json = r#"{"devDependencies":{"@sveltejs/kit":"2"}}"#;
    let cron = cron("/api/a");
    let found = compared(&[("package.json", json), ("vercel.json", &cron), page, server]);
    assert!(found.differences[0].is_held());
    assert!(found.differences[0].words().contains("asks for HTML"));
}

#[test]
fn the_older_settings_of_vercel_leave_everything_open_in_one_note() {
    let json = r#"{"builds":[{"src":"api/a.ts","use":"@vercel/node"}],"crons":[{"path":"/api/a"},{"path":"/api/b"}]}"#;
    let found = compared(&[("package.json", "{}"), ("vercel.json", json), FUNCTION]);
    assert_eq!((found.agree, found.differences.len()), (0, 0));
    let notes = found.notes();
    assert_eq!(notes.len(), 1);
    assert_eq!(
        (notes[0].cause, notes[0].count),
        ("the framework is set up in a way that is not read", 2)
    );
}

#[test]
fn a_page_for_many_addresses_does_not_hide_the_route_with_the_very_address() {
    let nearer = ["not compared: /jobs/a: the route with this very address doesn't take the method, and one for many addresses does"];
    let next = |more: &[(&str, &str)]| app("next", "/jobs/a", more);
    let page = ("app/jobs/[id]/page.tsx", "export default function P() {}");
    assert_eq!(next(&[page, ("app/jobs/a/route.ts", POST)]), nearer);
    assert_eq!(next(&[page, ("app/jobs/a/route.ts", GET)]), SILENT);
    let kit = |code| {
        let page = ("src/routes/jobs/[id]/+page.svelte", "<p/>");
        let server = ("src/routes/jobs/a/+server.ts", code);
        app("@sveltejs/kit", "/jobs/a", &[page, server])
    };
    assert_eq!(kit(POST), nearer);
    assert_eq!(kit(GET), SILENT);
    // Express asks the next route that fits.
    let express = ("src/index.ts", "import express from 'express'; const app = express(); app.post('/jobs/a', (q, r) => r.end()); app.get('/jobs/:id', (q, r) => r.end()); export default app;");
    assert_eq!(app("express", "/jobs/a", &[express]), SILENT);
}

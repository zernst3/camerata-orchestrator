//! What the final run found (#1808): a method that is read in another form, and two routes with
//! variable parts.

use super::{compared, cron, lines, GET, POST, SILENT};

const METHOD: &str = "not compared: /api/a: the route doesn't show which methods it takes";

fn app(package: &str, path: &str, more: &[(&str, &str)]) -> Vec<String> {
    let json = format!(r#"{{"dependencies":{{"{package}":"1"}}}}"#);
    let cron = cron(path);
    let mut files = vec![
        ("package.json", json.as_str()),
        ("vercel.json", cron.as_str()),
    ];
    files.extend_from_slice(more);
    lines(&compared(&files))
}

#[test]
fn a_helper_that_reads_the_method_in_any_form_leaves_it_open() {
    let route = (
        "server/api/a.ts",
        "export default defineEventHandler((event) => { check(event); return 'ok'; });",
    );
    for code in [
        "export function check(event) { const { method } = event; if (method !== 'POST') throw no(); }",
        "export function check(event) { const { path, method: m } = event; if (m !== 'POST') throw no(); }",
        "export function check({ method }) { if (method !== 'POST') throw no(); }",
        "export function check(event) { if (event['method'] !== 'POST') throw no(); }",
        "export function check(event) { if (event.node.req.method !== 'POST') throw no(); }",
        "export function check(event) { if (getRequestMethod(event) !== 'POST') throw no(); }",
        "export function check(event) { allow(event, isMethod); }",
    ] {
        assert_eq!(app("nuxt", "/api/a", &[route, ("server/utils/check.ts", code)]), [METHOD], "{code}");
    }
    for code in [
        "export const check = (event) => $fetch('/x', { method: 'POST' });",
        "export const check = (event) => fetch(url, { \"method\": \"PUT\", body });",
        "// The method is not looked at.\n/* method */\nexport const check = (event) => log(event.path);",
    ] {
        assert_eq!(app("nuxt", "/api/a", &[route, ("server/utils/check.ts", code)]), SILENT, "{code}");
    }
    // A handler that also gives out a helper, and one that only looks for itself.
    let shared = "export function check(event) { if (event.method !== 'POST') throw no(); } export default defineEventHandler(check);";
    assert_eq!(
        app("nuxt", "/api/a", &[route, ("server/api/b.ts", shared)]),
        [METHOD]
    );
    let alone = "export default defineEventHandler((event) => event.method);";
    assert_eq!(
        app("nuxt", "/api/a", &[route, ("server/api/b.ts", alone)]),
        SILENT
    );
}

#[test]
fn a_handler_that_takes_the_method_out_of_the_request_leaves_it_open() {
    for code in [
        "export default defineEventHandler((event) => { const { method } = event; if (method !== 'POST') throw no(); });",
        "export default defineEventHandler(({ method }) => { if (method !== 'POST') throw no(); });",
        "export default defineEventHandler((event) => { if (event['method'] !== 'POST') throw no(); });",
    ] {
        assert_eq!(app("nuxt", "/api/a", &[("server/api/a.ts", code)]), [METHOD], "{code}");
    }
    let calls =
        "export default defineEventHandler(() => $fetch('https://a.example', { method: 'POST' }));";
    assert_eq!(app("nuxt", "/api/a", &[("server/api/a.ts", calls)]), SILENT);
}

#[test]
fn a_helper_beside_the_routes_counts_too() {
    let guard =
        "export const check = (event) => { if (event.request.method !== 'POST') throw no(); };";
    let route = "import { check } from './guard'; export const fallback = (event) => { check(event); return new Response(); };";
    let kit = [
        ("src/routes/api/a/+server.ts", route),
        ("src/routes/api/a/guard.ts", guard),
    ];
    assert_eq!(app("@sveltejs/kit", "/api/a", &kit), [METHOD]);
}

#[test]
fn two_routes_with_variable_parts_that_take_other_methods_are_open() {
    let either = ["not compared: /jobs/clean: more than one route fits the address, and one of them doesn't take the method"];
    let name = |code| ("src/routes/jobs/[name]/+server.ts", code);
    let area = |code| ("src/routes/[area]/clean/+server.ts", code);
    let kit = |more: &[(&str, &str)]| app("@sveltejs/kit", "/jobs/clean", more);
    assert_eq!(kit(&[name(POST), area(GET)]), either);
    assert_eq!(kit(&[name(GET), area(POST)]), either);
    assert_eq!(kit(&[name(GET), area(GET)]), SILENT);
    let exact = ("src/routes/jobs/clean/+server.ts", GET);
    assert_eq!(kit(&[name(POST), exact]), SILENT);
    assert_eq!(kit(&[name(POST), area(POST)]).len(), 1);
    assert!(kit(&[name(POST), area(POST)])[0].starts_with("takes only POST"));
    // One address in two files, each with its own method.
    let nuxt = [
        (
            "server/routes/jobs/[id].get.ts",
            "export default defineEventHandler(() => 1);",
        ),
        (
            "server/routes/jobs/[id].post.ts",
            "export default defineEventHandler(() => 1);",
        ),
    ];
    assert_eq!(app("nuxt", "/jobs/clean", &nuxt), SILENT);
}

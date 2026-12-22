//! Section 6.3 of the design: every case that makes no problem, and the count that names it.

use super::{held, outcomes};

const SHOP: (&str, &str) = (
    "package.json",
    r#"{"name":"shop","dependencies":{"next":"16"}}"#,
);
const START: (&str, &str) = ("src/start.ts", "import './page';");
const ORDERS: (&str, &str) = (
    "app/api/orders/route.ts",
    "export function GET() { return Response.json([]); }",
);

/// The outcomes of the calls in one page of a Next.js app.
fn next(page: &str, more: &[(&str, &str)]) -> Vec<String> {
    let mut files = vec![SHOP, START, ORDERS, ("src/page.ts", page)];
    files.extend(more);
    outcomes(&files)
}

const SERVER: &str = r#"{"name":"server","dependencies":{"express":"5"}}"#;

/// The outcomes of an app of its own beside an Express server.
fn beside(page: &str, routes: &str) -> Vec<String> {
    outcomes(&[
        ("web/package.json", r#"{"name":"web","dependencies":{"react":"19"}}"#),
        ("web/src/start.ts", START.1),
        ("web/src/page.ts", page),
        ("server/package.json", SERVER),
        ("server/index.ts", &format!("import express from 'express'; const app = express(); {routes} app.listen(process.env.PORT);")),
    ])
}

const SIX: &str = "app.get('/api/a', f); app.get('/api/b', f); app.get('/api/c', f); app.get('/api/d', f); app.get('/api/orders/:id', f); app.post('/api/e', f);";

fn on_base(paths: &[&str]) -> String {
    paths
        .iter()
        .map(|p| format!("fetch(process.env.API_URL + '{p}');\n"))
        .collect()
}

#[test]
fn a_part_that_is_only_known_while_the_app_runs_is_no_problem() {
    for (page, expected) in [
        ("fetch('/api/orders/list');", "missing"),
        (
            "fetch(where());",
            "the address is put together while the app runs",
        ),
        (
            "fetch('/api/orders', { method: how() });",
            "fits, the method is chosen while the app runs",
        ),
        (
            "fetch('https://api.example.com/api/orders/list');",
            "outside",
        ),
        (
            "fetch('/api/orders%zz');",
            "the address holds a % sign that is no encoded character",
        ),
        (
            "fetch('/api/orders/list.json');",
            "the address may be a file",
        ),
        (
            "fetch('/data/list');",
            "the server has no address that starts like this one",
        ),
        (
            "fetch('/api/Orders');",
            "the address differs only by letter case",
        ),
        ("fetch('/api/orders/');", "fits"),
        ("fetch(`/api/orders${query}`);", "fits"),
        ("fetch('/api/orders?page=2#top');", "fits"),
        ("fetch('/api/%6frders');", "fits"),
        ("fetch('/api/orders', { method: 'OPTIONS' });", "fits"),
        (
            "fetch('/api/orders', { method: 'DELETE' });",
            "wrong method",
        ),
        (
            "fetch(a ? '/api/orders' : '/api/order');",
            "fits, several addresses fit",
        ),
        ("fetch(a ? '/api/orde' : '/api/order');", "missing"),
    ] {
        assert_eq!(next(page, &[]), [expected], "{page}");
    }
}

#[test]
fn a_value_in_the_address_fits_what_stands_there() {
    let more = [
        (
            "app/api/orders/[id]/route.ts",
            "export function GET() {} export function PATCH() {}",
        ),
        ("app/api/orders/open/route.ts", "export function GET() {}"),
        (
            "app/api/files/[...path]/route.ts",
            "export function GET() {}",
        ),
        (
            "app/api/tree/[[...path]]/route.ts",
            "export function GET() {}",
        ),
    ];
    for (page, expected) in [
        ("fetch('/api/orders/mine');", "fits"),
        (
            "fetch('/api/orders/mine', { method: 'DELETE' });",
            "wrong method",
        ),
        (
            "fetch('/api/orders/open', { method: 'PATCH' });",
            "wrong method",
        ),
        ("fetch(`/api/orders/${id}`, { method: 'PATCH' });", "fits"),
        (
            "fetch(`/api/orders/${id}`, { method: 'DELETE' });",
            "wrong method",
        ),
        (
            "fetch(`/api/orders/${tab}`);",
            "fits, several addresses fit",
        ),
        ("fetch(`/api/orders/${id}/lines`);", "missing"),
        ("fetch('/api/orders/mine/lines');", "missing"),
        (
            "fetch('/api/files/a/b/c', { method: 'PUT' });",
            "fits, a catch-all answers",
        ),
        ("fetch('/api/files');", "missing"),
        (
            "fetch(`/api/orders/open/${id}`);",
            "fits, several addresses fit",
        ),
        ("fetch('/api/tree');", "fits, a catch-all answers"),
    ] {
        assert_eq!(next(page, &more), [expected], "{page}");
    }
}

#[test]
fn a_value_in_the_address_is_not_the_word_that_stands_beside_it() {
    // `/api/users/stripe` answers GET only. `${id}` is not that word.
    let page = "fetch(`/api/users/${id}`, { method: 'PATCH' }); fetch(`/api/users/${id}`, { method: 'PUT' });";
    let more = [
        ("app/api/users/[id]/route.ts", "export function PATCH() {}"),
        ("app/api/users/stripe/route.ts", "export function GET() {}"),
    ];
    assert_eq!(next(page, &more), ["fits", "wrong method"]);
    // The value may be empty: then `/api/users` answers.
    let above = [
        more[0],
        more[1],
        ("app/api/users/route.ts", "export function PUT() {}"),
    ];
    assert_eq!(next(page, &above), ["fits", "fits, several addresses fit"]);
    // Express and Fastify look at the method with the address.
    let routes = "app.get('/api/users/open', f); app.patch('/api/users/:id', f);";
    let written = "fetch('http://localhost:3001/api/users/open', { method: 'PATCH' });";
    assert_eq!(beside(written, routes), ["fits"]);
}

#[test]
fn what_the_server_may_answer_beside_its_list_is_no_problem() {
    let missing = "fetch('/api/orders/list');";
    for (more, expected) in [
        (("proxy.ts", "export function proxy(req) { if (!req.cookies.get('s')) return NextResponse.redirect(new URL('/login', req.url)); }"), "missing"),
        (("proxy.ts", "export function proxy(req) { return NextResponse.rewrite(to(req)); }"), "the app rewrites addresses while it runs"),
        (("next.config.js", "module.exports = { rewrites: async () => [{ source: '/api/:path*', destination: 'https://api.example.com/:path*' }] };"), "outside"),
        (("next.config.js", "module.exports = { rewrites: async () => [{ source: '/api/:path*', destination: 'https://api.example.com/:path*', has: [{ type: 'host', value: 'x' }] }] };"), "the app rewrites addresses while it runs"),
        (("next.config.js", "module.exports = { rewrites: async () => [{ source: '/api/orders/list', destination: '/api/orders' }] };"), "fits"),
        (("next.config.js", "module.exports = { rewrites: async () => [{ source: '/v2/:path*', destination: 'https://api.example.com/:path*' }] };"), "missing"),
        (("next.config.js", "module.exports = { rewrites: async () => list() };"), "the app rewrites addresses while it runs"),
        (("next.config.js", "module.exports = { basePath: '/shop' };"), "the app runs below a base path"),
        (("vercel.json", r#"{"rewrites":[{"source":"/api/(.*)","destination":"https://api.example.com/$1"}]}"#), "outside"),
        (("vercel.json", r#"{"rewrites":[{"source":"/old","destination":"/new"}]}"#), "missing"),
        (("vercel.json", r#"{"routes":[{"src":"/a","dest":"/b"}]}"#), "the app rewrites addresses while it runs"),
        (("netlify.toml", "[[redirects]]\nfrom = \"/api/*\"\nto = \"https://api.example.com/:splat\"\n"), "outside"),
        (("public/_redirects", "/api/* https://api.example.com/:splat 200\n"), "outside"),
        (("app/api/[[...rest]]/route.ts", "import { handle } from 'some-kit'; export const GET = handle();"), "fits, a catch-all answers"),
        (("nginx.conf", "location /api { proxy_pass http://api; }"), "the base address is not shown and could not be proven"),
    ] {
        assert_eq!(next(missing, &[more]), [expected], "{more:?}");
    }
    let below = ("next.config.js", "module.exports = { basePath: '/shop' };");
    assert_eq!(next("fetch('/shop/api/orders');", &[below]), ["fits"]);
    assert_eq!(
        next("fetch('/shop/api/orders/list');", &[below]),
        ["missing"]
    );
}

#[test]
fn a_part_of_the_server_that_is_not_read_hides_nothing_elsewhere() {
    for part in [
        "import { kit } from 'some-kit'; app.use('/api/kit', kit);",
        "for (const p of list) app.get('/api/kit/' + p, f);",
        "app.use('/api/kit', load(name));",
    ] {
        let routes = format!("{part} app.get('/api/orders', f);");
        let page = "const base = 'http://localhost:3001'; fetch(base + '/api/kit/x'); fetch(base + '/api/order'); fetch(base + '/api/orders');";
        assert_eq!(
            beside(page, &routes),
            [
                "part of the server's addresses could not be read",
                "missing",
                "fits"
            ],
            "{part}"
        );
    }
}

#[test]
fn a_base_that_is_not_shown_is_proven_by_other_calls_or_by_none() {
    let not_proven = "the base address is not shown and could not be proven";
    // Two calls that fit prove nothing for a third one. By themselves they fit.
    assert_eq!(
        beside(&on_base(&["/api/a", "/api/b", "/api/x"]), SIX),
        ["fits", "fits", not_proven]
    );
    assert_eq!(
        beside(
            &on_base(&["/api/a", "/api/b", "/api/c", "/api/d", "/api/x"]),
            SIX
        ),
        ["fits", "fits", "fits", "fits", "missing"]
    );
    // The same address three times is one address.
    assert_eq!(
        beside(&on_base(&["/api/a", "/api/a", "/api/a", "/api/x"]), SIX),
        ["fits", "fits", "fits", not_proven]
    );
    assert_eq!(
        beside(
            &on_base(&["/api/a", "/x/1", "/x/2", "/x/3", "/x/4", "/x/5"]),
            SIX
        ),
        ["fits", not_proven, not_proven, not_proven, not_proven, not_proven]
    );
    // The base holds `/api` itself.
    assert_eq!(
        beside(&on_base(&["/a", "/b", "/c", "/d", "/x"]), SIX),
        [
            "fits",
            "fits",
            "fits",
            "fits",
            "the server has no address that starts like this one"
        ]
        .map(|s| if s.starts_with("the server") {
            "missing"
        } else {
            s
        })
    );
    // A base that a class or a name that changes holds is not one base.
    let own = "class Api { constructor(base) { this.base = base; } a() { fetch(this.base + '/api/a'); } b() { fetch(this.base + '/api/b'); } c() { fetch(this.base + '/api/c'); } d() { fetch(this.base + '/api/x'); } } new Api(one); new Api(two);";
    assert!(!beside(own, SIX).contains(&"missing".to_string()));
}

#[test]
fn the_brake_says_that_the_server_is_not_the_one() {
    let page = |paths: &[&str]| -> String {
        paths
            .iter()
            .map(|p| format!("fetch('http://localhost:3001{p}');\n"))
            .collect()
    };
    let brake = "most addresses the app calls do not fit this server, so the code does not show where the app is pointed";
    assert_eq!(
        beside(&page(&["/api/a", "/api/1", "/api/2", "/api/3"]), SIX),
        ["fits", brake, brake, brake]
    );
    assert_eq!(
        beside(&page(&["/api/a", "/api/b", "/api/2", "/api/3"]), SIX),
        ["fits", "fits", "missing", "missing"]
    );
    assert_eq!(
        beside(&page(&["/api/a", "/api/2", "/api/3"]), SIX),
        ["fits", "missing", "missing"]
    );
    // An app that calls itself has no brake.
    assert_eq!(
        next(
            "fetch('/api/1'); fetch('/api/2'); fetch('/api/3'); fetch('/api/4');",
            &[]
        ),
        ["missing"; 4]
    );
}

#[test]
fn calls_the_compiler_checks_and_one_sided_code_are_counted() {
    let typed = held(&[
        SHOP,
        START,
        ORDERS,
        (
            "src/page.ts",
            "import { hc } from 'hono/client'; const client = hc('/'); client.api.orders.$get();",
        ),
    ]);
    assert_eq!(typed.counts.typed, 1, "{:?}", typed.counts);
    assert_eq!(typed.counts.compared, 0);
    let page = ("src/page.ts", "fetch('/api/orders');");
    let app = |more: &[(&str, &str)]| {
        let mut files = vec![
            (
                "package.json",
                r#"{"name":"shop","dependencies":{"react":"19"}}"#,
            ),
            START,
            page,
        ];
        files.extend(more);
        outcomes(&files)
    };
    assert_eq!(
        app(&[]),
        ["no server code for this app is in the inspected code"]
    );
    assert_eq!(
        app(&[("server/go.mod", "module shop\nrequire github.com/gin-gonic/gin v1.10.0\n"), ("server/main.go", "package main\nimport \"net/http\"\nfunc main() { http.ListenAndServe(\":80\", nil) }\n")]),
        ["the server is written with a server in Go, which is not read"]
    );
    assert_eq!(outcomes(&[SHOP, ORDERS]), Vec::<String>::new());
}

#[test]
fn a_slash_at_the_end_is_counted_where_the_server_tells_it_apart() {
    let run = |kit: &str, code: &str| {
        outcomes(&[
            (
                "web/package.json",
                r#"{"name":"web","dependencies":{"react":"19"}}"#,
            ),
            ("web/src/start.ts", START.1),
            (
                "web/src/page.ts",
                "fetch('http://localhost:3001/api/a/'); fetch('http://localhost:3001/api/a');",
            ),
            (
                "server/package.json",
                &format!(r#"{{"name":"server","dependencies":{{"{kit}":"4"}}}}"#),
            ),
            ("server/index.ts", code),
        ])
    };
    let hono = "import { Hono } from 'hono'; import { serve } from '@hono/node-server'; const app = new Hono(); app.get('/api/a', (c) => c.json([])); serve({ fetch: app.fetch, port: 3001 });";
    let express = "import express from 'express'; const app = express(); app.get('/api/a', f); app.listen(3001);";
    assert_eq!(
        run("hono", hono),
        [
            "fits, the address ends with a slash, which this server may tell apart",
            "fits"
        ]
    );
    assert_eq!(run("express", express), ["fits", "fits"]);
}

#[test]
fn code_that_is_not_used_makes_no_problem() {
    let files = |import: &'static str| {
        [
            SHOP,
            ORDERS,
            ("src/start.ts", import),
            (
                "src/old.ts",
                "export const load = () => fetch('/api/orders/list');",
            ),
        ]
    };
    assert_eq!(
        outcomes(&files("import { load } from './old'; load();")),
        ["missing"]
    );
    assert_eq!(
        outcomes(&files("")),
        ["the call is in code that is not used"]
    );
}

#[test]
fn a_part_of_the_repository_proves_no_missing_address() {
    let files: Vec<(String, String)> = [
        SHOP,
        START,
        ORDERS,
        (
            "src/page.ts",
            "fetch('/api/orders/list'); fetch('/api/orders');",
        ),
    ]
    .iter()
    .map(|(p, c)| ((*p).to_string(), (*c).to_string()))
    .collect();
    let repo = crate::arch_checker::RepoView {
        spec: "acme/shop",
        files: &files,
    };
    let found = crate::client_server::compare(&repo, false);
    assert!(found.counts.adds_up());
    let shown: Vec<String> = found
        .results
        .iter()
        .map(|r| super::shown(&r.outcome))
        .collect();
    assert_eq!(shown, ["the code was not read as a whole", "fits"]);
}

#[test]
fn a_function_that_may_be_made_in_the_dashboard_needs_two_others() {
    let run = |names: &[&str]| {
        let calls: String = names
            .iter()
            .map(|n| format!("supabase.functions.invoke('{n}');\n"))
            .collect();
        let page = format!("import {{ createClient }} from '@supabase/supabase-js'; const supabase = createClient(url, key);\n{calls}");
        outcomes(&[
            (
                "package.json",
                r#"{"name":"shop","dependencies":{"react":"19"}}"#,
            ),
            START,
            ("src/page.ts", &page),
            (
                "supabase/functions/one/index.ts",
                "Deno.serve(() => Response.json({}));",
            ),
            (
                "supabase/functions/two/index.ts",
                "Deno.serve(() => Response.json({}));",
            ),
        ])
    };
    let few = "some functions the app calls are not in the inspected code";
    assert_eq!(run(&["one", "two", "three"]), ["fits", "fits", "missing"]);
    assert_eq!(run(&["one", "three"]), ["fits", few]);
    assert_eq!(
        run(&["one", "two", "three", "four"]),
        ["fits", "fits", few, few]
    );
}

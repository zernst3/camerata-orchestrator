use super::{compared, cron, lines, next, GET, NEXT, POST, SILENT};

const CART: &str = "app/api/cron/carts/route.ts";

#[test]
fn a_renamed_route_is_found_and_the_same_address_is_not() {
    let renamed = [
        ("app/api/cron/expired-carts/route.ts", GET),
        ("app/api/orders/route.ts", GET),
    ];
    assert_eq!(
        next("/api/cron/carts", &renamed),
        ["no route: /api/cron/carts @ vercel.json:3 and app/api/cron/expired-carts/route.ts:1"]
    );
    assert_eq!(next("/api/cron/carts", &[(CART, GET)]), SILENT);
}

#[test]
fn a_route_that_takes_only_post_is_found_and_one_with_get_is_not() {
    assert_eq!(
        next("/api/cron/carts", &[(CART, POST)]),
        ["takes only POST: /api/cron/carts @ vercel.json:3 and app/api/cron/carts/route.ts:1"]
    );
    let both = format!("{GET}\n{POST}");
    assert_eq!(next("/api/cron/carts", &[(CART, &both)]), SILENT);
}

#[test]
fn a_slash_that_the_app_wants_and_the_schedule_leaves_out_is_found() {
    let config = (
        "next.config.js",
        "module.exports = {\n  trailingSlash: true,\n};",
    );
    assert_eq!(
        next("/api/cron/carts", &[(CART, GET), config]),
        ["redirected to the slash: /api/cron/carts @ vercel.json:3 and next.config.js:2"]
    );
    assert_eq!(next("/api/cron/carts/", &[(CART, GET), config]), SILENT);
    // The app leaves both forms alone.
    let alone = (
        "next.config.js",
        "module.exports = { trailingSlash: true, skipTrailingSlashRedirect: true };",
    );
    assert_eq!(next("/api/cron/carts", &[(CART, GET), alone]), SILENT);
}

#[test]
fn a_slash_that_the_app_takes_away_is_found() {
    assert_eq!(
        next("/api/cron/carts/", &[(CART, GET)]),
        ["redirected without the slash: /api/cron/carts/ @ vercel.json:3 and -"]
    );
    let off = (
        "next.config.mjs",
        "const c = { trailingSlash: false };\nexport default c;",
    );
    assert_eq!(next("/api/cron/carts", &[(CART, GET), off]), SILENT);
}

#[test]
fn the_host_may_ask_for_the_slash_as_well() {
    let host = |slash: bool, path: &str| {
        format!("{{\n  \"trailingSlash\": {slash},\n  \"crons\": [{{ \"path\": \"{path}\" }}]\n}}")
    };
    let app = |json: &str| {
        lines(&compared(&[
            ("package.json", r#"{"dependencies":{"express":"5"}}"#),
            ("vercel.json", json),
            (
                "server.ts",
                "import express from 'express'; const app = express();
                 app.get('/api/cron/carts', (q, r) => r.json({})); app.listen(3000);",
            ),
        ]))
    };
    assert_eq!(
        app(&host(true, "/api/cron/carts")),
        ["redirected to the slash: /api/cron/carts @ vercel.json:3 and vercel.json:2"]
    );
    assert_eq!(app(&host(true, "/api/cron/carts/")), SILENT);
    assert_eq!(app(&host(false, "/api/cron/carts")), SILENT);
}

#[test]
fn a_redirect_rule_that_takes_the_address_is_found() {
    let config = |source: &str, more: &str| {
        format!(
            "export default {{ async redirects() {{ return [\n  {{ source: '{source}', destination: '/api/jobs/carts', permanent: true{more} }},\n]; }} }};"
        )
    };
    let with = |source: &str, more: &str| {
        let config = config(source, more);
        next(
            "/api/cron/carts",
            &[(CART, GET), ("next.config.mjs", &config)],
        )
    };
    let found = ["redirected by a rule: /api/cron/carts @ vercel.json:3 and next.config.mjs:2"];
    assert_eq!(with("/api/cron/carts", ""), found);
    assert_eq!(with("/api/cron/:path*", ""), found);
    assert_eq!(with("/api/cron/:name", ""), found);
    // Another address, and one level less.
    assert_eq!(with("/api/cron/orders", ""), SILENT);
    assert_eq!(with("/api/:name", ""), SILENT);
    // Only for some requests, and a rule behind the name.
    let open = ["not compared: /api/cron/carts: a rule may send the address somewhere else"];
    assert_eq!(
        with(
            "/api/cron/carts",
            ", has: [{ type: 'host', value: 'old.example' }]"
        ),
        open
    );
    assert_eq!(with("/api/cron/:name(\\\\d+)", ""), open);
}

#[test]
fn the_redirects_of_the_host_count_as_well() {
    let json = "{\n  \"redirects\": [\n    { \"source\": \"/api/cron/carts\", \"destination\": \"/x\" }\n  ],\n  \"crons\": [{ \"path\": \"/api/cron/carts\" }]\n}";
    let found = compared(&[NEXT, ("vercel.json", json), (CART, GET)]);
    assert_eq!(
        lines(&found),
        ["redirected by a rule: /api/cron/carts @ vercel.json:5 and vercel.json:3"]
    );
    let other = json.replace("\"source\": \"/api/cron/carts\"", "\"source\": \"/old\"");
    assert_eq!(
        lines(&compared(&[NEXT, ("vercel.json", &other), (CART, GET)])),
        SILENT
    );
}

#[test]
fn a_prefix_that_the_schedule_leaves_out_is_a_question_of_its_own() {
    let config = ("next.config.mjs", "export default { basePath: '/shop' };");
    assert_eq!(
        next("/api/cron/carts", &[(CART, GET), config]),
        ["without /shop: /api/cron/carts @ vercel.json:3 and app/api/cron/carts/route.ts:1"]
    );
    assert_eq!(next("/shop/api/cron/carts", &[(CART, GET), config]), SILENT);
    assert_eq!(
        next("/shop/api/cron/baskets", &[(CART, GET), config]),
        ["no route: /shop/api/cron/baskets @ vercel.json:3 and app/api/cron/carts/route.ts:1"]
    );
}

#[test]
fn correct_schedules_give_nothing() {
    // A parameter, the older router, a folder that is no part of the address, a page.
    assert_eq!(
        next("/api/cron/carts", &[("app/api/cron/[job]/route.ts", GET)]),
        SILENT
    );
    let old = "export default function handler(req, res) { res.json({}); }";
    assert_eq!(
        next("/api/cron/carts", &[("pages/api/cron/carts.ts", old)]),
        SILENT
    );
    assert_eq!(
        next(
            "/api/cron/carts",
            &[("src/app/(jobs)/api/cron/carts/route.ts", GET)]
        ),
        SILENT
    );
    let page = "export default function Page() { return null; }";
    let beside = ("app/api/orders/route.ts", GET);
    assert_eq!(
        next("/warm/start", &[("app/warm/[page]/page.tsx", page), beside]),
        SILENT
    );
    assert_eq!(
        next("/warm", &[("src/pages/warm.tsx", page), beside]),
        SILENT
    );
    assert_eq!(next("/api/cron/carts?limit=5", &[(CART, GET)]), SILENT);
    // A route that no schedule calls, and no schedule at all.
    assert_eq!(next("/api/cron/carts", &[(CART, GET), beside]), SILENT);
    assert_eq!(compared(&[NEXT, (CART, GET)]).calls, 0);
}

#[test]
fn each_app_answers_its_own_schedules() {
    let carts = cron("/api/cron/carts");
    let files = [
        ("apps/web/package.json", NEXT.1),
        ("apps/web/vercel.json", carts.as_str()),
        ("apps/web/app/api/cron/mails/route.ts", GET),
        ("apps/admin/package.json", NEXT.1),
        ("apps/admin/app/api/cron/carts/route.ts", GET),
    ];
    assert_eq!(
        lines(&compared(&files)),
        ["no route: /api/cron/carts @ apps/web/vercel.json:3 and apps/web/app/api/cron/mails/route.ts:1"]
    );
}

#[test]
fn every_schedule_is_compared_by_itself() {
    let json = "{ \"crons\": [\n { \"path\": \"/api/cron/carts\" },\n { \"path\": \"/api/cron/mail\" },\n { \"path\": \"/api/cron/carts\" }\n] }";
    let found = compared(&[NEXT, ("vercel.json", json), (CART, GET)]);
    assert_eq!((found.calls, found.agree), (3, 2));
    assert_eq!(
        lines(&found),
        ["no route: /api/cron/mail @ vercel.json:3 and app/api/cron/carts/route.ts:1"]
    );
}

#[test]
fn a_rewrite_to_the_route_is_answered_and_both_lists_on_one_line_are_not_told_apart() {
    let route = [(CART, GET)];
    let config = "export default {
  async rewrites() { return [{ source: '/api/cron/:job', destination: '/api/jobs/:job' }]; },
  async redirects() { return [{ source: '/old', destination: '/', permanent: true }]; },
};";
    let with = |config: &str| next("/api/cron/carts", &[route[0], ("next.config.mjs", config)]);
    assert_eq!(with(config), SILENT);
    assert_eq!(
        with(&config.replace('\n', " ")),
        ["not compared: /api/cron/carts: a rule may send the address somewhere else"]
    );
}

/// What the operator reads.
#[test]
fn the_operator_reads_the_numbers_and_each_difference() {
    let route = (CART, POST);
    let schedule = cron("/api/cron/carts");
    let files = [NEXT, ("vercel.json", schedule.as_str()), route];
    assert_eq!(
        compared(&files).lines(),
        [
            "Schedules that call an address: 1. Agree with a route: 0, differ: 1, nobody can \
             tell: 0. Times read: 1, wrong: 0.",
            "`GET /api/cron/carts` in vercel.json:3: the route doesn't take the method of the \
             schedule. See app/api/cron/carts/route.ts:1.",
        ]
    );
    assert!(compared(&[NEXT, route]).lines().is_empty());
}

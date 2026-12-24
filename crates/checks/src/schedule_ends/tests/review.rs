//! What the independent review found (#1808): the newer key of the host, addresses that end like a
//! file, and code that stands in front of the routes.

use super::{compared, next, scheduled, GET, NEXT, POST, SILENT};

const CART: &str = "app/api/cron/carts/route.ts";
const ENTRY: &str = r#"{ "path": "/api/cron/carts", "schedule": "0 3 * * *" }"#;
const ENTRY_GET: &str = r#"{ "path": "/api/cron/carts", "requestMethod": "GET" }"#;

#[test]
fn the_newer_key_is_read_and_a_renamed_route_is_found() {
    let renamed = [("app/api/cron/expired-carts/route.ts", POST)];
    assert_eq!(
        scheduled(ENTRY, &renamed),
        ["no route: /api/cron/carts @ vercel.json:3 and app/api/cron/expired-carts/route.ts:1"]
    );
    assert_eq!(scheduled(ENTRY, &[(CART, POST)]), SILENT);
}

#[test]
fn the_newer_key_asks_with_post_unless_it_says_get() {
    assert_eq!(
        scheduled(ENTRY, &[(CART, GET)]),
        ["takes only GET: /api/cron/carts @ vercel.json:3 and app/api/cron/carts/route.ts:1"]
    );
    assert_eq!(scheduled(ENTRY_GET, &[(CART, GET)]), SILENT);
    assert_eq!(
        scheduled(ENTRY_GET, &[(CART, POST)]),
        ["takes only POST: /api/cron/carts @ vercel.json:3 and app/api/cron/carts/route.ts:1"]
    );
    let odd = r#"{ "path": "/api/cron/carts", "requestMethod": 7 }"#;
    assert_eq!(
        scheduled(odd, &[(CART, GET)]),
        ["not compared: /api/cron/carts: the file doesn't show which method the schedule uses"]
    );
}

#[test]
fn a_schedule_that_starts_a_function_or_a_queue_has_no_address() {
    for entry in [
        r#"{ "function": "jobs/a.ts" }"#,
        r#"{ "topic": "carts" }"#,
        "7",
    ] {
        assert_eq!(
            scheduled(entry, &[(CART, GET)]),
            ["not compared: (not shown): the file doesn't show the address"]
        );
    }
}

#[test]
fn entries_of_the_newer_key_keep_their_own_lines() {
    // The names are not in the order of the alphabet, and one address stands there twice.
    let json = r#"{ "schedules": {
        "zoo": { "path": "/api/gone" },
        "carts": { "path": "/api/cron/carts" },
        "apes": { "path": "/api/gone" }
    } }"#;
    let found = compared(&[NEXT, ("vercel.json", json), (CART, POST)]);
    assert_eq!((found.calls, found.agree), (3, 1));
    let mut at: Vec<u32> = found.differences.iter().map(|d| d.at.line).collect();
    at.sort_unstable();
    assert_eq!(at, [2, 4]);
}

#[test]
fn a_list_of_schedules_in_another_form_is_named_as_not_read() {
    for key in ["schedules", "crons"] {
        let json = format!("{{ \"{key}\": \"load\" }}");
        let found = compared(&[NEXT, ("vercel.json", &json), (CART, GET)]);
        assert_eq!((found.calls, found.not_read.len()), (0, 1), "{key}");
    }
}

#[test]
fn only_for_the_older_key_is_it_known_that_a_redirect_is_not_followed() {
    let config = (
        "next.config.js",
        "module.exports = { trailingSlash: true };",
    );
    assert_eq!(
        scheduled(ENTRY, &[(CART, POST), config]),
        ["not compared: /api/cron/carts: the address is redirected, and nothing shows whether the schedule follows that"]
    );
}

#[test]
fn an_address_that_ends_like_a_file_loses_its_slash_too() {
    let route = ("app/mirror/gcc.git/route.ts", GET);
    assert_eq!(
        next("/mirror/gcc.git/", &[route]),
        ["redirected without the slash: /mirror/gcc.git/ @ vercel.json:3 and -"]
    );
    assert_eq!(next("/mirror/gcc.git", &[route]), SILENT);
    // With the slash switched on, a file keeps its address without one.
    let on = (
        "next.config.js",
        "module.exports = { trailingSlash: true };",
    );
    assert_eq!(next("/mirror/gcc.git", &[route, on]), SILENT);
    assert_eq!(
        next("/mirror/gcc.git/", &[route, on]),
        ["not compared: /mirror/gcc.git/: the code doesn't show whether an address ends with a slash"]
    );
}

const LOGIN: &str = "import { NextResponse } from 'next/server';
export function proxy(request) {
  if (!request.cookies.get('session')) return NextResponse.redirect(new URL('/login', request.url));
  return NextResponse.next();
}";
const OPEN: [&str; 1] =
    ["agrees: /api/cron/carts: code in front of the routes may answer the address first"];

fn with_matcher(matcher: &str) -> Vec<String> {
    let code = format!("{LOGIN}\nexport const config = {{ matcher: {matcher} }};");
    next("/api/cron/carts", &[(CART, GET), ("proxy.ts", &code)])
}

#[test]
fn code_in_front_that_may_send_the_schedule_to_the_login_is_said_beside_the_agreement() {
    for path in ["proxy.ts", "src/proxy.ts", "middleware.js"] {
        assert_eq!(
            next("/api/cron/carts", &[(CART, GET), (path, LOGIN)]),
            OPEN,
            "{path}"
        );
    }
    for matcher in [
        "'/api/:path*'",
        "['/account', '/api/cron/:job']",
        "[{ source: '/api/:path*', has: [{ type: 'cookie', key: 'a' }] }]",
        "['/((?!_next|favicon.ico).*)']",
        "load()",
    ] {
        assert_eq!(with_matcher(matcher), OPEN, "{matcher}");
    }
}

#[test]
fn code_in_front_that_does_not_get_the_address_changes_nothing() {
    for matcher in [
        "['/account/:path*']",
        "['/((?!api|_next).*)']",
        "['/((?!api/cron|_next).*)']",
        "[{ source: '/account' }]",
    ] {
        assert_eq!(with_matcher(matcher), SILENT, "{matcher}");
    }
    // It hands every request on.
    let header = "import { NextResponse } from 'next/server';
        export function middleware() { const r = NextResponse.next(); r.headers.set('x', '1'); return r; }";
    let files = [(CART, GET), ("middleware.ts", header)];
    assert_eq!(next("/api/cron/carts", &files), SILENT);
    // The one of another app.
    let files = [(CART, GET), ("apps/web/proxy.ts", LOGIN)];
    assert_eq!(next("/api/cron/carts", &files), SILENT);
}

#[test]
fn a_function_from_elsewhere_in_front_is_not_known_to_let_the_schedule_through() {
    for code in [
        "export { auth as proxy } from './auth';",
        "import { clerkMiddleware } from '@clerk/nextjs/server'; export default clerkMiddleware();",
        "const { guard } = require('./guard'); module.exports = { proxy: guard };",
        "export const proxy = () => new Response(null, { status: 401 });",
    ] {
        assert_eq!(
            next("/api/cron/carts", &[(CART, GET), ("proxy.ts", code)]),
            OPEN,
            "{code}"
        );
    }
}

#[test]
fn a_fault_that_the_code_in_front_cannot_mend_stays_one() {
    // A sign-in check adds no method to a route.
    assert_eq!(
        next("/api/cron/carts", &[(CART, POST), ("proxy.ts", LOGIN)]),
        ["takes only POST: /api/cron/carts @ vercel.json:3 and app/api/cron/carts/route.ts:1"]
    );
}

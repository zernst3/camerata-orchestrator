use super::{compared, compared_in, cron, lines, next, GET, NEXT, POST};

const OTHER: (&str, &str) = ("app/api/cron/mails/route.ts", GET);

fn not_compared(why: &str) -> [String; 1] {
    [format!("not compared: /api/cron/carts: {why}")]
}

#[test]
fn a_part_that_is_not_read_hides_a_missing_route() {
    let unread = "a part of the server that may answer the address is not read";
    let rule = "a rule may send the address somewhere else";
    let server = "the app holds another server that is not read";
    let prefix = "the code doesn't show what every address starts with";
    let page_extensions = "export default { pageExtensions: ['api.ts'] };";
    for (file, why) in [
        (
            ("next.config.mjs", "export default { rewrites: load };"),
            rule,
        ),
        (
            (
                "next.config.mjs",
                "import w from 'other-plugin'; export default w({});",
            ),
            prefix,
        ),
        (("next.config.mjs", page_extensions), unread),
        (
            (
                "middleware.ts",
                "import { go } from 'other'; export const middleware = go();",
            ),
            rule,
        ),
        (
            (
                "api/clean.py",
                "from http.server import BaseHTTPRequestHandler",
            ),
            server,
        ),
        (
            ("api/clean.ts", "export default (q, r) => r.end();"),
            server,
        ),
        (
            (
                "backend/main.py",
                "from fastapi import FastAPI\napp = FastAPI()",
            ),
            server,
        ),
        (
            ("backend/main.go", "package main\nimport \"net/http\""),
            server,
        ),
    ] {
        assert_eq!(
            next("/api/cron/carts", &[OTHER, file]),
            not_compared(why),
            "{file:?}"
        );
    }
    // A middleware that leaves the address out hides nothing.
    let out = "import { go } from 'other'; export const middleware = go();
               export const config = { matcher: ['/((?!api|_next).*)'] };";
    assert_eq!(
        next("/api/cron/carts", &[OTHER, ("middleware.ts", out)]).len(),
        1
    );
    assert!(next("/api/cron/carts", &[OTHER, ("middleware.ts", out)])[0].starts_with("no route"));
}

#[test]
fn a_rewrite_may_answer_a_missing_address() {
    let config = "export default { async rewrites() { return [{ source: '/api/cron/:job', destination: '/api/jobs/:job' }]; } };";
    let why = "a rule may send the address somewhere else";
    assert_eq!(
        next("/api/cron/carts", &[OTHER, ("next.config.mjs", config)]),
        not_compared(why)
    );
    let hosts = [
        r#""rewrites": [{ "source": "/api/(.*)", "destination": "/api/index" }]"#,
        r#""rewrites": [{ "destination": "/api/index" }]"#,
        r#""routes": [{ "src": "/api/.*", "dest": "/api/index" }]"#,
        r#""redirects": "load""#,
    ];
    for host in hosts {
        let json = format!("{{ {host}, \"crons\": [{{ \"path\": \"/api/cron/carts\" }}] }}");
        let found = compared(&[NEXT, ("vercel.json", &json), OTHER]);
        assert_eq!(lines(&found), not_compared(why), "{host}");
    }
}

#[test]
fn a_method_is_only_wrong_when_the_code_shows_all_of_them() {
    let route = "app/api/cron/carts/route.ts";
    let shown = "the route doesn't show which methods it takes";
    assert_eq!(
        next("/api/cron/carts", &[(route, "export * from '@acme/jobs';")]),
        not_compared(shown)
    );
    let config = ("next.config.mjs", "export default { rewrites: load };");
    assert_eq!(
        next("/api/cron/carts", &[(route, POST), config]),
        not_compared("a rule may send the address somewhere else")
    );
}

#[test]
fn a_route_that_takes_everything_shows_nothing() {
    assert_eq!(
        next("/api/cron/carts", &[("app/api/[...all]/route.ts", GET)]),
        not_compared("only a route that takes every address answers it")
    );
}

#[test]
fn settings_that_are_not_shown_leave_the_ending_and_the_prefix_open() {
    let route = ("app/api/cron/carts/route.ts", GET);
    let slash = (
        "next.config.mjs",
        "export default { trailingSlash: load() };",
    );
    assert_eq!(
        next("/api/cron/carts", &[route, slash]),
        not_compared("the code doesn't show whether an address ends with a slash")
    );
    let prefix = ("next.config.mjs", "export default { basePath: load() };");
    assert_eq!(
        next("/api/cron/carts", &[route, prefix]),
        not_compared("the code doesn't show what every address starts with")
    );
}

#[test]
fn a_file_a_cut_off_list_and_an_app_without_a_server_are_not_compared() {
    assert_eq!(
        next("/reports/daily.xml", &[OTHER]),
        ["not compared: /reports/daily.xml: the address may name a file"]
    );
    let carts = cron("/api/cron/carts");
    let cut = compared_in(&[NEXT, ("vercel.json", &carts), OTHER], false);
    assert_eq!(
        lines(&cut),
        not_compared("not every file of the repository was looked at")
    );
    let no_server = "the folder of the schedule holds no server that can be read";
    assert_eq!(
        lines(&compared(&[("vercel.json", &carts), ("readme.md", "x")])),
        not_compared(no_server)
    );
    // The settings stand at the top and the app stands below.
    let below = [
        ("vercel.json", carts.as_str()),
        ("apps/web/package.json", NEXT.1),
        ("apps/web/app/api/cron/mails/route.ts", GET),
    ];
    assert_eq!(lines(&compared(&below)), not_compared(no_server));
}

#[test]
fn a_file_that_cannot_be_read_is_named() {
    let found = compared(&[NEXT, ("vercel.json", "{ \"crons\": [ "), OTHER]);
    assert_eq!((found.calls, found.not_read.len()), (0, 1));
    assert_eq!(found.not_read[0].why.words(), "the file could not be read");
    let code = compared(&[
        NEXT,
        ("vercel.ts", "export const config = { crons: [] };"),
        OTHER,
    ]);
    assert_eq!(code.not_read[0].place.file, "vercel.ts");
    let no_path = compared(&[
        NEXT,
        ("vercel.json", "{ \"crons\": [{ \"schedule\": \"x\" }] }"),
    ]);
    assert_eq!(
        lines(&no_path),
        ["not compared: (not shown): the file doesn't show the address"]
    );
}

#[test]
fn nothing_of_a_query_or_a_key_gets_out() {
    let marker = "PLANTED-MARKER-7731";
    // Put together here, so that no text of this repository looks like a key.
    let key = format!("AKIA{}", "IOSFODNN7ABCDEFG");
    for path in [
        format!("/api/cron/carts?key={marker}"),
        format!("/api/cron/carts#{marker}"),
        format!("https://user:{marker}@shop.example/api"),
        format!("/api/cron/{key}"),
    ] {
        let json = cron(&path);
        let found = compared(&[NEXT, ("vercel.json", &json), OTHER]);
        let all = format!("{found:?}");
        assert!(!all.contains(marker) && !all.contains(&key), "{all}");
    }
    let broken = format!("{{ \"env\": {{ \"KEY\": \"{marker}\" }}, oops");
    let found = compared(&[NEXT, ("vercel.json", &broken), OTHER]);
    assert!(!format!("{found:?}").contains(marker));
}

#[test]
fn switched_off_it_does_nothing() {
    let files = [("vercel.json".to_string(), cron("/api/cron/carts"))];
    let repo = crate::arch_checker::RepoView {
        spec: "acme/shop",
        files: &files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    };
    assert_eq!(crate::schedule_ends::in_repo(&repo, true, false), None);
}

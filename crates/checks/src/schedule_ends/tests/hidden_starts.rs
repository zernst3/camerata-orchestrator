//! A rule whose address begins with a setting, and one whose target is shown, beside a schedule.

use super::{next, GET};

const OTHER: (&str, &str) = ("app/api/cron/mails/route.ts", GET);
const OPEN: [&str; 1] =
    ["not compared: /api/cron/carts: a rule may send the address somewhere else"];

fn of(source: &str, more: &str) -> Vec<String> {
    let config = format!("const base = process.env.BASE_PATH ?? '';\nexport default {{\n  {more}\n  async rewrites() {{\n    return [\n      {{ source: '/old/:id', destination: '/new/:id' }},\n      {{ source: {source}, destination: 'https://e.example/:path*' }},\n    ];\n  }},\n}};\n");
    next("/api/cron/carts", &[OTHER, ("next.config.mjs", &config)])
}

#[test]
fn a_rule_that_cannot_take_the_address_holds_nothing() {
    for source in [
        "`${base}/ingest/:path*`",
        "`${process.env.BASE}/ingest/:path*`",
        "base + '/ingest/:path*'",
    ] {
        for more in ["", "basePath: base,"] {
            let said = of(source, more);
            assert!(
                said[0].starts_with("no route"),
                "{source} {more}: {said:#?}"
            );
        }
    }
}

#[test]
fn a_rule_that_may_take_the_address_still_does() {
    for source in [
        "`${base}/cron/:path*`",
        "`${base}/api/:path*`",
        "`${base}/:path*`",
        "`${base}/${kind}/:path*`",
        "process.env.FROM",
        "base + kind + '/ingest/:path*'",
        "load('/ingest/:path*')",
    ] {
        assert_eq!(of(source, ""), OPEN, "{source}");
    }
    // A second list that isn't read.
    assert_eq!(of("`${base}/ingest/:path*`", "redirects: load,"), OPEN);
}

#[test]
fn a_plain_rule_behind_a_hidden_one_is_kept() {
    let config = |plain: &str| {
        format!(
            "const base = process.env.BASE_PATH ?? '';\nexport default {{\n  async rewrites() {{\n    return [\n      {{ source: `${{base}}/ingest/:path*`, destination: 'https://e.example/:path*' }},\n      {{ source: '{plain}', destination: 'https://jobs.example/:id' }},\n    ];\n  }},\n}};\n"
        )
    };
    let of = |plain| {
        next(
            "/api/cron/carts",
            &[OTHER, ("next.config.mjs", &config(plain))],
        )
    };
    assert_eq!(of("/api/cron/:id"), OPEN);
    assert!(of("/old/:id")[0].starts_with("no route"));
}

/// What is said of the schedule beside a rule from `source` to `target`: in the settings of Next.js,
/// and in the file of the host.
fn sent(source: &str, target: &str, more: &[(&str, &str)]) -> [Vec<String>; 2] {
    let config = format!("export default {{\n  async rewrites() {{\n    return [{{ source: '{source}', destination: '{target}' }}];\n  }},\n}};\n");
    let mut files = vec![OTHER, ("next.config.mjs", config.as_str())];
    files.extend(more);
    let in_settings = next("/api/cron/carts", &files);
    let host = format!("{{ \"rewrites\": [{{ \"source\": \"{source}\", \"destination\": \"{target}\" }}],\n\"crons\": [{{ \"path\": \"/api/cron/carts\", \"schedule\": \"0 3 * * *\" }}] }}");
    let mut files = vec![super::NEXT, ("vercel.json", host.as_str()), OTHER];
    files.extend(more);
    [in_settings, super::lines(&super::compared(&files))]
}

#[test]
fn a_rule_that_sends_the_address_where_nothing_is() {
    for (source, target) in [
        ("/api/cron/:job", "/api/jobs/:job"),
        ("/api/cron/:job", "/api/jobs/all"),
        ("/api/:path*", "/api/v1/:path*"),
        ("/api/cron/carts", "/api/cron/cart"),
    ] {
        for said in sent(source, target, &[]) {
            assert!(
                said[0].starts_with("no route"),
                "{source} {target}: {said:#?}"
            );
        }
    }
}

#[test]
fn a_rule_that_sends_the_address_to_a_route() {
    let there = ("app/api/jobs/[job]/route.ts", GET);
    for (source, target) in [
        ("/api/cron/:job", "/api/jobs/:job"),
        ("/api/cron/carts", "/api/jobs/all"),
    ] {
        for said in sent(source, target, &[there]) {
            assert!(
                !said.iter().any(|l| l.starts_with("no route")),
                "{source} {target}: {said:#?}"
            );
        }
    }
}

#[test]
fn a_rule_whose_target_is_not_known_holds_the_pair() {
    let server = (
        "api/index.py",
        "from http.server import BaseHTTPRequestHandler",
    );
    let all = ("app/api/jobs/[...rest]/route.ts", GET);
    for (source, target, more) in [
        ("/api/cron/:job", "https://e.example/:job", vec![]),
        ("/(.*)", "/index.html", vec![]),
        ("/api/cron/:job", "/", vec![]),
        ("/api/cron/:job", "/api/index", vec![server]),
        ("/api/cron/:job", "/api/jobs/:job", vec![all]),
        ("/api/cron/:job", "/api/jobs/:other", vec![]),
        ("/api/cron/:job(\\\\w+)", "/api/jobs/:job", vec![]),
    ] {
        for said in sent(source, target, &more) {
            assert!(!said.is_empty(), "{source} {target}");
            assert!(
                said[0].starts_with("not compared"),
                "{source} {target}: {said:#?}"
            );
        }
    }
}

#[test]
fn a_rule_that_leads_to_a_route_shows_the_other_end() {
    let jobs = ("app/api/jobs/[job]/route.ts", GET);
    let of = |to: &str, more: &str, others: &str| {
        let config = format!("export default {{\n  async rewrites() {{\n    return [\n      {{ source: '/api/cron/:job', destination: '{to}'{more} }},\n{others}    ];\n  }},\n}};\n");
        next(
            "/api/cron/carts",
            &[OTHER, jobs, ("next.config.mjs", &config)],
        )
    };
    assert_eq!(of("/api/jobs/:job", "", ""), Vec::<String>::new());
    // Only for some requests.
    let some = ", has: [{ type: 'header', key: 'x-a' }]";
    assert_eq!(of("/api/jobs/:job", some, ""), OPEN);
    // Another rule takes it from there, or takes the address too.
    for other in [
        "      { source: '/api/jobs/:id', destination: 'https://e.example/:id' },\n",
        "      { source: '/api/:path*', destination: 'https://e.example/:path*' },\n",
    ] {
        assert_eq!(of("/api/jobs/:job", "", other), OPEN, "{other}");
    }
    // Nothing is there.
    assert!(of("/api/tasks/:job", "", "")[0].starts_with("no route"));
}

#[test]
fn a_rule_that_leads_to_a_route_with_another_method() {
    let jobs = (
        "app/api/jobs/[job]/route.ts",
        "export async function POST() { return new Response('a'); }",
    );
    let config = "export default { async rewrites() { return [{ source: '/api/cron/:job', destination: '/api/jobs/:job' }]; } };\n";
    let found = next(
        "/api/cron/carts",
        &[OTHER, jobs, ("next.config.mjs", config)],
    );
    assert_eq!(found, OPEN);
}

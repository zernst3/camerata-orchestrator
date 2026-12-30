//! A rule whose address begins with a setting, beside a schedule.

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
            "const base = process.env.BASE_PATH ?? '';\nexport default {{\n  async rewrites() {{\n    return [\n      {{ source: `${{base}}/ingest/:path*`, destination: 'https://e.example/:path*' }},\n      {{ source: '{plain}', destination: '/new/:id' }},\n    ];\n  }},\n}};\n"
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

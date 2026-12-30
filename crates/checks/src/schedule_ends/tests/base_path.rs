//! An app that gets its base path from a setting: what is wrong under every base path is wrong.

use super::{next, GET, POST};

const OTHER: (&str, &str) = ("app/api/cron/mails/route.ts", GET);
const OPEN: [&str; 1] =
    ["not compared: /api/cron/carts: the code doesn't show what every address starts with"];
const ANY: [&str; 1] =
    ["not compared: /api/cron/carts: only a route that takes every address answers it"];
const RULE: [&str; 1] =
    ["not compared: /api/cron/carts: a rule may send the address somewhere else"];
const CONFIGS: [&str; 3] = [
    "export default { basePath: process.env.BASE_PATH };",
    "export default { basePath: process.env.BASE_PATH || '' };",
    "const basePath = process.env.BASE_PATH ?? ''; const config = { basePath }; export default config;",
];

#[test]
fn a_route_that_no_base_path_gives_is_missing() {
    for config in CONFIGS {
        let config = ("next.config.mjs", config);
        let said = next("/api/cron/carts", &[OTHER, config]);
        assert_eq!(said.len(), 1, "{said:#?}");
        assert!(said[0].starts_with("no route: "), "{said:#?}");
        // One that takes everything may answer it.
        let all = ("app/[...all]/route.ts", GET);
        assert_eq!(next("/api/cron/carts", &[OTHER, all, config]), ANY);
    }
}

#[test]
fn a_method_that_the_route_refuses_is_refused_under_every_base_path() {
    for config in CONFIGS {
        let config = ("next.config.mjs", config);
        for route in ["app/api/cron/carts/route.ts", "app/cron/carts/route.ts"] {
            let said = next("/api/cron/carts", &[(route, POST), config]);
            assert_eq!(said.len(), 1, "{said:#?}");
            assert!(said[0].starts_with("takes only POST"), "{said:#?}");
        }
    }
}

#[test]
fn a_route_that_some_base_path_gives_stays_open() {
    for config in CONFIGS {
        let config = ("next.config.mjs", config);
        // With no base path, with `/api`, and with one of two.
        for route in [
            "app/api/cron/carts/route.ts",
            "app/cron/carts/route.ts",
            "app/[x]/carts/route.ts",
        ] {
            assert_eq!(
                next("/api/cron/carts", &[(route, GET), config]),
                OPEN,
                "{route}"
            );
        }
        let two = [
            ("app/api/cron/carts/route.ts", POST),
            ("app/cron/carts/route.ts", GET),
            config,
        ];
        assert_eq!(next("/api/cron/carts", &two), OPEN);
        // What a rule in front of the routes does is not known.
        let front = (
            "middleware.ts",
            "import { go } from 'other'; export const middleware = go();",
        );
        assert_eq!(next("/api/cron/carts", &[OTHER, front, config]), RULE);
    }
}

/// Pages that nearly every app has: its first page, and one that takes any single word.
const PAGES: [(&str, &str); 2] = [
    (
        "app/page.tsx",
        "export default function Page() { return null; }",
    ),
    (
        "app/[slug]/page.tsx",
        "export default function Page() { return null; }",
    ),
];

#[test]
fn a_whole_address_is_no_base_path() {
    for config in CONFIGS {
        let config = ("next.config.mjs", config);
        let files = [OTHER, config, PAGES[0], PAGES[1]];
        let said = next("/api/cron/carts", &files);
        assert_eq!(said.len(), 1, "{said:#?}");
        assert!(said[0].starts_with("no route: "), "{said:#?}");
        // The first page is no reason for a wrong method either.
        let post = super::compared(&[
            super::NEXT,
            OTHER,
            config,
            PAGES[0],
            ("app/route.ts", GET),
            (
                ".github/workflows/a.yml",
                "on:\n  schedule:\n    - cron: '0 3 * * *'\njobs:\n  a:\n    steps:\n      - run: curl -X POST https://shop.vercel.app/api/cron/carts\n",
            ),
        ]);
        let said = super::lines(&post);
        assert!(
            said.iter().all(|l| !l.starts_with("takes only")),
            "{said:#?}"
        );
        // One word may well be the base path: somebody asks the first page now and then.
        let one = "not compared: /shop: the code doesn't show what every address starts with";
        assert_eq!(next("/shop", &[OTHER, config, PAGES[0]]), [one]);
        // A route that is there stays open.
        let right = [
            ("app/api/cron/carts/route.ts", GET),
            config,
            PAGES[0],
            PAGES[1],
        ];
        assert_eq!(next("/api/cron/carts", &right), OPEN);
    }
}

#[test]
fn a_rewrite_with_a_hidden_address_is_the_reason() {
    let config = "const basePath = process.env.BASE_PATH ?? '';\nexport default { basePath, async rewrites() { return [{ source: process.env.FROM, destination: '/a' }]; } };";
    let said = next(
        "/api/cron/carts",
        &[OTHER, ("next.config.mjs", config), PAGES[0]],
    );
    assert_eq!(said.len(), 1, "{said:#?}");
    assert!(
        !said[0].contains("what every address starts with"),
        "{said:#?}"
    );
    assert!(said[0].starts_with("not compared: "), "{said:#?}");
}

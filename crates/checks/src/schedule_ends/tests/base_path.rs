//! An app that gets its base path from a setting: what is wrong under every base path is wrong.

use super::{next, GET, POST};

const OTHER: (&str, &str) = ("app/api/cron/mails/route.ts", GET);
const OPEN: [&str; 1] =
    ["not compared: /api/cron/carts: the code doesn't show what every address starts with"];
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
        assert_eq!(next("/api/cron/carts", &[OTHER, all, config]), OPEN);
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
        assert_eq!(next("/api/cron/carts", &[OTHER, front, config]), OPEN);
    }
}

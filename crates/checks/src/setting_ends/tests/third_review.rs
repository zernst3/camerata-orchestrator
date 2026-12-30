//! What the third review found (#1808): ordinary mistakes that were only "can't tell", and names
//! that are set or not needed and were "can't tell" all the same.

use super::{compared, lines, SILENT};
use crate::setting_ends::form::{Comparison, Near};

const READ: &str = "go(process.env.STRIPE_SECRET_KEY!);";
const NOTHING: &str = "nothing in the files sets it, and a host may";

/// An app with one example that names `set` and one file with `code`.
fn with(set: &str, code: &str) -> Comparison {
    compared(&[(".env.example", set), ("src/app.ts", code)])
}

/// Names that agree, that a tool sets, that are not needed, and the lines.
fn counts(found: &Comparison) -> (usize, usize, usize, Vec<String>) {
    (found.agree, found.given, found.not_needed, lines(found))
}

#[test]
fn the_name_in_the_example_is_held_when_an_installed_package_may_read_it() {
    let package = |name| format!(r#"{{"dependencies":{{"{name}":"1"}}}}"#);
    for (name, set, is_held) in [
        ("resend", "RESEND_API_KEY", true),
        // The table knows that this package reads no name like that.
        ("resend", "RESEND_MAIN_KEY", false),
        ("stripe", "RESEND_API_KEY", false),
        ("@acme/mail", "ACME_MAIN_KEY", true),
        ("@azure/identity", "AZURE_MAIN_KEY", true),
    ] {
        let code = format!("go(process.env.{set}S!);");
        let found = compared(&[
            ("package.json", &package(name)),
            (".env.example", &format!("{set}=\n")),
            ("src/app.ts", &code),
        ]);
        let [other] = found.other_names.as_slice() else {
            panic!("{name}: {found:#?}");
        };
        assert_eq!(other.is_held(), is_held, "{name}");
        let says_so = other
            .words()
            .contains("an installed package may read it by itself");
        assert_eq!(says_so, is_held, "{name}");
    }
    let found = compared(&[
        ("requirements.txt", "gunicorn==23.0\nresend>=2\n"),
        (".env.example", "RESEND_API_KEY=\n"),
        ("app.py", "import os\nkey = os.environ['RESEND_API_KEYS']\n"),
    ]);
    assert!(found.other_names[0].is_held(), "{found:#?}");
}

#[test]
fn the_only_similar_pair_is_certain() {
    for (read, set) in [
        ("STRIPE_SECRET_KEY", "STRIPE_SECRET"),
        ("SMTP_PASSWORD", "SMTP_PASS"),
        ("SMTP_PASS", "SMTP_PASSWORD"),
        ("RESEND_API_KEY", "RESEND_KEY"),
        ("API_URL", "API_BASE_URL"),
    ] {
        let found = with(&format!("{set}=\n"), &format!("go(process.env.{read}!);"));
        let [other] = found.other_names.as_slice() else {
            panic!("{read}: {found:#?}");
        };
        assert!(other.near == Near::Similar);
        assert!(!other.is_held());
        assert!(
            other.words().contains("a similar setting"),
            "{}",
            other.words()
        );
        assert!(other.words().contains("no file we read uses it"));
    }
    let spelling = with("REDIS_URI=\n", "go(process.env.REDIS_URL!);");
    assert_eq!(spelling.other_names[0].near, Near::Spelling);
    assert!(spelling.other_names[0].words().contains("another spelling"));
}

#[test]
fn two_possible_pairs_or_the_example_of_another_part_stay_open() {
    let similar = "another place names a similar setting, and no file we read uses it";
    let two = with("STRIPE_SECRET=\nSTRIPE_TEST_SECRET_KEY=\n", READ);
    assert_eq!(
        lines(&two),
        [format!("not compared: STRIPE_SECRET_KEY: {similar}")]
    );
    let twice = with(
        "STRIPE_SECRET=\n",
        "go(process.env.STRIPE_SECRET_KEY!, process.env.STRIPE_SECRET_ID!);",
    );
    assert_eq!(twice.other_names.len(), 0, "{twice:#?}");
    assert_eq!(twice.not_compared.len(), 2);
    let above = compared(&[
        ("package.json", "{}"),
        (".env.example", "STRIPE_SECRET=\n"),
        ("apps/web/package.json", "{}"),
        ("apps/web/a.ts", READ),
    ]);
    assert_eq!(
        lines(&above),
        [format!("not compared: STRIPE_SECRET_KEY: {similar}")]
    );
}

#[test]
fn a_file_that_runs_the_app_sets_its_settings() {
    let compose = "services:\n  app:\n    build: .\n    environment:\n      A_URL: http://a\n      B_KEY: \"${B:-x}\"\n  db:\n    image: postgres\n";
    let list = "services:\n  app:\n    environment:\n      - A_URL=http://a # the shop\n      - 'B_KEY=x'\n    build:\n      context: .\n";
    let fly = "app = 'x'\n[env]\n  A_URL = \"http://a\"\n  B_KEY = 'x'\n[http_service]\n  internal_port = 8080\n";
    let docker =
        "FROM node:20 AS base\nENV A_URL=http://a\nFROM base\nENV B_KEY x\nCMD [\"node\"]\n";
    let folded = "FROM node:20\nENV A_URL=http://a \\\n    B_KEY=x\n";
    for (path, text) in [
        ("docker-compose.yml", compose),
        ("compose.yaml", list),
        ("fly.toml", fly),
        ("Dockerfile", docker),
        ("Dockerfile", folded),
    ] {
        let code = "go(process.env.A_URL!, process.env.B_KEY!);";
        let found = compared(&[(path, text), ("src/a.ts", code)]);
        assert_eq!(counts(&found), (2, 0, 0, vec![]), "{path}: {text}");
    }
}

#[test]
fn a_file_that_only_hands_it_on_or_runs_something_else_leaves_it_open() {
    let maybe = ["left out: A_URL: the code or another file may set it"];
    for (path, text) in [
        // It comes from outside, and nothing here sets it.
        (
            "compose.yml",
            "services:\n  app:\n    build: .\n    environment:\n      A_URL: ${A_URL}\n",
        ),
        (
            "compose.yml",
            "services:\n  app:\n    build: .\n    environment:\n      - A_URL\n",
        ),
        ("Dockerfile", "FROM node\nARG A_URL\nENV A_URL=$A_URL\n"),
        // It may be another program that gets it.
        (
            "compose.yml",
            "services:\n  db:\n    build: ./db\n    environment:\n      A_URL: x\n",
        ),
        (
            "Dockerfile",
            "FROM node AS build\nENV A_URL=x\nFROM nginx\n",
        ),
        // Somewhere else in the file.
        ("fly.toml", "[build.args]\n  A_URL = 'x'\n"),
    ] {
        let found = compared(&[
            (".env.example", "Z_URL=\n"),
            (path, text),
            ("a.ts", "go(process.env.A_URL!);"),
        ]);
        assert_eq!(lines(&found), maybe, "{path}: {text}");
    }
    // A program of somebody else gets it, and the app doesn't.
    for (path, text) in [
        (
            "compose.yml",
            "services:\n  db:\n    image: postgres\n    environment:\n      A_URL: x\n",
        ),
        ("db/Dockerfile", "FROM postgres\nENV A_URL=x\n"),
    ] {
        let found = compared(&[
            (".env.example", "Z_URL=\n"),
            (path, text),
            ("a.ts", "go(process.env.A_URL!);"),
        ]);
        let nothing = ["left out: A_URL: nothing in the files sets it, and a host may"];
        assert_eq!(lines(&found), nothing, "{path}: {text}");
    }
}

#[test]
fn a_name_with_another_value_in_the_code_is_not_needed() {
    for code in [
        "go(process.env.PAGE_SIZE ?? '20');",
        "go(process.env.PAGE_SIZE || 20);",
        "go((process.env.PAGE_SIZE as string) ?? size);",
        "go(Number(process.env.PAGE_SIZE) || 20);",
        "go(process.env.PAGE_SIZE?.split(',').map(trim) ?? []);",
        "go(process.env.PAGE_SIZE ? 1 : 0);",
        "go(!!process.env.PAGE_SIZE);",
        "go(Boolean(process.env.PAGE_SIZE));",
        "go(process.env.PAGE_SIZE === 'big');",
        "const { PAGE_SIZE = '20' } = process.env; go(PAGE_SIZE);",
        "const { PAGE_SIZE: size = '20' } = process.env; go(size);",
        "if ('PAGE_SIZE' in process.env) go();",
        "import { z } from 'zod'; z.object({ PAGE_SIZE: z.coerce.number().default(20) }).parse(process.env);",
        "import { z } from 'zod'; z.object({ PAGE_SIZE: z.string().min(1).optional() }).parse(process.env);",
        "import { z } from 'zod'; import { createEnv } from '@t3-oss/env-nextjs';
         createEnv({ server: { PAGE_SIZE: z.string().optional() }, runtimeEnv: { PAGE_SIZE: process.env.PAGE_SIZE } });",
    ] {
        assert_eq!(counts(&with("SHOP_URL=\n", code)), (0, 0, 1, vec![]), "{code}");
    }
}

#[test]
fn a_name_the_code_uses_as_it_is_stays_open() {
    for code in [
        "go(process.env.PAGE_SIZE!);",
        "go(process.env.PAGE_SIZE ?? '');",
        "go(process.env.PAGE_SIZE ?? undefined);",
        "go(process.env.PAGE_SIZE || fail('PAGE_SIZE'));",
        "go(process.env.PAGE_SIZE ? 1 : fail());",
        "go(process.env.PAGE_SIZE === given);",
        "go(process.env.PAGE_SIZE.split(',') ?? []);",
        // One place can do without it, and the other one can't.
        "go(process.env.PAGE_SIZE ?? '20'); go(process.env.PAGE_SIZE!);",
        "const { PAGE_SIZE } = process.env; go(PAGE_SIZE);",
    ] {
        let found = with("SHOP_URL=\n", code);
        assert_eq!(
            lines(&found),
            [format!("left out: PAGE_SIZE: {NOTHING}")],
            "{code}"
        );
    }
}

#[test]
fn a_tool_sets_its_own_names() {
    // The last look found that a tool sets them only for the code it runs, so the app has to show
    // the tool. The names of GitHub have their test in `last_look`.
    for code in [
        "go(process.env.NODE_ENV);",
        "go(process.env.VERCEL_URL!);",
        "go(process.env.NEXT_RUNTIME);",
        "go(import.meta.env.MODE, 1);",
        "go(import.meta.env.BASE_URL);",
        "const { NODE_ENV } = process.env; go(NODE_ENV);",
        "import { z } from 'zod'; z.object({ NODE_ENV: z.string() }).parse(process.env);",
    ] {
        let found = compared(&[
            (".env.example", "APP_BASE_URL=\n"),
            (
                "package.json",
                r#"{"dependencies":{"next":"16","vite":"7"}}"#,
            ),
            ("vercel.json", "{}"),
            ("src/app.ts", code),
        ]);
        assert_eq!(counts(&found), (0, 1, 0, vec![]), "{code}");
    }
    // Vite sets these only in `import.meta.env`, and a token is nobody's own.
    for name in [
        "MODE",
        "BASE_URL",
        "PROD",
        "GITHUB_TOKEN",
        "VERCEL_TOKEN",
        "AWS_REGION",
    ] {
        let found = with("SHOP_URL=\n", &format!("go(process.env.{name}!);"));
        assert_eq!(found.left_out.len(), 1, "{name}");
    }
}

#[test]
fn a_name_that_another_language_reads_in_small_letters_is_read() {
    let example = (".env.example", "REDIS_URI=\n");
    let app = ("src/app.ts", "go(process.env.REDIS_URL!);");
    for user in [
        ("src/main.rs", "struct Config { redis_uri: String }"),
        ("app/main.rb", "ENV.fetch(:redis_uri.upcase)"),
        (
            "src/main/resources/application.properties",
            "x=${redis.uri}",
        ),
        ("src/main/resources/application.yml", "url: ${redis-uri}"),
    ] {
        let found = compared(&[example, app, user]);
        assert_eq!(
            lines(&found),
            ["not compared: REDIS_URL: another place names a similar setting, and the code writes both names"],
            "{user:?}"
        );
        assert!(found.set_and_not_used.is_empty(), "{user:?}");
    }
    // In JavaScript the reader sees what is read, and a page reads nothing.
    for other in [
        ("src/b.ts", "const redis_uri = 1;"),
        ("README.md", "redis_uri"),
    ] {
        assert_eq!(
            compared(&[example, app, other]).other_names.len(),
            1,
            "{other:?}"
        );
    }
}

#[test]
fn notes_are_one_line_for_each_cause() {
    let example = "OLD_THING=\nPLAIN=\nSHOP_URL=\n";
    let code = "go(process.env.ONE_KEY!, process.env.TWO_IDS!, process.env.SHOP_URL!);\ngo(process.env.ONE_KEY!);\ngo(process.env[name()]);";
    let found = with(example, code);
    let notes: Vec<(&str, usize, usize)> = found
        .notes()
        .iter()
        .map(|n| (n.cause, n.count, n.places.len()))
        .collect();
    assert_eq!(
        notes,
        [
            (
                "an example file names it, and no file we read uses it",
                2,
                2
            ),
            (NOTHING, 2, 1),
            ("the code puts the name together while it runs", 1, 1),
        ]
    );
    // A pair that is held is a line of its own and stands in no note.
    let held = with("STRIPE_SECRET=\n", READ);
    assert_eq!((held.other_names.len(), held.notes().len()), (1, 0));
    assert_eq!(
        lines(&with("SHOP_URL=\n", "go(process.env.SHOP_URL!);")),
        SILENT
    );
}

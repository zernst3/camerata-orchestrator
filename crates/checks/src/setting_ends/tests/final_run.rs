//! What the final run found (#1808): a setting agrees only for the program and the host that the
//! files show it is given to. Whatever else may run the code leaves it open.

use super::{compared, lines};

const MAYBE: &str = "the code or another file may set it";
const NOTHING: &str = "nothing in the files sets it, and a host may";
const COMPOSE: (&str, &str) = (
    "compose.yml",
    "services:\n  web:\n    build: .\n    environment:\n      A_URL: x\n",
);

/// The app reads `A_URL`, and the first file gives it. Whether it agrees with `more` beside it.
fn agrees(more: &[(&str, &str)]) -> bool {
    let mut files = vec![("src/a.ts", "go(process.env.A_URL!);")];
    if !more.iter().any(|(path, _)| *path == "package.json") {
        files.push(("package.json", "{}"));
    }
    files.extend_from_slice(more);
    let found = compared(&files);
    assert_eq!(found.names, 1);
    if found.agree == 0 {
        assert_eq!(lines(&found), [format!("not compared: A_URL: {MAYBE}")]);
    }
    found.agree == 1
}

#[test]
fn every_file_of_a_host_is_a_program_of_its_own() {
    assert!(agrees(&[COMPOSE]));
    for (path, text) in [
        ("render.yaml", "services:\n  - type: web\n"),
        ("vercel.json", "{}"),
        ("netlify.toml", "[build]\n"),
        ("railway.toml", ""),
        ("wrangler.toml", "main = 'src/a.ts'\n"),
        ("heroku.yml", "run:\n  web: npm start\n"),
        ("Procfile", "web: npm start\n"),
        ("fly.toml", "app = 'a'\n"),
        ("fly.staging.toml", "app = 'a'\n"),
        ("k8s/web.yaml", "apiVersion: apps/v1\nkind: Deployment\n"),
        ("deploy/Dockerfile", "FROM node\n"),
        ("deploy/web.Dockerfile", "FROM node\n"),
        (
            "docker-compose.prod.yml",
            "services:\n  web:\n    build: .\n",
        ),
        (
            "package.json",
            r#"{"dependencies":{"@sveltejs/adapter-vercel":"5"}}"#,
        ),
        (
            "package.json",
            r#"{"dependencies":{"@astrojs/netlify":"5"}}"#,
        ),
    ] {
        assert!(!agrees(&[COMPOSE, (path, text)]), "{path}");
        // `fly.toml` takes the Dockerfile beside it, and gets what stands there.
        let docker = ("Dockerfile", "FROM node\nENV A_URL=x\n");
        assert_eq!(
            agrees(&[docker, (path, text)]),
            path == "fly.toml",
            "{path}"
        );
    }
    for (path, text) in [
        ("db/Dockerfile", "FROM postgres:16\nCOPY x /x\n"),
        (
            "web/Dockerfile",
            "FROM node AS build\nRUN x\nFROM nginx:alpine\n",
        ),
        (
            "docker-compose.test.yml",
            "services:\n  db:\n    image: postgres:16\n",
        ),
        ("config/values.yaml", "kind: shop\n"),
    ] {
        assert!(agrees(&[COMPOSE, (path, text)]), "{path}");
    }
}

#[test]
fn every_service_that_may_run_the_code_is_a_program_of_its_own() {
    let with = |web: &str, other: &str| {
        let text = format!(
            "services:\n  web:\n    build: .\n{web}    environment:\n      A_URL: x\n  other:\n{other}"
        );
        agrees(&[("compose.yml", &text)])
    };
    let env = "    environment:\n      A_URL: x\n";
    for (image, same) in [
        ("shop", "shop"),
        ("shop", "shop:latest"),
        ("ghcr.io/acme/shop:1", "ghcr.io/acme/shop:1"),
        ("'shop'", "\"shop\" # the same"),
    ] {
        let web = format!("    image: {image}\n");
        let other = format!("    image: {same}\n");
        assert!(!with(&web, &other), "{image} {same}");
        assert!(with(&web, &format!("{other}{env}")), "{image} {same}");
    }
    // Nothing shows what is in the image, so it may be the app.
    for image in [
        "ghcr.io/acme/shop",
        "acme/redis",
        "localhost:5000/postgres",
        "node:22",
        "${IMAGE}",
    ] {
        assert!(!with("", &format!("    image: {image}\n")), "{image}");
        assert!(!with("", &format!("    image: {image}\n{env}")), "{image}");
    }
    for image in [
        "postgres:16",
        "docker.io/library/redis:7-alpine",
        "'nginx'",
        "axllent/mailpit",
        "minio/minio@sha256:1",
    ] {
        assert!(with("", &format!("    image: {image}\n")), "{image}");
    }
}

#[test]
fn a_host_of_the_whole_repository_may_run_each_part() {
    let part = |more: &[(&str, &str)]| {
        let mut files = vec![
            ("apps/api/package.json", "{}"),
            ("apps/api/a.ts", "go(process.env.A_URL!);"),
            ("compose.yml", "services:\n  api:\n    build:\n      context: .\n      dockerfile: apps/api/Dockerfile\n    environment:\n      A_URL: x\n  web:\n    build:\n      context: .\n      dockerfile: apps/web/Dockerfile\n"),
            ("apps/web/package.json", "{}"),
        ];
        files.extend_from_slice(more);
        compared(&files).agree == 1
    };
    let whole = ("package.json", r#"{"workspaces":["apps/*"]}"#);
    let render = ("render.yaml", "services:\n");
    assert!(part(&[]));
    assert!(part(&[whole]));
    assert!(!part(&[render]));
    assert!(!part(&[whole, render]));
    assert!(!part(&[
        ("package.json", "{}"),
        ("pnpm-workspace.yaml", "packages:\n"),
        render
    ]));
    assert!(!part(&[whole, ("Dockerfile", "FROM node\n")]));
    // The program at the top has nothing to do with this package.
    assert!(part(&[("package.json", "{}"), render]));
    assert!(part(&[whole, ("apps/web/fly.toml", "app = 'a'\n")]));
}

#[test]
fn vercel_gives_its_names_only_where_nothing_else_may_run_the_code() {
    let given = |more: &[(&str, &str)]| {
        let mut files = vec![
            ("package.json", "{}"),
            (".env.example", "A_URL=\n"),
            ("vercel.json", "{}"),
            ("src/a.ts", "go(process.env.VERCEL_URL!);"),
        ];
        files.extend_from_slice(more);
        let found = compared(&files);
        if found.given == 0 {
            assert_eq!(
                lines(&found),
                [format!("not compared: VERCEL_URL: {NOTHING}")]
            );
        }
        found.given == 1
    };
    assert!(given(&[]));
    assert!(given(&[("db/Dockerfile", "FROM postgres\n")]));
    for path in [
        "deploy/Dockerfile",
        "docker/web.Dockerfile",
        "render.yaml",
        "heroku.yml",
    ] {
        assert!(!given(&[(path, "FROM node\n")]), "{path}");
    }
}

#[test]
fn a_script_is_run_by_a_workflow_only_when_nothing_else_starts_it() {
    let given = |scripts: &str, more: &[(&str, &str)]| {
        let json = format!(r#"{{"scripts":{{"release":"node scripts/release.js"{scripts}}}}}"#);
        let mut files = vec![
            ("package.json", json.as_str()),
            (".env.example", "A_URL=\n"),
            (
                ".github/workflows/a.yml",
                "jobs:\n  a:\n    steps:\n      - run: npm run release\n",
            ),
            ("scripts/release.js", "go(process.env.GITHUB_SHA);"),
        ];
        files.extend_from_slice(more);
        compared(&files).given == 1
    };
    assert!(given("", &[]));
    assert!(given(
        r#","start":"node a.js""#,
        &[("a.js", "go();"), ("Dockerfile", "CMD npm start\n")]
    ));
    for (path, text) in [
        (
            "Dockerfile",
            "FROM node\nCMD [\"npm\", \"run\", \"release\"]\n",
        ),
        ("Dockerfile", "FROM node\nCMD npm run release\n"),
        ("deploy/entry.sh", "pnpm release\n"),
        ("Procfile", "worker: node scripts/release.js\n"),
        ("render.yaml", "startCommand: yarn release\n"),
        ("Makefile", "go:\n\tnode ./scripts/release.js\n"),
        ("a.js", "import './scripts/release.js';"),
        ("a.js", "import './scripts/release';"),
        ("a.js", "spawn('npm', ['run', 'release']);"),
    ] {
        assert!(!given("", &[(path, text)]), "{path}: {text}");
    }
    for other in [
        r#","start":"npm run release && node a.js""#,
        r#","job":"node scripts/release.js""#,
        r#","all":"run-s build release""#,
    ] {
        assert!(!given(other, &[]), "{other}");
    }
}

#[test]
fn a_yes_or_no_from_a_setting_that_nothing_sets_gets_a_line() {
    for code in [
        "open({ test: !process.env.STRIPE_KEY });",
        "const test = !process.env.STRIPE_KEY;",
    ] {
        let found = compared(&[(".env.example", "A_URL=\n"), ("a.ts", code)]);
        assert_eq!(
            lines(&found),
            [format!("not compared: STRIPE_KEY: {NOTHING}")],
            "{code}"
        );
    }
}

//! What the independent review found (#1808): correct apps whose settings come from somewhere the
//! files do not show, and faults that were kept silent.

use super::{compared, lines, SILENT};

const SHOP: (&str, &str) = (".env.example", "SHOP_URL=\nREDIS_URI=\n");
const CODE: &str = "go(process.env.SHOP_URL!, process.env.REDIS_URL!);";
const FOUND: [&str; 1] = ["other name: REDIS_URL @ src/app.ts:1 and REDIS_URI @ .env.example:2"];

/// Every line, for the same app.
fn all(more: &[(&str, &str)]) -> Vec<String> {
    let mut files = vec![SHOP, ("src/app.ts", CODE)];
    files.extend_from_slice(more);
    lines(&compared(&files))
}

const SET: [&str; 1] = ["not compared: REDIS_URL: the code or another file may set it"];
const HIDDEN: [&str; 1] =
    ["not compared: REDIS_URL: a part that is not read may use or set the name"];

/// The differences alone, for an app that reads `REDIS_URL` while its example names `REDIS_URI`.
fn beside(more: &[(&str, &str)]) -> Vec<String> {
    let mut files = vec![SHOP, ("src/app.ts", CODE)];
    files.extend_from_slice(more);
    faults(&files)
}

fn faults(files: &[(&str, &str)]) -> Vec<String> {
    let mut found = lines(&compared(files));
    found.retain(|line| !line.starts_with("not compared") && !line.starts_with("left out"));
    found
}

#[test]
fn nothing_sets_it_is_never_a_difference() {
    let example = (".env.example", "SHOP_URL=\nSHOP_KEY=\n");
    for name in ["MAIL_API_KEY", "GITHUB_CLIENT_ID", "AWS_S3_REGION", "FLAGS"] {
        let code =
            format!("go(process.env.SHOP_URL!, process.env.SHOP_KEY!, process.env.{name}!);");
        let found = compared(&[example, ("src/app.ts", &code)]);
        assert_eq!(
            lines(&found),
            [format!(
                "left out: {name}: nothing in the files sets it, and a host may"
            )]
        );
    }
}

#[test]
fn another_spelling_is_found_also_for_a_name_that_starts_like_one_of_a_platform() {
    assert_eq!(beside(&[]), FOUND);
    let files = [
        (".env.example", "GITHUB_CLEINT_ID=\n"),
        ("src/app.ts", "go(process.env.GITHUB_CLIENT_ID!);"),
    ];
    assert_eq!(
        faults(&files),
        ["other name: GITHUB_CLIENT_ID @ src/app.ts:1 and GITHUB_CLEINT_ID @ .env.example:1"]
    );
}

#[test]
fn a_default_in_the_code_hides_no_other_spelling() {
    let files = [
        SHOP,
        (
            "src/app.ts",
            "go(process.env.REDIS_URL ?? 'redis://localhost');",
        ),
    ];
    assert_eq!(faults(&files), FOUND);
}

#[test]
fn code_that_sets_a_setting_leaves_the_other_spelling_open() {
    for code in [
        "process.env.REDIS_URL = make();",
        "process.env.REDIS_URL ??= make();",
        "process.env['REDIS_URL'] = make();",
        "Object.assign(process.env, { REDIS_URL: make() });",
        "const more = { REDIS_URL: make() }; Object.assign(process.env, more);",
        "process.env = { ...process.env, REDIS_URL: make() };",
        "import { fork } from 'node:child_process'; fork('a.js', { env: { REDIS_URL: make() } });",
        "import { fork } from 'child_process'; const env = { REDIS_URL: 1 }; fork('a.js', { env });",
        "export default { define: { 'process.env.REDIS_URL': make() } };",
        "export default { define: { 'import.meta.env.REDIS_URL': make() } };",
    ] {
        assert_eq!(all(&[("start.config.js", code)]), SET, "{code}");
        assert_eq!(all(&[("src/start.ts", code)]), SET, "{code}");
    }
}

#[test]
fn a_write_without_a_name_uses_no_name_of_the_example() {
    // It was "can't tell": such code may set the name that is read. It doesn't read the other one,
    // and that is what the row says: the name in the example is used by nothing.
    for code in [
        "for (const [k, v] of all) process.env[k] = v;",
        "Object.assign(process.env, load());",
        "process.env = load();",
        "Object.assign(process.env, { ...load() });",
        "Object.assign(process.env, { [name()]: 1 });",
        "import { fork } from 'child_process'; fork('a.js', { env: load() });",
        "import { fork } from 'child_process'; const env = load(); fork('a.js', { env });",
        "import { Worker } from 'worker_threads'; new Worker('a.js', { env: load() });",
        "export default { define: load() };",
        "export default { define: { 'process.env': load() } };",
    ] {
        assert_eq!(all(&[("src/start.ts", code)]), FOUND, "{code}");
    }
}

#[test]
fn a_start_script_or_another_file_that_may_set_it_leaves_it_open() {
    for file in [
        (
            "package.json",
            r#"{"scripts":{"start":"REDIS_URL=redis://a node ."}}"#,
        ),
        ("start.sh", "export REDIS_URL=redis://a\n"),
        ("Dockerfile", "ENV REDIS_URL=redis://a\n"),
        (
            "docker-compose.yml",
            "environment:\n  REDIS_URL: redis://a\n",
        ),
        // The wrong name is handed over under the right one.
        (
            "docker-compose.yml",
            "environment:\n  REDIS_URL: ${REDIS_URI}\n",
        ),
        (".env", "REDIS_URL=\n"),
    ] {
        assert_eq!(beside(&[file]), SILENT, "{file:?}");
    }
    // A page that names the right one sets nothing.
    assert_eq!(beside(&[("README.md", "Set `REDIS_URL`.")]), FOUND);
}

#[test]
fn a_form_that_is_not_read_is_named_and_hides_only_names_it_may_make() {
    for (path, code) in [
        (
            "src/a.ts",
            "import { ConfigService } from '@nestjs/config'; go(config.getOrThrow(key));",
        ),
        (
            "src/a.ts",
            "constructor(c) { this.a = c.getOrThrow('MAIL_KEY'); }",
        ),
        (
            "src/a.ts",
            "import { env } from '$env/dynamic/private'; go(env[key]);",
        ),
        ("src/a.ts", "app.get('/', (c) => c.json(c.env.MAIL_KEY));"),
        (
            "src/a.ts",
            "app.get('/', (c) => { const { MAIL_KEY } = c.env; go(MAIL_KEY); });",
        ),
        (
            "src/a.ts",
            "export default { fetch(request, env) { return go(env.MAIL_KEY); } };",
        ),
        ("main.go", "key := os.Getenv(name)"),
    ] {
        let mut files = vec![SHOP, ("src/app.ts", CODE)];
        files.push((path, code));
        let found = compared(&files);
        assert!(
            found.not_read.iter().any(|n| n.place.file == path),
            "{path}: {code}"
        );
        // The other spelling stands nowhere, so this part doesn't use it either.
        assert_eq!(beside(&[(path, code)]), FOUND, "{path}: {code}");
    }
    for (path, code) in [
        ("jobs/a.py", "app.config.from_prefixed_env()"),
        ("main.go", "key := viper.GetString(name)"),
        ("jobs/a.py", "from dynaconf import Dynaconf"),
    ] {
        assert_eq!(all(&[(path, code)]), HIDDEN, "{path}: {code}");
    }
    // The part that the code would need for the other name stands in a file, or in none.
    let parts = ("config/kinds.json", r#"["uri", "redis", "redis_uri"]"#);
    for (path, code) in [
        ("jobs/a.py", "key = os.environ[name.upper()]"),
        ("src/a.ts", "go(process.env[name.toUpperCase()]);"),
        ("src/a.ts", "go(process.env[`REDIS_${kind}`]);"),
        ("src/a.ts", "go(process.env['REDIS_' + kind]);"),
        ("jobs/a.py", "key = os.environ[f'{kind}_URI']"),
    ] {
        assert_eq!(all(&[(path, code), parts]), HIDDEN, "{path}: {code}");
        assert_eq!(all(&[(path, code)]), FOUND, "{path}: {code}");
    }
    let other = "go(process.env[`MAIL_${kind}`]);";
    assert_eq!(beside(&[("src/a.ts", other)]), FOUND);
    let in_class = "class Settings(BaseSettings):\n    redis_uri: str";
    assert_eq!(beside(&[("jobs/a.py", in_class)]), SILENT);
}

#[test]
fn an_example_counts_only_for_its_own_package() {
    let package = r#"{"name":"x"}"#;
    let read = "go(process.env.REDIS_URL!);";
    // The example of the top says nothing about a package below it, nor the other way round.
    for (example, code) in [
        (".env.example", "apps/web/src/a.ts"),
        ("apps/web/.env.example", "src/a.ts"),
        ("apps/api/.env.example", "apps/web/src/a.ts"),
    ] {
        let files = [
            ("package.json", package),
            ("apps/web/package.json", package),
            ("apps/api/package.json", package),
            (example, "REDIS_URI=\n"),
            (code, read),
        ];
        assert_eq!(faults(&files), SILENT, "{example}");
        assert_eq!(compared(&files).agree, 0, "{example}");
    }
    // One package names it right and the other one wrong.
    let files = [
        ("apps/web/package.json", package),
        ("apps/web/.env.example", "REDIS_URL=\n"),
        ("apps/web/src/a.ts", read),
        ("apps/api/package.json", package),
        ("apps/api/.env.example", "REDIS_URI=\n"),
        ("apps/api/src/a.ts", read),
    ];
    assert_eq!(
        faults(&files),
        ["other name: REDIS_URL @ apps/api/src/a.ts:1 and REDIS_URI @ apps/api/.env.example:1"]
    );
}

/// It was "can't tell" before the third review. Each may be a setting of its own, so it is held, but
/// a person sees it.
#[test]
fn a_word_more_a_plural_or_a_prefix_is_held_with_both_places() {
    for (read, set) in [
        ("MAIL_API_KEY", "MAIL_KEY"),
        ("AWS_S3_REGION", "AWS_REGION"),
        ("NEXT_PUBLIC_SENTRY_DSN", "SENTRY_DSN"),
        ("ALLOWED_ORIGINS", "ALLOWED_ORIGIN"),
    ] {
        let code = format!("go(process.env.{read}!);");
        let example = format!("{set}=\n");
        let found = compared(&[(".env.example", &example), ("src/app.ts", &code)]);
        assert_eq!(
            lines(&found),
            [format!(
                "other name: {read} @ src/app.ts:1 and {set} @ .env.example:1"
            )]
        );
    }
}

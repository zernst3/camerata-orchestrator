//! What the last look found (#1808): each way in which a name counts as set has an app with a
//! fault here, because each of them had made one silent.

use super::{compared, lines};
use crate::setting_ends::form::Comparison;

const NOTHING: &str = "nothing in the files sets it, and a host may";
const MAYBE: &str = "the code or another file may set it";
const EXAMPLE: (&str, &str) = (".env.example", "SHOP_URL=\n");
const FLY: (&str, &str) = ("fly.toml", "app = 'a'\n");

fn package(uses: &str) -> String {
    format!(r#"{{"dependencies":{{"{uses}":"1"}}}}"#)
}

/// The one file `path` reads `name`, in a package that uses `uses`, with `more` beside it.
fn reads(name: &str, path: &str, uses: &str, more: &[(&str, &str)]) -> Comparison {
    let (json, code) = (package(uses), format!("go({name}!);"));
    let mut files = vec![
        EXAMPLE,
        ("package.json", json.as_str()),
        (path, code.as_str()),
    ];
    files.extend_from_slice(more);
    let found = compared(&files);
    assert_eq!(found.names, 1, "{name}");
    found
}

fn open(name: &str, why: &str) -> Vec<String> {
    vec![format!("not compared: {name}: {why}")]
}

#[test]
fn a_name_of_next_or_vite_is_given_only_where_they_run_the_code() {
    for (name, uses) in [
        ("process.env.NODE_ENV", "next"),
        ("process.env.NEXT_RUNTIME", "next"),
        ("process.env.NODE_ENV", "vite"),
        ("import.meta.env.MODE", "vite"),
        ("import.meta.env.BASE_URL", "astro"),
    ] {
        assert_eq!(reads(name, "src/a.ts", uses, &[]).given, 1, "{name} {uses}");
    }
    let config = ("vite.config.ts", "export default {};");
    assert_eq!(
        reads("import.meta.env.MODE", "src/a.ts", "x", &[config]).given,
        1
    );
    for (name, short, uses) in [
        ("process.env.NODE_ENV", "NODE_ENV", "express"),
        ("process.env.NEXT_RUNTIME", "NEXT_RUNTIME", "vite"),
        // Bun has `import.meta.env` too, and gives none of these.
        ("import.meta.env.BASE_URL", "BASE_URL", "hono"),
        ("process.env.BASE_URL", "BASE_URL", "vite"),
    ] {
        assert_eq!(
            lines(&reads(name, "src/a.ts", uses, &[])),
            open(short, NOTHING),
            "{name}"
        );
    }
    // Another package of the repository uses it.
    let found = compared(&[
        ("apps/web/package.json", r#"{"dependencies":{"next":"16"}}"#),
        ("apps/api/package.json", "{}"),
        ("apps/api/.env.example", "SHOP_URL=\n"),
        ("apps/api/a.ts", "go(process.env.NODE_ENV!);"),
    ]);
    assert_eq!(lines(&found), open("NODE_ENV", NOTHING));
}

#[test]
fn a_name_of_vercel_is_given_only_to_what_runs_there() {
    let host = ("vercel.json", "{}");
    let url = "process.env.VERCEL_URL";
    assert_eq!(reads(url, "src/a.ts", "next", &[host]).given, 1);
    assert_eq!(
        reads(url, "src/a.ts", "@sveltejs/adapter-vercel", &[]).given,
        1
    );
    let database = ("compose.yml", "services:\n  db:\n    image: postgres\n");
    assert_eq!(reads(url, "src/a.ts", "next", &[host, database]).given, 1);
    for more in [
        vec![],
        vec![FLY],
        vec![host, FLY],
        vec![host, ("Dockerfile", "FROM node\n")],
        vec![host, ("compose.yml", "services:\n  app:\n    build: .\n")],
        vec![(".github/workflows/a.yml", "run: node src/a.ts"), host],
    ] {
        assert_eq!(
            lines(&reads(url, "src/a.ts", "next", &more)),
            open("VERCEL_URL", NOTHING),
            "{more:?}"
        );
    }
}

#[test]
fn a_name_of_github_is_given_only_to_what_a_workflow_runs() {
    let sha = "process.env.GITHUB_SHA";
    let direct = (
        ".github/workflows/a.yml",
        "steps:\n  - run: node scripts/tag.mjs --all\n",
    );
    assert_eq!(reads(sha, "scripts/tag.mjs", "x", &[direct]).given, 1);
    // Other code can take something from the file, and then runs it somewhere else.
    let shared = compared(&[
        EXAMPLE,
        (
            "scripts/tag.mjs",
            "export const sha = need(process.env.GITHUB_SHA!);",
        ),
        direct,
    ]);
    assert_eq!(lines(&shared), open("GITHUB_SHA", NOTHING));
    let script = |name: &str, workflow: &str| {
        let json = format!(r#"{{"scripts":{{"{name}":"node scripts/tag.mjs"}}}}"#);
        compared(&[
            EXAMPLE,
            ("package.json", &json),
            ("scripts/tag.mjs", "go(process.env.GITHUB_SHA!);"),
            (".github/workflows/a.yml", workflow),
        ])
    };
    assert_eq!(script("tag", "run: npm run tag\n").given, 1);
    for (name, workflow) in [
        ("tag", "run: npm run tags\n"),
        ("tag", "run: npm test\n"),
        // It is the app itself, which a workflow only tries out.
        ("start", "run: npm start\n"),
    ] {
        assert_eq!(
            lines(&script(name, workflow)),
            open("GITHUB_SHA", NOTHING),
            "{workflow}"
        );
    }
    // The app runs somewhere else, whatever its workflow does.
    for more in [
        vec![(".github/workflows/a.yml", "run: npm test\n")],
        vec![
            (".github/workflows/a.yml", "run: node src/a.ts\n"),
            ("Dockerfile", "FROM node\nCMD node src/a.ts\n"),
        ],
        vec![(".github/workflows/a.yml", "run: node lib/src/a.ts\n")],
    ] {
        assert_eq!(
            lines(&reads(sha, "src/a.ts", "x", &more)),
            open("GITHUB_SHA", NOTHING),
            "{more:?}"
        );
    }
}

#[test]
fn a_setting_counts_as_given_only_when_every_program_of_the_folder_gets_it() {
    let code = "go(process.env.QUEUE_URL!);";
    let env = "    environment:\n      QUEUE_URL: redis://q\n";
    let two = |web: &str, worker: &str| format!("services:\n  web:\n{web}  worker:\n{worker}");
    let with = |files: &[(&str, &str)]| {
        let mut all = vec![("package.json", "{}"), ("src/a.ts", code)];
        all.extend_from_slice(files);
        let found = compared(&all);
        (found.agree, lines(&found))
    };
    let own = format!("    build: .\n{env}");
    let agree = (1, vec![]);
    let maybe = (0, open("QUEUE_URL", MAYBE));
    assert_eq!(with(&[("compose.yml", &two(&own, &own))]), agree);
    assert_eq!(
        with(&[("compose.yml", &two(&own, "    image: redis\n"))]),
        agree
    );
    for other in [
        "    build: .\n",
        "    build:\n      context: .\n      dockerfile: worker.Dockerfile\n",
        "    build: .\n    environment:\n      QUEUE_URL: ${QUEUE_URL}\n",
        // It runs the same code without a build.
        "    image: node\n    volumes:\n      - .:/app\n",
        // What these build is not read.
        "    <<: *app\n",
        "    extends: app\n",
        "    build: ${DIR}\n",
    ] {
        assert_eq!(
            with(&[("compose.yml", &two(&own, other))]),
            maybe,
            "{other}"
        );
    }
    let flow = format!("services:\n  web:\n{own}  worker: {{ build: . }}\n");
    assert_eq!(with(&[("compose.yml", &flow)]), maybe);
    // The file that builds a program gives its settings to each one that is built with it.
    let docker = ("Dockerfile", "FROM node\nENV QUEUE_URL=redis://q\n");
    let plain = two("    build: .\n", "    build: .\n");
    assert_eq!(with(&[docker, ("compose.yml", &plain)]), agree);
    assert_eq!(
        with(&[
            docker,
            (
                "fly.toml",
                "app = 'a'\n[build]\n  dockerfile = 'x.Dockerfile'\n"
            )
        ]),
        maybe
    );
    let target = two(
        "    build: .\n",
        "    build:\n      context: .\n      target: base\n",
    );
    assert_eq!(with(&[docker, ("compose.yml", &target)]), maybe);
    assert_eq!(with(&[docker, ("Dockerfile.worker", "FROM node\n")]), maybe);
    // One place where it runs has the setting, and the other one doesn't.
    let one = format!("services:\n  web:\n{own}");
    assert_eq!(with(&[("compose.yml", &one), FLY]), maybe);
}

#[test]
fn an_empty_text_is_no_value_to_go_on_with() {
    for value in ["''", "\"\"", "undefined"] {
        let code = format!(
            "import {{ z }} from 'zod'; z.object({{ MAIL_KEY: z.string().default({value}) }}).parse(process.env);"
        );
        let found = compared(&[EXAMPLE, ("src/a.ts", &code)]);
        assert_eq!(lines(&found), open("MAIL_KEY", NOTHING), "{value}");
    }
}

#[test]
fn a_switch_that_is_handed_on_is_not_needed_and_a_check_is() {
    let not_needed = compared(&[
        EXAMPLE,
        ("a.config.ts", "export default { reuse: !process.env.CI };"),
    ]);
    assert_eq!(not_needed.not_needed, 1);
    let checked = compared(&[
        EXAMPLE,
        ("a.ts", "if (!process.env.MAIL_KEY) throw new Error('x');"),
    ]);
    assert_eq!(lines(&checked), open("MAIL_KEY", NOTHING));
}

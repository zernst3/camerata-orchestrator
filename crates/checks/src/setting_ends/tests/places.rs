//! Every place that names a setting for the code: a committed file with values, the list of a README,
//! a compose file and a workflow. And what counts as a use of a name.

use super::{compared, lines};
use crate::setting_ends::form::Kind;

const CODE: (&str, &str) = (
    "app/run.py",
    "import os\nREDIS_URL = os.getenv('REDIS_URL')\n",
);

fn found(more: &[(&str, &str)]) -> Vec<String> {
    let mut files = vec![CODE];
    files.extend_from_slice(more);
    lines(&compared(&files))
}

fn other(at: &str) -> Vec<String> {
    vec![format!(
        "other name: REDIS_URL @ app/run.py:2 and REDIS_URI @ {at}"
    )]
}

#[test]
fn a_wrong_name_is_found_wherever_the_setting_is_named() {
    let compose = "services:\n  web:\n    build: .\n    environment:\n      REDIS_URI: redis://a\n";
    let list = "# App\n| Name | Use |\n|---|---|\n| `REDIS_URI` | the queue |\n| `MAIL_KEY` | mail |\n| `MAIL_FROM` | mail |\n";
    let points = "- `MAIL_KEY`: mail\n- **REDIS_URI**: the queue\n- `MAIL_FROM`\n";
    let block = "```\nexport MAIL_KEY=x\nREDIS_URI=x\nMAIL_FROM=x\n```\n";
    let workflow = "jobs:\n  a:\n    steps:\n      - run: python app/run.py\n        env:\n          REDIS_URI: ${{ secrets.REDIS_URI }}\n";
    for (path, text, line, kind) in [
        (".env.example", "REDIS_URI=\n", 1, Kind::Example),
        (".env", "MAIL=\nREDIS_URI=x\n", 2, Kind::EnvFile),
        ("docker-compose.env", "REDIS_URI=x\n", 1, Kind::EnvFile),
        ("compose.yml", compose, 5, Kind::Deployment),
        ("README.md", list, 4, Kind::Page),
        ("README.md", points, 2, Kind::Page),
        ("README.md", block, 3, Kind::Page),
        (".github/workflows/a.yml", workflow, 6, Kind::Workflow),
    ] {
        assert_eq!(
            found(&[(path, text)]),
            other(&format!("{path}:{line}")),
            "{path}"
        );
        let whole = compared(&[CODE, (path, text)]);
        assert_eq!(whole.other_names[0].kind, kind, "{path}");
        let right = text.replace("REDIS_URI", "REDIS_URL");
        let whole = compared(&[CODE, (path, &right)]);
        assert!(whole.other_names.is_empty(), "{path}: {whole:#?}");
    }
}

#[test]
fn a_page_that_names_both_says_nothing_and_a_short_one_counts() {
    let both = "- `REDIS_URI`: a\n- `REDIS_URL`: b\n- `MAIL_KEY`: c\n";
    let few_both = "- `REDIS_URI`: a\n- `REDIS_URL`: b\n";
    for text in [both, few_both] {
        assert!(found(&[("README.md", text)]).is_empty(), "{text}");
    }
    let few = "- `REDIS_URI`: a\n- `MAIL_KEY`: c\n";
    assert_eq!(found(&[("README.md", few)]), other("README.md:1"));
    // A workflow that doesn't run the code has settings of its own.
    let workflow =
        "jobs:\n  a:\n    steps:\n      - run: ship\n        env:\n          REDIS_URI: x\n";
    assert!(found(&[(".github/workflows/a.yml", workflow)]).is_empty());
}

#[test]
fn a_variable_with_the_name_uses_no_setting() {
    let example = (".env.example", "REDIS_URI=\n");
    for (path, text) in [
        ("app/a.py", "REDIS_URI = REDIS_URL\nconnect(REDIS_URI)\n"),
        (
            "app/a.ts",
            "export const REDIS_URI = load();\nconnect(REDIS_URI);\n",
        ),
        ("Dockerfile", "FROM python\nENV REDIS_URI=x\n"),
        (
            "Makefile",
            "# REDIS_URI is old\nrun:\n\tREDIS_URI=x python app/run.py\n",
        ),
        (
            "app/b.py",
            "import os\nos.environ.setdefault('REDIS_URI', 'x')\n",
        ),
    ] {
        assert_eq!(
            found(&[example, (path, text)]),
            other(".env.example:1"),
            "{path}"
        );
    }
    for (path, text) in [
        ("app/a.py", "REDIS_URI = get('REDIS_URI')\n"),
        ("app/a.ts", "const REDIS_URI = env.REDIS_URI;\n"),
        ("start.sh", "run --queue \"$REDIS_URI\"\n"),
        (
            "compose.yml",
            "services:\n  web:\n    command: run ${REDIS_URI}\n",
        ),
    ] {
        let lines = found(&[example, (path, text)]);
        assert!(
            !lines.iter().any(|l| l.starts_with("other name")),
            "{path}: {lines:?}"
        );
    }
}

#[test]
fn a_name_that_only_tests_use_is_said_and_is_no_other_spelling() {
    let test = (
        "tests/test_run.py",
        "import os\na = os.environ['REDIS_URI'], os.environ['TEST_REDIS_URI']\n",
    );
    let whole = compared(&[
        CODE,
        (".env.example", "REDIS_URI=\nTEST_REDIS_URI=\n"),
        test,
    ]);
    assert!(whole.other_names.is_empty(), "{whole:#?}");
    let unused: Vec<&str> = whole
        .set_and_not_used
        .iter()
        .map(|s| s.name.as_str())
        .collect();
    assert_eq!(unused, ["REDIS_URI"]);
}

#[test]
fn a_name_in_small_letters_in_the_example_is_the_one_of_a_class() {
    let class =
        "from pydantic_settings import BaseSettings\nclass S(BaseSettings):\n    mail_key: str\n";
    let whole = compared(&[(".env.example", "mail_key=\n"), ("a.py", class)]);
    assert_eq!((whole.agree, lines(&whole)), (1, vec![]));
}

#[test]
fn an_option_of_a_command_reads_its_setting() {
    let code = "import click\n@click.option('--url', envvar='REDIS_URI')\ndef run(url): ...\n";
    let whole = compared(&[CODE, (".env.example", "REDIS_URI=\n"), ("a.py", code)]);
    assert!(whole.other_names.is_empty(), "{whole:#?}");
}

#[test]
fn another_key_of_the_same_service_is_a_wrong_name_only_for_words_of_a_key() {
    for (read, set, is_found) in [
        ("SHOP_API_KEY", "SHOP_SECRET_KEY", true),
        ("SHOP_PUBLIC_KEY", "SHOP_SECRET_KEY", false),
        ("SHOP_BOT_TOKEN", "SHOP_APP_TOKEN", false),
    ] {
        let code = format!("import os\nk = os.getenv('{read}')\n");
        let whole = compared(&[(".env.example", &format!("{set}=\n")), ("a.py", &code)]);
        assert_eq!(
            whole.other_names.len(),
            usize::from(is_found),
            "{read} {set}"
        );
        // Without it the code goes on, so the example may well name a sister only.
        let code = format!("import os\nk = os.getenv('{read}', 'x')\n");
        let whole = compared(&[(".env.example", &format!("{set}=\n")), ("a.py", &code)]);
        assert!(whole.other_names.is_empty(), "{read} {set}");
    }
}

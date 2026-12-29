//! What a value for the right name in another file says about the wrong one in the example (#1808).

use super::{compared, lines};

const CODE: &str = "import os\nkey = os.environ['MAIL_API_KEY']\n";

/// The result for an example with `name` and one more file.
fn with(name: &str, path: &str, text: &str) -> Vec<String> {
    let example = format!("{name}=\n");
    lines(&compared(&[
        (".env.example", &example),
        ("app/a.py", CODE),
        (path, text),
    ]))
}

fn is_certain(found: &[String]) -> bool {
    matches!(found, [line] if line.starts_with("other name: MAIL_API_KEY"))
}

fn is_open(found: &[String]) -> bool {
    matches!(found, [line] if line.starts_with("not compared: MAIL_API_KEY: the code or another"))
}

const COMPOSE: &str = "services:\n  web:\n    build: .\n    environment:\n      MAIL_API_KEY: a\n";

#[test]
fn a_value_for_a_test_or_in_an_example_holds_no_pair() {
    let json = r#"{"env": {"MAIL_API_KEY": "abc"}}"#;
    let set = "import os\nos.environ['MAIL_API_KEY'] = 'abc'\n";
    for (path, text) in [
        ("tests/conftest.py", set),
        ("app/mail/tests/test_send.py", set),
        ("tests/settings.json", json),
        ("examples/client.json", json),
        ("client_config_example.json", json),
        (".mcp.json.example", json),
        ("compose.ci.yml", COMPOSE),
        ("docker-compose.test.yml", COMPOSE),
    ] {
        let found = with("MAIL_KEY", path, text);
        assert!(is_certain(&found), "{path}: {found:?}");
        assert!(with("MAIL_API_KEY", path, text).is_empty(), "{path}");
    }
    // What runs the app, and what the app does itself.
    for (path, text) in [
        ("compose.yml", COMPOSE),
        ("app/start.py", set),
        ("client.json", json),
    ] {
        let found = with("MAIL_KEY", path, text);
        assert!(is_open(&found), "{path}: {found:?}");
    }
}

#[test]
fn a_plural_is_a_mistake_whatever_gives_the_right_name_a_value() {
    let found = with("MAIL_API_KEYS", "compose.yml", COMPOSE);
    assert!(is_certain(&found), "{found:?}");
    assert!(with("MAIL_API_KEY", "compose.yml", COMPOSE).is_empty());
    // Something uses it.
    let both = "import os\nkeys = os.environ['MAIL_API_KEYS']\n";
    let found = compared(&[
        (".env.example", "MAIL_API_KEYS=\n"),
        ("app/a.py", CODE),
        ("app/b.py", both),
        ("compose.yml", COMPOSE),
    ]);
    assert!(found.other_names.is_empty(), "{found:#?}");
}

#[test]
fn another_kind_of_key_that_has_a_default_is_open() {
    let of = |name: &str, code: &str| {
        let example = format!("{name}=\n");
        lines(&compared(&[(".env.example", &example), ("app/a.py", code)]))
    };
    let code = "import os\nos.getenv('MAIL_API_KEY', 'a')\n";
    let found = of("MAIL_API_TOKEN", code);
    assert!(
        matches!(found.as_slice(), [line] if line.starts_with("not compared: MAIL_API_KEY: an example")),
        "{found:?}"
    );
    assert!(of("MAIL_API_KEY", code).is_empty());
    // Two that fit say nothing about either, and nor does a name that something reads.
    assert!(of("MAIL_API_TOKEN=\nMAIL_API_SECRET", code).is_empty());
    let both = format!("{code}os.getenv('MAIL_API_TOKEN', 'a')\n");
    assert!(of("MAIL_API_TOKEN", &both).is_empty());
}

#[test]
fn a_compose_file_for_tests_says_nothing_about_the_app() {
    let code = "import os\ndef send():\n    os.environ['MAIL_API_KEY']\n";
    let compose = "services:\n  db:\n    image: postgres\n";
    let of = |path: &str| lines(&compared(&[("app/a.py", code), (path, compose)]));
    assert_eq!(of("compose.yml").len(), 1);
    assert_eq!(of("tests/compose.yml"), Vec::<String>::new());
}

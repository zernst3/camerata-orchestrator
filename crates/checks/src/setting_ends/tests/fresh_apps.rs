//! Correct apps that got a certain row when the check met apps nobody had looked at (#1808).

use super::{compared, lines};

fn faults(files: &[(&str, &str)]) -> Vec<String> {
    let mut found = lines(&compared(files));
    found.retain(|line| line.starts_with("other") || line.starts_with("missing"));
    found
}

const NONE: [&str; 0] = [];

#[test]
fn a_class_of_settings_stops_the_program_only_where_it_is_made_on_load() {
    let class = "from pydantic_settings import BaseSettings\nclass Queue(BaseSettings):\n    queue_host: str\n";
    let of = |more: &str| {
        let code = format!("{class}{more}");
        faults(&[(".env.example", "MAIL_FROM=\n"), ("app/a.py", &code)])
    };
    assert_eq!(of("queue = Queue()\n").len(), 1);
    assert_eq!(of("class App:\n    queue = Queue()\n").len(), 1);
    for later in [
        "",
        "def get():\n    return Queue()\n",
        "queue = Queue(queue_host='a')\n",
        "make = lambda: Queue()\n",
    ] {
        assert_eq!(of(later), NONE, "{later}");
    }
}

#[test]
fn a_class_that_takes_its_settings_from_somewhere_else_misses_none() {
    let of = |body: &str| {
        let code = format!(
            "from pydantic_settings import BaseSettings, SettingsConfigDict\nclass Base(BaseSettings):\n{body}\n\
             class Queue(Base):\n    queue_host: str\nqueue = Queue()\n"
        );
        faults(&[(".env.example", "MAIL_FROM=\n"), ("app/a.py", &code)])
    };
    assert_eq!(of("    pass").len(), 1);
    for body in [
        "    @classmethod\n    def settings_customise_sources(cls, a, **more):\n        return (a, Store(a))",
        "    model_config = SettingsConfigDict(secrets_dir='/run/secrets')",
        "    model_config = {'yaml_file': 'a.yml'}",
        "    class Config:\n        secrets_dir = '/run/secrets'",
    ] {
        assert_eq!(of(body), NONE, "{body}");
    }
}

#[test]
fn a_part_that_stands_inside_the_name_of_the_example_is_no_other_name() {
    let code = "import os\nclass App:\n    def one(self, name):\n        return os.getenv(f'{self.start}_{name}')\n    def key(self):\n        return self.one('ACCESS_KEY')\n";
    let example = "SHOP_MAIL_ACCESS_KEY=\n";
    assert_eq!(
        faults(&[(".env.example", example), ("app/a.py", code)]),
        NONE
    );
    // The other way round is a fault: a word of the name is missing.
    let code = "NAMES = ['SHOP_MAIL_ACCESS_KEY']\n";
    let found = faults(&[(".env.example", "SHOP_ACCESS_KEY=\n"), ("app/a.py", code)]);
    assert_eq!(found.len(), 1, "{found:?}");
}

#[test]
fn a_setting_inside_another_one_is_read_with_it() {
    let code = "from pydantic_settings import BaseSettings, SettingsConfigDict\nclass App(BaseSettings):\n    \
                model_config = SettingsConfigDict(env_prefix='SHOP_', env_nested_delimiter='__')\n    mail: Mail = Mail()\n    queue: Queue = Queue()\napp = App()\n";
    for name in ["SHOP_MAIL__HOST", "SHOP_QUEUE__MAIN__HOST"] {
        let example = format!("{name}=\n");
        let found = compared(&[(".env.example", &example), ("app/a.py", code)]);
        assert_eq!(found.other_names.len(), 0, "{name}: {found:#?}");
        assert_eq!(found.set_and_not_used.len(), 0, "{name}");
    }
    let found = compared(&[(".env.example", "SHOP_MIAL__HOST=\n"), ("app/a.py", code)]);
    assert_eq!(found.set_and_not_used.len(), 1, "{found:#?}");
}

#[test]
fn a_word_of_a_page_with_small_letters_is_no_setting() {
    let code = "import os\nos.getenv('SHOP_TO')\n";
    let page = |name: &str| {
        format!("| Name | For |\n|---|---|\n| `SHOP_A` | a |\n| `SHOP_B` | b |\n| `{name}` | c |\n")
    };
    let of = |name: &str| faults(&[("README.md", &page(name)), ("app/a.py", code)]);
    assert_eq!(of("SHOP_TableId"), NONE);
    assert_eq!(
        of("SHOP_TOO"),
        ["other name: SHOP_TO @ app/a.py:2 and SHOP_TOO @ README.md:5"]
    );
}

#[test]
fn a_first_step_for_a_reader_is_beside_the_app() {
    let code = "import os\nif not os.getenv('SHOP_MODEL'):\n    raise ValueError('SHOP_MODEL')\n";
    for (path, count) in [
        ("shop/server.py", 1),
        ("getting_started/server.py", 0),
        ("shop_examples/server.py", 0),
        ("tutorials/a/server.py", 0),
    ] {
        let found = faults(&[(".env.example", "MAIL_FROM=\n"), (path, code)]);
        assert_eq!(found.len(), count, "{path}: {found:?}");
    }
}

#[test]
fn a_second_file_with_a_wrong_letter_is_a_fault_of_its_own() {
    let code = "import os\nos.environ['MAIL_HOST']\nos.environ.get('MAIL_PORT')\n";
    let of = |path: &str, text: &str| {
        let right = "MAIL_HOST=\nMAIL_PORT=\n";
        lines(&compared(&[
            (".env.example", right),
            ("app/a.py", code),
            (path, text),
        ]))
    };
    let compose = |name: &str| {
        format!("services:\n  web:\n    build: .\n    environment:\n      {name}: a\n")
    };
    let page = |name: &str| {
        format!("| Name | For |\n|---|---|\n| `{name}` | a |\n| `MAIL_PORT` | b |\n| `MAIL_OLD` | c |\n")
    };
    for (path, wrong, right) in [
        (
            "deploy/.env.example",
            "MAIL_HST=\n".into(),
            "MAIL_HOST=\n".into(),
        ),
        ("compose.yml", compose("MAIL_HST"), compose("MAIL_HOST")),
        ("README.md", page("MAIL_HST"), page("MAIL_HOST")),
    ] {
        let found = of(path, &wrong);
        assert_eq!(found.len(), 1, "{path}: {found:?}");
        assert!(found[0].starts_with("other name: MAIL_HOST"), "{found:?}");
        assert!(found[0].contains(path), "{found:?}");
        assert_eq!(of(path, &right), NONE, "{path}");
    }
}

#[test]
fn a_second_file_with_another_name_is_open() {
    let code =
        "import os\nos.environ['MAIL_KEY']\nos.environ['SHOP_A_URL']\nos.environ['SHOP_B_URL']\n";
    let right = "MAIL_KEY=\nSHOP_A_URL=\nSHOP_B_URL=\n";
    let of = |text: &str| {
        lines(&compared(&[
            (".env.example", right),
            ("app/a.py", code),
            ("deploy/.env.example", text),
        ]))
    };
    let found = of("MAIL_KEYS=\n");
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].starts_with("not compared: MAIL_KEY"), "{found:?}");
    // The file names both, two names fit, or none does.
    assert_eq!(of("MAIL_KEY=\nMAIL_KEYS=\n"), NONE);
    assert_eq!(of("SHOP_C_URL=\n"), NONE);
    assert_eq!(of("SMTP_HOST=\n"), NONE);
}

#[test]
fn a_setting_that_a_page_tells_to_set_is_not_missing_for_certain() {
    let code = "import os\nif not os.getenv('SHOP_MODEL'):\n    raise ValueError('SHOP_MODEL')\n";
    let of = |path: &str, text: &str| {
        let files = [
            (".env.example", "MAIL_FROM=\n"),
            ("shop/a.py", code),
            (path, text),
        ];
        let found = compared(&files);
        (found.missing.len(), found.not_compared.len())
    };
    assert_eq!(of("README.md", "Set the model.\n"), (1, 0));
    assert_eq!(of("README.md", "The error says `SHOP_MODEL`.\n"), (1, 0));
    for (path, text) in [
        (
            "README.md",
            "```bash\nSHOP_MODEL=large  # for the shop\n```\n",
        ),
        ("docs/setup.md", "- `SHOP_MODEL`: the model\n"),
        ("docs/setup.rst", "export SHOP_MODEL=large\n"),
    ] {
        assert_eq!(of(path, text), (0, 1), "{path}");
    }
}

#[test]
fn a_setting_of_settings_is_named_by_its_parts() {
    let of = |example: &str| {
        let code = "from pydantic_settings import BaseSettings\nclass App(BaseSettings):\n    \
                    db: Database\n    class Config:\n        env_nested_delimiter = '__'\napp = App()\n";
        faults(&[(".env.example", example), ("app/a.py", code)])
    };
    assert_eq!(of("DB__HOST=\nDB__PORT=\n"), NONE);
    assert_eq!(of("MAIL__HOST=\n"), ["missing: DB @ app/a.py:3, to start"]);
}

#[test]
fn a_file_that_sets_up_a_host_reads_no_setting() {
    let of = |path: &str| {
        let text =
            "param a string\nvar all = [\n  {\n    name: 'SHOP_QUEUE_HOST'\n    value: a\n  }\n]\n";
        faults(&[("deploy/dev.env", "QUEUE_HOST=a\n"), (path, text)])
    };
    assert_eq!(of("infra/app.bicep"), NONE);
    assert_eq!(of("infra/app.tf"), NONE);
    assert_eq!(of("infra/app.rs").len(), 1);
}

#[test]
fn a_name_that_another_setting_is_made_of_is_used() {
    let code = "import os\nos.environ['SHOP_QUEUE_HOST']\nos.environ['QUEUE_URL']\n";
    let of = |path: &str, url: &str| {
        let mut found = faults(&[
            (path, &format!("QUEUE_HOST=a\nQUEUE_URL={url}\n")),
            ("app/a.py", code),
        ]);
        // Without the pair the setting is missing.
        found.retain(|line| line.starts_with("other"));
        found
    };
    for path in [".env.example", "deploy/dev.env"] {
        assert_eq!(of(path, "queue://${QUEUE_HOST}:1").len(), 0, "{path}");
        assert_eq!(of(path, "queue://$QUEUE_HOST").len(), 0, "{path}");
        assert_eq!(of(path, "queue://a").len(), 1, "{path}");
    }
}

#[test]
fn what_only_a_tool_beside_the_app_reads_is_no_other_name() {
    let of = |path: &str| {
        let code = "import os\nos.environ['TRIAL_LOG_LEVEL']\n";
        faults(&[(".env.example", "LOG_LEVEL=a\n"), (path, code)])
    };
    assert_eq!(of("app/config.py").len(), 1);
    assert_eq!(of("testing/config.py"), NONE);
    assert_eq!(of("scripts/config.py"), NONE);
}

#[test]
fn a_value_in_capitals_is_no_name_in_capitals() {
    let of = |line: &str| {
        let code = format!("import os\n{line}\nos.environ.get('SHOP_CUSTOMER_SLUG')\n");
        let mut found = faults(&[(".env.example", "SHOP_SLUG=a\n"), ("app/a.py", &code)]);
        found.retain(|line| line.starts_with("other"));
        found
    };
    for value in [
        "a = os.getenv('SHOP_LEVEL', 'info').upper()",
        "a = os.environ['SHOP_LEVEL'].upper()",
        "a = os.environ.get(\"SHOP_LEVEL\", b.upper())",
        "a = os.getenv(f'STORE_{b.upper()}')",
    ] {
        assert_eq!(of(value).len(), 1, "{value}");
    }
    for name in [
        "a = os.getenv(b.upper())",
        "a = os.environ[f'{b}_{c.upper()}']",
        "a = os.getenv(b) or os.environ.get(b.upper())",
        "a = [n.upper() for n in os.environ]",
        "a = os.getenv('SHOP_LEVEL').upper() or os.getenv(b.upper())",
    ] {
        assert_eq!(of(name), NONE, "{name}");
    }
}

#[test]
fn a_wrong_letter_counts_though_another_example_has_the_name() {
    let of = |name: &str| {
        let code = "from .secrets import get_secret\na = get_secret('SHOP_API_TOKEN')\n";
        faults(&[
            (".env.example", &format!("{name}=a\n")),
            ("deploy/.env.example", "SHOP_API_TOKEN=a\n"),
            ("app/a.py", code),
        ])
    };
    assert_eq!(of("SHOP_APITOKEN").len(), 1);
    assert_eq!(of("SHOP_API_TOKEN"), NONE);
    assert_eq!(of("MAIL_API_TOKEN"), NONE);
}

#[test]
fn data_that_was_too_large_hides_no_setting() {
    use super::super::may_hold_a_setting as may;
    use crate::ends_files::{LONG_LINE, TOO_LARGE};
    for path in [
        "data/catalog.json",
        "docs/a.html",
        "data/a.jsonl",
        "bin/server",
    ] {
        assert!(!may(path, TOO_LARGE), "{path}");
        assert!(may(path, "over the limit on the number of files"), "{path}");
    }
    assert!(!may("docs/a.html", LONG_LINE));
    assert!(!may(".claude/skills/write", "links are not followed"));
    assert!(!may("docs/a.md", LONG_LINE));
    for path in [
        "app/a.py",
        "web/a.ts",
        "deploy/a.yaml",
        "Makefile",
        ".env",
        "shared",
    ] {
        assert!(may(path, LONG_LINE), "{path}");
        assert!(may(path, "links are not followed"), "{path}");
    }
    assert!(may("app/a.py", TOO_LARGE));
    assert!(may(".claude/settings.json", "links are not followed"));
}

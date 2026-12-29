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

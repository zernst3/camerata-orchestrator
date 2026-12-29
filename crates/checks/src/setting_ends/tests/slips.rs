//! One wrong letter in an example file, and what else in the repository may leave a pair open.

use super::{compared, lines};

const CODE: (&str, &str) = (
    "app/run.py",
    "import os\nHOST = os.getenv('QUEUE_HOST', 'localhost')\n",
);

fn found(example: &str, more: &[(&str, &str)]) -> Vec<String> {
    let mut files = vec![CODE, (".env.example", example)];
    files.extend_from_slice(more);
    lines(&compared(&files))
}

fn other(name: &str) -> Vec<String> {
    vec![format!(
        "other name: QUEUE_HOST @ app/run.py:2 and {name} @ .env.example:1"
    )]
}

fn open(why: &str) -> Vec<String> {
    vec![format!("not compared: QUEUE_HOST: {why}")]
}

const SET: &str = "the code or another file may set it";
const HIDDEN: &str = "a part that is not read may use or set the name";

#[test]
fn a_wrong_letter_is_a_fault_whatever_else_sets_the_right_name() {
    for more in [
        ("start.sh", "export QUEUE_HOST=queue\n"),
        ("Dockerfile", "ENV QUEUE_HOST=queue\n"),
        (
            "app/set.py",
            "import os\nos.environ['QUEUE_HOST'] = find()\n",
        ),
        ("app/a.py", "import os\nos.getenv(f'QUEUE_{kind}')\n"),
        ("requirements.txt", "queue-client\n"),
    ] {
        assert_eq!(
            found("QUEUE_HST=\n", &[more]),
            other("QUEUE_HST"),
            "{more:?}"
        );
        assert_eq!(found("QUEUE_HOST=\n", &[more]), Vec::<String>::new());
    }
    // Something reads it after all.
    let reader = ("app/b.py", "import os\nos.getenv('QUEUE_HST')\n");
    assert!(!found("QUEUE_HST=\n", &[reader])
        .iter()
        .any(|l| l.starts_with("other")));
}

#[test]
fn a_name_that_is_only_handed_on_or_listed_has_no_value_there() {
    let compose = |value: &str| {
        format!("services:\n  web:\n    build: .\n    environment:\n      QUEUE_HOST: {value}\n")
    };
    for value in ["${QUEUE_HOST}", "\"${QUEUE_HOST:-queue}\"", "$QUEUE_HOST"] {
        let file = compose(value);
        let more = [("compose.yml", file.as_str())];
        assert_eq!(
            found("QUEUE_MAIN_HOST=\n", &more),
            other("QUEUE_MAIN_HOST"),
            "{value}"
        );
    }
    for value in ["queue", "${QUEUE_HOST_OF_ALL}", "${MAIN_HOST}"] {
        let file = compose(value);
        let more = [("compose.yml", file.as_str())];
        assert_eq!(found("QUEUE_MAIN_HOST=\n", &more), open(SET), "{value}");
    }
    for (path, text) in [
        (
            "server.json",
            "{\"env\": [{\n\"name\": \"QUEUE_HOST\",\n\"description\": \"the queue\"}]}",
        ),
        (
            "server.json",
            "{\"env\": {\n\"QUEUE_HOST\": {\"description\": \"the queue\"}}}",
        ),
        (
            "tool.json",
            "{\"env\": {\n\"QUEUE_HOST\": \"<your host>\"}}",
        ),
        (
            "tool.json",
            "{\"env\": {\n\"QUEUE_HOST\": \"${config:queue.host}\"}}",
        ),
        ("check.sh", "for v in QUEUE_HOST; do test_it; done\n"),
    ] {
        assert_eq!(
            found("QUEUE_MAIN_HOST=\n", &[(path, text)]),
            other("QUEUE_MAIN_HOST"),
            "{text}"
        );
    }
    for (path, text) in [
        (
            "deploy.yaml",
            "env:\n  - name: QUEUE_HOST\n    value: queue\n",
        ),
        (
            "deploy.yaml",
            "env:\n  - name: QUEUE_HOST\n    valueFrom:\n      a: b\n",
        ),
        ("tool.json", "{\"env\": {\n\"QUEUE_HOST\": \"queue\"}}"),
        (".env", "QUEUE_HOST=\n"),
        ("Dockerfile", "ENV QUEUE_HOST queue\n"),
    ] {
        assert_eq!(
            found("QUEUE_MAIN_HOST=\n", &[(path, text)]),
            open(SET),
            "{text}"
        );
    }
}

#[test]
fn a_name_is_put_together_only_of_parts_that_stand_somewhere() {
    let made = (
        "app/a.py",
        "import os\ndef a(name):\n    return os.getenv('QUEUE_' + name)\n",
    );
    assert_eq!(found("QUEUE_HOSTS=\n", &[made]), other("QUEUE_HOSTS"));
    for text in ["a('HOSTS')\n", "a('hosts')\n"] {
        assert_eq!(
            found("QUEUE_HOSTS=\n", &[made, ("app/b.py", text)]),
            open(HIDDEN),
            "{text}"
        );
    }
    // One more word may be what a person types in: the queue of a shop.
    assert_eq!(found("QUEUE_NORTH_HOST=\n", &[made]), open(HIDDEN));
    // The start is taken away here, and nothing put behind it.
    let cut = (
        "app/a.py",
        "def a(name):\n    return name.replace('QUEUE_', '')\n",
    );
    assert_eq!(
        found("QUEUE_NORTH_HOST=\n", &[cut]),
        other("QUEUE_NORTH_HOST")
    );
}

#[test]
fn code_that_no_reader_knows_is_searched_for_the_name_it_writes() {
    let one = |example: &str, path: &str, code: &str| {
        lines(&compared(&[(".env.example", example), (path, code)]))
    };
    for (path, code) in [
        ("app/names.py", "NAMES = {\n    'host': 'QUEUE_HOST',\n}\n"),
        (
            "src/filter.ts",
            "export function f(\n  env: Env) { return env.QUEUE_HOST; }",
        ),
        ("main.rb", "# a queue\nhost = ENV.fetch('QUEUE_HOST')\n"),
    ] {
        for name in ["QUEUE_HST", "QUEUE_HOSTS"] {
            let expected = format!("other name: QUEUE_HOST @ {path}:2 and {name} @ .env.example:1");
            assert_eq!(one(&format!("{name}=\n"), path, code), [expected], "{path}");
        }
        assert_eq!(
            one("QUEUE_HOST=\n", path, code),
            Vec::<String>::new(),
            "{path}"
        );
        assert_eq!(
            one("QUEUE_PORT=\n", path, code),
            Vec::<String>::new(),
            "{path}"
        );
        // Both names are there, so nothing was mixed up.
        let both = "QUEUE_HOSTS=\n# QUEUE_HOST=\n";
        assert_eq!(one(both, path, code), Vec::<String>::new(), "{path}");
    }
    for (path, code) in [
        ("app/a.py", "# QUEUE_HOST is the old name\n"),
        ("examples/a.py", "\nNAMES = ['QUEUE_HOST']\n"),
        ("tests/a.py", "\nNAMES = ['QUEUE_HOST']\n"),
        ("README.md", "\n`QUEUE_HOST` is the old name.\n"),
        // A variable of the code, and the start of names that it puts together.
        ("app/a.py", "\nQUEUE_HOST = 3\n"),
        ("app/a.py", "\nSTART = 'QUEUE_HOSTS_'\n"),
    ] {
        assert_eq!(
            one("QUEUE_HOSTS=\n", path, code),
            Vec::<String>::new(),
            "{path}: {code}"
        );
    }
}

#[test]
fn a_name_of_an_unknown_package_holds_no_wrong_letter() {
    let of = |name: &str, package: &str| {
        let list = format!("{package}\n");
        let found = compared(&[CODE, (".env.example", name), ("requirements.txt", &list)]);
        found
            .other_names
            .iter()
            .map(|o| o.is_held())
            .collect::<Vec<_>>()
    };
    assert_eq!(of("QUEUE_HST=\n", "queue-client"), [false]);
    assert_eq!(of("QUEUE_HOSTS=\n", "queue-client"), [true]);
    assert_eq!(of("QUEUE_HOSTS=\n", "flask"), [false]);
}

#[test]
fn a_setting_of_ssh_that_the_system_does_not_set_is_compared() {
    let code = "import os\nos.getenv('SSH_HOST')\nos.getenv('SSH_AUTH_SOCK')\n";
    let found = compared(&[(".env.example", "SSH_HST=\n"), ("app/a.py", code)]);
    assert_eq!(
        lines(&found),
        ["other name: SSH_HOST @ app/a.py:2 and SSH_HST @ .env.example:1"]
    );
}

#[test]
fn a_name_made_of_a_start_and_a_written_part_is_used() {
    let code = "import os\ndef a(name):\n    return os.getenv('ACME_' + name)\nP = a('PORT')\n";
    let found = compared(&[
        (".env.example", "ACME_PORT=\nACME_PRT=\n"),
        ("app/a.py", code),
    ]);
    let unused: Vec<&str> = found
        .set_and_not_used
        .iter()
        .map(|s| s.name.as_str())
        .collect();
    assert_eq!(unused, ["ACME_PRT"]);
}

#[test]
fn a_first_word_that_the_app_uses_for_its_own_settings_holds_no_pair() {
    let read = |names: &[&str]| {
        let reads = names.iter().map(|n| format!("os.environ['{n}']\n"));
        let code = format!("import os\n{}", reads.collect::<String>());
        let found = compared(&[
            ("requirements.txt", "queue-client\n"),
            (".env.example", "QUEUE_HOSTS=\n"),
            ("app/run.py", &code),
        ]);
        let held = found.other_names.iter().map(|o| o.is_held());
        held.collect::<Vec<_>>()
    };
    assert_eq!(read(&["QUEUE_HOST"]), [true]);
    assert_eq!(read(&["QUEUE_HOST", "QUEUE_USER", "OTHER_NAME"]), [true]);
    assert_eq!(read(&["QUEUE_HOST", "QUEUE_USER", "QUEUE_SIZE"]), [false]);
    // One more word: the package may know a setting that the app doesn't.
    assert_eq!(
        read(&["QUEUE_MAIN_HOSTS", "QUEUE_USER", "QUEUE_SIZE"]),
        [true]
    );
}

#[test]
fn a_package_whose_settings_are_known_by_name_holds_no_other_one() {
    let held = |name: &str, read: &str| {
        let found = compared(&[
            ("requirements.txt", "openai\nanthropic\n"),
            (".env.example", &format!("{name}=\n")),
            ("app/run.py", &format!("import os\nos.environ['{read}']\n")),
        ]);
        found
            .other_names
            .iter()
            .map(|o| o.is_held())
            .collect::<Vec<_>>()
    };
    for (name, read) in [
        ("OPENAI_API_KEYS", "OPENAI_API_KEY"),
        ("ANTHROPIC_API_TOKEN", "ANTHROPIC_API_KEY"),
        ("AZURE_OPENAI_ENDPOINTS", "AZURE_OPENAI_ENDPOINT"),
    ] {
        assert_eq!(held(name, read), [false], "{name}");
        // The package reads the right one by itself.
        assert_eq!(held(read, name), [true], "{read}");
    }
}

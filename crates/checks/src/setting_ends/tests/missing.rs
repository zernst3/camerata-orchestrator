//! A setting that the code can't do without and that the example file leaves out: a certain fault
//! only when the program stops at once, or when the example names nearly everything else.

use super::{compared, lines, view};
use crate::setting_ends::form::{Need, Why};
use crate::setting_ends::read;

const EXAMPLE: &str = "SHOP_URL=\nSHOP_KEY=\n";
const STOPS: &str = "a part of the code stops without it, and the example file doesn't name it";
const NOTHING: &str = "nothing in the files sets it, and a host may";

fn with(path: &str, code: &str) -> Vec<String> {
    lines(&compared(&[(".env.example", EXAMPLE), (path, code)]))
}

#[test]
fn a_setting_the_program_does_not_start_without_is_missing() {
    let one = |path: &str| vec![format!("missing: MAIL_KEY @ {path}:2, to start")];
    for (path, code) in [
        ("app/settings.py", "import os\nKEY = os.environ['MAIL_KEY']"),
        ("app/settings.py", "import os\nif not os.getenv('MAIL_KEY'):\n    raise ValueError"),
        ("app/settings.py", "import os\nkey = os.getenv('MAIL_KEY')\nassert key"),
        ("app/settings.py", "import environ; env = environ.Env()\nKEY = env('MAIL_KEY')"),
        ("app/settings.py", "from decouple import config\nKEY = config('MAIL_KEY')"),
        ("src/env.ts", "\nif (!process.env.MAIL_KEY) throw new Error('no key');"),
        ("src/env.ts", "\nconst key = process.env.MAIL_KEY;\nif (!key) { process.exit(1); }"),
        (
            "src/env.ts",
            "import { z } from 'zod'; export const env =\nz.object({ MAIL_KEY: z.string() }).parse(process.env);",
        ),
    ] {
        assert_eq!(with(path, code), one(path), "{code}");
    }
    let words = compared(&[
        (".env.example", EXAMPLE),
        ("a.py", "import os\nKEY = os.environ['MAIL_KEY']"),
    ]);
    let line = &words.lines()[1];
    assert!(
        line.starts_with("The code needs `MAIL_KEY` in a.py:2: the program stops"),
        "{line}"
    );
}

#[test]
fn a_part_that_may_never_run_leaves_it_open() {
    for (path, code) in [
        (
            "app/pay.py",
            "import os\ndef pay():\n    return os.environ['MAIL_KEY']",
        ),
        (
            "app/pay.py",
            "import os\nif FAST:\n    KEY = os.environ['MAIL_KEY']",
        ),
        (
            "app/pay.py",
            "import os\ntry:\n    KEY = os.environ['MAIL_KEY']\nexcept ImportError:\n    pass",
        ),
        (
            "src/pay.ts",
            "const pay = () => { if (!process.env.MAIL_KEY) throw new Error('x'); };",
        ),
    ] {
        assert_eq!(
            with(path, code),
            [format!("not compared: MAIL_KEY: {STOPS}")],
            "{code}"
        );
    }
    // A tool beside the app has settings of its own, and so has a package without an example.
    let tool = "import os\nKEY = os.environ['MAIL_KEY']";
    assert_eq!(
        with("scripts/pay.py", tool),
        [format!("left out: MAIL_KEY: {NOTHING}")]
    );
    let alone = compared(&[("compose.yml", "services: {}"), ("app/pay.py", tool)]);
    assert_eq!(lines(&alone), [format!("not compared: MAIL_KEY: {STOPS}")]);
}

#[test]
fn an_example_that_names_nearly_everything_should_name_it_too() {
    let names: Vec<String> = (0..9).map(|n| format!("SHOP_{n}_KEY")).collect();
    let example: String = names.iter().map(|n| format!("{n}=\n")).collect();
    let reads: String = names
        .iter()
        .map(|n| format!("k = os.getenv('{n}')\n"))
        .collect();
    let code = format!("import os\n{reads}def pay():\n    return os.environ['MAIL_KEY']");
    let found = |example: &str| lines(&compared(&[(".env.example", example), ("a.py", &code)]));
    assert_eq!(found(&example), ["missing: MAIL_KEY @ a.py:12, somewhere"]);
    let half: String = names[..5].iter().map(|n| format!("{n}=\n")).collect();
    assert!(found(&half).contains(&format!("not compared: MAIL_KEY: {STOPS}")));
    // Code that sets settings nobody sees the names of may set this one.
    let more = ("b.py", "import os\nos.environ.update(load())");
    let set = compared(&[(".env.example", &example), ("a.py", &code), more]);
    assert_eq!(set.not_compared[0].why, Why::WritesNotShown);
}

#[test]
fn what_the_system_sets_is_given() {
    let files = [(
        "a.py",
        "import os\nk = os.environ['HOME'] + os.environ['XDG_DATA_HOME']",
    )];
    let files = super::owned(&files);
    let ends = read(&view(&files));
    assert!(
        ends.reads.iter().all(|r| r.need == Need::Given),
        "{ends:#?}"
    );
}

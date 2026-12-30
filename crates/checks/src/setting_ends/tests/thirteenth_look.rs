//! Wrong names that got no line at all: in what a file starts, and in code that has a value of its own.

use super::compared;
use crate::ends_shared::spot;

const APP: (&str, &str) = (
    "app/a.py",
    "import os\na = os.environ['SHOP_URL']\nb = os.environ['SHOP_KEY']\n",
);
const EXAMPLE: (&str, &str) = (".env.example", "SHOP_URL=\nSHOP_KEY=\n");

/// The places of the notes whose words have `part`.
fn noted(files: &[(&str, &str)], part: &str) -> Vec<String> {
    let found = compared(&[&[APP, EXAMPLE], files].concat());
    let notes = found.notes().into_iter().filter(|n| n.cause.contains(part));
    let mut places: Vec<String> = notes.flat_map(|n| n.places).map(|at| spot(&at)).collect();
    places.sort();
    places
}

const ODD: &str = "no other line of the repo has this name";
const ONCE: &str = "only this file has the name";
const OWN: &str = "a value of its own";

fn database(name: &str) -> String {
    format!("services:\n  db:\n    image: postgres:16\n    environment:\n      {name}: a\n")
}

#[test]
fn a_wrong_letter_in_a_setting_of_a_database_has_a_line() {
    let odd = |name: &str| noted(&[("docker-compose.yml", &database(name))], ODD);
    assert_eq!(odd("POSGRES_USER"), ["docker-compose.yml:5"]);
    assert_eq!(odd("USER_POSTGRES"), ["docker-compose.yml:5"]);
    assert!(odd("POSTGRES_USER").is_empty());
    // A name of its own is near nothing.
    assert!(odd("SHARED_BUFFERS").is_empty());
}

#[test]
fn a_missing_word_has_a_line_only_for_a_program_everybody_knows() {
    let with = |image: &str| {
        let file = format!(
            "services:\n  db:\n    image: {image}\n    environment:\n      MONGO_ROOT_PASSWORD: a\n"
        );
        noted(&[("compose.yml", &file)], ODD)
    };
    assert_eq!(with("mongo:7"), ["compose.yml:5"]);
    assert!(with("acme/store:7").is_empty());
}

#[test]
fn a_name_for_another_program_is_held_against_the_other_files() {
    let relay = |name: &str| {
        format!("services:\n  relay:\n    image: acme/relay\n    environment:\n      {name}: a\n")
    };
    let (wrong, right) = (relay("RELAY_LEVL"), relay("RELAY_LEVEL"));
    let two = |more: &str| {
        let files = [
            ("a/compose.yml", wrong.as_str()),
            ("b/compose.yml", right.as_str()),
            ("notes.txt", more),
        ];
        noted(&files, ODD)
    };
    // Each stands once, and nobody can say which one is wrong.
    assert_eq!(two(""), ["a/compose.yml:5", "b/compose.yml:5"]);
    assert_eq!(two("set RELAY_LEVEL\n"), ["a/compose.yml:5"]);
    // A second line has it, so somebody means it.
    assert!(two("set RELAY_LEVL\nset RELAY_LEVEL\n").is_empty());
    assert!(noted(&[("a/compose.yml", &wrong)], ODD).is_empty());
}

#[test]
fn two_names_that_one_program_gets_are_two() {
    let file = "services:\n  relay:\n    image: acme/relay\n    environment:\n      RELAY_LEVL: a\n      RELAY_LEVEL: a\n";
    assert!(noted(&[("compose.yml", file)], ODD).is_empty());
}

/// Code in a second file that asks for `name`, beside `SHOP_MAIL_PORT` in a third one.
fn asked(name: &str, more: &str, part: &str) -> Vec<String> {
    let code = format!("import os\nc = os.getenv('{name}', '1')\n{more}");
    let other = "import os\nd = os.getenv('SHOP_MAIL_PORT', '1')\n";
    let files = [
        ("app/b.py", code.as_str()),
        ("app/c.py", other),
        ("app/d.py", other),
    ];
    noted(&files, part)
}

#[test]
fn a_name_of_one_file_beside_nearly_the_same_in_others_has_a_line() {
    let once = |name: &str| asked(name, "", ONCE);
    assert_eq!(once("SHOP_MAIL_MAIN_PORT"), ["app/b.py:2"]);
    assert_eq!(once("SHOP_PORT_MAIL"), ["app/b.py:2"]);
    assert_eq!(once("SHOP_MAL_PORT"), ["app/b.py:2"]);
    assert!(once("SHOP_MAIL_PORT").is_empty());
    // A sister is another setting.
    assert!(once("SHOP_MAIL_HOST").is_empty());
    // The file has both, so it means two.
    let both = "e = os.getenv('SHOP_MAIL_PORT')\n";
    assert!(asked("SHOP_MAIL_MAIN_PORT", both, ONCE).is_empty());
}

#[test]
fn a_name_that_a_second_file_has_is_meant() {
    let files = [
        (
            "app/b.py",
            "import os\nc = os.getenv('SHOP_MAIL_MAIN_PORT', '1')\n",
        ),
        (
            "app/c.py",
            "import os\nd = os.getenv('SHOP_MAIL_PORT', '1')\n",
        ),
        ("app/d.py", "PORT = 'SHOP_MAIL_PORT'\n"),
        (
            "docs/ports.md",
            "The port `SHOP_MAIL_MAIN_PORT` is for the main one.\n",
        ),
    ];
    assert_eq!(noted(&files, ONCE), [""; 0]);
}

#[test]
fn a_setting_with_a_value_of_its_own_that_no_file_names_is_said() {
    assert_eq!(
        asked("SHOP_MAIL_HOST", "", OWN),
        ["app/b.py:2", "app/c.py:2"]
    );
    let named = [("app/b.py", "import os\nc = os.getenv('SHOP_KEY', '1')\n")];
    assert!(noted(&named, OWN).is_empty());
    // A script that somebody starts by hand is no part of the app.
    let script = [(
        "scripts/b.py",
        "import os\nc = os.getenv('SHOP_MAIL_HOST', '1')\n",
    )];
    assert!(noted(&script, OWN).is_empty());
}

#[test]
fn a_package_without_a_file_of_settings_has_no_such_line() {
    let code = "import os\nc = os.getenv('SHOP_MAIL_HOST', '1')\n";
    let found = compared(&[("app/b.py", code)]);
    assert!(found.notes().is_empty());
}

/// The certain pairs of code that asks for `name` in one file, when a second one and the example
/// have `SHOP_MAIL_KEY`.
fn certain(name: &str, more: &[(&str, &str)]) -> Vec<String> {
    let code = format!("import os\nc = os.getenv('{name}', '1')\n");
    let other = "import os\nd = os.getenv('SHOP_MAIL_KEY', '1')\n";
    let files = [
        APP,
        (".env.example", "SHOP_URL=\nSHOP_KEY=\nSHOP_MAIL_KEY=\n"),
        ("app/b.py", code.as_str()),
        ("app/c.py", other),
    ];
    let found = compared(&[&files, more].concat());
    let sure = found.other_names.iter().filter(|o| !o.is_held());
    sure.map(|o| format!("{} for {}", o.read.as_str(), o.set.as_str()))
        .collect()
}

#[test]
fn the_same_words_in_another_form_that_only_one_file_has() {
    for wrong in ["SHOP_KEY_MAIL", "SHOP_MAILKEY", "SHOPMAIL_KEY"] {
        let said = [format!("{wrong} for SHOP_MAIL_KEY")];
        assert_eq!(certain(wrong, &[]), said);
        // A sentence with the right name is on its side.
        let page = ("app/README.txt", "Set SHOP_MAIL_KEY first.\n");
        assert_eq!(certain(wrong, &[page]), said);
        // A second file has it, so it may be meant.
        let page = format!("Set {wrong} too.\n");
        assert!(
            certain(wrong, &[("notes.txt", &page)]).is_empty(),
            "{wrong}"
        );
    }
    assert!(certain("SHOP_MAIL_KEY", &[]).is_empty());
    assert!(certain("SHOP_MAIL_HOST", &[]).is_empty());
    // One more word may be another setting.
    assert!(certain("SHOP_MAIL_MAIN_KEY", &[]).is_empty());
}

#[test]
fn an_old_name_asked_for_beside_the_new_one_is_meant() {
    let code = "import os\nc = os.getenv('SHOP_MAIL_KEY') or os.getenv('SHOP_KEY_MAIL')\n";
    let other = "import os\nd = os.getenv('SHOP_MAIL_KEY', '1')\n";
    let example = (".env.example", "SHOP_URL=\nSHOP_KEY=\nSHOP_MAIL_KEY=\n");
    let found = compared(&[APP, example, ("app/b.py", code), ("app/c.py", other)]);
    assert!(found.other_names.iter().all(|o| o.is_held()), "{found:#?}");
}

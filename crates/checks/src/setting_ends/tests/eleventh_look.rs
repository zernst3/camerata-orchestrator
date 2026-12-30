//! Names with a mistake in them that had no word at all: in what services share, in a line that
//! hands a name on to itself, and in a part of a longer setting.

use super::compared;

const CODE: (&str, &str) = (
    "app/a.py",
    "import os\na = os.environ['SHOP_URL'], os.environ['SHOP_KEY']\nb = os.environ['MAIL_API_KEY']\n",
);
const EXAMPLE: (&str, &str) = (".env.example", "SHOP_URL=a\nSHOP_KEY=a\nMAIL_API_KEY=a\n");
const IMAGE: (&str, &str) = (
    "Dockerfile",
    "FROM python:3.12\nCOPY . /srv\nCMD python app/a.py\n",
);

/// How many certain pairs, and which lines name `place`.
fn of(files: &[(&str, &str)], place: &str) -> (usize, usize) {
    let found = compared(&[&[CODE, EXAMPLE], files].concat());
    let certain = found.other_names.iter().filter(|o| !o.is_held()).count();
    let open = found.not_compared.iter().map(|n| n.similar.as_ref());
    let open = open
        .flatten()
        .filter(|s| format!("{}:{}", s.place.file, s.place.line) == place);
    let notes = found.notes().into_iter().map(|n| n.line());
    (
        certain,
        open.count() + notes.filter(|n| n.contains(place)).count(),
    )
}

/// A compose file whose services take over what stands under `x-shop`.
fn shared(shared: &str, name: &str) -> String {
    format!("x-shop: &shop\n{shared}  restart: always\n\nservices:\n  web:\n    <<: *shop\n    ports: [\"80:80\"]\n  jobs:\n    <<: *shop\n    environment:\n      {name}: a\n")
}

#[test]
fn a_service_that_takes_over_what_it_is_built_from() {
    for built in [
        "  build: .\n",
        "  build:\n    context: .\n",
        "  image: acme/shop:1\n  build:\n    context: .\n    dockerfile: Dockerfile\n",
        "  image: acme/shop:1\n",
    ] {
        let wrong = shared(built, "MAIL_KEY");
        assert_eq!(
            of(&[IMAGE, ("compose.yml", &wrong)], "compose.yml:12").0,
            1,
            "{built}"
        );
        let right = shared(built, "MAIL_API_KEY");
        assert_eq!(
            of(&[IMAGE, ("compose.yml", &right)], "compose.yml").0,
            0,
            "{built}"
        );
    }
    // A program of somebody else, which may well have a `MAIL_KEY`.
    for built in ["  image: acme/relay:1\n", "  build: ./relay\n"] {
        let other = shared(built, "MAIL_KEY");
        assert_eq!(
            of(&[IMAGE, ("compose.yml", &other)], "compose.yml").0,
            0,
            "{built}"
        );
    }
}

#[test]
fn a_service_that_takes_over_and_has_its_own() {
    // Its own image counts, wherever the line stands that takes the rest over.
    for own in [
        "    <<: *shop\n    image: acme/relay:1\n",
        "    image: acme/relay:1\n    <<: *shop\n",
    ] {
        let compose = format!("x-shop: &shop\n  image: acme/shop:1\n\nservices:\n  relay:\n{own}    environment:\n      MAIL_KEY: a\n");
        assert_eq!(
            of(&[IMAGE, ("compose.yml", &compose)], "compose.yml").0,
            0,
            "{own}"
        );
    }
    // What another service has, and a list of parts.
    let service = "services:\n  web: &web\n    build: .\n  jobs:\n    <<: *web\n    environment:\n      MAIL_KEY: a\n";
    assert_eq!(of(&[IMAGE, ("compose.yml", service)], "compose.yml").0, 1);
    let list = "x-log: &log\n  init: true\nx-shop: &shop\n  build: .\nservices:\n  jobs:\n    <<: [*log, *shop]\n    environment:\n      MAIL_KEY: a\n";
    assert_eq!(of(&[IMAGE, ("compose.yml", list)], "compose.yml").0, 1);
    let build = "x-build: &build\n  context: .\nservices:\n  jobs:\n    build: *build\n    environment:\n      MAIL_KEY: a\n";
    assert_eq!(of(&[IMAGE, ("compose.yml", build)], "compose.yml").0, 1);
}

#[test]
fn a_list_of_settings_that_services_share() {
    let of_list = |name: &str| {
        let compose = format!("x-shop: &shop\n  build: .\n  environment:\n    - SHOP_URL=a\n    - {name}=a\n\nservices:\n  web:\n    <<: *shop\n");
        of(&[IMAGE, ("compose.yml", &compose)], "compose.yml:5")
    };
    assert_eq!(of_list("MAIL_KEY").0, 1);
    assert_eq!(of_list("MAIL_API_KEY"), (0, 0));
}

#[test]
fn an_image_that_hands_a_name_on_to_itself() {
    let of_line = |line: &str| {
        let docker = format!("FROM python:3.12\nCOPY . /srv\n{line}\nCMD python app/a.py\n");
        of(&[("Dockerfile", &docker)], "Dockerfile:4").0
    };
    assert_eq!(
        of_line("ARG MAIL_AP_KEY\nENV MAIL_AP_KEY=${MAIL_AP_KEY}"),
        1
    );
    assert_eq!(
        of_line("ARG MAIL_AP_KEY\nENV SHOP_URL=a MAIL_AP_KEY=$MAIL_AP_KEY"),
        1
    );
    assert_eq!(
        of_line("ARG MAIL_API_KEY\nENV MAIL_API_KEY=${MAIL_API_KEY}"),
        0
    );
    // The build uses it for something of its own.
    let used =
        "ARG MAIL_KEY\nENV MAIL_KEY=${MAIL_KEY}\nRUN curl -d \"$MAIL_KEY\" https://a.example";
    assert_eq!(of_line(used), 0);
}

#[test]
fn a_longer_name_that_gets_the_value_of_a_shorter_one() {
    let code = "import os\na = os.environ['SHOP_SECRET_KEY'], os.environ['SHOP_URL']\n";
    let compose = "services:\n  web:\n    build: .\n    environment:\n      SHOP_URL: a\n      SHOP_SECRET_KEY: ${SECRET_KEY:-a}\n";
    let files = [
        ("app/a.py", code),
        IMAGE,
        ("compose.yml", compose),
        (".env.example", "SECRET_KEY=a\n"),
    ];
    let found = compared(&files);
    assert_eq!(found.set_and_not_used, []);
}

#[test]
fn a_part_of_a_longer_setting_with_a_wrong_letter() {
    let code =
        "import os\na = os.environ['DB'], os.environ['SHOP_KEY']\nb = os.environ['DB__PASSWORD']\n";
    let certain = |name: &str| {
        let compose = format!("services:\n  web:\n    build: .\n    environment:\n      SHOP_KEY: a\n      {name}: a\n");
        let files = [("app/a.py", code), IMAGE, ("compose.yml", compose.as_str())];
        compared(&files).other_names.len()
    };
    assert_eq!(certain("DB__PASSORD"), 1);
    assert_eq!(certain("DB__PASSWORD"), 0);
    // Another part of `DB`.
    assert_eq!(certain("DB__SCHEMA"), 0);
}

#[test]
fn a_program_that_nobody_knows_gets_a_name_like_one_of_the_app() {
    let of_name = |names: &str| {
        let compose = format!(
            "services:\n  relay:\n    image: acme/relay:1\n    environment:\n      {names}: a\n"
        );
        of(&[("compose.yml", &compose)], "compose.yml:5")
    };
    // One word more, one word less, a plural and another order.
    for name in [
        "MAIL_KEY",
        "MAIL_API_KEYS",
        "MAIL_MAIN_API_KEY",
        "API_MAIL_KEY",
    ] {
        assert_eq!(of_name(name), (0, 1), "{name}");
    }
    for name in ["MAIL_API_KEY", "MAIL_FOLDER", "RELAY_KEY"] {
        assert_eq!(of_name(name), (0, 0), "{name}");
    }
    // It gets both, so they are two.
    assert_eq!(of_name("MAIL_API_KEY: a\n      MAIL_KEY"), (0, 0));
    // A database has its own names.
    let store = "services:\n  db:\n    image: postgres:16\n    environment:\n      MAIL_KEY: a\n";
    assert_eq!(of(&[("compose.yml", store)], "compose.yml:5"), (0, 0));
}

/// The certain pairs and the open ones when a second file of the app has `line`.
fn beside_the_app(path: &str, line: &str) -> (Vec<String>, usize) {
    let text = format!("import os\n{line}\n");
    let found = compared(&[CODE, EXAMPLE, (path, &text)]);
    let certain = found.other_names.iter().filter(|o| !o.is_held());
    let certain = certain.map(|o| format!("{} {}", o.set.as_str(), o.words()));
    let open = found.not_compared.iter().filter(|n| n.similar.is_some());
    (certain.collect(), open.count())
}

#[test]
fn code_that_sets_a_name_with_a_wrong_letter() {
    let said =
        "MIAL_API_KEY other code sets another spelling of it, and no file we read uses that one";
    let wrong = "os.environ['MIAL_API_KEY'] = 'a'";
    assert_eq!(
        beside_the_app("app/b.py", wrong),
        (vec![said.to_string()], 0)
    );
    // `ap` may be a word, and the letters `mial` stand in the code.
    let short = "os.environ['MAIL_AP_KEY'] = 'a'";
    assert_eq!(beside_the_app("app/b.py", short), (vec![], 1));
    let word = format!("{wrong}\nmial = 1");
    assert_eq!(beside_the_app("app/b.py", &word), (vec![], 1));
    // The code gives another program the same value under its own name.
    let both = "os.environ['MIAL_API_KEY'] = os.environ['MAIL_API_KEY']";
    assert_eq!(beside_the_app("app/b.py", both), (vec![], 1));
    // Words in another order may be a setting of the program that the code starts.
    let turned = "os.environ['MAIL_KEY_API'] = 'a'";
    assert_eq!(beside_the_app("app/b.py", turned), (vec![], 1));
    for line in [
        "os.environ['MAIL_API_KEY'] = 'a'",
        // Somebody reads it.
        "os.environ['MIAL_API_KEY'] = 'a'\nrun('echo $MIAL_API_KEY')",
        // Another setting, and a plural.
        "os.environ['MAIL_KEY'] = 'a'",
        "os.environ['MAIL_API_KEYS'] = 'a'",
    ] {
        assert_eq!(beside_the_app("app/b.py", line), (vec![], 0), "{line}");
    }
    // A test and a script by hand try out what they like.
    for path in ["tests/test_b.py", "examples/b.py"] {
        assert_eq!(beside_the_app(path, wrong), (vec![], 0), "{path}");
    }
}

#[test]
fn one_place_with_a_wrong_letter_while_another_has_the_name() {
    // The code asks for both, so a person decides.
    let text = "import os\na = values.get('MIAL_API_KEY') or 'a'\n";
    let found = compared(&[CODE, EXAMPLE, ("app/b.py", text)]);
    let held = found.other_names.iter().filter(|o| o.is_held());
    let held: Vec<&str> = held.map(|o| o.read.as_str()).collect();
    assert_eq!(held, ["MIAL_API_KEY"]);
    for line in [
        "a = values.get('MAIL_API_KEY')",
        "a = values.get('MAIL_API_KEYS')",
        "a = values.get('MAIL_KEY')",
        "# a = values.get('MIAL_API_KEY')",
    ] {
        assert_eq!(beside_the_app("app/b.py", line), (vec![], 0), "{line}");
    }
}

/// The certain pairs and the open ones of a compose file that gives the app `name`, when the code
/// reads `SHOP_VENV` and another file has `text`.
fn short_word(name: &str, text: &str) -> (usize, usize) {
    let code = "import os\na = os.environ['SHOP_URL'], os.environ['SHOP_KEY']\nb = os.getenv('SHOP_VENV', 'a')\n";
    let compose = format!("services:\n  web:\n    build: .\n    environment:\n      SHOP_URL: a\n      SHOP_KEY: a\n      {name}: a\n");
    let files = [
        ("app/a.py", code),
        IMAGE,
        ("compose.yml", compose.as_str()),
        ("install.sh", text),
    ];
    let found = compared(&files);
    let certain = found.other_names.iter().filter(|o| !o.is_held()).count();
    let open = found.not_compared.iter().filter(|n| n.similar.is_some());
    (certain, open.count())
}

#[test]
fn two_short_words_that_the_repo_has_are_no_slip() {
    // Both are words that settings use everywhere.
    assert_eq!(short_word("SHOP_ENV", "a=1\n"), (0, 1));
    assert_eq!(short_word("SHOP_VENV", "a=1\n"), (0, 0));
    // Another name has the word, so the repo means it.
    assert_eq!(short_word("SHOP_VNEV", "a=1\n"), (1, 0));
    assert_eq!(short_word("SHOP_VNEV", "MAIN_VNEV_FOLDER=a\n"), (0, 1));
    // The letters alone stand in any text.
    assert_eq!(short_word("SHOP_VNEV", "vnev = 1 # a VNEV\n"), (1, 0));
    assert_eq!(short_word("SHOP_VNEV", "echo $SHOP_VNEV_\n"), (1, 0));
    // One letter is no word that is meant.
    assert_eq!(slip_of("SHOP_DB_NAME", "SHOP_B_NAME", "MAIN_B_NAME=a\n"), 1);
    assert_eq!(
        slip_of("SHOP_DB_NAME", "SHOP_CB_NAME", "MAIN_CB_NAME=a\n"),
        0
    );
    // A longer word that stands twice may be the same mistake twice.
    let long = |text: &str| {
        let code = "import os\na = os.environ['SHOP_URL'], os.environ['SHOP_SEARCH_KEY']\n";
        let example = "SHOP_URL=a\nSHOP_SEACH_KEY=a\n";
        let files = [
            ("app/a.py", code),
            (".env.example", example),
            ("b.md", text),
        ];
        compared(&files).other_names.len()
    };
    assert_eq!(long("The seach runs at night, and search is fast.\n"), 1);
}

/// How many certain pairs there are for code that reads `name` and an example with `wrong`.
fn slip_of(name: &str, wrong: &str, text: &str) -> usize {
    let code = format!("import os\na = os.environ['SHOP_URL'], os.environ['{name}']\n");
    let example = format!("SHOP_URL=a\n{wrong}=a\n");
    let more = format!("MAIN_DB_URL=a\n{text}");
    let files = [
        ("app/a.py", code.as_str()),
        (".env.example", example.as_str()),
        ("install.sh", more.as_str()),
    ];
    compared(&files).other_names.len()
}

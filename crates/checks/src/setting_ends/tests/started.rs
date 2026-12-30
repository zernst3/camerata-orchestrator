//! The names that a compose file, a `Dockerfile` or an app manifest gives a program of the app.
//! Whether every program gets a setting is one question, and whether anybody reads the name another.

use super::{compared, lines, SILENT};

const CODE: (&str, &str) = (
    "app/a.py",
    "import os\nURL = os.environ.get('SHOP_URL')\nKEY = os.environ.get('MAIL_API_KEY')\nHOST = os.environ.get('QUEUE_HOST')\n",
);
const RIGHT: (&str, &str) = (".env.example", "SHOP_URL=a\nMAIL_API_KEY=a\nQUEUE_HOST=a\n");
const SHORT: (&str, &str) = (".env.example", "SHOP_URL=a\nMAIL_API_KEY=a\n");
const DOCKER: (&str, &str) = (
    "Dockerfile",
    "FROM python:3\nCOPY . .\nCMD python app/a.py\n",
);
const UNUSED: &str = "a file that starts the app names it, and no file we read uses it";

/// The rows, and the places of the note on names that nothing uses.
fn found(files: &[(&str, &str)]) -> Vec<String> {
    let all = compared(files);
    let mut found = lines(&all);
    found.retain(|line| !line.starts_with("left out"));
    let notes = all
        .notes()
        .into_iter()
        .filter(|n| n.line().contains(UNUSED));
    found.extend(notes.map(|n| n.line()));
    found
}

fn compose(environment: &str) -> String {
    format!("services:\n  web:\n    build: .\n    environment:\n{environment}")
}

#[test]
fn a_wrong_letter_in_what_starts_the_app_is_certain_whatever_else_starts_it() {
    let web = compose("      SHOP_URL: a\n      QUEUE_HSOT: a\n");
    let procfile = ("Procfile", "web: python app/a.py\n");
    let second = ("compose.prod.yml", "services:\n  web:\n    build: .\n");
    for example in [RIGHT, SHORT] {
        for more in [vec![], vec![procfile], vec![second], vec![procfile, second]] {
            let mut files = vec![CODE, example, DOCKER, ("compose.yml", web.as_str())];
            files.extend(more);
            let found = found(&files);
            assert_eq!(found.len(), 1, "{found:#?}");
            assert!(
                found[0].starts_with(
                    "other name: QUEUE_HOST @ app/a.py:4 and QUEUE_HSOT @ compose.yml:6"
                ),
                "{found:#?}"
            );
        }
    }
    let web = web.replace("HSOT", "HOST");
    assert_eq!(
        found(&[CODE, RIGHT, DOCKER, procfile, ("compose.yml", &web)]),
        SILENT
    );
}

#[test]
fn every_form_of_a_file_that_starts_the_app() {
    let service = "      SHOP_URL: a\n      QUEUE_HSOT: ${QUEUE_HSOT}\n";
    let list = "      - SHOP_URL=a\n      - QUEUE_HSOT\n";
    let shared = "x-env: &env\n  SHOP_URL: a\n  QUEUE_HSOT: a\nservices:\n  web:\n    build: .\n    environment: *env\n";
    let (service, list) = (compose(service), compose(list));
    let image = service.replace("build: .", "image: acme/shop:3");
    let pods = "kind: Deployment\nspec:\n  containers:\n    - name: web\n      env:\n        - name: SHOP_URL\n          value: a\n        - name: MAIL_API_KEY\n          value: a\n        - name: QUEUE_HSOT\n          value: a\n";
    for (path, text) in [
        ("compose.yml", service.as_str()),
        ("compose.yml", list.as_str()),
        ("compose.yml", shared),
        ("deploy/compose.yml", &image.replace("QUEUE_HSOT: $", "MAIL_API_KEY: a\n      QUEUE_HSOT: $")),
        ("Dockerfile", "FROM python:3\nENV SHOP_URL=a QUEUE_HSOT=a\n"),
        ("fly.toml", "[env]\nSHOP_URL = \"a\"\nQUEUE_HSOT = \"a\"\n"),
        ("app.json", "{\"name\": \"a\", \"env\": {\"SHOP_URL\": {}, \"QUEUE_HSOT\": {\"value\": \"a\"}}}"),
        ("render.yaml", "services:\n  - type: web\n    envVars:\n      - key: SHOP_URL\n        value: a\n      - key: QUEUE_HSOT\n        sync: false\n"),
        ("serverless.yml", "provider:\n  environment:\n    SHOP_URL: a\n    QUEUE_HSOT: a\n"),
        ("deploy/web.yaml", pods),
        ("README.md", "# Shop\n\n- `QUEUE_HSOT`: where the queue is\n"),
    ] {
        for example in [RIGHT, SHORT] {
            let wrong = found(&[CODE, example, (path, text)]);
            assert!(wrong.iter().any(|l| l.starts_with("other name: QUEUE_HOST")), "{path}: {wrong:#?}");
        }
        let right = text.replace("HSOT", "HOST");
        assert_eq!(found(&[CODE, RIGHT, (path, &right)]), SILENT, "{path}");
    }
}

#[test]
fn what_a_program_of_somebody_else_gets_is_no_name_of_the_app() {
    // Nothing shows that the image holds the app, and one is known to hold something else.
    for image in ["acme/queue:3", "postgres:16"] {
        let text = format!(
            "services:\n  other:\n    image: {image}\n    environment:\n      HOST_QUEUE: a\n      OTHER_NAME: a\n"
        );
        let found = found(&[CODE, RIGHT, DOCKER, ("compose.yml", &text)]);
        assert_eq!(found, SILENT, "{image}");
    }
}

#[test]
fn a_name_like_no_other_is_said_to_be_unused() {
    let web = compose("      SHOP_URL: a\n      OLD_CATALOG_DIR: a\n      PYTHONUNBUFFERED: 1\n      TZ: a\n      PORT: 1\n");
    let found_in = |more: &[(&str, &str)]| {
        let mut files = vec![CODE, RIGHT, DOCKER, ("compose.yml", web.as_str())];
        files.extend_from_slice(more);
        found(&files)
    };
    let said = found_in(&[]);
    assert_eq!(said.len(), 1, "{said:#?}");
    assert!(said[0].contains("compose.yml:6"), "{said:#?}");
    assert!(!said[0].contains("compose.yml:7"), "{said:#?}");
    // A script of the image uses it.
    let start = ("start.sh", "ls \"$OLD_CATALOG_DIR\"\n");
    assert_eq!(found_in(&[start]), SILENT);
}

#[test]
fn a_right_name_beside_the_wrong_one_leaves_only_the_note() {
    let web = compose("      QUEUE_HOST: a\n      QUEUE_HSOT: a\n");
    let said = found(&[CODE, RIGHT, DOCKER, ("compose.yml", &web)]);
    assert_eq!(said.len(), 1, "{said:#?}");
    assert!(said[0].contains(UNUSED), "{said:#?}");
    // In another service it is wrong all the same.
    let two = "services:\n  web:\n    build: .\n    environment:\n      QUEUE_HOST: a\n  worker:\n    build: .\n    environment:\n      QUEUE_HSOT: a\n";
    let said = found(&[CODE, RIGHT, DOCKER, ("compose.yml", two)]);
    assert_eq!(said.len(), 1, "{said:#?}");
    assert!(said[0].starts_with("other name: QUEUE_HOST"), "{said:#?}");
}

#[test]
fn a_word_more_or_less_beside_a_right_example_is_not_passed_over() {
    let web = compose("      SHOP_URL: a\n      MAIL_KEY: a\n");
    let said = found(&[CODE, RIGHT, DOCKER, ("compose.yml", &web)]);
    assert!(!said.is_empty());
    assert!(
        said.iter().all(|line| !line.contains("example file")),
        "{said:#?}"
    );
    let web = web.replace("MAIL_KEY", "MAIL_API_KEY");
    assert_eq!(found(&[CODE, RIGHT, DOCKER, ("compose.yml", &web)]), SILENT);
}

#[test]
fn a_word_more_counts_only_for_the_code_that_is_started() {
    let web = compose("      SHOP_URL: a\n      MAIL_API_KEY: a\n      LOG_LEVEL: a\n");
    let app = "import os\nos.environ.get('SHOP_URL')\nos.environ.get('MAIL_API_KEY')\n";
    let level = "import os\nLEVEL = os.environ.get('TRIAL_LOG_LEVEL', 'a')\n";
    let of = |path: &str| {
        found(&[
            ("src/a.py", app),
            SHORT,
            DOCKER,
            ("compose.yml", &web),
            (path, level),
        ])
    };
    assert!(of("src/log.py")[0].starts_with("other name: TRIAL_LOG_LEVEL"));
    // Another project in the same repository.
    let other = of("course/log.py");
    assert!(
        other[0].starts_with("not compared: TRIAL_LOG_LEVEL: another place"),
        "{other:#?}"
    );
}

const LISTED: &str = "a page lists it, and no file we read uses it";

/// A page that lists the settings of the app, with `line` in it, and says more below.
fn page(line: &str, more: &str) -> Vec<String> {
    let text = format!("# Shop\n\n- `SHOP_URL`: a\n- `MAIL_API_KEY`: a\n- `{line}`: a\n\n{more}\n");
    let files = [CODE, RIGHT, ("README.md", text.as_str())];
    let mut said = found(&files);
    let notes = compared(&files).notes().into_iter().map(|n| n.line());
    said.extend(notes.filter(|line| line.contains(LISTED)));
    said
}

#[test]
fn a_wrong_letter_on_a_page_counts_though_the_page_has_the_right_name_too() {
    for more in [
        "",
        "- `QUEUE_HOST`: b",
        "QUEUE_HOST=a",
        "Set QUEUE_HOST first.",
    ] {
        let said = page("QUEUE_HSOT", more);
        assert_eq!(said.len(), 1, "{more}: {said:#?}");
        assert!(said[0].starts_with("other name: QUEUE_HOST"), "{more}");
        assert_eq!(page("QUEUE_HOST", more), SILENT, "{more}");
    }
}

#[test]
fn a_name_that_a_page_lists_and_nothing_uses_is_said() {
    let said = page("OLD_CATALOG_DIR", "");
    assert!(
        matches!(said.as_slice(), [line] if line.contains(LISTED)),
        "{said:#?}"
    );
    // A word more or less, where the page has the right name as well.
    let said = page("MAIL_KEY", "");
    assert!(
        matches!(said.as_slice(), [line] if line.contains(LISTED)),
        "{said:#?}"
    );
    // A page about something else lists other names.
    let other = "- `A_ONE`: a\n- `A_TWO`: a\n- `A_THREE`: a\n- `SHOP_URL`: a\n";
    let notes = compared(&[CODE, RIGHT, ("docs/README.md", other)]).notes();
    assert!(notes.iter().all(|n| !n.line().contains(LISTED)));
}

#[test]
fn a_name_in_a_form_that_no_reader_knows_is_found_for_every_file() {
    let code = "from .own import setting\nA = setting('QUEUE_HOST')\nB = setting('SHOP_URL')\nC = setting('MAIL_API_KEY')\n";
    let web = compose("      SHOP_URL: a\n      QUEUE_HSOT: a\n");
    let list = "- `SHOP_URL`: a\n- `MAIL_API_KEY`: a\n- `QUEUE_HSOT`: a\n";
    for (path, text) in [("compose.yml", web.as_str()), ("README.md", list)] {
        for example in [RIGHT, SHORT] {
            let of = |text: &str| found(&[("app/a.py", code), example, DOCKER, (path, text)]);
            let wrong = of(text);
            assert_eq!(wrong.len(), 1, "{path}: {wrong:#?}");
            assert!(
                wrong[0].starts_with("other name: QUEUE_HOST @ app/a.py:2"),
                "{path}"
            );
            assert_eq!(of(&text.replace("HSOT", "HOST")), SILENT, "{path}");
            // A word more may be a setting of somebody else.
            let more = of(&text.replace("QUEUE_HSOT", "QUEUE_MAIN_HOST"));
            assert!(
                more.iter().all(|line| !line.starts_with("other")),
                "{more:#?}"
            );
        }
    }
}

#[test]
fn a_service_without_a_build_that_is_the_app_all_the_same() {
    let web = compose("      SHOP_URL: a\n");
    // The other file only changes the service.
    let gpu = "services:\n  web:\n    environment:\n      QUEUE_HSOT: a\n";
    let said = found(&[
        CODE,
        RIGHT,
        DOCKER,
        ("compose.yml", &web),
        ("compose.gpu.yml", gpu),
    ]);
    assert!(said[0].starts_with("other name: QUEUE_HOST"), "{said:#?}");
    let other = gpu
        .replace("web:", "queue:")
        .replace("QUEUE_HSOT", "HOST_QUEUE");
    let said = found(&[
        CODE,
        RIGHT,
        DOCKER,
        ("compose.yml", &web),
        ("compose.gpu.yml", &other),
    ]);
    assert_eq!(said, SILENT);
    // The image has the name of the project.
    let project = ("pyproject.toml", "[project]\nname = \"acme-shop\"\n");
    for (image, is_app) in [
        ("ghcr.io/acme/acme-shop:3", true),
        ("acme_shop", true),
        ("acme/queue", false),
    ] {
        let text = format!(
            "services:\n  web:\n    image: {image}\n    environment:\n      HOST_QUEUE: a\n"
        );
        let said = found(&[CODE, RIGHT, project, ("compose.yml", &text)]);
        assert_eq!(!said.is_empty(), is_app, "{image}: {said:#?}");
    }
}

#[test]
fn a_name_that_is_only_handed_on_with_a_message_is_not_used() {
    for value in [
        "${NAME}",
        "${NAME:?}",
        "${NAME:?set NAME first}",
        "\"${NAME?set NAME}\"",
    ] {
        for example in [RIGHT, SHORT] {
            let of = |name: &str| {
                let line = format!("      {name}: {}\n", value.replace("NAME", name));
                let web = compose(&format!("      SHOP_URL: a\n{line}"));
                found(&[CODE, example, DOCKER, ("compose.yml", &web)])
            };
            let wrong = of("QUEUE_HSOT");
            assert_eq!(wrong.len(), 1, "{value}: {wrong:#?}");
            assert!(wrong[0].starts_with("other name: QUEUE_HOST"), "{value}");
            assert_eq!(of("QUEUE_HOST"), SILENT, "{value}");
        }
    }
}

#[test]
fn an_image_with_the_name_of_the_project_in_two_parts() {
    let project = ("pyproject.toml", "[project]\nname = \"acme-shop-server\"\n");
    for (image, is_app) in [
        ("registry.acme.org/tools/acme-shop/server:3", true),
        ("registry.acme.org/tools/queue/server:3", false),
    ] {
        let text = format!(
            "services:\n  web:\n    image: {image}\n    environment:\n      HOST_QUEUE: a\n"
        );
        let said = found(&[CODE, RIGHT, project, ("compose.yml", &text)]);
        assert_eq!(!said.is_empty(), is_app, "{image}: {said:#?}");
    }
}

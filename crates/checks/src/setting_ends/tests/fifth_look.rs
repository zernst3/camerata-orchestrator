//! What the fifth look of the review showed: words of tools in front of a name, and parts of the
//! settings that somebody chooses.

use super::{compared, lines, SILENT};

const OPEN: &str = "a part of the code stops without it, and the example file doesn't name it";

/// The lines of an app whose image gets `line`, and whose code reads `name`.
fn image(line: &str, name: &str) -> Vec<String> {
    let code = format!("import os\na = os.environ['SHOP_URL']\nb = os.environ['SHOP_KEY']\nc = os.environ.get('{name}', 'a')\n");
    let docker = format!("FROM python:3\nENV SHOP_URL=a\nENV SHOP_KEY=a\nENV {line}=1\nCOPY . .\nCMD python shop/main.py\n");
    let files = [
        ("shop/main.py", code.as_str()),
        ("Dockerfile", &docker),
        (".env.example", "SHOP_URL=a\nSHOP_KEY=a\n"),
    ];
    let mut said = lines(&compared(&files));
    said.retain(|line| !line.starts_with("left out"));
    said
}

#[test]
fn a_word_of_a_tool_in_front_of_a_name() {
    for (line, name) in [
        ("PIP_NO_CACHE_DIR", "NO_CACHE"),
        ("PIP_NO_CACHE_DIR", "NO_CACHE_DIR"),
        ("PIP_INDEX_URL", "INDEX_URL"),
        ("UV_CACHE_DIR", "CACHE_DIR"),
        ("POETRY_CACHE_DIR", "CACHE_DIR"),
        ("NPM_CONFIG_CACHE_DIR", "CACHE_DIR"),
        ("GUNICORN_CMD_ARGS", "CMD_ARGS"),
        ("HF_CACHE_DIR", "CACHE_DIR"),
        ("PLAYWRIGHT_BROWSERS_PATH", "BROWSERS_PATH"),
    ] {
        assert_eq!(image(line, name), SILENT, "{line} {name}");
    }
    // A tool that is not on any list.
    let said = image("NEWTOOL_CACHE_DIR", "CACHE_DIR");
    assert_eq!(said, ["not compared: CACHE_DIR: another place names a similar setting, and no file we read uses it"]);
    for (line, name) in [
        ("SHOP_CACHE_DIR", "CACHE_DIR"),
        ("CACHE_MAIN_DIR", "CACHE_DIR"),
        ("CACHE_DRI", "CACHE_DIR"),
    ] {
        let said = image(line, name);
        assert!(
            said[0].starts_with("other name: "),
            "{line} {name}: {said:#?}"
        );
    }
}

#[test]
fn a_part_of_the_settings_that_somebody_chooses() {
    let example = (".env.example", "SHOP_URL=a\nSHOP_KEY=a\n");
    let base = (
        "conf/settings/base.py",
        "import os\na = os.environ['SHOP_URL'], os.environ['SHOP_KEY']\n",
    );
    let part = (
        "conf/settings/aws.py",
        "from .base import *\nimport os\nKEY = os.environ['AWS_KEY']\n",
    );
    let normal = ("conf/settings/production.py", "from .base import *\n");
    let of = |chosen: &str| {
        let manage = format!("import os\nos.environ.setdefault('DJANGO_SETTINGS_MODULE', 'conf.settings.{chosen}')\n");
        let said = lines(&compared(&[
            example,
            base,
            part,
            normal,
            ("manage.py", &manage),
        ]));
        said.join("\n")
    };
    assert_eq!(of("production"), format!("not compared: AWS_KEY: {OPEN}"));
    assert_eq!(
        of("aws"),
        "missing: AWS_KEY @ conf/settings/aws.py:3, to start"
    );
}

#[test]
fn a_part_of_the_code_that_a_word_chooses() {
    let example = (".env.example", "SHOP_URL=a\nSHOP_KEY=a\n");
    let start = "import os\na = os.environ['SHOP_URL'], os.environ['SHOP_KEY']\n";
    let part = (
        "shop/store/aws.py",
        "import os\nKEY = os.environ['AWS_KEY']\n",
    );
    let main = format!("{start}from importlib import import_module\nstore = import_module(f'shop.store.{{kind}}')\n");
    let files = [
        example,
        part,
        ("shop/main.py", main.as_str()),
        ("shop/store/disk.py", "x = 1\n"),
    ];
    assert_eq!(
        lines(&compared(&files)),
        [format!("not compared: AWS_KEY: {OPEN}")]
    );
    let part = (
        "src/aws.js",
        "const k = process.env.AWS_KEY;\nif (!k) throw new Error('no key');\nmodule.exports = k;\n",
    );
    let of = |load: &str| {
        let main = format!("const kind = process.argv[2], a = [process.env.SHOP_URL, process.env.SHOP_KEY];\n{load}\n");
        lines(&compared(&[
            example,
            part,
            ("src/index.js", &main),
            ("src/local.js", "module.exports = 1;"),
        ]))
    };
    for load in [
        "const s = kind === 'aws' ? require('./aws') : require('./local');",
        "const s = kind === 'aws' && require('./aws');",
        "const s = require(`./${kind}`);",
    ] {
        assert_eq!(
            of(load),
            [format!("not compared: AWS_KEY: {OPEN}")],
            "{load}"
        );
    }
    assert_eq!(
        of("const s = require('./aws');"),
        ["missing: AWS_KEY @ src/aws.js:1, to start"]
    );
}

#[test]
fn a_file_that_something_names_as_a_start() {
    let example = (".env.example", "SHOP_URL=a\nSHOP_KEY=a\n");
    let start = (
        "shop/main.py",
        "import os\na = os.environ['SHOP_URL'], os.environ['SHOP_KEY']\n",
    );
    let code = "import os\nKEY = os.environ['MAIL_KEY']\n";
    let of = |path: &str, code: &str, more: (&str, &str)| {
        let said = lines(&compared(&[example, start, (path, code), more]));
        assert_eq!(said.len(), 1, "{path}: {said:#?}");
        said[0].starts_with("missing: ")
    };
    let none = ("LICENSE", "");
    assert!(!of("shop/mails.py", code, none));
    for more in [
        ("Dockerfile", "FROM python\nCMD python shop/mails.py\n"),
        ("Procfile", "mails: python -m shop.mails\n"),
        (
            "pyproject.toml",
            "[project.scripts]\nmails = \"shop.mails:go\"\n",
        ),
        (
            "package.json",
            "{\"scripts\": {\"mails\": \"python shop/mails.py\"}}",
        ),
    ] {
        assert!(of("shop/mails.py", code, more), "{more:?}");
    }
    let guarded = format!("{code}if __name__ == '__main__':\n    go()\n");
    assert!(of("shop/mails.py", &guarded, none));
    assert!(of("mails/main.py", code, none));
    assert!(of(
        "app/api/mails/route.ts",
        "const k = process.env.MAIL_KEY;\nif (!k) throw new Error('no key');\n",
        none
    ));
}

#[test]
fn what_may_set_a_name_is_named() {
    let code = "import os\na = os.environ['SHOP_URL']\nb = os.environ['MAIL_HOST']\n";
    let example = (".env.example", "SHOP_URL=a\nMAIL_MAIN_HOST=a\n");
    for (more, place) in [
        (
            ("app/b.py", "import os\nos.environ['MAIL_HOST'] = 'a'\n"),
            "app/b.py:2",
        ),
        (
            ("infra/a.yml", "# all\nlist:\n  MAIL_HOST: a\n"),
            "infra/a.yml:3",
        ),
        (("infra/a.sh", "MAIL_HOST=a run\n"), "infra/a.sh:1"),
    ] {
        let notes = compared(&[("app/a.py", code), example, more]).notes();
        let note = notes.iter().find(|note| note.cause.ends_with("may set it"));
        let note = note.unwrap_or_else(|| panic!("{notes:#?}")).line();
        assert!(note.contains(place), "{note}");
        assert!(note.contains("app/a.py:3"), "{note}");
    }
}

/// The app of the next tests: the example has `MAIL_AUTH_TOKEN` as the code does, if it `is_named`.
fn given(path: &str, text: &str, is_named: bool) -> Vec<String> {
    let code = "import os\na = os.environ['SHOP_URL'], os.environ['SHOP_KEY']\nb = os.environ.get('MAIL_AUTH_TOKEN')\n";
    let more = if is_named { "MAIL_AUTH_TOKEN=a\n" } else { "" };
    let example = format!("SHOP_URL=a\nSHOP_KEY=a\n{more}");
    let mut said = lines(&compared(&[
        ("app/a.py", code),
        (".env.example", &example),
        (path, text),
    ]));
    said.retain(|line| !line.starts_with("left out"));
    said
}

#[test]
fn another_word_where_the_app_is_started() {
    let own = |name: &str| {
        format!("services:\n  web:\n    build: .\n    environment:\n      {name}: a\n")
    };
    let two = |name: &str| {
        format!("services:\n  web:\n    image: acme/shop-web\n    environment:\n      SHOP_URL: a\n      SHOP_KEY: a\n      {name}: a\n")
    };
    for is_named in [true, false] {
        for name in ["MAIL_TOKEN", "MAIL_TOKEN_AUTH", "MAIL_AUTH_MAIN_TOKEN"] {
            for text in [own(name), two(name)] {
                let said = given("compose.yml", &text, is_named);
                assert!(
                    said[0].starts_with("other name: MAIL_AUTH_TOKEN @ app/a.py:3"),
                    "{text}{said:#?}"
                );
            }
        }
        // A program of somebody else, and a name of its own beside the right one.
        let others =
            "services:\n  mail:\n    image: mailer:3\n    environment:\n      MAIL_TOKEN: a\n";
        assert_eq!(given("compose.yml", others, is_named), SILENT);
        let both = format!("{}      MAIL_AUTH_TOKEN: a\n", own("MAIL_TOKEN"));
        let said = given("compose.yml", &both, is_named);
        assert!(
            !said.iter().any(|l| l.starts_with("other name")),
            "{said:#?}"
        );
        // The image has another program with settings of its own.
        let more = format!("{}      MAIL_BOX: a\n", own("MAIL_TOKEN"));
        let said = given("compose.yml", &more, true);
        assert!(
            !said.iter().any(|l| l.starts_with("other name")),
            "{said:#?}"
        );
        // Only the last words are the same, so it may be a setting of another program in the image.
        let said = given("compose.yml", &own("AUTH_TOKEN"), true);
        assert!(
            !said.iter().any(|l| l.starts_with("other name")),
            "{said:#?}"
        );
    }
}

#[test]
fn another_word_in_the_list_of_a_page() {
    let page = |name: &str| {
        format!(
            "| Name | For |\n|---|---|\n| `SHOP_URL` | a |\n| `SHOP_KEY` | a |\n| `{name}` | a |\n"
        )
    };
    for name in ["MAIL_TOKEN", "MAIL_TOKEN_AUTH", "MAIL_AUTH_MAIN_TOKEN"] {
        let said = given("README.md", &page(name), true);
        assert_eq!(
            said,
            [format!(
                "other name: MAIL_AUTH_TOKEN @ app/a.py:3 and {name} @ README.md:5"
            )]
        );
        let both = format!("{}| `MAIL_AUTH_TOKEN` | a |\n", page(name));
        assert_eq!(given("README.md", &both, true), SILENT);
    }
    // Two words more say something else.
    for is_named in [true, false] {
        let said = given("README.md", &page("MAIL_AUTH_TOKEN_CACHE_DIR"), is_named);
        assert!(
            !said.iter().any(|l| l.starts_with("other name")),
            "{said:#?}"
        );
    }
    // A page about other programs.
    let other = "| Name |\n|---|\n| `MAIL_TOKEN` |\n| `MAIL_BOX` |\n| `MAIL_CITY` |\n";
    let said = given("README.md", other, true);
    assert!(
        !said.iter().any(|l| l.starts_with("other name")),
        "{said:#?}"
    );
}

#[test]
fn words_in_another_order_are_a_mistake_wherever_the_right_name_stands() {
    let compose = |name: &str| {
        format!("services:\n  web:\n    build: .\n    environment:\n      {name}: a\n")
    };
    let page = "| `SHOP_URL` | a |\n| `SHOP_KEY` | a |\n| `MAIL_TOKEN_AUTH` | a |\n";
    let code = "import os\na = os.environ['SHOP_URL'], os.environ['SHOP_KEY']\nb = os.environ.get('MAIL_AUTH_TOKEN'), os.environ.get('MAIL_AUTH')\n";
    let example = (".env.example", "SHOP_URL=a\nSHOP_KEY=a\n");
    let more = (
        ".env.example",
        "SHOP_URL=a\nSHOP_KEY=a\nMAIL_AUTH_TOKEN=a\nMAIL_AUTH=a\n",
    );
    let wrong = compose("MAIL_TOKEN_AUTH");
    let both = format!("{wrong}      MAIL_AUTH: a\n");
    let right = compose("MAIL_AUTH_TOKEN");
    for example in [example, more] {
        for files in [
            vec![
                ("compose.yml", wrong.as_str()),
                ("deploy/compose.prod.yml", &right),
            ],
            vec![("compose.yml", both.as_str())],
            vec![("README.md", page)],
            vec![
                ("README.md", page),
                ("docs/a.md", "| `MAIL_AUTH_TOKEN` | a |\n"),
            ],
        ] {
            let mut all = vec![("app/a.py", code), example];
            all.extend(files.iter().copied());
            let said = lines(&compared(&all));
            assert!(
                said.iter()
                    .any(|l| l.starts_with("other name: MAIL_AUTH_TOKEN")),
                "{files:?} {said:#?}"
            );
        }
    }
}

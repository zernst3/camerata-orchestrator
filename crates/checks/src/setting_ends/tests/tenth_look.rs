//! A setting renamed in the code while the old name stands on in it: which places still take the
//! value, and which only write the word.

use super::{compared, lines};

const OLD: (&str, &str) = (
    ".env.example",
    "SHOP_URL=a\nSHOP_KEY=a\nSHOP_RELAY_TOKEN=a\n",
);
const NEW: &str = "import os\na = os.environ['SHOP_URL'], os.environ['SHOP_KEY']\nb = os.environ['SHOP_RELAY_MAIN_TOKEN']\n";

/// Whether the new name in the code and the old one in the example are one certain pair.
fn is_certain(more: &[(&str, &str)]) -> bool {
    let mut files = vec![OLD];
    if !more.iter().any(|(path, _)| *path == "app/a.py") {
        files.push(("app/a.py", NEW));
    }
    files.extend(more);
    let found = compared(&files);
    let mut pairs = found.other_names.iter().filter(|o| !o.is_held());
    pairs.any(|o| o.set.as_str() == "SHOP_RELAY_TOKEN")
}

#[test]
fn a_place_that_only_writes_the_old_name() {
    let code = |line: &str| format!("{NEW}{line}");
    for line in [
        "# export SHOP_RELAY_TOKEN=a\n",
        "# docker run -e SHOP_RELAY_TOKEN shop\n",
        "def f():\n    \"\"\"Start it.\n\n    export SHOP_RELAY_TOKEN=a\n    SHOP_RELAY_TOKEN=a shop\n    \"\"\"\n",
        "raise ValueError('Set SHOP_RELAY_TOKEN in the environment.')\n",
        "raise ValueError(\n    'Set SHOP_RELAY_TOKEN in your .env file')\n",
        "raise ValueError(f'SHOP_RELAY_TOKEN={b!r} is not one of them')\n",
        "logger.error('SHOP_RELAY_TOKEN=%s is wrong here', b)\n",
        "set_key(str(path), 'SHOP_RELAY_TOKEN', b)\n",
        "child = {'SHOP_RELAY_TOKEN': settings.token}\n",
        "child = {'SHOP_RELAY_TOKEN': str(b)}\n",
        "missing = [n for n, v in (('SHOP_RELAY_TOKEN', self.token),) if not v]\n",
    ] {
        assert!(is_certain(&[("app/a.py", &code(line))]), "{line}");
    }
}

#[test]
fn a_place_that_may_take_the_value_under_the_old_name() {
    let code = |line: &str| format!("{NEW}{line}");
    for line in [
        "c = lookup('SHOP_RELAY_TOKEN')\n",
        "for name in ('SHOP_KEY', 'SHOP_RELAY_TOKEN'):\n    check(name)\n",
        "FIELDS = {'SHOP_RELAY_TOKEN': 'relay_token'}\n",
        "FIELDS = {'SHOP_RELAY_TOKEN': str}\n",
        "FIELDS = {'SHOP_RELAY_TOKEN': Optional[str]}\n",
        "FIELDS = {'SHOP_RELAY_TOKEN': Field(default=None)}\n",
        "run('curl -H $SHOP_RELAY_TOKEN http://a.example')\n",
        "SCRIPT = \"\"\"\ncurl -H $SHOP_RELAY_TOKEN http://a.example\n\"\"\"\n",
        "if 'SHOP_RELAY_TOKEN' in os.environ:\n    pass\n",
        "NAMES = [('SHOP_RELAY_TOKEN', 'relay')]\n",
        "NAMES = [('SHOP_RELAY_TOKEN', str)]\n",
    ] {
        assert!(!is_certain(&[("app/a.py", &code(line))]), "{line}");
    }
    let script = "#!/bin/sh\ncurl -H \"$SHOP_RELAY_TOKEN\" http://a.example\n";
    assert!(!is_certain(&[("start.sh", script)]));
}

#[test]
fn a_tool_beside_the_app_that_still_reads_the_old_name() {
    let tool = "import os\nc = os.environ['SHOP_RELAY_TOKEN']\n";
    let workflow = "jobs:\n  a:\n    steps:\n      - run: test -n \"$SHOP_RELAY_TOKEN\"\n";
    for (path, text) in [
        ("examples/try.py", tool),
        (".github/workflows/a.yml", workflow),
    ] {
        let slip = NEW.replace("RELAY_MAIN_TOKEN", "RELAY_TOEKN");
        assert!(is_certain(&[("app/a.py", &slip), (path, text)]), "{path}");
        // When nothing in the app is like it, a line says who reads it.
        let app = NEW.replace("SHOP_RELAY_MAIN_TOKEN", "SHOP_COLOURS");
        let files = [OLD, ("app/a.py", app.as_str()), (path, text)];
        let found = compared(&files);
        assert!(!lines(&found).iter().any(|l| l.starts_with("other name")));
        let notes = found.notes().into_iter().map(|n| n.line());
        let notes = notes.collect::<Vec<_>>().join("\n");
        assert!(
            notes.contains("only code for tools, examples or workflows"),
            "{path}: {notes}"
        );
    }
    // One word more may well be the tool's own setting.
    assert!(!is_certain(&[("examples/try.py", tool)]));
}

const WRONG: &str = "import os\na = os.environ['SHOP_URL'], os.environ['SHOP_KEY']\nb = os.environ['MAIL_API_KEY']\n";
const RIGHT: (&str, &str) = (".env.example", "SHOP_URL=a\nSHOP_KEY=a\nMAIL_API_KEY=a\n");

/// How many certain pairs a wrong name in a compose file or an image gives.
fn started(files: &[(&str, &str)]) -> usize {
    let files = [&[RIGHT, ("app/a.py", WRONG)], files].concat();
    let found = compared(&files);
    found.other_names.iter().filter(|o| !o.is_held()).count()
}

#[test]
fn a_plural_with_another_ending() {
    let of = |code: &str, example: &str| {
        let code = format!("import os\na = os.environ['SHOP_URL'], os.environ['SHOP_KEY']\nb = os.environ['{code}']\n");
        let example = format!("SHOP_URL=a\nSHOP_KEY=a\n{example}=a\n");
        let files = [("app/a.py", code.as_str()), (".env.example", &example)];
        let found = compared(&files);
        found.other_names.iter().filter(|o| !o.is_held()).count()
    };
    assert_eq!(of("SHOP_TRUSTED_PROXY", "SHOP_TRUSTED_PROXIES"), 1);
    assert_eq!(of("SHOP_TRUSTED_PROXIES", "SHOP_TRUSTED_PROXY"), 1);
}

#[test]
fn a_copy_that_goes_on_in_the_next_line() {
    let docker = "FROM python:3.12\nCOPY \\\n    # the code\n    app \\\n    setup.py \\\n    /srv/\nENV SHOP_URL=a MAIL_KEY=a\nCMD python app/a.py\n";
    assert_eq!(started(&[("Dockerfile", docker)]), 1);
    let other = docker.replace("    app \\\n", "    docs \\\n");
    assert_eq!(started(&[("Dockerfile", &other)]), 0);
}

#[test]
fn a_program_from_the_web_in_front_of_the_app() {
    let docker = "FROM python:3.12\nCOPY . /srv\nRUN curl -fsSL https://a.example/agent -o /agent\nENV SHOP_URL=a MAIL_KEY=a\nCMD [\"/agent\", \"python\", \"app/a.py\"]\n";
    assert_eq!(started(&[("Dockerfile", docker)]), 0);
    let own = docker.replace("\"/agent\", ", "");
    assert_eq!(started(&[("Dockerfile", &own)]), 1);
}

#[test]
fn an_image_of_a_language_that_sees_the_code() {
    let of = |image: &str, sees: &str| {
        let compose = format!("services:\n  web:\n    image: {image}\n{sees}    environment:\n      SHOP_URL: a\n      SHOP_KEY: a\n      MAIL_KEY: a\n");
        started(&[("compose.yml", &compose)])
    };
    let sees = "    volumes:\n      - .:/app\n";
    assert_eq!(of("python:3.12", sees), 1);
    // The folder has none of the code, or the image is somebody else's.
    assert_eq!(of("python:3.12", "    volumes:\n      - ./docs:/app\n"), 0);
    assert_eq!(of("acme/relay:1", sees), 0);
}

#[test]
fn a_name_of_the_system_in_the_example_has_its_line() {
    let code = "import os\na = os.environ['SHOP_URL'], os.environ['SHOP_KEY']\nb = os.environ['LANGUAGES']\n";
    let of = |path: &str, text: &str| {
        let found = compared(&[("app/a.py", code), (path, text)]);
        let notes = found.notes().into_iter().map(|n| n.line());
        notes.collect::<Vec<_>>().join("\n")
    };
    let example = "SHOP_URL=a\nSHOP_KEY=a\nLANGUAGE=a\n";
    assert!(of(".env.example", example).contains(".env.example:3"));
    let docker = "FROM python\nCOPY . .\nENV LANGUAGE=a\n";
    assert!(!of("Dockerfile", docker).contains("Dockerfile:3"));
}

#[test]
fn the_first_places_have_something_like_them_on_the_other_side() {
    let words = [
        "RED", "BLUE", "PINK", "GREY", "GOLD", "LIME", "TEAL", "NAVY", "PLUM", "SAND",
    ];
    let mut code = "import os\n".to_string();
    let mut example = String::new();
    for word in words {
        for end in ["PIXEL", "CORNER"] {
            code.push_str(&format!("x = os.getenv('{word}_{end}')\n"));
            example.push_str(&format!("{word}_OF_THE_{end}_WALL_SIDE=a\n"));
        }
    }
    code.push_str("y = os.getenv('SHOP_CARTS_FOLDER'), os.getenv('SHOP_CARTS_PATH')\n");
    example.push_str("SHOP_CARTS_NAME=a\nSHOP_CARTS_PLACE=a\n");
    let files = [("app/a.py", code.as_str()), (".env.example", &example)];
    let notes = compared(&files).notes().into_iter().map(|n| n.line());
    let notes: Vec<String> = notes.collect();
    let of = |sign: &str| {
        notes
            .iter()
            .find(|n| n.contains(sign))
            .cloned()
            .unwrap_or_default()
    };
    let unused = of("no file we read uses it");
    assert!(
        unused.contains("in .env.example:21, .env.example:22,"),
        "{unused}"
    );
    let unset = of("nothing in the files sets it");
    assert!(unset.contains("in app/a.py:22,"), "{unset}");
}

/// The words of the pairs with a name that is left over.
fn left_over(code: &str, example: &str) -> Vec<String> {
    let found = compared(&[("app/a.py", code), (".env.example", example)]);
    found.other_names.iter().map(|o| o.words()).collect()
}

#[test]
fn a_name_left_over_is_said_to_be_no_more_than_that() {
    let code = "import os\na = os.environ['SHOP_MAIL_HOST'], os.environ['SHOP_MAIL_USER']\nb = os.environ['SHOP_MAIL_PASSWORD']\n";
    for old in ["SHOP_MAIL_FOOTER", "SHOP_MAIL_DOMAIN", "SHOP_MAIL_RETRIES"] {
        let words = left_over(
            code,
            &format!("SHOP_MAIL_HOST=a\nSHOP_MAIL_USER=a\n{old}=a\n"),
        );
        let said =
            "the code stops without the first, and no file sets it; no file we read uses the \
                    second, so it may be another name for the first";
        assert_eq!(words, [said], "{old}");
    }
}

#[test]
fn an_old_name_that_something_else_mentions_has_its_line() {
    let code = "import os\na = os.environ['SHOP_URL'], os.environ['SHOP_KEY']\nb = os.getenv('SHOP_IDLE_MINUTES', 1)\n";
    let example = "SHOP_URL=a\nSHOP_KEY=a\nSHOP_TIMEOUT=a\n";
    for (path, text) in [
        (
            "app/b.py",
            "SHOP_TIMEOUT = 5\n\ndef wait():\n    return SHOP_TIMEOUT\n",
        ),
        (
            "app/b.ts",
            "export const SHOP_TIMEOUT = 5;\nexport const wait = () => SHOP_TIMEOUT;\n",
        ),
        ("app/b.py", "# SHOP_TIMEOUT is gone\nx = 1\n"),
        ("README.md", "The old SHOP_TIMEOUT was dropped.\n"),
        (
            "tests/test_a.py",
            "def test_a(monkeypatch):\n    monkeypatch.setenv('SHOP_TIMEOUT', '1')\n",
        ),
        (
            "tests/test_a.py",
            "import os\ndef test_a():\n    assert os.environ['SHOP_TIMEOUT']\n",
        ),
    ] {
        let found = compared(&[("app/a.py", code), (".env.example", example), (path, text)]);
        let notes: Vec<String> = found.notes().into_iter().map(|n| n.line()).collect();
        assert!(
            notes.iter().any(|n| n.contains(".env.example:3")),
            "{text}: {notes:#?}"
        );
    }
}

#[test]
fn a_setting_of_a_package_with_a_wrong_letter_has_its_line() {
    let code = "import os, psycopg\na = os.environ['SHOP_URL'], os.environ['SHOP_KEY']\nb = psycopg.connect()\n";
    let of = |name: &str| {
        let compose = format!("services:\n  web:\n    build: .\n    environment:\n      SHOP_URL: a\n      SHOP_KEY: a\n      PGHOST: db\n      {name}: a\n");
        let files = [
            ("app/a.py", code),
            ("requirements.txt", "psycopg\n"),
            (
                "Dockerfile",
                "FROM python:3.12\nCOPY . .\nCMD python app/a.py\n",
            ),
            ("compose.yml", &compose),
        ];
        let notes = compared(&files).notes().into_iter().map(|n| n.line());
        notes.filter(|n| n.contains("compose.yml:8")).count()
    };
    assert_eq!(of("PGPASWORD"), 1);
    assert_eq!(of("PGPASSWORD"), 0);
    assert_eq!(of("PGTZ"), 0);
}

#[test]
fn a_table_that_code_goes_through_holds_no_labels() {
    let table = "{'SHOP_RELAY_HOSTS': users(), 'SHOP_RELAY_PORT': '25'}";
    let ask = "{k: os.environ.get(k, v) for k, v in DEFAULTS.items()}";
    let certain = |files: &[(&str, &str)]| {
        let first = ("app/a.py", "import os\na = os.environ['SHOP_URL'], os.environ['SHOP_KEY']\nb = os.environ['SHOP_RELAY_HOST']\n");
        let example = (
            ".env.example",
            "SHOP_URL=a\nSHOP_KEY=a\nSHOP_RELAY_HOSTS=a\n",
        );
        let found = compared(&[&[first, example], files].concat());
        found.other_names.iter().filter(|o| !o.is_held()).count()
    };
    let one = format!("import os\nDEFAULTS = {table}\nconf = {ask}\n");
    assert_eq!(certain(&[("app/b.py", &one)]), 0);
    // The table stands in another file.
    let there = format!("DEFAULTS = {table}\n");
    let here = format!("import os\nfrom .b import DEFAULTS\nconf = {ask}\n");
    assert_eq!(certain(&[("app/b.py", &there), ("app/c.py", &here)]), 0);
    let pairs = "import os\nfor name, of in (('SHOP_RELAY_HOSTS', conf.mail), ('SHOP_RELAY_PORT', conf.mail)):\n    setattr(of, name, os.environ.get(name))\n";
    assert_eq!(certain(&[("app/b.py", pairs)]), 0);
    let script = "const spec = { \"SHOP_RELAY_HOSTS\": words(), \"SHOP_RELAY_PORT\": words() };\nexport const conf = Object.entries(spec).map(([k, take]) => [k, take(process.env[k])]);\n";
    assert_eq!(certain(&[("app/b.ts", script)]), 0);
    // Nobody goes through this one.
    assert_eq!(certain(&[("app/b.py", &there)]), 1);
}

/// What comes out when a class of settings has a field that the compose file has under another name.
fn renamed_field(class: &str, old: &str) -> (usize, usize) {
    let code = format!("from pydantic_settings import BaseSettings, SettingsConfigDict\nclass Settings(BaseSettings):\n    model_config = SettingsConfigDict(env_prefix='SHOP_'{class}\nsettings = Settings()\n");
    let compose = format!("services:\n  web:\n    build: .\n    environment:\n      SHOP_MAIL_HOST: a\n      SHOP_MAIL_PORT: 5\n      {old}: a\n");
    let files = [
        ("app/a.py", code.as_str()),
        (
            "Dockerfile",
            "FROM python:3.12\nCOPY . .\nCMD python app/a.py\n",
        ),
        ("compose.yml", &compose),
    ];
    let found = compared(&files);
    let open = found.not_compared.iter().filter(|n| n.similar.is_some());
    (found.other_names.len(), open.count())
}

#[test]
fn a_renamed_field_of_a_class_of_settings() {
    let needed =
        ")\n    mail_host: str\n    mail_port: int = 25\n    mail_sender: str\n    url: str = 'x'";
    assert_eq!(renamed_field(needed, "SHOP_MAIL_FROM"), (1, 0));
    // The app goes on with the value in the code, and both names stand in one line.
    let not_needed = needed.replace("mail_sender: str", "mail_sender: str = 'x'");
    assert_eq!(renamed_field(&not_needed, "SHOP_MAIL_FROM"), (0, 1));
    // Nothing is wrong.
    assert_eq!(renamed_field(needed, "SHOP_MAIL_SENDER"), (0, 0));
    // The old name is like one field, so it is no other half of `SHOP_URL`.
    assert_eq!(renamed_field(&not_needed, "SHOP_SENDER"), (1, 0));
}

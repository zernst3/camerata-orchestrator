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

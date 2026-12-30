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

//! What the seventh look of the review showed: a name with another word, where the app is started, is
//! often right.

use super::{compared, lines};

const EXAMPLE: (&str, &str) = (".env.example", "SHOP_URL=a\nSHOP_KEY=a\nMAIL_API_KEY=a\n");
const CODE: &str = "import os\na = os.environ['SHOP_URL'], os.environ['SHOP_KEY']\nb = os.environ.get('MAIL_API_KEY')\n";

/// The rows for the example, the code and `more`, with the right name in the example and without it.
fn certain(more: &[(&str, &str)]) -> [usize; 2] {
    let of = |example: (&'static str, &'static str)| {
        let mut files = vec![example];
        if !more.iter().any(|(path, _)| path.ends_with(".py")) {
            files.push(("app/a.py", CODE));
        }
        files.extend(more);
        let all = compared(&files);
        all.other_names.iter().filter(|o| !o.is_held()).count()
    };
    [
        of(EXAMPLE),
        of((".env.example", "SHOP_URL=a\nSHOP_KEY=a\n")),
    ]
}

fn compose(name: &str) -> String {
    format!(
        "services:\n  web:\n    build: .\n    environment:\n      SHOP_URL: a\n      {name}: a\n"
    )
}

#[test]
fn a_name_with_file_behind_it() {
    let right = compose("MAIL_API_KEY_FILE");
    // Nobody reads the file.
    assert_eq!(certain(&[("compose.yml", &right)]), [1, 1]);
    let python = "for name in list(os.environ):\n    if name.endswith('_FILE'):\n        os.environ[name[:-5]] = open(os.environ[name]).read()\n";
    let python = format!("{CODE}{python}");
    let node = "for (const [k, v] of Object.entries(process.env)) {\n  if (k.endsWith('_FILE')) process.env[k.slice(0, -5)] = read(v);\n}\n";
    let shell = "#!/bin/sh\nfor v in $(env | grep _FILE= | cut -d= -f1); do\n  export \"${v%_FILE}\"=\"$(cat \"$(printenv $v)\")\"\ndone\nexec python app/a.py\n";
    for more in [
        ("app/a.py", python.as_str()),
        ("src/a.js", node),
        ("start.sh", shell),
    ] {
        assert_eq!(
            certain(&[("compose.yml", &right), more]),
            [0, 0],
            "{}",
            more.0
        );
        let page = "| `SHOP_URL` | a |\n| `SHOP_KEY` | a |\n| `MAIL_API_KEY_FILE` | a |\n";
        assert_eq!(certain(&[("README.md", page), more]), [0, 0], "{}", more.0);
        // Another mistake is still one.
        let wrong = compose("MAIL_API_KYE");
        assert_eq!(
            certain(&[("compose.yml", &wrong), more]),
            [1, 1],
            "{}",
            more.0
        );
    }
}

#[test]
fn a_name_in_an_example_that_code_reads_by_its_end() {
    let python = "for name in list(os.environ):\n    if name.endswith('_FILE'):\n        os.environ[name[:-5]] = open(os.environ[name]).read()\n";
    let files = [
        ("app/a.py", &*format!("{CODE}{python}")),
        (
            ".env.example",
            "SHOP_URL=a\nSHOP_KEY=a\nMAIL_API_KEY_FILE=a\n",
        ),
    ];
    let said = lines(&compared(&files));
    assert!(
        !said.iter().any(|l| l.starts_with("other name")),
        "{said:#?}"
    );
}

#[test]
fn a_block_that_two_services_share() {
    for (start, use_it) in [
        (
            "x-env: &env\n  SHOP_URL: a\n  MAIL_KEY: a\n",
            "    environment: *env\n",
        ),
        (
            "x-env: &env\n  SHOP_URL: a\n  MAIL_KEY: a\n",
            "    environment:\n      <<: *env\n      A: a\n",
        ),
    ] {
        let one = format!("{start}services:\n  web:\n    build: .\n{use_it}");
        assert_eq!(certain(&[("compose.yml", &one)]), [1, 1], "{one}");
        let two = format!("{one}  db:\n    image: mysql:8\n{use_it}");
        assert_eq!(certain(&[("compose.yml", &two)]), [0, 0], "{two}");
    }
    let lent = "services:\n  web:\n    build: .\n    environment: &env\n      SHOP_URL: a\n      MAIL_KEY: a\n  db:\n    image: mysql:8\n    environment: *env\n";
    assert_eq!(certain(&[("compose.yml", lent)]), [0, 0]);
}

#[test]
fn an_image_without_the_code_that_reads_the_name() {
    let two = |build: &str| {
        format!("services:\n  web:\n    build: .\n    environment:\n      SHOP_URL: a\n      SHOP_KEY: a\n  other:\n    build:{build}\n    environment:\n      MAIL_KEY: a\n")
    };
    let own = (
        "Dockerfile",
        "FROM python:3\nCOPY . .\nCMD python app/a.py\n",
    );
    let near = two(" ./broker");
    let far = two("\n      context: .\n      dockerfile: broker/Dockerfile");
    for docker in [
        "FROM rabbitmq:3\n",
        "FROM rabbitmq:3\nCOPY a.conf /etc/\n",
        "FROM debian:12\nRUN apt-get install broker\n",
    ] {
        for text in [&near, &far] {
            let more = [
                ("compose.yml", text.as_str()),
                own,
                ("broker/Dockerfile", docker),
            ];
            assert_eq!(certain(&more), [0, 0], "{text}{docker}");
        }
    }
    // The other image holds the code too.
    let worker = (
        "broker/Dockerfile",
        "FROM python:3-slim AS build\nCOPY app/ /app\nFROM build\nCMD python app/a.py\n",
    );
    assert_eq!(certain(&[("compose.yml", &far), own, worker]), [1, 1]);
}

#[test]
fn an_image_on_top_of_one_that_nobody_knows() {
    let of = |from: &str| {
        let docker =
            format!("FROM {from}\nCOPY . .\nENV SHOP_URL=a MAIL_KEY=a\nCMD python app/a.py\n");
        let plain = format!("FROM {from}\nCOPY . .\nCMD python app/a.py\n");
        let one = certain(&[("Dockerfile", &docker)]);
        let two = certain(&[
            ("Dockerfile", &plain),
            ("compose.yml", &compose("MAIL_KEY")),
        ]);
        assert_eq!(one, two, "{from}");
        one
    };
    for known in [
        "python:3.12-slim",
        "docker.io/library/python:3",
        "mcr.microsoft.com/playwright/python:v1",
        "ghcr.io/astral-sh/uv:python3.12",
        "node:${V}",
    ] {
        assert_eq!(of(known), [1, 1], "{known}");
    }
    for other in [
        "registry.acme.example/base/python:3",
        "ghcr.io/acme/base:1",
        "${BASE}",
    ] {
        assert_eq!(of(other), [0, 0], "{other}");
    }
}

#[test]
fn a_class_whose_fields_lie_in_the_name() {
    let of = |delimiter: &str, name: &str| {
        let code = format!("from pydantic_settings import BaseSettings, SettingsConfigDict\nclass Settings(BaseSettings):\n    model_config = SettingsConfigDict(env_nested_delimiter='{delimiter}')\n    shop_url: str\n    shop_key: str\n    mail_api_key: Key = Key()\n");
        certain(&[("app/a.py", &code), ("compose.yml", &compose(name))])[0]
    };
    assert_eq!(of("_", "MAIL_API_KEY_BACKUP"), 0);
    assert_eq!(of("__", "MAIL_API_KEY__BACKUP"), 0);
    assert_eq!(of("__", "MAIL_KEY"), 1);
}

#[test]
fn a_name_with_the_word_of_a_tool_and_another_word() {
    let code = "import os\na = os.environ['SHOP_URL']\nb = os.environ.get('HF_HUB_URL')\n";
    let of = |name: &str| {
        let files = [
            ("app/a.py", code),
            ("compose.yml", &compose(name)),
            (".env.example", "SHOP_URL=a\nHF_HUB_URL=a\n"),
        ];
        lines(&compared(&files))
    };
    for name in ["HF_HUB_ULR", "HF_URL_HUB"] {
        assert!(
            of(name)
                .iter()
                .any(|l| l.starts_with("other name: HF_HUB_URL")),
            "{name}: {:#?}",
            of(name)
        );
    }
    // The tool may have such a setting itself.
    for name in ["HF_URL", "HF_HUB_MAIN_URL", "HF_HUB_URI"] {
        let said = of(name);
        assert!(
            said.iter()
                .any(|l| l.starts_with("not compared: HF_HUB_URL")),
            "{name}: {said:#?}"
        );
    }
    assert!(!of("HF_HOME").iter().any(|l| l.contains("HF_")));
    assert!(!of("PIP_NO_CACHE_DIR").iter().any(|l| l.contains("PIP_")));
}

#[test]
fn a_name_in_an_image_that_is_no_proof_still_has_its_line() {
    let text = "services:\n  web:\n    build: .\n    environment:\n      MAIL_KEY: a\n";
    for name in ["MAIL_KEY", "MAIL_KEY_API"] {
        let text = text.replace("MAIL_KEY", name);
        let docker = "FROM acme/base:1\nCOPY . .\n";
        let files = [
            ("app/a.py", CODE),
            EXAMPLE,
            ("compose.yml", &text),
            ("Dockerfile", docker),
        ];
        let said = lines(&compared(&files));
        assert!(
            said.iter().any(|l| l.contains("MAIL_")),
            "{name}: {said:#?}"
        );
        assert!(
            !said.iter().any(|l| l.starts_with("other name")),
            "{name}: {said:#?}"
        );
    }
}

#[test]
fn a_mark_at_the_start_of_a_file() {
    // Some editors begin every file with it, and nobody sees it.
    let mark = '\u{feff}';
    let right = compose("MAIL_API_KEY");
    let wrong = compose("MAIL_API_KYE");
    let docker = "ENV MAIL_API_KYE=a\n";
    let docker = format!("FROM python:3\nCOPY . .\n{docker}");
    let example = "MAIL_API_KYE=a\nSHOP_URL=a\nSHOP_KEY=a\n";
    for (path, text) in [
        ("compose.yml", wrong.as_str()),
        ("Dockerfile", &docker),
        (".env.example", example),
        ("fly.toml", "[env]\nMAIL_API_KYE = \"a\"\n"),
    ] {
        let of = |text: &str| {
            let mut files = vec![("app/a.py", CODE), (path, text)];
            if path != ".env.example" {
                files.push(EXAMPLE);
            }
            lines(&compared(&files))
        };
        let plain = of(text);
        assert!(plain[0].starts_with("other name: "), "{path}: {plain:#?}");
        assert_eq!(of(&format!("{mark}{text}")), plain, "{path}");
    }
    let code = format!("{mark}{CODE}");
    let files = [
        ("app/a.py", code.as_str()),
        EXAMPLE,
        ("compose.yml", &right),
    ];
    assert_eq!(lines(&compared(&files)).len(), 0);
}

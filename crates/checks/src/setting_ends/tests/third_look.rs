//! What the third look of the review showed: a service in another language, packages of the app's
//! own family, a page with one name, and a setting that is renamed in the code only.

use super::{compared, lines, SILENT};

const CODE: &str = "import os\na = os.environ['MAIL_API_KEY']\nb = os.environ['SHOP_URL']\nc = os.environ['SHOP_KEY']\nd = os.environ['SHOP_CACHE_DIR']\n";
const EXAMPLE: &str = "MAIL_API_KEY=a\nSHOP_URL=a\nSHOP_KEY=a\nSHOP_CACHE_DIR=a\n";

/// Every line about a difference, a doubt or a name that nothing uses.
fn found(files: &[(&str, &str)]) -> Vec<String> {
    let all = compared(files);
    let mut found = lines(&all);
    found.retain(|line| !line.starts_with("left out"));
    let notes = all.notes().into_iter().map(|n| n.line());
    found.extend(
        notes.filter(|line| line.contains("no file we read uses it") || line.contains(BOTH)),
    );
    found
}

#[test]
fn a_service_that_writes_sections_with_two_underscores() {
    let web = "services:\n  web:\n    build: .\n    environment:\n      SHOP_URL: a\n      SHOP_KEY: a\n  mails:\n    build: ./mails\n    environment:\n      NAME: a\n";
    let of = |name: &str, example: &str| {
        let web = web.replace("NAME", name);
        let files = [
            ("app/a.py", CODE),
            ("Dockerfile", "FROM python"),
            ("mails/Program.cs", "class A {}"),
            (".env.example", example),
            ("compose.yml", web.as_str()),
        ];
        let mut said = lines(&compared(&files));
        said.retain(|line| line.starts_with("other"));
        said
    };
    for example in [EXAMPLE, "SHOP_URL=a\nSHOP_KEY=a\nSHOP_CACHE_DIR=a\n"] {
        assert_eq!(of("MAIL__API_KEY", example), SILENT);
        assert_eq!(of("Mail__ApiKey", example), SILENT);
        // One letter is still one.
        assert_eq!(of("MAIL_API_KYE", example).len(), 1);
    }
}

#[test]
fn the_name_of_the_project_is_no_package() {
    let project =
        "[project]\nname = \"shop\"\ndependencies = [\"shop-language-data\", \"acmepay\"]\n";
    let web = |line: &str| {
        format!("services:\n  web:\n    build: .\n    environment:\n      SHOP_URL: a\n      {line}: a\n")
    };
    let of = |name: &str| {
        let web = web(name);
        found(&[
            ("app/a.py", CODE),
            ("Dockerfile", "FROM python"),
            ("pyproject.toml", project),
            (".env.example", EXAMPLE),
            ("compose.yml", &web),
        ])
    };
    assert!(
        of("SHOP_CAHCE_DIR")[0].starts_with("other name: SHOP_CACHE_DIR"),
        "{:#?}",
        of("SHOP_CAHCE_DIR")
    );
    assert_eq!(of("SHOP_OLD_FOLDER").len(), 1);
    // This one belongs to the package.
    assert_eq!(of("ACMEPAY_MODE"), SILENT);
    assert_eq!(of("SHOP_KEY"), SILENT);
}

#[test]
fn another_word_on_a_page_with_one_name() {
    let of = |name: &str, example: &str| {
        let page = format!("# Shop\n\nSet these:\n\n- `{name}`: where it is\n");
        found(&[
            (
                "app/a.py",
                "import os\na = os.environ['DATABASE_URL']\nb = os.environ['SHOP_KEY']\n",
            ),
            (".env.example", example),
            ("README.md", &page),
        ])
    };
    for example in ["DATABASE_URL=a\nSHOP_KEY=a\n", "SHOP_KEY=a\n"] {
        let said = of("DB_URL", example);
        assert!(said.iter().any(|l| l.contains("README.md:5")), "{said:#?}");
        // One of them is in the example, so it is not sure that the page is wrong.
        let is_certain = said[0].starts_with("other name: DATABASE_URL");
        assert_eq!(is_certain, !example.contains("DATABASE"), "{said:#?}");
    }
    assert_eq!(of("DATABASE_URL", "DATABASE_URL=a\nSHOP_KEY=a\n"), SILENT);
    // Maybe for another program. The page is the app's own, so the name has its line and no more.
    let other = of("OTHER_TOOL_HOME", "DATABASE_URL=a\nSHOP_KEY=a\n");
    assert_eq!(
        other,
        ["Worth knowing (1): a page lists it, and no file we read uses it, in README.md:5."]
    );
}

/// The code reads `new` under the old name, which the example still has.
const RENAMED: [(&str, &str); 7] = [
    ("app/a.py", "import os\nQUEUE_HOST = os.environ['NEW']\ngo(QUEUE_HOST)\n"),
    ("app/a.py", "import os\nCONFIG = {'QUEUE_HOST': os.environ['NEW']}\ngo(CONFIG['QUEUE_HOST'])\n"),
    ("app/a.py", "import os\napp.config['QUEUE_HOST'] = os.environ['NEW']\ngo(app.config['QUEUE_HOST'], app.config.get('QUEUE_HOST'))\n"),
    ("app/a.py", "import os\nset(QUEUE_HOST=os.environ['NEW'])\ngo(settings.QUEUE_HOST)\n"),
    ("src/a.ts", "export const env = { QUEUE_HOST: process.env.NEW! };\ngo(env.QUEUE_HOST);"),
    ("src/a.ts", "const config = {\n  QUEUE_HOST: must(process.env.NEW!),\n};\ngo(config.QUEUE_HOST, config['QUEUE_HOST']);"),
    ("src/a.ts", "export const QUEUE_HOST = process.env.NEW!;\ngo(QUEUE_HOST);"),
];

#[test]
fn a_setting_that_is_renamed_in_the_code_only() {
    for (path, code) in RENAMED {
        let of = |name: &str| {
            found(&[
                (path, &code.replace("NEW", name)),
                (".env.example", "QUEUE_HOST=a\n"),
            ])
        };
        assert_eq!(of("QUEUE_HOST"), SILENT, "{code}");
        let said = of("QUEUE_HOSTS");
        assert!(
            said.first()
                .is_some_and(|l| l.starts_with("other name: QUEUE_HOSTS")),
            "{code}: {said:#?}"
        );
        let said = of("BROKER_ADDRESS");
        assert!(
            said.iter().any(|l| l.contains(".env.example:1")),
            "{code}: {said:#?}"
        );
    }
}

#[test]
fn an_old_name_that_is_still_asked_for() {
    for more in [
        "b = secret('QUEUE_HOST')",
        "b = os.environ.get('QUEUE_HOST')",
        "b = load(['QUEUE_HOST'])",
    ] {
        let code = format!("import os\nQUEUE_HOST = os.environ['QUEUE_HOSTS']\n{more}\n");
        let said = found(&[("app/a.py", &code), (".env.example", "QUEUE_HOST=a\n")]);
        assert!(
            said.iter().all(|l| !l.starts_with("other name")),
            "{more}: {said:#?}"
        );
    }
}

#[test]
fn a_script_beside_the_app_that_somebody_runs_by_hand() {
    let of = |path: &str| {
        let code = "import os\nBASE = os.environ['SHOP_TRIAL_URL']\n";
        let files = [("shop/a.py", CODE), (".env.example", EXAMPLE), (path, code)];
        lines(&compared(&files))
    };
    let missing = |said: &[String]| said.iter().any(|line| line.starts_with("missing"));
    for path in [
        "e2e_workflows.py",
        "demo_sdk.py",
        "tools_demo.py",
        "smoke.py",
        "shop/bench_api.py",
    ] {
        assert!(!missing(&of(path)), "{path}");
    }
    for path in ["workflows.py", "shop/orders.py", "shop/democracy.py"] {
        assert!(missing(&of(path)), "{path}");
    }
}

/// The place of a name in a file that starts the app or on a page is said, if nothing else is.
fn is_said(files: &[(&str, &str)], place: &str) -> bool {
    let all = compared(files);
    let notes = all.notes().into_iter().map(|n| n.line());
    let certain = lines(&all)
        .into_iter()
        .filter(|line| line.starts_with("other"));
    notes.chain(certain).any(|line| line.contains(place))
}

#[test]
fn a_name_on_a_page_like_one_that_the_code_uses_is_said() {
    // The code reads both settings through a function of a package, and hides one more.
    let code = "from kit.env import env\na = env('SHOP_ADMIN_PASSWORD', default='')\nb = env(f'SHOP_{key}')\n";
    let of = |name: &str| {
        let page = format!("# Shop\n\n- `{name}`: the password. It starts `{name}` things.\n");
        let files = [
            ("shop/a.py", code),
            ("README.md", page.as_str()),
            (".env.example", "SHOP_ADMIN_PASSWORD=a\n"),
        ];
        is_said(&files, "README.md:3")
    };
    for wrong in [
        "SHOP_PASSWORD_ADMIN",
        "SHOP_PASSWORD",
        "SHOP_ADMIN_PASWORD",
        "OTHER_TOOL_HOME",
        // The code may make this one, and nobody can tell.
        "SHOP_COLOURS",
    ] {
        assert!(of(wrong), "{wrong}");
    }
    assert!(!of("SHOP_ADMIN_PASSWORD"));
}

#[test]
fn a_name_for_a_program_like_one_that_the_code_uses_is_said() {
    let code = "def load(env):\n    return {'url': env.get('SHOP_REDIS_URL'), 'key': env['SHOP_KEY'], 'db': env['SHOP_DATABASE_URL']}\nall = f'SHOP_{x}'\n";
    let of = |name: &str| {
        let web = format!("services:\n  web:\n    build: .\n    environment:\n      SHOP_KEY: a\n      SHOP_DATABASE_URL: a\n      {name}: ${{{name}:-a}}\n");
        let files = [
            ("shop/a.py", code),
            ("Dockerfile", "FROM python"),
            ("compose.yml", web.as_str()),
        ];
        is_said(&files, "compose.yml:7")
    };
    for wrong in ["SHOP_URL", "REDIS_SHOP_URL", "SHOP_REDS_URL"] {
        assert!(of(wrong), "{wrong}");
    }
    assert!(!of("SHOP_REDIS_URL"));
}

#[test]
fn one_wrong_letter_in_what_any_image_is_given() {
    let code = "import os\na = os.environ.get('QUEUE_HOST', 'a')\nb = os.environ.get('POSTGRES_DB', 'a')\n";
    let of = |image: &str, name: &str| {
        let web =
            format!("services:\n  one:\n    image: {image}\n    environment:\n      {name}: a\n");
        found(&[("shop/a.py", code), ("compose.yml", &web)])
    };
    for image in ["somebody/things:1", "postgres:16"] {
        assert_eq!(of(image, "QUEUE_HSOT").len(), 1, "{image}");
        assert_eq!(of(image, "POSTRES_DB").len(), 1, "{image}");
        // Names of others are theirs.
        for right in [
            "QUEUE_HOST",
            "POSTGRES_DB",
            "POSTGRES_USER",
            "QUEUE_MODE",
            "HOST_QUEUE",
        ] {
            assert_eq!(of(image, right), SILENT, "{image} {right}");
        }
    }
    let docker = "FROM python:3\nENV QUEUE_HSOT=a\nCMD uvicorn main:app\n";
    assert_eq!(
        found(&[("docker/a.py", code), ("docker/Dockerfile", docker)]).len(),
        1
    );
}

#[test]
fn more_places_that_give_a_name_with_a_mistake() {
    let code =
        "import os\na = os.environ.get('QUEUE_HOST', 'a')\nb = os.environ.get('QUEUE_KEY', 'a')\n";
    let web = "services:\n  web:\n    build: .\n    environment:\n      NAME: a\n";
    let args = "services:\n  web:\n    build:\n      context: .\n      args:\n        NAME: a\n";
    let list = "services:\n  web:\n    build:\n      context: .\n      args:\n        - NAME=a\n";
    let page = "# Queue\n\n| Name | What |\n|---|---|\n| `NAME` | where it is |\n| `QUEUE_KEY` | the key |\n";
    let docker = "FROM python:3 AS base\nENV NAME=/a\nFROM base\nCMD python a.py\n";
    for (path, text) in [
        ("docker-compose-local.yml", web),
        ("docker-compose_gpu.yaml", web),
        ("compose-cli.yml", web),
        ("compose.yml", args),
        ("compose.yml", list),
        ("README.md", page),
        ("Dockerfile", docker),
    ] {
        let of = |name: &str| {
            let text = text.replace("NAME", name);
            let docker = (
                "Dockerfile",
                "FROM python:3\nARG QUEUE_HOST\nENV QUEUE_HOST=$QUEUE_HOST\nCMD python a.py\n",
            );
            let mut files = vec![("app/a.py", code), (path, text.as_str())];
            files.extend((path != "Dockerfile").then_some(docker));
            found(&files)
        };
        for wrong in ["QUEUE_HSOT", "QUEUEHOST"] {
            assert_eq!(of(wrong).len(), 1, "{path} {wrong}: {:#?}", of(wrong));
        }
        assert_eq!(of("QUEUE_HOST"), SILENT, "{path}");
        for right in ["TITLE", "QUEUE"] {
            let said = of(right);
            assert!(
                said.iter().all(|l| l.starts_with("Worth knowing (1)")),
                "{path}: {said:#?}"
            );
        }
    }
}

#[test]
fn an_image_of_the_app_itself_reads_nothing_else() {
    let code = "import os\na = os.environ.get('SHOP_HTTP_PORT', 'a')\nb = os.environ.get('SHOP_KEY', 'a')\n";
    let web = |image: &str| format!("services:\n  web:\n    image: {image}\n    env_file: .env\n");
    let project = "[project]\nname = \"acme-shop\"\n";
    let of = |image: &str| {
        let page = "# Shop\n\n| Name | What |\n|---|---|\n| `SHOP_PORT` | where |\n| `SHOP_KEY` | the key |\n| `OTHER_TOOL_HOME` | a |\n";
        let files = [
            ("app/a.py", code),
            ("pyproject.toml", project),
            ("compose.yml", &web(image)),
            ("README.md", page),
            ("Dockerfile", "FROM python"),
        ];
        found(&files)
    };
    let said = of("acme/acme-shop:3");
    // One for the port, and the line for what the page lists of another program.
    assert_eq!(said.len(), 2, "{said:#?}");
    assert!(said[0].contains("SHOP_HTTP_PORT"), "{said:#?}");
}

/// Code that reads `NEW` and still says the old name to a person.
const TOLD: [(&str, &str); 6] = [
    ("app/a.py", "import os\n# QUEUE_HOST says where\na = os.environ['NEW']\n"),
    ("app/a.py", "\"\"\"The queue.\n\nQUEUE_HOST: where it is\n\"\"\"\nimport os\na = os.environ['NEW']\n"),
    ("app/a.py", "import os\na = os.environ['NEW']\nif not a:\n    raise ValueError(f\"Set QUEUE_HOST, not {a}\")\n"),
    ("app/a.py", "from pydantic_settings import BaseSettings\nfrom pydantic import Field\nclass Settings(BaseSettings):\n    host: str = Field(alias='NEW', description='The QUEUE_HOST of it')\n"),
    ("src/a.ts", "// QUEUE_HOST says where\nconst a = process.env.NEW!;\ngo(a);"),
    ("src/a.ts", "const a = process.env.NEW;\nif (!a) throw new Error(`QUEUE_HOST is ${a} missing`);"),
];

#[test]
fn a_sentence_about_the_old_name_uses_nothing() {
    for (path, code) in TOLD {
        let of = |name: &str| {
            let code = code.replace("NEW", name);
            found(&[(path, &code), (".env.example", "QUEUE_HOST=a\n")])
        };
        assert_eq!(of("QUEUE_HOST"), SILENT, "{code}");
        for wrong in ["QUEUE_HSOT", "QUEUE_MAIN_HOST"] {
            let said = of(wrong);
            assert!(
                said.first().is_some_and(|l| l.starts_with("other name: ")),
                "{code} {wrong}: {said:#?}"
            );
        }
        let said = of("BROKER");
        assert!(
            said.iter().any(|l| l.contains(".env.example:1")),
            "{code}: {said:#?}"
        );
    }
}

#[test]
fn a_command_in_a_text_uses_the_name() {
    for (path, more) in [
        ("app/a.py", "run('docker run -e QUEUE_HOST acme/queue')"),
        ("app/a.py", "run('echo $QUEUE_HOST and more')"),
        ("app/a.py", "run(\"\"\"\necho ${QUEUE_HOST}\n\"\"\")"),
        ("app/a.py", "write('''\nQUEUE_HOST=a\n''')"),
        ("app/a.py", "run('QUEUE_HOST=a python b.py')"),
        ("src/b.ts", "run(`echo \\${QUEUE_HOST} now`);"),
        ("src/b.ts", "run('echo $QUEUE_HOST now');"),
    ] {
        let read = "import os\na = os.environ['QUEUE_MAIN_HOST']\n";
        let files = [
            ("app/r.py", read),
            (path, more),
            (".env.example", "QUEUE_HOST=a\n"),
        ];
        let said = found(&files);
        assert!(
            said.iter().all(|l| !l.starts_with("other name")),
            "{more}: {said:#?}"
        );
    }
}

/// The line about two names that are both in the code.
const BOTH: &str = "another place names a similar setting, and the code writes both names";

#[test]
fn a_name_like_one_that_the_code_only_writes_is_left_to_a_person() {
    let example = (".env.example", "QUEUE_HOST=a\nQUEUE_KEY=a\n");
    for more in [
        ("app/b.py", "KEPT = ['QUEUE_HOST', 'QUEUE_KEY']\n"),
        ("app/b.py", "import os\nos.system('echo $QUEUE_HOST')\n"),
    ] {
        for wrong in ["HOST_QUEUE", "QUEUE_MAIN_HOST"] {
            // A page has the name too, so somebody may mean it.
            let page = format!("The other one is {wrong}.\n");
            let page = ("notes.txt", page.as_str());
            let code = format!(
                "import os\na = os.environ.get('{wrong}', 'a')\nb = os.environ.get('QUEUE_KEY')\n"
            );
            let said = found(&[("app/a.py", &code), more, example, page]);
            assert!(
                said.iter().any(|l| l.contains(BOTH)),
                "{more:?} {wrong}: {said:#?}"
            );
            assert!(
                said.iter()
                    .any(|l| l.contains("app/a.py:2") && l.contains(".env.example:1")),
                "{said:#?}"
            );
        }
    }
}

#[test]
fn two_settings_that_the_code_reads() {
    let of = |name: &str, example: &str| {
        let code = format!(
            "import os\na = os.environ.get('{name}', 'a')\nb = os.environ.get('QUEUE_HOST', 'a')\n"
        );
        let said = found(&[("app/a.py", &code), (".env.example", example)]);
        said.iter().filter(|l| l.contains(BOTH)).count()
    };
    // Nobody has two settings that differ in one letter.
    assert_ne!(of("QUEUE_HSOT", "QUEUE_HOST=a\n"), 0);
    assert_eq!(of("QUEUE_MAIN_HOST", "QUEUE_HOST=a\n"), 0);
    assert_eq!(of("QUEUE_HSOT", "QUEUE_HOST=a\nQUEUE_HSOT=a\n"), 0);
    assert_eq!(of("QUEUE_HOST", "QUEUE_HOST=a\n"), 0);
}

/// Places that name `QUEUE_HOST` and use nothing.
const NO_USE: [(&str, &str); 12] = [
    ("tests/test_a.py", "def test_a(monkeypatch):\n    monkeypatch.setenv('QUEUE_HOST', 'a')\n    monkeypatch.delenv('QUEUE_HOST', raising=False)\n"),
    ("tests/test_a.py", "@patch.dict(os.environ, {'QUEUE_HOST': 'a'})\ndef test_a():\n    os.environ['QUEUE_HOST'] = 'a'\n"),
    ("src/a.test.ts", "it('a', () => { process.env.QUEUE_HOST = 'a'; delete process.env.QUEUE_HOST; });"),
    ("app/start.py", "def go(env):\n    env['QUEUE_HOST'] = ask()\n    env.pop('QUEUE_HOST', None)\n"),
    ("app/start.py", "def go():\n    set_secret(\"QUEUE_HOST\", ask())\n"),
    ("setup.mjs", "setVar(\"QUEUE_HOST\", a);\ntext = setEnv(text, 'QUEUE_HOST', b);"),
    ("app/b.py", "def go():\n    \"\"\"Text.\n\n    ``QUEUE_HOST=a`` says where.\n    \"\"\"\n"),
    (".gitignore", "# no real QUEUE_HOST here\n.env\n"),
    ("server.json", "{\"env\": [{\"name\": \"QUEUE_HOST\", \"isRequired\": true}]}"),
    ("mcp.json.example", "{\"mcpServers\": {\"a\": {\"env\": {\"QUEUE_HOST\": \"a\"}}}}"),
    (".app-config.example.json", "{\"mcpServers\": {\"a\": {\"env\": {\"QUEUE_HOST\": \"${QUEUE_HOST}\"}}}}"),
    ("run.ps1", "@\"\nQUEUE_HOST=a\n\"@ | Set-Content .env\n"),
];

#[test]
fn a_place_that_only_sets_a_name_doesnt_use_it() {
    for (path, text) in NO_USE {
        let of = |name: &str| {
            let code = format!("import os\na = os.environ.get('{name}', 'a')\n");
            found(&[
                ("app/a.py", &code),
                (path, text),
                (".env.example", "QUEUE_HOST=a\n"),
            ])
        };
        assert_eq!(of("QUEUE_HOST"), SILENT, "{path}");
        let said = of("QUEUE_MAIN_HOST");
        assert!(
            said[0].starts_with("other name: "),
            "{path} {text}: {said:#?}"
        );
    }
}

#[test]
fn one_wrong_letter_in_the_code_beside_the_right_name() {
    let example = (
        ".env.example",
        "QUEUE_TOKEN=a\nQUEUE_KEY=a\nQUEUE_MODEL=a\nQUEUE_USER_NAME=a\n",
    );
    let right = [
        ("app/b.py", "KEPT = ['QUEUE_TOKEN', 'QUEUE_MODEL', 'QUEUE_USER_NAME']\n"),
        ("app/b.py", "import os\nb = os.environ['QUEUE_TOKEN'], os.environ['QUEUE_MODEL'], os.environ['QUEUE_USER_NAME']\n"),
    ];
    for other in right {
        let of = |code: &str| {
            let said = found(&[("app/a.py", code), other, example]);
            said.into_iter().find(|l| l.starts_with("other name: "))
        };
        let read = |name: &str| format!("import os\na = os.environ.get('{name}', 'a')\n");
        assert_eq!(
            of(&read("QUEUE_TOKN")).as_deref(),
            Some("other name: QUEUE_TOKN @ app/a.py:2 and QUEUE_TOKEN @ .env.example:1")
        );
        // `mode` is a word of its own, and here the code has it.
        assert_eq!(of(&format!("{}mode = a\n", read("QUEUE_MODE"))), None);
        // The same words, and no other file has them parted so.
        assert_eq!(
            of(&read("QUEUE_USERNAME")).as_deref(),
            Some("other name: QUEUE_USERNAME @ app/a.py:2 and QUEUE_USER_NAME @ .env.example:4")
        );
        assert_eq!(of(&read("QUEUE_MAIN_TOKEN")), None);
        // The old name is asked for on purpose.
        let both = "import os\na = os.environ.get('QUEUE_TOKEN') or os.environ.get('QUEUE_TOKN')\n";
        assert_eq!(of(both), None);
    }
}

#[test]
fn the_words_about_a_slip_beside_the_right_name() {
    let code = "import os\na = os.environ.get('QUEUE_TOKN', 'a')\n";
    let of = |more: &str| {
        let all = compared(&[
            ("app/a.py", code),
            ("app/b.py", more),
            (".env.example", "QUEUE_TOKEN=a\n"),
        ]);
        all.other_names[0].words()
    };
    assert_eq!(
        of("KEPT = ['QUEUE_TOKEN']\n"),
        "the example file names another spelling, and nothing we read sets this one"
    );
    assert_eq!(
        of(""),
        "the example file names another spelling, and no file we read uses it"
    );
}

#[test]
fn letters_of_other_languages_beside_a_name() {
    let example = (".env.example", "QUEUE_HOST=a\n");
    for text in [
        "# 한글(QUEUE_HOST)·QUEUE_HOST\n",
        "a = '한글(QUEUE_HOST)'\n",
        "a = 'é\"QUEUE_HOST\"é', é(\"QUEUE_HOST\")\n",
        "é.éset(\"QUEUE_HOST\")\n",
    ] {
        let code = format!("import os\na = os.environ.get('QUEUE_HOTS', 'a')\n{text}");
        for path in [
            "app/a.py",
            "app/b.rb",
            "app/c.md",
            "app/d.yml",
            "app/e.json",
            "app/f.sh",
        ] {
            let read = "import os\na = os.environ.get('QUEUE_HOTS', 'a')\n";
            compared(&[("app/r.py", read), (path, &code), example]);
        }
    }
}

#[test]
fn a_test_that_only_gives_a_name_keeps_no_pair_apart() {
    let code = "import os\na = os.environ.get('QUEUE_MAIN_HOST', 'a')\n";
    let example = (".env.example", "QUEUE_HOST=a\n");
    let of = |test: &str| {
        let said = found(&[("app/a.py", code), ("tests/test_a.py", test), example]);
        said.iter()
            .any(|l| l.starts_with("other name: QUEUE_MAIN_HOST"))
    };
    for test in [
        "def test_a(m):\n    run(env={'QUEUE_HOST': 'a'})\n",
        "NAMES = ['QUEUE_HOST']\n",
        "def test_a():\n    with pytest.raises(E, match='QUEUE_HOST'):\n        go()\n",
        "import os\ndef test_a(m):\n    m.setenv('QUEUE_HOST', 'a')\n    assert os.environ['QUEUE_HOST'] == 'a'\n",
    ] {
        assert!(of(test), "{test}");
    }
    // The test runs with what a person sets for it.
    for test in [
        "import os\nHOST = os.environ['QUEUE_HOST']\n",
        "import os\nHOST = os.getenv('QUEUE_HOST')\n",
        "import os\nif 'QUEUE_HOST' not in os.environ:\n    skip()\n",
    ] {
        assert!(!of(test), "{test}");
    }
}

//! What apps that nobody had looked at before showed: names that both sides mean.

use super::*;

fn certain(files: &[(&str, &str)]) -> Vec<String> {
    let found = compared(files);
    let sure = found.other_names.iter().filter(|o| !o.is_held());
    let pairs = sure.map(|o| format!("{} for {}", o.read.as_str(), o.set.as_str()));
    let missing = found.missing.iter().map(|m| m.name.as_str().to_string());
    pairs.chain(missing).collect()
}

const CODE: &str = "import os\na = os.environ['SHOP_URL']\nb = os.getenv('SHOP_AUTH_PORT')\n";

#[test]
fn a_program_that_gets_the_value_of_the_setting_under_another_name() {
    let of = |value: &str| {
        let line = format!("AUTH_PORT={value}");
        let compose = format!(
            "services:\n  auth:\n    build: .\n    environment:\n      - SHOP_URL=a\n      - {line}\n"
        );
        certain(&[
            ("app/a.py", CODE),
            (
                "Dockerfile",
                "FROM python:3.12\nCOPY . .\nCMD python app/a.py\n",
            ),
            ("compose.yml", &compose),
        ])
    };
    assert_eq!(of("8030"), ["SHOP_AUTH_PORT for AUTH_PORT"]);
    assert!(of("${SHOP_AUTH_PORT:-8030}").is_empty());
    assert!(of("$SHOP_AUTH_PORT").is_empty());
    assert_eq!(of("${OTHER_PORT}"), ["SHOP_AUTH_PORT for AUTH_PORT"]);
}

#[test]
fn a_word_of_code_that_asks_for_no_setting() {
    let of = |line: &str| {
        let code = format!("import os\na = os.environ['SHOP_URL']\n{line}\n");
        let example = (".env.example", "SHOP_URL=\nSHOP_PROXY_URLS=\n");
        certain(&[("app/a.py", &code), example])
    };
    let said = ["SHOP_PROXY_URL for SHOP_PROXY_URLS"];
    assert_eq!(of("b = conf('SHOP_PROXY_URL')"), said);
    // A wrong letter is seen by a text for people as well.
    let text = "\"\"\"\n{\n  'SHOP_PRXY_URLS': 'a',\n}\n\"\"\"";
    assert_eq!(of(text), ["SHOP_PRXY_URLS for SHOP_PROXY_URLS"]);
    // A text for people, and what a program gets that this one starts.
    assert!(of("\"\"\"\n{\n  'SHOP_PROXY_URL': 'a',\n}\n\"\"\"").is_empty());
    assert!(of("env.append({'name': 'SHOP_PROXY_URL', 'value': b})").is_empty());
    // The text says it, and the code asks for it too.
    assert_eq!(
        of("\"\"\"\n'SHOP_PROXY_URL'\n\"\"\"\nb = conf('SHOP_PROXY_URL')"),
        said
    );
}

#[test]
fn a_database_in_an_image_of_somebody() {
    let of = |image: &str| {
        let code = "import os\na = os.environ['SHOP_URL']\nb = os.getenv('POSTGRES_DATABASE')\n";
        let compose = format!(
            "services:\n  db:\n    image: {image}\n    environment:\n      POSTGRES_DB: a\n  web:\n    build: .\n    environment:\n      SHOP_URL: a\n"
        );
        certain(&[("app/a.py", code), ("compose.yml", &compose)])
    };
    assert!(of("timescale/timescaledb-ha:pg14").is_empty());
    assert!(of("docker.io/supabase/postgres:15").is_empty());
}

#[test]
fn a_script_that_tells_what_to_set() {
    let of = |head: &str| {
        let code = format!(
            "{head}\nconst key = process.env.SHOP_USER;\nif (!key) throw new Error('no');\n"
        );
        let files = [
            ("tasks/add.js", code.as_str()),
            ("tasks/b.js", "go(process.env.SHOP_URL);"),
            (".env.example", "SHOP_URL=\n"),
        ];
        certain(&files)
    };
    assert_eq!(of("// Adds a user."), ["SHOP_USER"]);
    assert!(of("// SHOP_USER=ada node tasks/add.js").is_empty());
    assert!(of("/*\n *   $env:SHOP_USER=...; node tasks/add.js\n */").is_empty());
    assert_eq!(of("// Needs SHOP_USER."), ["SHOP_USER"]);
}

#[test]
fn a_name_that_stands_in_the_middle_of_a_longer_one() {
    let of = |line: &str, longer: &str| {
        let code = format!("import os\na = os.environ['SHOP_URL']\n{line}\n");
        let example = format!("SHOP_URL=\n{longer}=\n");
        certain(&[("app/a.py", &code), (".env.example", &example)])
    };
    // The key of a table, and a setting for how long a token is good.
    for line in [
        "b = conf.get('ACCESS_TOKEN')",
        "b = os.getenv('ACCESS_TOKEN')",
    ] {
        assert!(of(line, "JWT_ACCESS_TOKEN_LIFETIME").is_empty(), "{line}");
    }
    let read = "b = os.getenv('ACCESS_TOKEN')";
    assert_eq!(of(read, "SHOP_ACCESS_TOKEN").len(), 1);
}

#[test]
fn a_line_that_ends_in_letters_of_another_alphabet() {
    let script = "echo \"查看状态: $SHOP_AUTH_PORT\"\necho \"é=${SHOP_AUTH_PORT}\"\nAUTH_PORT=$é\n";
    let files = [("app/a.py", CODE), ("run.sh", script)];
    assert!(certain(&files).is_empty());
}

#[test]
fn a_wrong_name_that_the_code_sets_and_asks_for() {
    let of = |name: &str| {
        let code = format!(
            "import os\na = os.environ['SHOP_URL']\nif key:\n    os.environ['{name}'] = key\nb = os.getenv('{name}')\n"
        );
        let example = (".env.example", "SHOP_URL=\nSHOP_MAIL_KEY=\n");
        let page = ("README.md", "Set `SHOP_MAIL_KEY` first.\n");
        certain(&[("app/a.py", &code), example, page])
    };
    assert_eq!(of("SHOP_KEY_MAIL"), ["SHOP_KEY_MAIL for SHOP_MAIL_KEY"]);
    assert!(of("SHOP_MAIL_KEY").is_empty());
    assert!(of("SHOP_MAIL_CACHE").is_empty());
}

#[test]
fn a_piece_of_a_page_that_stands_in_a_file() {
    let of = |path: &str| {
        let code = "import os\nassert os.getenv('SHOP_KEY'), 'no'\n";
        let app = ("app/a.py", "import os\na = os.environ['SHOP_URL']\n");
        certain(&[app, (path, code), (".env.example", "SHOP_URL=\n")])
    };
    assert_eq!(of("app/b.py"), ["SHOP_KEY"]);
    assert!(of("snippets/readme/snippet-03.py").is_empty());
}

#[test]
fn a_slip_in_the_first_word_that_a_package_has_too() {
    let of = |name: &str, right: &str, package: &str| {
        let code = format!(
            "import os\nimport {package}\na = os.environ['SHOP_URL']\nb = os.getenv('{name}')\n"
        );
        let example = format!("SHOP_URL=\n{right}=\n");
        let needs = format!("{package}\n");
        certain(&[
            ("app/a.py", &code),
            (".env.example", &example),
            ("requirements.txt", &needs),
        ])
    };
    for name in ["GILAB_URL", "GITTLAB_URL", "GTILAB_URL"] {
        assert_eq!(of(name, "GITLAB_URL", "gitlab").len(), 1, "{name}");
    }
    assert!(of("GITLAB_URL", "GITLAB_URL", "gitlab").is_empty());
    // Two words that somebody means, and a short one.
    assert!(of("MODAL_ID", "MODEL_ID", "model").is_empty());
    assert!(of("GEOSERVE_URL", "GEOSERVER_URL", "geoserver").is_empty());
    assert!(of("NEN_URL", "NEON_URL", "neon").is_empty());
}

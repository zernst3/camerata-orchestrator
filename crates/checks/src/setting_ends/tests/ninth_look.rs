//! What the looks between the first two markers showed: who opens the file behind `NAME_FILE`, what an
//! image of a language holds, and the names that the system itself reads.

use super::{compared, lines};

const EXAMPLE: (&str, &str) = (".env.example", "SHOP_URL=a\nSHOP_KEY=a\nMAIL_API_KEY=a\n");
const CODE: &str = "import os\na = os.environ['SHOP_URL'], os.environ['SHOP_KEY']\nb = os.environ['MAIL_API_KEY']\n";
const DOCKER: (&str, &str) = (
    "Dockerfile",
    "FROM python:3.12\nCOPY . /app\nENTRYPOINT [\"/app/start.sh\"]\n",
);

fn web(names: &str) -> String {
    format!("services:\n  web:\n    build: .\n    environment:\n      SHOP_URL: a\n      SHOP_KEY: a\n{names}")
}

/// The certain rows, and whether a line names the place where the app is started.
fn said(files: &[(&str, &str)]) -> (usize, bool) {
    let found = compared(files);
    let certain = found.other_names.iter().filter(|o| !o.is_held()).count();
    let mut notes = found.notes().into_iter().map(|n| n.line());
    let mut all = lines(&found).into_iter().filter(|l| l.starts_with("other"));
    let is_named = |l: String| l.contains("compose.yml:7");
    (certain, notes.any(is_named) || all.any(is_named))
}

fn with_file(more: &[(&str, &str)]) -> (usize, bool) {
    let compose = web("      MAIL_API_KEY_FILE: /run/secrets/a\n");
    let mut files = vec![EXAMPLE, DOCKER, ("compose.yml", compose.as_str())];
    if !more.iter().any(|(path, _)| *path == "app/a.py") {
        files.push(("app/a.py", CODE));
    }
    files.extend(more);
    said(&files)
}

const LOCAL: &str = "#!/bin/sh\nfrom_file() {\n  local f=\"$1_FILE\"\n  eval \"p=\\${$f}\"\n  [ -n \"$p\" ] && export \"$1=$(cat \"$p\")\"\n}\n";
const FILE_ENV: &str = "#!/bin/bash\nfile_env() {\n  local var=\"$1\"\n  local fileVar=\"${var}_FILE\"\n  export \"$var\"=\"$(< \"${!fileVar}\")\"\n}\n";

#[test]
fn a_name_of_a_file_that_something_opens() {
    let python = |line: &str| format!("{CODE}{line}");
    let ends = [
        "for k in list(os.environ):\n    if k.lower().endswith('_file'):\n        os.environ[k[:-5]] = open(os.environ[k]).read()\n",
        "for k in list(os.environ):\n    if k.endswith('FILE'):\n        os.environ[k[:-5]] = open(os.environ[k]).read()\n",
        "def secret(name):\n    return open(os.environ[name + '_FILE']).read()\nc = secret('MAIL_API_KEY')\n",
        "def secret(name):\n    return open(os.environ[f'{name}_FILE']).read()\nc = secret('MAIL_API_KEY')\n",
        "import environ\nenv = environ.FileAwareEnv()\nc = env('MAIL_API_KEY')\n",
    ];
    for code in ends.map(python) {
        assert_eq!(with_file(&[("app/a.py", &code)]).0, 0, "{code}");
    }
    for start in [
        format!("{LOCAL}from_file MAIL_API_KEY\nexec python app/a.py\n"),
        format!("{FILE_ENV}file_env MAIL_API_KEY\nexec python app/a.py\n"),
        format!("{FILE_ENV}for name in SHOP_KEY MAIL_API_KEY; do file_env $name; done\n"),
    ] {
        assert_eq!(with_file(&[("start.sh", &start)]).0, 0, "{start}");
    }
}

#[test]
fn a_name_of_a_file_that_nothing_opens() {
    assert_eq!(with_file(&[]), (1, true));
    // Only a person is told of it.
    let remark = "#!/bin/sh\n# Secrets may come as _FILE one day.\nexec python app/a.py\n";
    assert_eq!(with_file(&[("start.sh", remark)]), (1, true));
    let code = format!("{CODE}# a name with _FILE at its end\n");
    assert_eq!(with_file(&[("app/a.py", &code)]), (1, true));
    // The script does it for another setting, so this one is likely forgotten.
    for start in [LOCAL, FILE_ENV] {
        let call = match start == LOCAL {
            true => "from_file SHOP_KEY",
            false => "file_env SHOP_KEY",
        };
        let start = format!("{start}{call}\nexec python app/a.py\n");
        let (_, is_named) = with_file(&[("start.sh", &start)]);
        assert!(is_named, "{start}");
    }
    // The script belongs to the image of the database.
    let start = format!("{FILE_ENV}file_env MAIL_API_KEY\n");
    let store = ("store/Dockerfile", "FROM postgres:16\nCOPY start.sh /\n");
    let (_, is_named) = with_file(&[("store/start.sh", &start), store]);
    assert!(is_named);
}

#[test]
fn an_image_of_a_language_with_a_program_of_somebody_else() {
    let of = |docker: &str, relay: &str| {
        let compose = format!(
            "{}  relay:\n    build: ./relay\n{relay}    environment:\n      MAIL_KEY: a\n",
            web("")
        );
        let files = [
            EXAMPLE,
            DOCKER,
            ("app/a.py", CODE),
            ("relay/Dockerfile", docker),
            ("compose.yml", &compose),
        ];
        said(&files).0
    };
    for docker in [
        "FROM python:3.12\nRUN pip install some-relay\nCMD [\"some-relay\"]\n",
        "FROM node:22\nRUN npm install -g some-relay\nCMD [\"some-relay\"]\n",
    ] {
        assert_eq!(of(docker, ""), 0, "{docker}");
        // The code comes in while it runs.
        let sees = "    volumes:\n      - .:/app\n";
        assert_eq!(of(docker, sees), 1, "{docker}");
    }
    let one = |docker: &str| {
        let files = [EXAMPLE, ("app/a.py", CODE), ("Dockerfile", docker)];
        let found = compared(&files);
        found.other_names.iter().filter(|o| !o.is_held()).count()
    };
    let own = "FROM python:3.12\nCOPY . /app\nENV SHOP_URL=a MAIL_KEY=a\nCMD python app/a.py\n";
    assert_eq!(one(own), 1);
    let agent = own.replace("ENV", "COPY --from=acme/agent:1 /agent /agent\nENV");
    assert_eq!(one(&agent), 0);
    let uv = own.replace("ENV", "COPY --from=ghcr.io/astral-sh/uv:1 /uv /uv\nENV");
    assert_eq!(one(&uv), 1);
}

#[test]
fn a_name_that_the_system_reads_itself() {
    let of = |own: &str, system: &str| {
        let code = format!("import os\na = os.environ['SHOP_URL'], os.environ['SHOP_KEY']\nb = os.environ.get('{own}', '')\n");
        let example = format!("SHOP_URL=a\nSHOP_KEY=a\n{system}=a\n");
        let in_example = [("app/a.py", code.as_str()), (".env.example", &example)];
        let compose = web(&format!("      {system}: a\n"));
        let right = format!("SHOP_URL=a\nSHOP_KEY=a\n{own}=a\n");
        let started = [
            ("app/a.py", code.as_str()),
            (".env.example", &right),
            DOCKER,
            ("compose.yml", &compose),
        ];
        [said(&in_example).0, said(&started).0]
    };
    for (own, system) in [
        ("SSL_CERT", "SSL_CERT_FILE"),
        ("HTTP_PROXY_URL", "HTTP_PROXY"),
        ("PYTHON_PATH", "PYTHONPATH"),
        ("CA_BUNDLE", "REQUESTS_CA_BUNDLE"),
    ] {
        assert_eq!(of(own, system), [0, 0], "{own} {system}");
    }
    // One that no system has.
    assert_eq!(of("SSL_CERT", "SSL_CERT_BODY"), [1, 1]);
}

#[test]
fn a_word_that_only_begins_like_a_read() {
    let of = |line: &str| {
        let code =
            format!("import os\na = os.environ['SHOP_URL'], os.environ['SHOP_KEY']\n{line}\n");
        let example = "SHOP_URL=a\nSHOP_KEY=a\nSHOP_COLOURS=a\n";
        let files = [("app/a.py", code.as_str()), (".env.example", example)];
        let notes = compared(&files).notes().into_iter().map(|n| n.line());
        notes.collect::<Vec<_>>().join("\n")
    };
    let unused = "no file we read uses it";
    let made = "puts the name together while it runs";
    assert!(of("print('State of environment', a.upper())").contains(unused));
    assert!(of("b = os.environ[a.upper()]").contains(made));
    // In a built file everything stands in one line.
    let far = format!("c = a.upper(); {} b = os.environ[a]", "d = 1; ".repeat(100));
    assert!(of(&far).contains(unused));
}

#[test]
fn a_setting_that_is_commented_out_in_the_example() {
    let of = |line: &str, more: &str| {
        let code = format!("import os\na = os.environ['SHOP_URL'], os.environ['SHOP_KEY']\nb = os.environ.get('SHOP_DEPLOYMENT_ID')\n{more}\n");
        let example = format!("SHOP_URL=a\nSHOP_KEY=a\n{line}\n");
        let files = [("app/a.py", code.as_str()), (".env.example", &example)];
        let notes = compared(&files).notes().into_iter().map(|n| n.line());
        notes.collect::<Vec<_>>().join("\n")
    };
    for line in ["# SHOP_DEPLOYMENT_NAME=a", "#SHOP_DEPLOYMENT_NAME="] {
        assert!(of(line, "").contains(".env.example:3"), "{line}");
        // Some code reads it.
        let read = of(line, "c = os.environ.get('SHOP_DEPLOYMENT_NAME')");
        assert!(!read.contains(".env.example:3"), "{line}: {read}");
    }
    // A sentence, and a setting of somebody else.
    for line in ["# Use a=b here", "# HTTP_PROXY=a", "# PIP_INDEX_URL=a"] {
        assert!(!of(line, "").contains(".env.example:3"), "{line}");
    }
}

#[test]
fn one_word_instead_of_another() {
    let code = |last: &str| {
        format!(
            "import os\na = os.environ['SHOP_DB_HOST'], os.environ['SHOP_DB_USER']\nb = {last}\n"
        )
    };
    let example = "SHOP_DB_HOST=a\nSHOP_DB_USER=a\nSHOP_DB_NAME=a\n";
    let of = |last: &str, example: &str| {
        let code = code(last);
        lines(&compared(&[("app/a.py", &code), (".env.example", example)]))
    };
    let is_certain = |all: &[String]| {
        let start = "other name: SHOP_DB_DATABASE";
        all.iter()
            .any(|l| l.starts_with(start) && l.contains("SHOP_DB_NAME"))
    };
    let needed = "os.environ['SHOP_DB_DATABASE']";
    assert!(is_certain(&of(needed, example)));
    // It goes on without the setting. Both words name a database, `SCHEMA` and `NAME` don't.
    assert!(is_certain(&of("os.getenv('SHOP_DB_DATABASE')", example)));
    let without = of("os.getenv('SHOP_DB_SCHEMA')", example);
    let doubt = "not compared: SHOP_DB_SCHEMA: another place names a similar setting";
    assert!(without[0].starts_with(doubt), "{without:#?}");
    // Two of either side are left over.
    let two = format!("{needed}, os.environ['SHOP_DB_PORT']");
    assert!(!is_certain(&of(&two, example)));
    let more = format!("{example}SHOP_DB_SCHEMA=a\n");
    assert!(!is_certain(&of(needed, &more)));
    // The other one stands there too, or code reads the name.
    let both = format!("{example}SHOP_DB_DATABASE=a\n");
    assert!(!is_certain(&of(needed, &both)));
    let read = format!("{needed}, os.environ['SHOP_DB_NAME']");
    assert!(!is_certain(&of(&read, example)));
    // Nothing else of the kind stands there.
    assert!(!is_certain(&of(needed, "SHOP_URL=a\nSHOP_DB_NAME=a\n")));
}

#[test]
fn a_name_left_over_where_nothing_stops() {
    // However long the names are, both may be left over and mean two things.
    for start in ["SHOP_LOG", "SHOP_MAIL_SMTP", "SHOP_MAX_IMAGE_OF_USER"] {
        let code = format!("import os\na = os.getenv('{start}_WIDTH', 1), os.getenv('{start}_BYTES', 1)\nb = os.environ['SHOP_URL'], os.environ['SHOP_KEY']\n");
        let example = format!("SHOP_URL=a\nSHOP_KEY=a\n{start}_WIDTH=a\n{start}_MB=a\n");
        let found = compared(&[("app/a.py", code.as_str()), (".env.example", &example)]);
        let open = found.not_compared.iter().filter(|n| n.similar.is_some());
        assert_eq!((found.other_names.len(), open.count()), (0, 1), "{start}");
    }
}

#[test]
fn one_word_instead_of_another_where_the_app_is_started() {
    let code = "import os\na = os.environ['SHOP_DB_HOST'], os.environ['SHOP_DB_USER']\nb = os.environ['SHOP_DB_DATABASE']\n";
    let block =
        "    environment:\n      SHOP_DB_HOST: a\n      SHOP_DB_USER: a\n      SHOP_DB_NAME: a\n";
    let of = |service: &str| {
        let compose = format!("services:\n{service}{block}");
        let files = [("app/a.py", code), DOCKER, ("compose.yml", &compose)];
        let found = compared(&files);
        found.other_names.iter().filter(|o| !o.is_held()).count()
    };
    assert_eq!(of("  web:\n    build: .\n"), 1);
    assert_eq!(of("  web:\n    image: acme/other:1\n"), 0);
}

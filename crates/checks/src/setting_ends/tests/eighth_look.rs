//! What the review of the first marker showed: a name that nobody asks for was passed over when the
//! word stands somewhere, or when it stands alone on a page.

use super::super::Comparison;
use super::compared;

const CODE: &str = "import os\na = os.environ['SHOP_URL'], os.environ['SHOP_KEY']\nb = os.environ['SHOP_AUTH_SECRET']\n";
const EXAMPLE: (&str, &str) = (
    ".env.example",
    "SHOP_URL=a\nSHOP_KEY=a\nSHOP_AUTH_SECRET=a\n",
);

/// The words of the notes that name `place`.
fn notes_at(found: &Comparison, place: &str) -> Vec<String> {
    let notes = found.notes();
    let here = notes.iter().map(|n| format!("{n:?}"));
    let (file, line) = place.split_once(':').unwrap();
    let place = format!("file: \"{file}\", line: {line},");
    here.filter(|n| n.contains(&place)).collect()
}

fn says(files: &[(&str, &str)], place: &str, words: &str) -> bool {
    let found = compared(files);
    let notes = notes_at(&found, place);
    notes.iter().any(|n| n.contains(words))
}

const WRITTEN: &str = "the code writes the name, and no line we read asks for it";
const LISTED: &str = "a page lists it, and no file we read uses it";

#[test]
fn a_name_that_the_code_only_writes_has_its_line() {
    let example = (
        ".env.example",
        "SHOP_URL=a\nSHOP_KEY=a\nSHOP_AUTH_TOKEN=a\n",
    );
    for more in [
        "SHOP_AUTH_TOKEN = 'token'\n",
        "KEYS = {'SHOP_AUTH_TOKEN': 1}\n",
        "text = f'{SHOP_AUTH_TOKEN}'\n",
        "assert header == 'SHOP_AUTH_TOKEN'\n",
    ] {
        let code = CODE.replace("SHOP_AUTH_SECRET", "SHOP_AUTH_KIND") + more;
        let found = compared(&[example, ("app/a.py", &code)]);
        let other = |o: &super::super::form::OtherName| o.set.as_str() == "SHOP_AUTH_TOKEN";
        let has_pair = found.other_names.iter().any(other);
        let has_pair = has_pair || found.not_compared.iter().any(|n| n.similar.is_some());
        let has_line = !notes_at(&found, ".env.example:3").is_empty();
        assert!(has_pair || has_line, "{more}: {found:#?}");
    }
}

#[test]
fn a_name_that_a_line_may_ask_for_has_none() {
    let example = (".env.example", "SHOP_URL=a\nSHOP_KEY=a\nMAIL_BOX_SIZE=a\n");
    let asks = [
        (
            "app/b.py",
            "import os\nc = os.environ.get('MAIL_BOX_SIZE')\n",
        ),
        ("app/b.py", "c = setting('MAIL_BOX_SIZE')\n"),
        (
            "app/b.py",
            "for name in ['MAIL_BOX_SIZE', 'A_B']:\n    ask(name)\n",
        ),
        ("start.sh", "run --size \"$MAIL_BOX_SIZE\"\n"),
        ("app/a.rb", "x = ENV['MAIL_BOX_SIZE']\n"),
        ("src/a.ts", "import {\n  A_B,\n  MAIL_BOX_SIZE,\n} from '$env/static/private';\nshow(MAIL_BOX_SIZE);\n"),
    ];
    for more in asks {
        let files = [example, ("app/a.py", CODE), more];
        assert!(!says(&files, ".env.example:3", WRITTEN), "{more:?}");
    }
    let written = ("app/b.py", "MAIL_BOX_SIZE = 4\nshow(MAIL_BOX_SIZE)\n");
    let files = [example, ("app/a.py", CODE), written];
    let found = compared(&files);
    assert_eq!(notes_at(&found, ".env.example:3").len(), 1, "{found:#?}");
}

#[test]
fn one_name_alone_on_a_page_has_its_line() {
    for name in ["SHOP_AUTH_TOKEN", "SHOP_COLOUR", "MAIL_BOX_SIZE"] {
        for page in [
            format!("# Shop\n\n```bash\nexport {name}=a\n```\n"),
            format!("# Shop\n\n- `SHOP_URL`: a\n- `{name}`: b\n"),
        ] {
            let files = [EXAMPLE, ("app/a.py", CODE), ("README.md", &page)];
            assert!(says(&files, "README.md:4", LISTED), "{page}");
        }
    }
    // The right name, one that is told of as something else, and a page beside the app.
    let right = "# Shop\n\n```bash\nexport SHOP_AUTH_SECRET=a\n```\n";
    let files = [EXAMPLE, ("app/a.py", CODE), ("README.md", right)];
    assert!(!says(&files, "README.md:4", LISTED));
    let other = "# Try\n\n```bash\nexport MAIL_BOX_SIZE=a\n```\n";
    let files = [
        EXAMPLE,
        ("app/a.py", CODE),
        ("examples/one/README.md", other),
    ];
    assert!(!says(&files, "examples/one/README.md:4", LISTED));
}

const DOCKER: &str = "FROM python:3.12\nCOPY . /app\nCMD python app/a.py\n";
const STORE: &str =
    "import os\na = os.environ['SHOP_URL'], os.environ['SHOP_KEY']\nb = os.environ['POSTGRES_PASSWORD']\n";

/// The certain rows for an app that needs the password of its database, with `third` as the last line
/// of the example, `web` in its own service and `store` as the service beside it.
fn beside(third: &str, web: &str, store: &str) -> usize {
    let example = format!("SHOP_URL=a\nSHOP_KEY=a\n{third}");
    let compose = format!(
        "services:\n  web:\n    build: .\n    environment:\n      SHOP_URL: a\n      SHOP_KEY: a\n{web}  store:\n{store}"
    );
    let found = compared(&[
        ("app/a.py", STORE),
        ("Dockerfile", DOCKER),
        (".env.example", &example),
        ("docker-compose.yml", &compose),
    ]);
    let other = found.other_names.iter().filter(|o| !o.is_held()).count();
    other + found.missing.len()
}

#[test]
fn a_setting_of_another_program_sets_nothing_for_the_app() {
    for given in [
        "      POSTGRES_PASSWORD: a\n",
        "      - POSTGRES_PASSWORD=a\n",
    ] {
        let store = format!("    image: postgres:16\n    environment:\n{given}");
        for third in ["POSTGRES_PASS=a\n", ""] {
            assert_eq!(beside(third, "", &store), 1, "{third} {given}");
        }
        assert_eq!(beside("POSTGRES_PASSWORD=a\n", "", &store), 0);
    }
}

/// The same with the setting in the image of the store.
fn in_image(image: &str) -> usize {
    let example = "SHOP_URL=a\nSHOP_KEY=a\nPOSTGRES_PASS=a\n";
    let compose = "services:\n  web:\n    build: .\n    environment:\n      SHOP_URL: a\n      SHOP_KEY: a\n  store:\n    build:\n      context: .\n      dockerfile: store/Dockerfile\n";
    let found = compared(&[
        ("app/a.py", STORE),
        ("Dockerfile", DOCKER),
        ("store/Dockerfile", image),
        (".env.example", example),
        ("docker-compose.yml", compose),
    ]);
    found.other_names.iter().filter(|o| !o.is_held()).count()
}

#[test]
fn a_setting_in_the_image_of_another_program() {
    let env = "ENV POSTGRES_PASSWORD=a\n";
    let copy = "COPY store/first.sql /docker-entrypoint-initdb.d/\n";
    assert_eq!(in_image(&format!("FROM postgres:16\n{env}")), 1);
    assert_eq!(in_image(&format!("FROM postgres:16\n{copy}{env}")), 1);
    // It has the code of the app, or may have it.
    assert_eq!(
        in_image(&format!("FROM postgres:16\nCOPY . /app\n{env}")),
        0
    );
    assert_eq!(in_image(&format!("FROM python:3.12\n{copy}{env}")), 0);
    assert_eq!(in_image(&format!("FROM nginx\n{copy}{env}")), 0);
    assert_eq!(in_image(&format!("FROM acme/tool\n{copy}{env}")), 0);
}

#[test]
fn a_setting_that_the_app_may_get_still_holds_the_pair() {
    let given = "    environment:\n      POSTGRES_PASSWORD: a\n";
    let own = "      POSTGRES_PASSWORD: a\n";
    let lent = "    image: postgres:16\n    environment: &all\n      POSTGRES_PASSWORD: a\n";
    for third in ["POSTGRES_PASS=a\n", ""] {
        for store in [
            // Nobody knows what is in this one.
            format!("    image: acme/tool\n{given}"),
            format!("    build: .\n{given}"),
            // A web server hands out the app, and may put the value in it.
            format!("    image: nginx\n    volumes:\n      - ./dist:/www\n{given}"),
            lent.to_string(),
        ] {
            assert_eq!(beside(third, "", &store), 0, "{third} {store}");
        }
        let store = format!("    image: postgres:16\n{given}");
        assert_eq!(beside(third, own, &store), 0, "{third}");
    }
}

/// Two programs of the app. `page` reads the key, and the compose file gives it to `api`.
fn in_a_sister(api: &str, copies: &str) -> usize {
    let page = "import os\na = os.environ['SHOP_URL'], os.environ['MAIL_API_KEY']\n";
    let docker = format!("FROM python:3.12\n{copies}CMD python a.py\n");
    let compose = "services:\n  page:\n    build: ./page\n    environment:\n      SHOP_URL: a\n  api:\n    build:\n      context: .\n      dockerfile: api/Dockerfile\n    environment:\n      SHOP_KEY: a\n      MAIL_API_KEY: a\n";
    let found = compared(&[
        ("page/a.py", page),
        ("api/a.py", api),
        (
            "page/Dockerfile",
            "FROM python:3.12\nCOPY . .\nCMD python a.py\n",
        ),
        ("api/Dockerfile", &docker),
        (".env.example", "SHOP_URL=a\nSHOP_KEY=a\nMAIL_API_TOKEN=a\n"),
        ("docker-compose.yml", compose),
    ]);
    found.other_names.iter().filter(|o| !o.is_held()).count()
}

#[test]
fn a_setting_of_another_part_of_the_app_sets_nothing_for_this_one() {
    let other = "import os\nb = os.environ['SHOP_KEY']\n";
    assert_eq!(in_a_sister(other, "COPY api/ .\n"), 1);
    // It has the code of both, or reads the key too, or nobody knows what it has.
    assert_eq!(in_a_sister(other, "COPY . .\n"), 0);
    let both = "import os\nb = os.environ['SHOP_KEY'], os.environ['MAIL_API_KEY']\n";
    assert_eq!(in_a_sister(both, "COPY api/ .\n"), 0);
    assert_eq!(in_a_sister("import shop\nshop.run()\n", "COPY api/ .\n"), 0);
}

#[test]
fn a_page_of_the_app_with_names_that_are_mostly_not_read() {
    let page =
        "| `SHOP_URL` | a |\n| `PROXY_POLL` | b |\n| `PROXY_KIND` | c |\n| `PROXY_WAIT` | d |\n";
    let files = [EXAMPLE, ("app/a.py", CODE), ("README.md", page)];
    assert!(says(&files, "README.md:2", LISTED));
}

#[test]
fn a_name_that_the_code_may_put_together() {
    let code = format!(
        "{CODE}for kind in ['colour']:\n    c = os.environ.get(f'SHOP_{{kind.upper()}}')\n"
    );
    let example = (
        ".env.example",
        "SHOP_URL=a\nSHOP_KEY=a\nSHOP_AUTH_SECRET=a\nSHOP_COLOUR=a\nSHOP_WAIT=a\n",
    );
    let files = [example, ("app/a.py", &code)];
    let made = "only if it puts that name together while it runs";
    assert!(says(&files, ".env.example:4", made));
    // The other part stands nowhere, so nothing asks for this one.
    let unused = "an example file names it, and no file we read uses it";
    assert!(says(&files, ".env.example:5", unused));
}

#[test]
fn a_name_for_a_program_that_nobody_can_place() {
    // The code reads it out of a map that it was handed, so the name is only known as a word.
    let code = format!("{CODE}def start(env):\n    return env.get('SHOP_MODELS_DIR')\n");
    let of = |name: &str| {
        let compose = format!("services:\n  tool:\n    image: ghcr.io/acme/tool:1\n    environment:\n      {name}: /a\n");
        let more = "SHOP_URL=a\nSHOP_KEY=a\nSHOP_AUTH_SECRET=a\nSHOP_MODELS_DIR=a\n";
        let files = [
            (".env.example", more),
            ("app/a.py", &code),
            ("compose.yml", &compose),
        ];
        says(&files, "compose.yml:5", "no file we read uses it")
    };
    assert!(of("SHOP_MODLS_DIR"));
    // The right one, and two of the other program.
    for name in ["SHOP_MODELS_DIR", "MODELS_SHOP_DIR", "TOOL_LEVEL"] {
        assert!(!of(name), "{name}");
    }
}

#[test]
fn an_example_file_with_any_word_in_its_name() {
    let code = "import os\na = os.environ['SHOP_URL'], os.environ['SHOP_KEY']\nb = os.environ['MAIL_API_KEY']\n";
    let of = |path: &str| {
        let wrong = "SHOP_URL=a\nSHOP_KEY=a\nMAIL_API_KYE=a\n";
        let found = compared(&[("app/a.py", code), (path, wrong)]);
        found.other_names.iter().filter(|o| !o.is_held()).count()
    };
    for path in [
        ".env.prod.example",
        ".env.docker.example",
        "shop.env.example",
        "services.env.template",
        "env.example.txt",
        ".env.example.jinja",
        ".env_example",
    ] {
        assert_eq!(of(path), 1, "{path}");
    }
    for path in ["env.example.ts", "example-environment.md", "shop.example"] {
        assert_eq!(of(path), 0, "{path}");
    }
}

#[test]
fn a_name_that_belongs_to_a_family_of_its_own() {
    let code = "import os\na = os.environ['SHOP_URL'], os.environ['SHOP_KEY']\nb = os.environ.get('RESULTS_PATH', 'results/')\n";
    let of = |more: &str| {
        let example = format!("SHOP_URL=a\nSHOP_KEY=a\n{more}");
        let found = compared(&[("app/a.py", code), (".env.example", &example)]);
        found.other_names.iter().filter(|o| !o.is_held()).count()
    };
    let family =
        "RESULTS_SERVER=a\nRESULTS_SERVER_USER=a\nRESULTS_SERVER_PATH=a\nRESULTS_SERVER_PORT=a\n";
    assert_eq!(of(family), 0);
    assert_eq!(of("RESULTS_SERVER_PATH=a\n"), 1);
    // Each of them has the same word too many.
    let code = "import os\nfor_all = os.environ.get('CORS_ORIGINS', ''), os.environ.get('CORS_HEADERS', ''), os.environ.get('CORS_METHODS', '')\na = os.environ['SHOP_URL'], os.environ['SHOP_KEY']\n";
    let example = "SHOP_URL=a\nSHOP_KEY=a\nCORS_ALLOW_ORIGINS=a\nCORS_ALLOW_HEADERS=a\nCORS_ALLOW_METHODS=a\n";
    let all = compared(&[("app/a.py", code), (".env.example", example)]);
    let certain = all.other_names.iter().filter(|o| !o.is_held()).count();
    assert_eq!(certain, 3, "{all:#?}");
    // Others with only the first word are no family of the longer name.
    assert_eq!(
        of("RESULTS_SERVER_PATH=a\nRESULTS_LEVEL=a\nRESULTS_KIND=a\n"),
        1
    );
}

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
    found.extend(notes.filter(|line| line.contains("no file we read uses it")));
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
    // A page about something else.
    assert_eq!(
        of("OTHER_TOOL_HOME", "DATABASE_URL=a\nSHOP_KEY=a\n"),
        SILENT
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

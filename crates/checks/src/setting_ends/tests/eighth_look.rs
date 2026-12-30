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

//! A setting stops the program only when its file is loaded in any case, and when nothing else can
//! take its place.

use super::{compared, lines, SILENT};

const EXAMPLE: (&str, &str) = (".env.example", "SHOP_URL=a\nSHOP_KEY=a\n");
const STORE: &str = "import os\nBUCKET = os.environ['REMOTE_BUCKET']\n";
const REMOTE: &str =
    "const b = process.env.REMOTE_BUCKET;\nif (!b) throw new Error('no bucket');\nexport { b };\n";
const OPEN: &str =
    "not compared: REMOTE_BUCKET: a part of the code stops without it, and the example file doesn't name it";

fn python(main: &str, more: &[(&str, &str)]) -> Vec<String> {
    let base = "import os\na = os.getenv('SHOP_URL'), os.getenv('SHOP_KEY')\n";
    let mut files = vec![
        EXAMPLE,
        ("app/__init__.py", ""),
        ("app/base.py", base),
        ("app/main.py", main),
        ("app/stores/__init__.py", ""),
        ("app/stores/remote.py", STORE),
    ];
    files.extend_from_slice(more);
    lines(&compared(&files))
}

fn script(main: &str) -> Vec<String> {
    let files = [
        EXAMPLE,
        (
            "src/base.ts",
            "export const a = [process.env.SHOP_URL, process.env.SHOP_KEY];",
        ),
        ("src/main.ts", main),
        ("src/remote.ts", REMOTE),
    ];
    lines(&compared(&files))
}

#[test]
fn a_file_that_every_start_loads_needs_its_setting() {
    let sure = ["missing: REMOTE_BUCKET @ app/stores/remote.py:2, to start"];
    for main in [
        "from .stores.remote import BUCKET\n",
        "from app.stores import remote\n",
        "import app.stores.remote\n",
    ] {
        assert_eq!(python(main, &[]), sure, "{main}");
    }
    let sure = ["missing: REMOTE_BUCKET @ src/remote.ts:1, to start"];
    for main in [
        "import { b } from './remote';",
        "const { b } = require('./remote');",
        "const { b } = await import('./remote');",
    ] {
        assert_eq!(script(main), sure, "{main}");
    }
}

#[test]
fn a_file_that_is_loaded_when_it_is_wanted_leaves_it_open() {
    for main in [
        "def store(kind):\n    if kind == 'remote':\n        from .stores.remote import BUCKET\n        return BUCKET\n",
        "if __name__ == '__main__':\n    pass\n",
        "import sys\nif 'remote' in sys.argv:\n    import app.stores.remote\n",
        "try:\n    from app.stores import remote\nexcept Exception:\n    remote = None\n",
        "from typing import TYPE_CHECKING\nif TYPE_CHECKING:\n    from .stores.remote import BUCKET\n",
    ] {
        assert_eq!(python(main, &[]), [OPEN], "{main}");
    }
    for main in [
        "export async function store(kind: string) { return kind === 'a' ? null : import('./remote'); }",
        "if (process.argv[2]) { await import('./remote.js'); }",
        "export const store = () => require('./remote');",
        // Nothing loads it that we know of.
        "export {};",
        "const kinds = { remote: () => import('./remote') };",
    ] {
        assert_eq!(script(main), [OPEN], "{main}");
    }
}

#[test]
fn the_way_to_the_file_counts_and_not_only_its_last_step() {
    let main = "def store():\n    from .kinds import BUCKET\n    return BUCKET\n";
    let kinds = ("app/kinds.py", "from .stores.remote import BUCKET\n");
    assert_eq!(python(main, &[kinds]), [OPEN]);
    // A test, or a script beside the app, starts nothing of the app.
    let test = ("tests/test_a.py", "from app.stores.remote import BUCKET\n");
    let tool = ("scripts/a.py", "from app.stores.remote import BUCKET\n");
    assert_eq!(python(main, &[kinds, test, tool]), [OPEN]);
    // Another part loads it in any case.
    let worker = ("app/worker.py", "from .stores.remote import BUCKET\n");
    assert_eq!(python(main, &[kinds, worker]).len(), 1);
    assert_ne!(python(main, &[kinds, worker]), [OPEN]);
    // A host starts the file by its name.
    let host = ("Procfile", "web: gunicorn app.stores.remote:BUCKET\n");
    assert_ne!(python(main, &[kinds, host]), [OPEN]);
}

#[test]
fn a_part_that_a_table_names_is_loaded_when_it_is_wanted() {
    let load =
        "import importlib\ndef store(kind):\n    return importlib.import_module(KINDS[kind])\n";
    let of = |line: &str| python(&format!("{load}{line}\n"), &[]);
    assert_eq!(of("KINDS = {'remote': 'app.stores.remote'}"), [OPEN]);
    assert_eq!(
        of("def b():\n    return importlib.import_module('app.stores.remote')"),
        [OPEN]
    );
    // The names of all parts, and the one that is started.
    assert_ne!(of("APPS = ['app.stores.remote']"), [OPEN]);
    assert_ne!(
        of("import uvicorn\nuvicorn.run('app.stores.remote:BUCKET')"),
        [OPEN]
    );
}

#[test]
fn one_of_two_is_enough() {
    let of = |code: &str| {
        let code =
            format!("import os\na = os.getenv('SHOP_KEY')\nb = os.getenv('SHOP_TOKEN')\n{code}\n");
        let files = [
            (".env.example", "SHOP_KEY=a\n"),
            ("app/a.py", code.as_str()),
        ];
        let mut found = lines(&compared(&files));
        found.retain(|line| line.starts_with("missing"));
        found
    };
    for code in [
        "assert a is not None or b is not None",
        "assert a or b",
        "assert any([a, b])",
        "assert os.getenv('SHOP_KEY') is not None or os.getenv('SHOP_TOKEN') is not None",
        "if not (a or b):\n    raise SystemExit('one')",
        "if not a and not b:\n    raise SystemExit('one')",
        "if not any((a, b)):\n    raise SystemExit('one')",
        "c = os.getenv('SHOP_KEY') or os.getenv('SHOP_TOKEN')\nassert c",
        "c = os.getenv('SHOP_KEY') or os.getenv('SHOP_TOKEN')\nif not c:\n    raise SystemExit('one')",
    ] {
        assert_eq!(of(code), SILENT, "{code}");
    }
    for code in [
        "assert a and b",
        "assert b is not None",
        "if not (b):\n    raise SystemExit('one')",
        "if not a or not b:\n    raise SystemExit('both')",
        "if a is None or b is None:\n    raise SystemExit('both')",
        "if not all([a, b]):\n    raise SystemExit('both')",
        "if not os.getenv('SHOP_TOKEN') or not a:\n    raise SystemExit('both')",
    ] {
        assert_eq!(of(code).len(), 1, "{code}");
    }
}

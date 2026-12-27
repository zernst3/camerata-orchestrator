//! Whether one place has run before another. `write()` stands for the one, `here()` for the other
//! and `renew()` for a new value.

use crate::client_server::syntax::tree::{NodeId, Syntax};
use crate::extract::{ecma_walk, python};
use crate::tool_ends::order::Before::{Always, Maybe, Never};
use crate::tool_ends::order::{Before, Reached};

fn after(path: &str, source: &str) -> Before {
    let parsed = match path {
        "a.py" => python::parse(source),
        _ => ecma_walk::parse_path(path, source),
    };
    let tree = Syntax::new(&parsed.expect("the sample is code"), source, |_| false);
    let calls = |text: &str| -> Vec<NodeId> {
        let nodes = tree.subtree(tree.root());
        nodes
            .filter(|n| matches!(tree.kind(*n), "call" | "call_expression"))
            .filter(|n| tree.text(*n) == text)
            .collect()
    };
    let reached = Reached::new(&tree, calls("here()")[0], tree.root());
    reached.after(calls("write()")[0], &calls("renew()"))
}

#[test]
fn in_typescript() {
    for (source, expected) in [
        ("write(); here();", Always),
        ("here(); write();", Never),
        ("if (a) { write(); } here();", Maybe),
        ("if (a) { write(); } else { here(); }", Never),
        ("if (a) { write(); return; } here();", Never),
        ("if (a) { write(); here(); }", Always),
        ("if (write()) { here(); }", Always),
        ("a && write(); here();", Maybe),
        (
            "switch (a) { case 1: write(); break; case 2: here(); }",
            Never,
        ),
        ("switch (a) { case 1: write(); case 2: here(); }", Maybe),
        ("switch (a) { case 1: write(); break; } here();", Maybe),
        ("try { write(); } catch { } here();", Always),
        ("try { write(); } catch { here(); }", Maybe),
        ("try { write(); return b(); } catch { here(); }", Maybe),
        ("try { a(); } catch { write(); } here();", Maybe),
        // The next round sees it, unless the name has got a new value by then.
        ("for (const a of b) { here(); write(); }", Maybe),
        ("for (const a of b) { renew(); here(); write(); }", Never),
        (
            "for (const a of b) { if (a) renew(); here(); write(); }",
            Maybe,
        ),
        (
            "for (const a of b) { if (a) { write(); continue; } here(); }",
            Maybe,
        ),
        (
            "for (const a of b) { renew(); if (a) { write(); continue; } here(); }",
            Never,
        ),
        // Nobody knows when these run.
        ("const run = () => { here(); }; write();", Maybe),
        ("function run() { write(); } here();", Maybe),
        ("list.forEach(() => { write(); }); here();", Maybe),
    ] {
        assert_eq!(after("a.ts", source), expected, "{source}");
    }
}

#[test]
fn in_python() {
    for (source, expected) in [
        ("write()\nhere()\n", Always),
        ("here()\nwrite()\n", Never),
        ("if a:\n    write()\nhere()\n", Maybe),
        ("if a:\n    write()\nelif b:\n    here()\n", Never),
        ("if a:\n    write()\nelse:\n    here()\n", Never),
        (
            "for a in b:\n    if a:\n        write()\n        continue\n    here()\n",
            Maybe,
        ),
        (
            "for a in b:\n    renew()\n    if a:\n        write()\n        continue\n    here()\n",
            Never,
        ),
        (
            "match a:\n    case 1:\n        write()\n    case 2:\n        here()\n",
            Never,
        ),
        ("match a:\n    case 1:\n        write()\nhere()\n", Maybe),
        ("try:\n    write()\nexcept KeyError:\n    here()\n", Maybe),
        (
            "try:\n    write()\n    a = b()\nfinally:\n    here()\n",
            Maybe,
        ),
        ("with a:\n    write()\nhere()\n", Always),
        ("while a:\n    write()\nhere()\n", Maybe),
        ("write() if a else b\nhere()\n", Maybe),
        ("a or write()\nhere()\n", Maybe),
        ("def run():\n    here()\nwrite()\n", Maybe),
    ] {
        assert_eq!(after("a.py", source), expected, "{source}");
    }
}

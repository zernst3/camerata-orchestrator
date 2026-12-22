//! The map ends on any input, and what it does not read it names. Steps are counted, not time.

use super::{lines, map, one};
use crate::client_server::limits::MAX_CALLS;
use crate::client_server::syntax::{Program, TOO_DEEP};

#[test]
fn a_wrapper_that_calls_itself_ends() {
    assert_eq!(
        one("function api(p) { if (x) return api('/again' + p); return fetch('/api' + p); }\napi('/a');"),
        ["a.ts:1 GET /api/again{value}", "a.ts:2 GET /api/a"]
    );
    assert_eq!(
        one("const a = (p) => b(p);\nconst b = (p) => a(p);\na('/x');\nconst u = v;\nconst v = u;\nfetch(u);"),
        ["a.ts:6 GET run time"]
    );
}

#[test]
fn modules_that_export_each_other_end() {
    let files = [
        ("a.ts", "export * from './b';\nexport { x } from './b';\n"),
        ("b.ts", "export * from './a';\nexport { x } from './a';\n"),
        (
            "c.ts",
            "import { x, y } from './a';\nx('/a');\ny('/b');\nfetch('/c/d');\n",
        ),
    ];
    assert_eq!(lines(&files), ["c.ts:4 GET /c/d"]);
}

#[test]
fn a_file_nested_past_the_limit_is_named() {
    let deep = format!("{}1{}", "(".repeat(500), ")".repeat(500));
    let map = map(&[("a.ts", &deep), ("b.ts", "fetch('/api/x');")]);
    assert_eq!(map.unread.get("a.ts"), Some(&TOO_DEEP));
    assert_eq!(map.side.calls.len(), 1);
}

#[test]
fn a_long_sum_and_a_long_chain_end() {
    let sum = vec!["'a'"; 5_000].join(" + ");
    assert_eq!(
        one(&format!("fetch({sum});")),
        ["a.ts:1 GET run time"],
        "past the steps of one value the address is not shown"
    );
    let chain = format!("x{};", ".then(f)".repeat(5_000));
    assert_eq!(one(&chain), [""; 0]);
}

#[test]
fn calls_past_the_limit_are_counted() {
    // Each caller of the wrapper is a call: twice as many as one map lists.
    let mut source = String::from("const api = (p) => fetch('/api' + p);\n");
    let calls = MAX_CALLS + 500;
    for _ in 0..calls {
        source.push_str("api('/a');\n");
    }
    let map = map(&[("a.ts", &source)]);
    assert_eq!(map.side.calls.len() + map.side.over_limit, calls);
    assert_eq!(map.side.calls.len(), MAX_CALLS);
}

#[test]
fn the_work_grows_with_the_code_and_not_faster() {
    let steps = |calls: usize| {
        let mut source = String::from("const api = (p) => fetch('/api' + p);\n");
        for i in 0..calls {
            source.push_str(&format!("const c{i} = api('/a{i}');\n"));
        }
        let files = vec![("a.ts".to_string(), source)];
        let (program, unread) = Program::read(&files, |_| true);
        assert!(unread.is_empty());
        let side = crate::client_server::app::read(&program, |_| true);
        assert_eq!(side.calls.len(), calls);
        program.work.total()
    };
    let (small, large) = (steps(100), steps(1_000));
    assert!(large <= small * 11, "{small} steps, then {large}");
}

//! Each reason for which a place of JavaScript or TypeScript is called correct, beside the place
//! that only looks like it.

use super::*;

/// The fit of the row on the line that ends in `// <-`.
fn js(lint: &str, marked: &str) -> Fit {
    said(lint, "", marked)
}

fn said(lint: &str, message: &str, marked: &str) -> Fit {
    let line = marked.lines().position(|l| l.contains("<-")).unwrap() + 1;
    let source = marked.replace(" // <-", "");
    FileText::new("src/app.tsx", &source).lint_row(lint, line, message)
}

fn all(lint: &str, wanted: &str, places: &[&str]) {
    for place in places {
        let fit = js(lint, place);
        let is = match fit {
            Fit::Correct(_) => "correct",
            Fit::Unclear(_) => "open",
            Fit::Low(_) => "low",
            Fit::Fault => "fault",
        };
        assert_eq!(is, wanted, "{fit:?} of\n{place}");
    }
}

/// Only a declaration on the line, and only a name of its own that changes, speaks for `let`.
#[test]
fn a_name_that_changes_is_the_one_on_the_line() {
    let lint = "prefer-const";
    all(
        lint,
        "correct",
        &[
            "let { a, b } = row; // <-\n[b] = next();",
            "let { a, b } = row; // <-\nb++;",
        ],
    );
    all(
        lint,
        "fault",
        &[
            // Another name changes, or is only read.
            "let { a, b } = row; // <-\nc = 2;",
            "let { a, b } = row; // <-\n[c] = next();",
            "let { a, b } = row; // <-\nc++;",
            "let { a, b } = row; // <-\ncheck(b);\nrow.b = 2;",
            // Another line's `let` gets its value later.
            "let late;\nlet a = 1; // <-\nlate = 2;",
            "let a = 1; // <-\nlet late;\nlate = 2;",
            // The value is given on the line of the declaration, too.
            "let a = 1; b = a; // <-",
            "const list = [];\nlet a = 1; // <-",
        ],
    );
}

#[test]
fn a_script_for_old_browsers_or_a_pasted_loader_is_told_from_own_code() {
    let lint = "no-var";
    let loader = |body: &str, before: &str| {
        format!("{before}\n(function () {{\n  var d = document; // <-\n  {body}\n}})();")
    };
    let adds = "var g = d.createElement('script'); d.body.insertBefore(g, d.body.firstChild);";
    all(lint, "correct", &[&loader(adds, "const x = 1;")]);
    all(
        lint,
        "fault",
        &[
            // It makes no script tag, or never puts it in the page.
            &loader("d.createElement('script');", "const x = 1;"),
            &loader(
                "d.createElement('div'); d.body.appendChild(x);",
                "const x = 1;",
            ),
            &loader("d.write('script'); d.body.appendChild(x);", "const x = 1;"),
            // The file is written for today's browsers: one word of the new syntax says so.
            "const x = 1;\nvar a = 1; // <-",
            "const load = require('x');\nvar a = 1; // <-",
            "var a = require('x'); // <-",
            "var a = () => 1; // <-",
            // A long function of the app that adds a script on the way.
            &loader(
                &format!("{adds}\n{}", "work(); ".repeat(400)),
                "const x = 1;",
            ),
            // A default beside a loader is no queue of the loader.
            &format!("const x = 1;\nvar a = b || []; // <-\nfunction load(d) {{ {adds} }}"),
            &format!("const x = 1;\nvar a = window.a || 3; // <-\nfunction load(d) {{ {adds} }}"),
        ],
    );
    all(
        lint,
        "open",
        &["var a = 1; // <-", "run('x');\nvar a = 1; // <-"],
    );
}

#[test]
fn a_loose_comparison_is_judged_by_what_both_sides_are() {
    let lint = "eqeqeq";
    all(
        lint,
        "correct",
        &[
            "if (a == null) {} // <-",
            "if (undefined != a) {} // <-",
            "if (void 0 == a) {} // <-",
            "if (typeof a == 'string') {} // <-",
            "if (a.toString() == 'x') {} // <-",
            "if ('x' == a.toLowerCase()) {} // <-",
            "if (a.length == 3) {} // <-",
            "if (Number(a) == (b - 1)) {} // <-",
            "if (!a == Boolean(b)) {} // <-",
        ],
    );
    all(
        lint,
        "fault",
        &[
            "if (a == 0) {} // <-",
            "if ('' == a) {} // <-",
            "if (a != false) {} // <-",
            "if (a.length == '3') {} // <-",
            "if (a.toString() == 3) {} // <-",
            // The comparison of the next line is another row.
            "if (a == 0) {} // <-\nif (a == null) {}",
        ],
    );
    all(
        lint,
        "open",
        &[
            "if (a == b) {} // <-",
            "if (a == 'x') {} // <-",
            "if (a.trim() == 'x') {} // <-",
            "if (a + b == 'x') {} // <-",
        ],
    );
}

#[test]
fn any_is_explained_by_the_words_beside_it_and_no_other() {
    let lint = "@typescript-eslint/no-explicit-any";
    all(
        lint,
        "correct",
        &[
            "type F = (...args: any[]) => void; // <-",
            "type F = new (...args: Array<any>) => void; // <-",
            "const a: any = f(); // the library has no types <-\n",
            "// The library gives no types.\nconst a: any = f(); // <-",
            "// The library gives\n// no types.\n// Not even for f.\nconst a: any = f(); // <-",
            "const a = {\n  // The library gives no types.\n  b: f() as any, // <-\n};",
        ],
    );
    all(lint, "open", &["// Keep it.\nconst a: any = f(); // <-"]);
    all(
        lint,
        "fault",
        &[
            "const a: any = f(); // <-",
            "type F = (a: string, ...args: any[]) => void; // <-",
            "type F = (...args: string[]) => any; // <-",
            "function f(...args: any[]) { return args; } // <-",
            // A comment on other code, on the whole object, or with a gap between.
            "// The library gives no types.\nconst a = {\n  b: f() as any, // <-\n};",
            "// The library gives no types.\n\nconst a: any = f(); // <-",
            "g(); // The library gives no types.\nconst a: any = f(); // <-",
            "const a: any = f(); // <-\n// The library gives no types.\ng();",
            "// eslint-disable-next-line any\nconst a: any = f(); // <-",
        ],
    );
}

#[test]
fn a_value_that_can_be_missing_keeps_its_row() {
    let lint = "@typescript-eslint/no-non-null-assertion";
    all(
        lint,
        "correct",
        &[
            "const el = document.getElementById('root')!; // <-",
            "const el = document.querySelector('#app-root')!; // <-",
            "createRoot(document.getElementById('page')!); // <-",
            "app.mount(document.querySelector('.shop')!); // <-",
            "function f() { if (map.has(k)) { return map.get(k)!; } } // <-",
            "// It always exists here.\nconst a = b.c!; // <-",
            "function f() { return () => box.current!; } // <-",
        ],
    );
    all(
        lint,
        "fault",
        &[
            "const el = document.getElementById('price')!; // <-",
            "show(document.getElementById('price')!); // <-",
            "const el = find('root')!; // <-",
            "const a = req.params!; // <-",
            "const a = req.params.id!; // <-",
            "const a = session!; // <-",
            "function f() { return map.get(k)!; } // <-",
            // Another function asks, or the line that names it asks nothing.
            "function g() { if (map.get(k)) { go(); } }\nfunction f() { return map.get(k)!; } // <-",
            "function f() {\n  log(map.get(k));\n  if (a) { go(); }\n  return map.get(k)!; // <-\n}",
        ],
    );
    all(
        lint,
        "open",
        &[
            "const a = b.c!; // <-",
            "function f() {\n  if (map.get(k)) { go(); }\n  return map.get(k)!; // <-\n}",
            "function f() { return box.current!; } // <-",
        ],
    );
}

/// The words of the linter, and where a comment about the left out value can stand.
#[test]
fn a_left_out_value_is_open_only_beside_a_comment_on_the_hook() {
    let lint = "react-hooks/exhaustive-deps";
    let missing = "React Hook useEffect has a missing dependency: 'a'.";
    let of = |place: &str| said(lint, missing, place);
    for open in [
        "// Only once.\nuseEffect(() => { go(a); }, []); // <-",
        "useEffect(() => {\n  go(a);\n  // only once\n}, []); // <-",
        "useEffect(() => { go(a); }, []); // only once <-\n",
    ] {
        assert!(matches!(of(open), Fit::Unclear(_)), "{open}");
    }
    for fault in [
        "useEffect(() => { go(a); }, []); // <-",
        // A comment on another part of the hook.
        "useEffect(() => {\n  // Load it.\n  go(a);\n  go(b);\n}, []); // <-",
        "useEffect(() => { go(a); }, []); // <-\n// Then the rest.\ngo();",
        // The array of another call.
        "// Only once.\nrun(() => { go(a); }, []); // <-",
    ] {
        assert_eq!(of(fault), Fit::Fault, "{fault}");
    }
    let place = "useEffect(() => { go(a); }, [b]); // <-";
    for slower in [
        "React Hook useEffect has an unnecessary dependency: 'b'.",
        "The function makes the dependencies change on every render.",
        "The object seems to change on every call.",
    ] {
        let fit = said(lint, slower, place);
        assert!(matches!(fit, Fit::Correct(_)), "{slower}");
    }
}

#[test]
fn a_hook_is_no_hook_only_where_the_file_shows_it() {
    let lint = "react-hooks/rules-of-hooks";
    let react = "import { useState } from 'react';\n";
    let with = |code: &str| format!("{react}{code}");
    all(
        lint,
        "correct",
        &[
            "test.extend({ page: async ({ a }, use) => { await use(a); } }); // <-",
            "import { ref } from 'vue';\nif (a) { useRoute(); } // <-",
            &with("it('x', () => { renderHook(() => useState(1)); }); // <-"),
        ],
    );
    all(
        lint,
        "fault",
        &[
            &with("if (a) { useState(1); } // <-"),
            &with("run(() => useState(1)); // <-"),
            &with("test('x', async ({ a }, go) => { use(a); }); // <-"),
        ],
    );
    all(lint, "open", &["if (a) { useThing(); } // <-"]);
}

#[test]
fn a_skipped_test_needs_a_reason_that_is_one() {
    let lint = "jest/no-disabled-tests";
    all(
        lint,
        "correct",
        &[
            "it.skip('pays, blocked by the bank', () => {}); // <-",
            "it.skip('pays #123', () => {}); // <-",
            "it.skip('pays (AB-12)', () => {}); // <-",
            "it.skip('pays https://example.com/1', () => {}); // <-",
            "test.skip(isMobile, 'not on a phone'); // <-",
            "test.skip(() => isMobile, 'not on a phone'); // <-",
            "// The bank is down.\nit.skip('pays', () => {}); // <-",
        ],
    );
    all(
        lint,
        "fault",
        &[
            "it.skip('pays', () => {}); // <-",
            "it.skip('pays x#', () => {}); // <-",
            "it.skip('pays # 12', () => {}); // <-",
            "it.skip('pays A-12', () => {}); // <-",
            "it.skip('pays re-12', () => {}); // <-",
            "it.skip('pays AB-1x', () => {}); // <-",
            "it.skip('pays AB-', () => {}); // <-",
            "it.skip('pays 12', () => {}); // <-",
            "it.skip('pays', () => {}, 'until the bank is back'); // <-",
            "test.skip(() => { pays(); }); // <-",
        ],
    );
}

/// The comment has to stand at the place or right above its statement.
#[test]
fn a_comment_speaks_for_the_statement_it_stands_at() {
    let lint = "@typescript-eslint/no-explicit-any";
    all(
        lint,
        "correct",
        &[
            // At the end of the first line of a statement that goes on.
            "const a = // the library has no types\n  b as any; // <-",
            // Above a statement in a block, a class and a call.
            "function f() {\n  // The library has no types.\n  return b as any; // <-\n}",
            "class A {\n  // The library has no types.\n  b: any; // <-\n}",
            "f(\n  // The library has no types.\n  b as any, // <-\n);",
        ],
    );
    all(
        lint,
        "fault",
        &[
            // Above the function, the class or the call around it.
            "// The library has no types.\nfunction f() {\n  return b as any; // <-\n}",
            "// The library has no types.\nclass A {\n  b: any; // <-\n}",
            "// The library has no types.\nf(\n  b as any, // <-\n);",
            // Below it.
            "f(b as any); // <-\n// The library has no types.",
        ],
    );
}

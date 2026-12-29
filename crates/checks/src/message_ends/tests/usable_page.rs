//! Events that the code of a page sends to itself.

use super::{repo, Seen};

const SENDS: &str = "export function add(cart) {\n  window.dispatchEvent(new CustomEvent(\"cart:changed\", { detail: { count: cart.count, total: cart.total } }));\n}\n";
const TAKES: &str = "window.addEventListener(\"cart:changed\", (e) => {\n  badge.textContent = e.detail.count.toFixed();\n  sum(e.detail.total);\n});\n";

fn app(sends: &str, takes: &str) -> Seen {
    repo(&[("web/cart.ts", sends), ("web/badge.ts", takes)])
}

fn rows(seen: &Seen) -> Vec<String> {
    let notes = seen.notes().len();
    let lines = seen.found.lines(&seen.lists);
    let rows = lines.len().saturating_sub(1 + notes);
    lines.into_iter().skip(1).take(rows).collect()
}

/// Nothing to look at and nothing open.
#[track_caller]
fn right(seen: &Seen) {
    assert_eq!(rows(seen), Vec::<String>::new());
    let notes = seen.notes();
    let is_open = |note: &&String| !note.contains("a library or another page");
    assert_eq!(notes.iter().find(is_open), None);
}

#[test]
fn an_event_that_has_another_name_at_one_end() {
    right(&app(SENDS, TAKES));
    right(&app(
        &SENDS.replace("cart:changed", "basket"),
        &TAKES.replace("cart:changed", "basket"),
    ));
    for (sends, takes) in [
        (SENDS.replace("cart:changed", "cart:updated"), TAKES.into()),
        (SENDS.into(), TAKES.replace("cart:changed", "cart-chnged")),
        // Nothing but the fields says that they belong together.
        (SENDS.replace("cart:changed", "basket"), TAKES.into()),
    ] {
        let found = rows(&app(&sends, &takes));
        assert_eq!(found.len(), 1, "{found:#?}");
        assert!(found[0].contains("web/cart.ts:2") && found[0].contains("web/badge.ts:1"));
        assert!(!found[0].starts_with("For a person"), "{found:#?}");
    }
}

#[test]
fn the_fields_of_the_detail() {
    let found = rows(&app(&SENDS.replace("count:", "amount:"), TAKES));
    assert_eq!(found.len(), 1, "{found:#?}");
    assert!(found[0].contains("`count` is read"), "{found:#?}");
    let taken = TAKES.replace("(e) =>", "({ detail }) =>");
    let taken = taken.replace("e.detail", "detail");
    right(&app(SENDS, &taken));
    let found = rows(&app(&SENDS.replace("count:", "amount:"), &taken));
    assert_eq!(found.len(), 1, "{found:#?}");
    // The event has no detail at all.
    let bare = SENDS.replace(", { detail: { count: cart.count, total: cart.total } }", "");
    assert_eq!(rows(&app(&bare, TAKES)).len(), 2);
}

#[test]
fn events_with_one_end_are_named_and_no_fault() {
    let takes = "document.addEventListener(\"shown.bs.modal\", open);\ndocument.addEventListener(\"click\", open);\nnew EventSource(\"/live\").addEventListener(\"tick\", open);\n";
    let sends = "el.dispatchEvent(new CustomEvent(\"picked\", { detail: 1 }));\nel.dispatchEvent(new Event(\"change\"));\n";
    let seen = app(sends, takes);
    assert_eq!(rows(&seen), Vec::<String>::new());
    assert_eq!(seen.lists.ends.len(), 2);
    let lines = seen.found.lines(&seen.lists);
    let one_end = lines.iter().filter(|n| n.contains("a library or another"));
    let one_end: Vec<&String> = one_end.collect();
    assert_eq!(one_end.len(), 1, "{lines:#?}");
    assert!(one_end[0].starts_with("Not read"), "{lines:#?}");
    assert!(one_end[0].contains("web/badge.ts:1") && one_end[0].contains("web/cart.ts:1"));
}

#[test]
fn what_only_looks_like_a_fault() {
    let named = "import { CHANGED } from \"./names\";\n";
    let names = "export const CHANGED = \"cart:changed\";\n";
    let sends = format!("{named}{}", SENDS.replace("\"cart:changed\"", "CHANGED"));
    let seen = repo(&[
        ("web/cart.ts", &sends),
        ("web/badge.ts", TAKES),
        ("web/names.ts", names),
    ]);
    right(&seen);
    // A small helper on each side.
    let sends = "const tell = (name, detail) => window.dispatchEvent(new CustomEvent(name, { detail }));\nexport function add(cart) { tell(\"cart:changed\", { count: cart.count, total: cart.total }); }\n";
    let takes = "const on = (name, run) => window.addEventListener(name, (e) => run(e.detail));\non(\"cart:changed\", (d) => badge(d.count));\n";
    right(&app(sends, takes));
    let found = rows(&app(&sends.replace("cart:changed", "cart:updated"), takes));
    assert_eq!(found.len(), 1, "{found:#?}");
    // A class of its own.
    let sends = "class Changed extends CustomEvent {\n  constructor(cart) { super(\"cart:changed\", { detail: { count: cart.count, total: 1 } }); }\n}\nexport const add = (cart) => window.dispatchEvent(new Changed(cart));\n";
    right(&app(sends, TAKES));
    let found = rows(&app(&sends.replace("cart:changed", "cart:updated"), TAKES));
    assert_eq!(found.len(), 1, "{found:#?}");
}

#[test]
fn an_open_name_leaves_it_to_a_person() {
    let open = "socket.onmessage = (m) => window.dispatchEvent(new CustomEvent(m.data));\n";
    let sends = SENDS.replace("cart:changed", "cart:updated");
    let seen = repo(&[
        ("web/cart.ts", &sends),
        ("web/badge.ts", TAKES),
        ("web/open.ts", open),
    ]);
    let found = rows(&seen);
    assert_eq!(found.len(), 1, "{found:#?}");
    assert!(found[0].starts_with("For a person to decide"), "{found:#?}");
}

/// What isn't compared is said, with its file.
#[test]
fn other_events_are_named_as_not_read() {
    let seen = repo(&[
        ("web/frame.ts", "frame.contentWindow.postMessage({ type: \"ready\" }, \"*\");\n"),
        ("web/tabs.ts", "export const tabs = new BroadcastChannel(\"tabs\");\n"),
        ("server/bus.ts", "import { EventEmitter } from \"node:events\";\nexport const bus = new EventEmitter();\nbus.emit(\"paid\");\n"),
        ("web/box.ts", "import { Output, EventEmitter } from \"@angular/core\";\nexport class Box { @Output() saved = new EventEmitter<string>(); }\n"),
    ]);
    let notes = seen.notes();
    for word in ["between windows", "inside one process", "Angular outputs"] {
        assert!(
            notes.iter().any(|note| note.contains(word)),
            "{word}: {notes:?}"
        );
    }
    assert_eq!(notes.len(), 3, "{notes:?}");
}

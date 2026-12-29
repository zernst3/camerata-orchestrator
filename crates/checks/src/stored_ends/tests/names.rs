//! A key that is read or removed under another name than it is written under. Every fault stands
//! beside what only looks like one.

use super::{compared, differences};
use crate::stored_ends::compare::Compared;
use crate::stored_ends::form::{Hides, NotCounted};

#[track_caller]
fn is_quiet(files: &[(&str, &str)]) -> Compared {
    let found = compared(files);
    assert_eq!(differences(&found), [""; 0], "{files:#?}");
    assert!(found.held.is_empty(), "{:#?}", found.lines());
    assert!(found.not_compared.is_empty(), "{:#?}", found.lines());
    found
}

#[track_caller]
fn is_fault(files: &[(&str, &str)], parts: [&str; 2]) {
    let found = compared(files);
    let said = differences(&found);
    assert_eq!(said.len(), 1, "{:#?}\n{files:#?}", found.lines());
    assert!(parts.iter().all(|part| said[0].contains(part)), "{said:?}");
}

const SAVE: &str = "export const save = (c) => localStorage.setItem('cart-items', c);";
const LOAD: &str = "export const load = () => localStorage.getItem('cart-items');";

#[test]
fn a_reader_with_another_spelling_is_a_fault() {
    let app = |key: &str| format!("export const count = () => localStorage.getItem('{key}');");
    is_quiet(&[("a.ts", SAVE), ("b.ts", &app("cart-items"))]);
    // The only reader, and one of two.
    let bad = app("cartItems");
    let parts = ["`cartItems` is read", "`cart-items` is written"];
    is_fault(&[("a.ts", SAVE), ("b.ts", &bad)], parts);
    is_fault(&[("a.ts", SAVE), ("b.ts", LOAD), ("c.ts", &bad)], parts);
}

#[test]
fn a_reader_that_still_looks_under_the_old_name_is_no_fault() {
    for load in [
        "export const load = () => localStorage.getItem('cart-items') ?? localStorage.getItem('cartItems');",
        "export function load() { const now = localStorage.getItem('cart-items'); if (now) return now; return localStorage.getItem('cartItems'); }",
        "export const load = () => localStorage.getItem('cart-items');
export function move() { const old = localStorage.getItem('cartItems'); if (old) { localStorage.setItem('cart-items', old); localStorage.removeItem('cartItems'); } }",
        "export const load = () => localStorage.getItem('cart-items');
export function move() { const old = localStorage.getItem('cart'); if (old) save(JSON.parse(old)); }",
        // It only cleans up.
        "export const load = () => { localStorage.removeItem('cartItems'); return localStorage.getItem('cart-items'); };",
        "export const load = () => localStorage.getItem('cart-items');
export const clean = () => localStorage.removeItem('cart:v1');",
    ] {
        is_quiet(&[("a.ts", SAVE), ("b.ts", load)]);
    }
    // A copy of the old value, for the case that something goes wrong.
    is_quiet(&[(
        "a.ts",
        "export function move() { const old = localStorage.getItem('vault'); if (!old) return; localStorage.setItem('vault-backup', old); }",
    )]);
}

#[test]
fn a_key_that_was_renamed_at_one_end_is_a_fault() {
    let app = |written: &str, read: &str| {
        let write = format!("export const KEY = '{written}';\nexport const save = (v) => localStorage.setItem(KEY, v);");
        let read = format!("export const load = () => localStorage.getItem('{read}');");
        // Keys of the app that have nothing to do with it.
        let more = "document.cookie = 'sidebar=1'; localStorage.setItem('shop.panel.open', '1'); localStorage.setItem('shop.menu.open', '1'); localStorage.getItem('shop.debug.open');";
        [("a.ts", write), ("b.ts", read), ("c.ts", more.to_string())]
    };
    for (written, read) in [
        ("draft:v2", "draft"),
        ("draft", "app.draft"),
        ("user_theme", "user_mode"),
        ("draft-{}", "draft_{}"),
    ] {
        let same = app(written, written);
        is_quiet(&same.each_ref().map(|(p, c)| (*p, c.as_str())));
        let other = app(written, read);
        let files = other.each_ref().map(|(p, c)| (*p, c.as_str()));
        is_fault(
            &files,
            [
                &format!("`{read}` is read"),
                &format!("`{written}` is written"),
            ],
        );
    }
}

#[test]
fn two_names_in_one_file_with_one_end_each_belong_together() {
    let app = |read: &str| {
        format!("export const save = (v) => localStorage.setItem('basket', v);\nexport const load = () => localStorage.getItem('{read}');")
    };
    is_quiet(&[("a.ts", &app("basket"))]);
    is_fault(
        &[("a.ts", &app("cart"))],
        ["`cart` is read", "`basket` is written"],
    );
    // In two files nothing holds them together.
    is_quiet(&[
        (
            "a.ts",
            "export const save = (v) => localStorage.setItem('basket', v);",
        ),
        (
            "b.ts",
            "export const debug = () => localStorage.getItem('trace');",
        ),
    ]);
    // Another program may set a cookie, so a person decides.
    let found = compared(&[(
        "a.ts",
        "export const f = (req, res) => { res.cookie('visit', 1); return req.cookies.partner; };",
    )]);
    assert_eq!((found.differences.len(), found.held.len()), (0, 1));
    assert!(found.lines()[1].starts_with("Likely a fault, for a person to check: `partner`"));
}

#[test]
fn a_key_in_the_other_store_is_a_fault() {
    let app = |store: &str| {
        format!("export const save = (v) => sessionStorage.setItem('step', v);\nexport const load = () => {store}.getItem('step');")
    };
    is_quiet(&[("a.ts", &app("sessionStorage"))]);
    is_fault(
        &[("a.ts", &app("localStorage"))],
        ["read from local storage", "written to session storage"],
    );
    is_quiet(&[(
        "a.ts",
        "export const save = (v) => sessionStorage.setItem('step', v);\nexport const load = () => sessionStorage.getItem('step') ?? localStorage.getItem('step');",
    )]);
}

#[test]
fn a_key_that_is_kept_because_another_one_is_removed_is_a_fault() {
    let app = |removed: &str| {
        format!("export const start = (t) => localStorage.setItem('access_token', t);\nexport const token = () => localStorage.getItem('access_token');\nexport const end = () => localStorage.removeItem('{removed}');")
    };
    is_quiet(&[("a.ts", &app("access_token"))]);
    is_fault(
        &[("a.ts", &app("accessToken"))],
        ["`accessToken` is removed", "nothing removes it"],
    );
}

#[test]
fn a_key_that_goes_to_code_that_is_not_known_is_no_certain_fault() {
    let load = "export const count = () => localStorage.getItem('cartItems');";
    for hidden in [
        "import { persist } from './made';\npersist('cartItems', items);",
        "import { keep } from 'some-store';\nkeep({ name: 'cartItems', items });",
        "import { keep } from 'some-store';\nconst CART = 'cartItems';\nkeep(CART);",
    ] {
        let found = compared(&[("a.ts", SAVE), ("b.ts", load), ("c.ts", hidden)]);
        assert_eq!(differences(&found), [""; 0], "{hidden}");
        assert_eq!(
            found.not_compared.len(),
            1,
            "{hidden}\n{:#?}",
            found.lines()
        );
        assert!(
            found.not_compared[0].reason.contains("in c.ts:"),
            "{hidden}"
        );
    }
    let page = "<script>localStorage.setItem('cartItems', x)</script>";
    let found = compared(&[("a.ts", SAVE), ("b.ts", load), ("page.html", page)]);
    assert!(found.not_compared[0].reason.ends_with("in page.html:1"));
    // Neither a type nor a comparison keeps anything.
    let beside = "type Key = 'cartItems' | 'theme';\nexport const is = (event) => event.key === 'cartItems';";
    let found = compared(&[("a.ts", SAVE), ("b.ts", load), ("c.ts", beside)]);
    assert_eq!(found.differences.len(), 1, "{:#?}", found.lines());
}

#[test]
fn a_file_that_nobody_saw_may_be_the_other_end() {
    let load = "export const count = () => localStorage.getItem('cartItems');";
    let mut ends = super::ends(&[("a.ts", SAVE), ("b.ts", load)]);
    ends.not_counted.push(NotCounted {
        place: crate::client_server::Place::top("big.ts"),
        reason: "it is too large to read".to_string(),
        hides: Hides::Everything,
    });
    let found = super::compare(&ends);
    assert!(found.differences.is_empty());
    assert!(found.not_compared[0]
        .reason
        .ends_with("it is too large to read in big.ts:1"));
}

#[test]
fn a_key_that_is_removed_under_two_names_is_for_a_person() {
    let app = |end: &str| {
        format!("export const start = (t) => localStorage.setItem('access_token', t);\nexport const token = () => localStorage.getItem('access_token');\nexport const expired = () => localStorage.removeItem('access_token');\nexport const end = () => {{ {end} }};")
    };
    let found = compared(&[("a.ts", &app("localStorage.removeItem('accessToken');"))]);
    assert_eq!((found.differences.len(), found.held.len()), (0, 1));
    assert!(
        found.lines()[1].ends_with("and removed elsewhere."),
        "{:?}",
        found.lines()
    );
    // Both names at once: the old one is cleaned up.
    is_quiet(&[(
        "a.ts",
        &app("localStorage.removeItem('access_token'); localStorage.removeItem('accessToken');"),
    )]);
}

#[test]
fn parts_of_a_key_in_another_order_are_a_fault() {
    let app = |read: &str| {
        format!(
            "export function useDay(view, today) {{
  const [day, setDay] = useState(() => localStorage.getItem({read}) ?? today);
  useEffect(() => {{ localStorage.setItem(`calendar-day:${{view.id}}`, day); }}, [day]);
}}"
        )
    };
    is_quiet(&[("a.ts", &app("`calendar-day:${view.id}`"))]);
    is_fault(
        &[("a.ts", &app("`${view.id}:calendar-day`"))],
        ["`{}:calendar-day` is read", "`calendar-day:{}` is written"],
    );
}

#[test]
fn a_folder_for_tools_hides_no_code_of_the_product() {
    for (path, hides) in [
        (".agents/skills/shop", Hides::Nothing),
        ("web/.storybook/main.ts", Hides::Nothing),
        ("web/src/big.ts", Hides::Everything),
        ("lib", Hides::Everything),
    ] {
        assert_eq!(Hides::of_missing(path), hides, "{path}");
    }
}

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
fn two_names_in_one_file_with_one_end_each_are_for_a_person() {
    let app = |read: &str| {
        format!("export const save = (v) => localStorage.setItem('basket', v);\nexport const load = () => localStorage.getItem('{read}');")
    };
    is_quiet(&[("a.ts", &app("basket"))]);
    // The place alone is no proof: a person decides.
    let found = compared(&[("a.ts", &app("cart"))]);
    assert_eq!((found.differences.len(), found.held.len()), (0, 1));
    // The same field in both values is.
    let same = |read: &str| {
        format!("export const save = (n) => localStorage.setItem('basket', JSON.stringify({{ items: n }}));\nexport const load = () => JSON.parse(localStorage.getItem('cart') ?? '{{}}').{read};")
    };
    is_fault(
        &[("a.ts", &same("items"))],
        ["`cart` is read", "`basket` is written"],
    );
    // A flag that a person sets, a sign-in of another page, and what another program reads.
    is_quiet(&[("a.ts", &same("token"))]);
    is_quiet(&[("a.ts", "if (localStorage.getItem('debug') === '1') show();\nlocalStorage.setItem('last_visit', String(Date.now()));")]);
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
    let page = "<body data-key='cartItems'></body>";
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

/// With the text of such a file only the keys that stand in it are open.
#[test]
fn a_file_that_is_too_large_opens_the_keys_that_stand_in_it() {
    let load = "export const count = () => localStorage.getItem('cartItems');";
    let with = |text: &str| {
        let mut ends = super::ends(&[("a.ts", SAVE), ("b.ts", load)]);
        crate::stored_ends::add_unread(&mut ends, "big.ts", "it is too large to read", Some(text));
        super::compare(&ends)
    };
    let data = with("export const names = ['cart', 'tide'];");
    assert_eq!((data.differences.len(), data.not_compared.len()), (1, 0));
    // It is still said that the file was not read.
    assert!(data
        .lines()
        .iter()
        .any(|line| line.contains("too large to read, in big.ts:1")));
    // It uses the store with keys of its own.
    let other = with("localStorage.setItem('cart' , a); localStorage.setItem(x + 'Item', a);");
    assert_eq!((other.differences.len(), other.not_compared.len()), (1, 0));
    for text in [
        "\nkeep('cartItems', items);",
        "localStorage.setItem('cart' + part, items)",
        "localStorage.setItem(`cart${part}`, items)",
        "localStorage.setItem(kind+\"Items\", items)",
        "localStorage.setItem(`${kind}Items`, items)",
    ] {
        let open = with(text);
        assert_eq!(
            (open.differences.len(), open.not_compared.len()),
            (0, 1),
            "{text}"
        );
    }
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

#[test]
fn two_names_of_which_only_the_ending_differs_belong_together() {
    // `app` stands in many keys.
    let more = "localStorage.setItem('app.a', '1'); show(localStorage.getItem('app.a')); localStorage.setItem('app.b', '1'); show(localStorage.getItem('app.b'));";
    let app = |written: &str, read: &str| {
        let write = format!("export const save = (v) => localStorage.setItem('{written}', v);");
        let read = format!("export const load = () => localStorage.getItem('{read}');");
        compared(&[("a.ts", &write), ("b.ts", &read), ("c.ts", more)])
    };
    for (written, read) in [
        ("app.language", "app.lang"),
        ("app.sort", "app.sort.order"),
        ("app.filters", "app.filter"),
    ] {
        assert!(app(written, written).differences.is_empty());
        let found = app(written, read);
        assert_eq!(found.differences.len(), 1, "{written} {:#?}", found.lines());
    }
    for (written, read) in [("app.visit", "app.debug"), ("app.id", "app.identity")] {
        let found = app(written, read);
        let said = (found.differences.len(), found.held.len(), found.loose.len());
        assert_eq!(said, (0, 0, 2), "{written} {:#?}", found.lines());
    }
    // A third key fits one of them as well.
    let third = "localStorage.setItem('app.languages', v);";
    let found = compared(&[
        ("a.ts", "localStorage.setItem('app.language', v);"),
        ("b.ts", "localStorage.getItem('app.lang');"),
        ("c.ts", more),
        ("d.ts", third),
    ]);
    assert!(found.differences.is_empty(), "{:#?}", found.lines());
}

/// The app keeps `quiz_` and a subject, and two more keys with that beginning.
#[test]
fn a_key_that_only_fits_a_gap_is_no_pair() {
    let app = |read: &str| {
        let write = "export const save = (s, v) => localStorage.setItem('quiz_' + s, v);\nexport const load = (s) => localStorage.getItem('quiz_' + s);";
        let page = format!("export const fold = (v) => localStorage.setItem('quiz_side_collapsed', v);\nexport const isFolded = () => localStorage.getItem('{read}');");
        compared(&[("a.ts", write), ("b.ts", &page)])
    };
    let right = app("quiz_side_collapsed");
    assert_eq!((right.both_ends, right.not_compared.len()), (2, 0));
    let wrong = app("quiz_collapsed");
    assert_eq!((wrong.differences.len(), wrong.not_compared.len()), (0, 1));
    let lines = wrong.lines();
    let says = |line: &String| {
        line.starts_with("Can't tell whether both ends of `quiz_collapsed`")
            && line.contains("`quiz_side_collapsed` is written")
            && line.contains("`quiz_{}` in a.ts:")
    };
    assert!(lines.iter().any(says), "{lines:?}");
}

/// The helper keeps the time beside each key, so each word stands in twice as many keys.
#[test]
fn a_key_that_is_kept_beside_each_key_makes_no_word_common() {
    let helper = "export const put = (key, v) => { localStorage.setItem(key, v); localStorage.setItem(key + ':ts', '1'); };\nexport const get = (key) => localStorage.getItem(key);";
    let used = "import { put, get } from './helper';\nput('dismissedPlatformBanners', 1); put('dismissedUpdates', 1); get('dismissedUpdates');";
    let read =
        "import { get } from './helper';\nexport const seen = () => get('dismissedBanners');";
    is_fault(
        &[("helper.ts", helper), ("a.ts", used), ("b.ts", read)],
        [
            "`dismissedBanners` is read",
            "`dismissedPlatformBanners` is written",
        ],
    );
}

//! What stands inside a stored value: fields and texts. Every fault has a correct twin, and what
//! is not shown is named.

use super::{compared, differences};

#[track_caller]
fn is_quiet(source: &str) {
    let found = compared(&[("src/a.ts", source)]);
    assert_eq!(differences(&found), [""; 0], "{source}");
    assert!(
        found.fields_not_shown.is_empty(),
        "{:?}\n{source}",
        found.fields_not_shown
    );
}

#[track_caller]
fn is_fault(source: &str, part: &str) {
    let found = compared(&[("src/a.ts", source)]);
    let said = differences(&found);
    assert_eq!(said.len(), 1, "{:#?}\n{source}", found.lines());
    assert!(said[0].contains(part), "{part}: {said:?}");
}

#[track_caller]
fn is_not_shown(source: &str) {
    let found = compared(&[("src/a.ts", source)]);
    assert_eq!(differences(&found), [""; 0], "{source}");
    assert_eq!(found.fields_not_shown, ["line"], "{source}");
    assert!(found.lines()[0].contains("does not show what is written: `line`"));
}

/// Ways to read the field `NAME` of the value under `line`, which nothing copes with.
const READS: &[&str] = &[
    "export const load = () => JSON.parse(localStorage.getItem('line')).NAME.toFixed(0);",
    "export const load = () => { const line = JSON.parse(localStorage.getItem('line') ?? '{}'); return line.NAME * 2; };",
    "export const load = () => { const { NAME } = JSON.parse(localStorage.getItem('line')!) as Line; show(NAME); };",
    "export const load = () => { const raw = localStorage.getItem('line'); if (!raw) return null; const line: Line = JSON.parse(raw); show(line.NAME); };",
    "const stored = () => JSON.parse(localStorage.getItem('line') || '{}');\nexport const load = () => show(stored().NAME);",
    "function read(key: string) { try { const raw = window.localStorage.getItem(key); return raw ? JSON.parse(raw) : null; } catch { return null; } }\nexport const load = () => { const line = read('line'); if (line) show(line.NAME); };\nexport const other = () => show(read('other').title);",
    "const get = (key: string) => localStorage.getItem(key);\nexport const load = () => { const line = JSON.parse(get('line')!); show(line.NAME); };",
];

/// Ways to write the value under `line` with the field `NAME`.
const WRITES: &[&str] = &[
    "export const save = (NAME: number) => localStorage.setItem('line', JSON.stringify({ NAME }));",
    "export const save = (n: number) => { const line = { NAME: n, id: 1 }; localStorage.setItem('line', JSON.stringify(line)); };",
    "type Stored = { NAME: number };\nexport function save(line: Stored) { localStorage.setItem('line', JSON.stringify(line)); }",
    "const put = (key: string, value: unknown) => localStorage.setItem(key, JSON.stringify(value));\nexport const save = (n: number) => put('line', { NAME: n });\nput('other', { title: 'a' });",
    "const put = (key: string, value: string) => localStorage.setItem(key, value);\nexport const save = (n: number) => put('line', JSON.stringify({ NAME: n }));",
];

fn source(read: &str, reads: &str, write: &str, writes: &str) -> String {
    format!(
        "{}\n{}\n",
        read.replace("NAME", reads),
        write.replace("NAME", writes)
    )
}

#[test]
fn a_field_that_nothing_writes_is_a_fault() {
    for (n, read) in READS.iter().enumerate() {
        for (m, write) in WRITES.iter().enumerate() {
            // A type of its own for the reader says nothing about what is written.
            let _ = (n, m);
            is_quiet(&source(read, "quantity", write, "quantity"));
            let bad = source(read, "quantity", write, "qty");
            is_fault(&bad, "reads `quantity`");
        }
    }
}

#[test]
fn a_field_that_the_code_copes_without_is_a_fault_beside_one_that_is_lost() {
    let read =
        "export const load = () => JSON.parse(localStorage.getItem('line') ?? '{}').NAME ?? 1;";
    let one =
        "export const save = (n) => localStorage.setItem('line', JSON.stringify({ NAME: n }));";
    is_quiet(&source(read, "quantity", one, "quantity"));
    is_fault(
        &source(read, "quantity", one, "qty"),
        "`qty` is written in src/a.ts:2, and nothing reads it",
    );
    // An older field that nobody writes any more, beside those that are.
    is_quiet(
        "export const save = (n) => localStorage.setItem('line', JSON.stringify({ quantity: n }));
export const load = () => { const l = JSON.parse(localStorage.getItem('line') ?? '{}'); return l.quantity ?? l.qty ?? 1; };",
    );
    is_quiet(
        "export const save = (n) => localStorage.setItem('line', JSON.stringify({ quantity: n }));
export const load = () => { const l = JSON.parse(localStorage.getItem('line') ?? '{}'); if (l.qty) l.quantity = l.qty; return l.quantity; };",
    );
}

#[test]
fn a_schema_reads_the_fields_it_names() {
    let app = |field: &str, given: &str| {
        format!(
            "import {{ z }} from 'zod';
const Settings = z.object({{ {field}: z.string().default('EUR'), density: z.string().default('normal') }});
export const save = (code: string, density: string) => localStorage.setItem('settings', JSON.stringify({{ {given}: code, density }}));
export const load = () => Settings.parse(JSON.parse(localStorage.getItem('settings') ?? '{{}}')).{field};"
        )
    };
    is_quiet(&app("currency", "currency"));
    is_fault(
        &app("currency", "currency_code"),
        "`currency_code` is written",
    );
}

#[test]
fn a_value_that_is_put_together_from_what_was_there_keeps_its_fields() {
    let app = |read: &str| {
        format!(
            "const load = () => JSON.parse(localStorage.getItem('line') ?? '{{}}');
export const setTheme = (theme) => localStorage.setItem('line', JSON.stringify({{ ...load(), theme }}));
export const setSize = (size) => localStorage.setItem('line', JSON.stringify({{ ...load(), size }}));
export const show = () => draw(load().theme, load().{read}.toFixed());"
        )
    };
    is_quiet(&app("size"));
    is_fault(&app("fontSize"), "reads `fontSize`");
}

#[test]
fn what_is_written_and_not_shown_is_named_for_its_key() {
    let read =
        "export const load = () => JSON.parse(localStorage.getItem('line')).quantity.toFixed(0);";
    for write in [
        "export const save = (line) => localStorage.setItem('line', JSON.stringify(line));",
        "export const save = (more) => localStorage.setItem('line', JSON.stringify({ id: 1, ...more }));",
        "export const save = () => localStorage.setItem('line', JSON.stringify(store.current()));",
        "export const save = (line) => localStorage.setItem('line', line);",
        "export const save = (n) => { const line = { id: 1 }; fill(line, n); localStorage.setItem('line', JSON.stringify(line)); };",
    ] {
        is_not_shown(&format!("{write}\n{read}"));
    }
    // A name that comes in while the app runs may be any.
    is_quiet(
        "export const save = (n) => localStorage.setItem('line', JSON.stringify({ quantity: n }));
export const load = (key) => JSON.parse(localStorage.getItem('line'))[key];",
    );
}

#[test]
fn a_list_has_no_fields_and_a_method_is_none() {
    is_quiet(
        "export const save = (items: string[]) => localStorage.setItem('line', JSON.stringify(items));
export const load = () => { const all = JSON.parse(localStorage.getItem('line') ?? '[]'); return all.length ? all.map((one) => one.trim()) : []; };",
    );
}

#[test]
fn a_text_that_is_never_written_is_a_fault() {
    let app = |written: &str, read: &str| {
        format!(
            "export const close = () => localStorage.setItem('seen', '{written}');
export const isClosed = () => localStorage.getItem('seen') === '{read}';"
        )
    };
    is_quiet(&app("1", "1"));
    is_fault(
        &app("1", "true"),
        "compares it with `true`, and only `1` is written",
    );
    // An older text beside the new one.
    is_quiet("export const close = () => localStorage.setItem('seen', '1');
export const isClosed = () => { const seen = localStorage.getItem('seen'); return seen === '1' || seen === 'true'; };");
    // The code does not show what is written.
    is_quiet(
        "export const close = (v) => localStorage.setItem('seen', String(v));
export const isClosed = () => localStorage.getItem('seen') === 'true';",
    );
    let switched = |case: &str| {
        format!(
            "export const dark = () => sessionStorage.setItem('mode', 'dark');
export const light = () => sessionStorage.setItem('mode', 'light');
export function draw() {{ switch (sessionStorage.getItem('mode')) {{ case '{case}': return night(); default: return day(); }} }}"
        )
    };
    is_quiet(&switched("dark"));
    is_fault(&switched("night"), "compares it with `night`");
}

#[test]
fn a_cookie_has_an_inside_as_well() {
    let app = |read: &str| {
        format!(
            "import {{ cookies }} from 'next/headers';
export async function save(open: boolean) {{ (await cookies()).set('panel', JSON.stringify({{ open, width: 200 }})); }}
export async function load() {{ const jar = await cookies(); const panel = JSON.parse(jar.get('panel')?.value ?? '{{}}'); return panel.{read} + panel.width; }}"
        )
    };
    is_quiet(&app("open"));
    is_fault(&app("isOpen"), "`open` is written");
}

#[test]
fn a_type_says_what_the_state_of_a_page_holds() {
    let app = |read: &str| {
        format!(
            "import {{ useEffect, useState }} from 'react';
interface Item {{ id: string; quantity: number; note?: string }}
export function Cart() {{
  const [items, setItems] = useState<Item[] | null>(null);
  useEffect(() => {{ if (items) localStorage.setItem('line', JSON.stringify(items)); }}, [items]);
}}
export function total() {{
  let sum = 0;
  for (const item of JSON.parse(localStorage.getItem('line') ?? '[]')) sum += item.{read} * 2;
  return sum;
}}"
        )
    };
    is_quiet(&app("quantity"));
    is_fault(&app("qty"), "reads `[].qty`");
}

#[test]
fn a_field_of_an_item_and_one_below_another_are_compared() {
    let app = |read: &str| {
        format!(
            "export const save = (id, n) => localStorage.setItem('line', JSON.stringify({{ shop: {{ name: 'a' }}, items: [{{ id, quantity: n }}] }}));
export const load = () => {{ const line = JSON.parse(localStorage.getItem('line')); show(line.shop.name); return line.items.map((item) => item.id + item.{read}); }};"
        )
    };
    is_quiet(&app("quantity"));
    is_fault(
        &app("qty"),
        "reads `items[].qty` from it, and nothing writes that. `items[].quantity`",
    );
    is_fault(
        &app("quantity").replace("line.shop.name", "line.shop.title"),
        "reads `shop.title`",
    );
    // Items that come from code that is not shown.
    let open = app("qty").replace("[{ id, quantity: n }]", "made(id)");
    let found = compared(&[("src/a.ts", &open)]);
    assert_eq!(differences(&found), [""; 0]);
    assert_eq!(found.fields_not_shown, ["line"]);
}

#[test]
fn a_form_from_before_that_the_code_asks_for_is_worth_knowing_and_no_fault() {
    let app = |old: &str| {
        format!(
            "export const save = (layout) => localStorage.setItem('line', JSON.stringify({{ layout }}));
export const load = () => {{
  const saved = JSON.parse(localStorage.getItem('line') ?? '{{}}');
  if (Array.isArray(saved.layout)) return saved.layout;
  {old}
  return [];
}};"
        )
    };
    for old in [
        "if (Array.isArray(saved.order)) return saved.order.map(place);",
        "if (typeof saved.order === 'object') return place(saved.order);",
        "if (saved.order !== undefined && saved.order.length > 0) return place(saved.order);",
    ] {
        let found = compared(&[("src/a.ts", &app(old))]);
        assert_eq!(differences(&found), [""; 0], "{old}");
        assert_eq!(found.without.len(), 1, "{old}");
        let lines = found.lines();
        assert!(
            lines[1].starts_with("Worth knowing: `line` in local storage: the code"),
            "{lines:?}"
        );
    }
    // It asks for one field and another one gets lost.
    let bad = "export const save = (me, n) => localStorage.setItem('line', JSON.stringify({ owner: me, n }));
export const load = (me) => { const saved = JSON.parse(localStorage.getItem('line') ?? '{}'); return saved.principal !== me || typeof saved.n !== 'number' ? 0 : saved.n; };";
    is_fault(bad, "`owner` is written");
}

/// What an older version saved is taken over, and the new value has a version or a date that
/// nobody reads.
#[test]
fn an_old_field_beside_a_date_that_nobody_reads_is_no_fault() {
    let app = |written: &str, read: &str| {
        format!("export const save = (items, theme) => localStorage.setItem('line', JSON.stringify({{ {written} }}));
export const load = () => {{ const p = JSON.parse(localStorage.getItem('line') ?? '{{}}'); {read} }};")
    };
    for (written, read) in [
        (
            "version: 2, items",
            "return { items: p.items ?? [], coupon: p.coupon ?? null };",
        ),
        (
            "theme, savedAt: Date.now()",
            "const old = p.colour; if (old) return old; return p.theme;",
        ),
        (
            "theme, savedAt: Date.now()",
            "if (p.mode === 'night') return 'dark'; return p.theme;",
        ),
    ] {
        let found = compared(&[("src/a.ts", &app(written, read))]);
        assert_eq!(differences(&found), [""; 0], "{read}");
        assert_eq!(found.without.len(), 1, "{read} {:#?}", found.lines());
    }
    // The two names are alike.
    is_fault(
        &app("version: 2, itemsList: items", "return p.items ?? [];"),
        "reads `items` from it, and nothing writes that. `itemsList` is written",
    );
}

#[test]
fn a_text_of_an_older_version_is_worth_knowing() {
    let save =
        "export const save = (dark) => localStorage.setItem('mode', dark ? 'dark' : 'light');\n";
    let old = "export const load = () => { if (localStorage.getItem('mode') === 'night') return 'dark'; return localStorage.getItem('mode'); };";
    let found = compared(&[("src/a.ts", &format!("{save}{old}"))]);
    assert_eq!(
        (found.differences.len(), found.without.len()),
        (0, 1),
        "{:#?}",
        found.lines()
    );
    is_fault(
        &format!("{save}export const isDark = () => localStorage.getItem('mode') === 'night';"),
        "compares it with `night`",
    );
}

/// The key comes from a function with a parameter, and the app calls it with a plain text or with
/// a value.
#[test]
fn a_key_from_a_function_is_compared_whatever_it_is_called_with() {
    let app = |read: &str, calls: &str| {
        format!("const key = (s) => `ui.${{s}}`;
export const save = (s, a) => localStorage.setItem(key(s), JSON.stringify({{ open: a, width: 3 }}));
export const load = (s) => {{ const p = JSON.parse(localStorage.getItem(key(s))); return [p.{read}, p.width]; }};
{calls}")
    };
    for calls in [
        "",
        "load('a'); save(user.id, 1);",
        "load(user.id); save('a', 1);",
        "load('a'); save('a', 1);",
        "load('a'); load(user.id); save(user.id, 1);",
    ] {
        is_quiet(&app("open", calls));
        is_fault(&app("isOpen", calls), "reads `isOpen` from it");
    }
}

/// The helper of an app is one object, and its methods call one another by `this`.
#[test]
fn a_method_that_uses_another_one_of_its_object_is_followed() {
    let store = "export const Store = {
  get(key) { return JSON.parse(localStorage.getItem(key)); },
  set(key, value) { localStorage.setItem(key, JSON.stringify(value)); },
  add(key, name) { const all = this.get(key) || {}; all[name] = true; [1].forEach(() => this.set(key, all)); },
};";
    let app = |key: &str| {
        let used = format!("import {{ Store }} from './store';\nexport const open = () => Store.get('open-parts');\nexport const fold = (n) => Store.add('{key}', n);");
        compared(&[("src/store.js", store), ("src/a.js", &used)])
    };
    assert_eq!(app("open-parts").both_ends, 1);
    let wrong = differences(&app("openParts"));
    assert_eq!(wrong.len(), 1);
    // Both places are those that give the name, and not the helper.
    assert!(
        wrong[0].contains("in src/a.js:2, and nothing writes it"),
        "{wrong:?}"
    );
    assert!(wrong[0].contains("in src/a.js:3"), "{wrong:?}");
}

/// An older version of the app stored the field under another name, and the value says which it is.
#[test]
fn a_field_of_an_older_version_is_no_fault() {
    let app = |read: &str| {
        let save = "export const save = (name, open) => localStorage.setItem('profile', JSON.stringify({ v: 2, name, open }));";
        let load = format!("export function load() {{\n  const p = JSON.parse(localStorage.getItem('profile'));\n  {read}\n}}");
        compared(&[("save.js", save), ("load.js", &load)])
    };
    for read in [
        "if (p.v === 2) return p.name; return p.title.trim();",
        "if (p.v === 2) { return p.name; } else { return p.title.trim(); }",
        "if ('title' in p) return p.title.trim(); return p.name;",
        "if (p.v !== 2) { return p.title.trim(); } show(p.name);",
        "switch (p.v) { case 2: return p.name; default: return p.title.trim(); }",
    ] {
        assert_eq!(differences(&app(read)), [""; 0], "{read}");
    }
    // Another field picks the way: it is worth knowing.
    let found = app("if (p.open) return p.name; return p.title.trim();");
    assert_eq!((found.differences.len(), found.without.len()), (0, 1));
    for read in [
        "if (!p) return null; return p.title.trim();",
        "if (p.v !== 2) return null; return p.title.trim();",
        "if (p.open) show(1); return p.title.trim();",
        "return p.title.trim();",
    ] {
        assert_eq!(differences(&app(read)).len(), 1, "{read}");
    }
}

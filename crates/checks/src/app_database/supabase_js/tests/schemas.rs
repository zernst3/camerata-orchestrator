//! Rows whose names a schema says, and rows that are a copy of another one.

use super::*;

const SCHEMAS: &str = "import { z } from 'zod';
const base = { id: z.string(), note: z.string().optional() };
const Order = z.object({ ...base, total: z.number() });
const Change = Order.partial().omit({ total: true }).extend({ state: z.enum(['a']) });
type Row = z.infer<typeof Order>;
";

fn written(code: &str) -> Vec<String> {
    asked(&format!("{SCHEMAS}{code}"))
}

#[test]
fn a_checked_row_has_the_names_of_its_schema() {
    for (code, names) in [
        ("const row = Order.parse(body); supabase.from('orders').insert(row);", "id, note, total"),
        ("supabase.from('orders').update(Change.parse(await req.json())).eq('id', 1);", "id, note, state"),
        ("const done = Order.safeParse(body); supabase.from('orders').insert({ ...done.data, by: 1 });",
         "by, id, note, total"),
        ("const { data } = Order.safeParse(body); supabase.from('orders').insert(data);", "id, note, total"),
        ("const add = (row: Row) => supabase.from('orders').insert(row);", "id, note, total"),
        ("const add = (row: Omit<z.infer<typeof Order>, 'note'> & { by: string }) => supabase.from('orders').insert([row]);",
         "by, id, total"),
        ("const { note, ...rest } = Order.parse(body); supabase.from('orders').insert(rest);", "id, total"),
        ("const add = ({ id, ...rest }: Row) => supabase.from('orders').insert(rest);", "note, total"),
        ("const api = { add: base2.input(Order).mutation(({ input }) => supabase.from('orders').insert(input)) };",
         "id, note, total"),
        ("const add = client2.schema(Order).action(async ({ parsedInput }) => { await supabase.from('orders').insert({ ...parsedInput }); });",
         "id, note, total"),
    ] {
        let reads = if code.contains(".eq(") { "reads[id] " } else { "" };
        assert_eq!(written(code), [format!("orders {reads}writes[{names}]")], "{code}");
    }
}

#[test]
fn a_schema_that_lets_others_through_does_not_show_all() {
    for code in [
        "const Open = Order.passthrough(); supabase.from('orders').insert(Open.parse(body));",
        "const Other = Order.transform(toRow2); supabase.from('orders').insert(Other.parse(body));",
        "const done = Order.safeParse(body); supabase.from('orders').insert(done);",
        "supabase.from('orders').insert(json.parse(body));",
    ] {
        let found = written(code);
        assert!(found[0].contains('*'), "{code} {found:?}");
    }
}

#[test]
fn a_copy_of_a_row_has_its_names() {
    let clean = "function clean<T>(input: T): T { const out = { ...input } as T;
        Object.keys(out).forEach((key) => { if (out[key as keyof T] === undefined) { out[key as keyof T] = null; } });
        return out; }\n";
    for (code, names) in [
        ("supabase.from('orders').insert(clean({ id: 1, total: 2 }));", "id, total"),
        ("const add = (row: Row) => supabase.from('orders').insert(clean({ ...row, by: 1 }));",
         "by, id, note, total"),
        ("const at = (row) => ({ ...row, at: 1 }); supabase.from('orders').insert(at({ id: 1 }));", "at, id"),
        ("supabase.from('orders').insert(Object.fromEntries(Object.entries({ id: 1, note }).filter(([, v]) => v)));",
         "id, note"),
    ] {
        let found = written(&format!("{clean}{code}"));
        assert_eq!(found, [format!("orders writes[{names}]")], "{code}");
    }
    let open = "supabase.from('orders').insert(clean(body));";
    assert!(written(&format!("{clean}{open}"))[0].contains('*'));
}

#[test]
fn a_name_that_only_some_forms_have_is_kept_apart() {
    let sometimes = |code: &str| {
        let text = format!("{CLIENT}{SCHEMAS}{code}");
        read(&[("src/a.ts", &text)]).queries[0].sometimes.clone()
    };
    for (code, names) in [
        ("const add = (row: { id: string; a: string } | { id: string; b: string }) => supabase.from('orders').insert(row);",
         vec!["a", "b"]),
        ("const add = (row: { id: string } & ({ a: string } | { a: string; b: string })) => supabase.from('orders').insert(row);",
         vec!["b"]),
        ("const add = (row: { a: string } | { b: string }) => supabase.from('orders').insert({ ...row, a: 1, b: 2 });",
         vec![]),
        ("function make(x) { if (x) return { error: x }; return { id: 1, total: 2 }; }
          const made = make(a); supabase.from('orders').insert({ ...made, id: 2 });", vec!["error", "total"]),
        ("const Any = z.union([z.object({ a: z.string() }), z.object({ a: z.string(), b: z.string() })]);
          supabase.from('orders').insert(Any.parse(x));", vec!["b"]),
        ("supabase.from('orders').insert(x ? { a: 1 } : { b: 1 });", vec![]),
    ] {
        assert_eq!(sometimes(code), names, "{code}");
    }
}

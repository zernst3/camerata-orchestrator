//! Rows, filters and columns that the code puts together in several places.

use super::*;

/// The whole queries, without the reasons.
fn whole(code: &str) -> Vec<String> {
    let found = read(&[("src/a.ts", &format!("{CLIENT}{code}"))]);
    assert_eq!(found.queries_not_read, [], "{code}");
    let open: Vec<&String> = found.queries.iter().flat_map(|q| &q.open).collect();
    assert!(open.is_empty(), "{code}: {open:?}");
    found.queries.iter().map(said).collect()
}

#[test]
fn the_input_of_a_tool_has_the_names_of_its_schema() {
    for code in [
        "tool({ inputSchema: Order, execute: async (order) => supabase.from('orders').insert(order) });",
        "tool({ parameters: z.object({ total: z.number(), note: z.string() }),
           async execute(order) { await supabase.from('orders').insert(order); } });",
        "tool(async (order) => supabase.from('orders').insert(order), { name: 'add', schema: Order });",
    ] {
        let code = format!(
            "import {{ z }} from 'zod';
             const Order = z.object({{ total: z.number(), note: z.string() }});\n{code}"
        );
        assert_eq!(whole(&code), ["orders writes[note, total]"], "{code}");
    }
}

#[test]
fn a_method_behind_a_type_is_called() {
    let code = "await (supabase.rpc as any)('close', { day: 1 }); await (supabase as any).from('orders').select('id');";
    assert_eq!(whole(code), ["orders reads[id]", "close(day)"]);
}

#[test]
fn a_row_that_gets_another_value_has_the_names_of_each() {
    let code = "let row: Record<string, unknown> = {};
        switch (field) { case 'a': row = { title }; break; case 'b': row = { goal: 1 }; }
        supabase.from('orders').update(row);";
    assert_eq!(whole(code), ["orders writes[goal, title]"]);
    let open = "let row = {}; if (a) row = other(); supabase.from('orders').update(row);";
    assert_eq!(asked(open), ["orders writes[*]"]);
}

#[test]
fn a_key_that_is_put_into_a_path_leaves_the_column_shown() {
    let code = "supabase.from('orders').select(`id, kept:extra->${key}`).order(`meta->>${by}`);";
    assert_eq!(whole(code), ["orders reads[extra, id, meta]"]);
    assert_eq!(
        asked("supabase.from('orders').select(`id, ${column}`);"),
        ["orders reads[*]"]
    );
    let joined =
        "supabase.from('orders').select('id').or(all.map((one) => `note.cs.${one}`).join(','));";
    assert_eq!(whole(joined), ["orders reads[id, note]"]);
}

#[test]
fn a_function_that_a_caller_hands_over_adds_to_the_query() {
    let recent = "function recent(scope = (q) => q) {
          return scope(supabase.from('orders').select('id')).order('at'); }\n";
    let code = format!("{recent} recent((q) => q.eq('state', 'new')); recent();");
    assert_eq!(whole(&code), ["orders reads[at, id, state]"]);
    let code = format!("{recent} recent(other);");
    let found = read(&[("src/a.ts", &format!("{CLIENT}{code}"))]);
    assert_eq!(found.queries[0].open.len(), 1);
}

#[test]
fn a_client_from_a_file_that_is_not_there_names_the_file() {
    let code = "import { db } from '../shared/db'; import { make } from './make';
        db.from('orders').select('id'); const own = make(); own.from('orders').select('id');";
    let found = read(&[("src/a.ts", code)]);
    let why: Vec<&str> = found
        .queries_not_read
        .iter()
        .map(|n| n.reason.as_str())
        .collect();
    assert!(
        matches!(why[..], [one, other] if one.ends_with("`../shared/db`") && other.ends_with("`./make`")),
        "{why:?}"
    );
}

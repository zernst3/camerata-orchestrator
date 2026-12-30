//! Rows and columns that the code shows only by a type, or by what the callers of a function give.

use super::*;

const TABLE: &str = "create table projects (
  id uuid primary key, title text not null, owner_id uuid not null, note text
);";
/// What `supabase gen types` writes.
const LIVE: &str = r#"
export type Database = { public: { Tables: { projects: {
  Row: { id: string; title: string; owner_id: string; note: string | null };
  Insert: { id?: string; title: string; owner_id: string; note?: string | null };
  Update: { id?: string; title?: string; owner_id?: string; note?: string | null };
} }; Functions: {} } };
export type TablesInsert<T extends keyof Database["public"]["Tables"]> =
  Database["public"]["Tables"][T]["Insert"];
export type TablesUpdate<T extends keyof Database["public"]["Tables"]> =
  Database["public"]["Tables"][T]["Update"];
"#;

fn asked(code: &str) -> Comparison {
    let import = "import type { Database, TablesInsert, TablesUpdate } from './live';";
    let more = [
        ("src/live.ts", LIVE),
        (
            "src/own.ts",
            "import { Database } from './live';
             export type Row<T extends string> = Database['public']['Tables'][T]['Insert'];
             export type NewProject = Row<'projects'>;
             export interface Draft { title: string; owner_id: string }
             export interface Named extends Draft { colour: string }",
        ),
        ("src/all.ts", "export * from './own';"),
    ];
    compared_with(&[TABLE], &format!("{import}\n{code}"), &more)
}

/// The query is compared in full, and nothing is wrong with it.
fn is_silent(code: &str) {
    let found = asked(code);
    assert!(
        differences(&found).is_empty(),
        "{code}\n{:?}",
        differences(&found)
    );
    assert!(
        found.not_compared.is_empty(),
        "{code}\n{:?}",
        found.not_compared
    );
    assert_eq!(found.compared, 1, "{code}");
}

#[test]
fn a_row_with_a_type_of_the_live_database_is_compared_in_full() {
    for code in [
        "const add = (row: TablesInsert<'projects'>) => supabase.from('projects').insert(row);",
        "const add = (rows: TablesInsert<'projects'>[]) => supabase.from('projects').insert(rows);",
        "const add = (row: TablesInsert<'projects'>) => supabase.from('projects').insert([row]);",
        "const save = (id: string, row: Partial<TablesUpdate<'projects'>>) =>
           supabase.from('projects').update(row).eq('id', id);",
        "const save = (row: Omit<TablesUpdate<'projects'>, 'id'>) =>
           supabase.from('projects').update({ ...row, note: 'a' });",
        "type New = Database['public']['Tables']['projects']['Insert'];
         function add(row: New) { return supabase.from('projects').insert(row); }",
        "const add = ({ row }: { row: TablesInsert<'projects'> }) =>
           supabase.from('projects').insert(row);",
        "const row = build() as TablesInsert<'projects'>; supabase.from('projects').insert(row);",
        "const row: TablesInsert<'projects'> = build(); supabase.from('projects').insert(row);",
        "import { NewProject } from './all';
         const add = (row: NewProject) => supabase.from('projects').insert(row);",
    ] {
        is_silent(code);
    }
}

#[test]
fn a_name_beside_such_a_type_is_still_compared() {
    let code = "const save = (row: TablesUpdate<'projects'>) =>
        supabase.from('projects').update({ ...row, colour: 'red' }).eq('id', 1);";
    let found = asked(code);
    assert_eq!(differences(&found), ["column projects.colour (never made)"]);
    assert!(found.not_compared.is_empty(), "{:?}", found.not_compared);
}

#[test]
fn a_type_that_the_app_writes_shows_its_names() {
    let wrong = "function add(row: { title: string; owner_id: string; colour: string }) {
          return supabase.from('projects').insert(row); }";
    let expected = ["column projects.colour (never made)"];
    assert_eq!(differences(&asked(wrong)), expected);
    let above = "import { Named } from './own';
        const add = (row: Named) => supabase.from('projects').insert(row);";
    assert_eq!(differences(&asked(above)), expected);
    let own = "import { Draft } from './own';
        async function add(row: Draft) { await supabase.from('projects').insert(row); }";
    is_silent(
        &own.replace("Draft", "Row")
            .replace("row: Row", "row: Row<'projects'>"),
    );
    is_silent(
        "function add(row: { id: string; title: string; owner_id: string }) {
          return supabase.from('projects').insert(row); }",
    );
}

#[test]
fn a_value_that_shows_its_names_counts_before_its_type() {
    let code = "const row: { title: string; [key: string]: unknown } = { title: 'a', colour: 'b' };
        supabase.from('projects').update(row).eq('id', 1);";
    let expected = ["column projects.colour (never made)"];
    assert_eq!(differences(&asked(code)), expected);
}

#[test]
fn a_row_may_hold_more_than_its_type_says() {
    let code = "function add(row: { id: string; title: string }) {
        return supabase.from('projects').insert(row); }";
    let found = asked(code);
    assert!(differences(&found).is_empty(), "{:?}", differences(&found));
    assert_eq!(
        reason(&found, "projects.owner_id"),
        "the type of the new row does not name it, and the row may hold more than its type says"
    );
}

#[test]
fn a_type_that_does_not_show_all_its_names_stays_open() {
    for code in [
        "const add = (row: any) => supabase.from('projects').insert(row);",
        "const add = (row: Record<string, unknown>) => supabase.from('projects').insert(row);",
        "const add = (row: { title: string; [k: string]: string }) =>
           supabase.from('projects').update(row);",
        "const add = <T>(row: T) => supabase.from('projects').insert(row);",
        "import { Order } from 'some-package';
         const add = (row: Order) => supabase.from('projects').insert(row);",
        // The type of another table.
        "const add = (row: Database['public']['Tables']['people']['Insert']) =>
           supabase.from('projects').insert(row);",
    ] {
        let found = asked(code);
        assert!(
            differences(&found).is_empty(),
            "{code}\n{:?}",
            differences(&found)
        );
        let reasons: Vec<&str> = found
            .not_compared
            .iter()
            .map(|n| n.reason.as_str())
            .collect();
        assert_eq!(reasons, [reasons::NOT_ALL_NAMES], "{code}");
    }
}

#[test]
fn a_column_that_the_callers_or_the_type_name() {
    let list =
        "function list(by = 'title') { return supabase.from('projects').select('id').order(by); }";
    is_silent(&format!("{list} list(); list('note');"));
    let wrong = format!("{list} list(); list('rank');");
    let expected = ["column projects.rank (never made)"];
    assert_eq!(differences(&asked(&wrong)), expected);
    let typed = "type By = 'title' | 'rank';
        const list = async (by: By) => { await supabase.from('projects').select('id').order(by); };";
    assert_eq!(differences(&asked(typed)), expected);
    // Nobody calls it here, or one call does not show what it gives.
    for code in [list.to_string(), format!("{list} list(params.get('by'));")] {
        let found = asked(&code);
        assert!(differences(&found).is_empty(), "{code}");
        assert_eq!(
            found.not_compared.len(),
            1,
            "{code}\n{:?}",
            found.not_compared
        );
    }
}

#[test]
fn a_name_of_one_form_of_a_row_is_no_certain_fault() {
    let both =
        "const save = (row: { id: string; created_by: string } | { id: string; note: string }) =>
        supabase.from('projects').update(row).eq('id', row.id);";
    let found = asked(both);
    assert_eq!(differences(&found), Vec::<String>::new());
    let open: Vec<&str> = found
        .not_compared
        .iter()
        .map(|n| n.reason.as_str())
        .collect();
    assert_eq!(open.len(), 1, "{open:?}");
    assert_eq!(open, [reasons::ALLOWED]);
    // Every form has it, so the row that goes there has it too.
    let every = both.replace("note: string", "created_by: string");
    assert_eq!(asked(&every).differences.len(), 1);
}

#[test]
fn a_name_that_old_types_keep_is_said() {
    let gone = [TABLE, "alter table projects rename column note to remark;"];
    let code = "supabase.from('projects').select('id, note');";
    let found = compared_with(&gone, code, &[("src/live.ts", LIVE)]);
    assert!(found.differences.is_empty() && found.in_types_only.is_empty());
    let open: Vec<&str> = found
        .not_compared
        .iter()
        .map(|n| n.reason.as_str())
        .collect();
    assert_eq!(open.len(), 1);
    assert!(open[0].contains("the types are old"), "{open:?}");
    assert_eq!(compared_with(&gone, code, &[]).differences.len(), 1);
}

#[test]
fn a_column_of_another_table_that_may_be_asked_is_no_certain_fault() {
    let tables = "create table bills (id uuid primary key, paid boolean);
                  create table visits (id uuid primary key, day date);";
    let said = |code: &str| {
        let found = compared_with(&[tables], code, &[]);
        let open = found.not_compared.iter().map(|n| n.reason.clone());
        (found.differences.len(), open.collect::<Vec<_>>())
    };
    for code in [
        "const TABLE_OF = { bill: 'bills', visit: 'visits' };
         const one = (kind: keyof typeof TABLE_OF) => {
           if (kind === 'bill') return supabase.from(TABLE_OF[kind]).select('id, paid'); };",
        "const one = (table: 'bills' | 'visits') => supabase.from(table).select('id, paid');",
    ] {
        let (faults, open) = said(code);
        assert_eq!((faults, open.len()), (0, 1), "{code} {open:?}");
        assert!(
            open[0].contains("one of the others has the column"),
            "{open:?}"
        );
        // None of the tables has it.
        assert_eq!(said(&code.replace("paid')", "payed')")).0, 2, "{code}");
    }
    let each =
        "for (const table of ['bills', 'visits']) await supabase.from(table).select('paid');";
    assert_eq!(said(each).0, 1);
}

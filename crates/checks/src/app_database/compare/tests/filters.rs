//! Filters whose values are put in, and queries behind a condition: the names in them are compared.

use super::*;
use crate::app_database::compare::reasons;

const ORDERS: &str = "create table orders (id int, status text, note text, total int);";

fn of(code: &str) -> (Vec<String>, Vec<String>) {
    let found = compared(&[ORDERS], code);
    let reasons = found.not_compared.iter().map(|n| n.reason.clone());
    (differences(&found), reasons.collect())
}

#[test]
fn the_columns_of_an_or_filter_are_compared() {
    let right = "supabase.from('orders').select('id')
        .or(`status.ilike.%${term}%,and(total.gt.${least},note.is.null),id.in.(${ids.join(',')})`);";
    assert_eq!(of(right), (vec![], vec![]));
    let wrong = right.replace("note.is", "remark.is");
    assert_eq!(
        of(&wrong),
        (
            vec!["column orders.remark (never made)".to_string()],
            vec![]
        )
    );
}

#[test]
fn an_or_filter_that_does_not_show_its_columns_is_open() {
    for code in [
        "supabase.from('orders').select('id').or(filters.join(','));",
        "supabase.from('orders').select('id').or(`${column}.eq.1`);",
        "supabase.from('orders').select('id').or(`status.eq.new,${more}`);",
    ] {
        assert_eq!(
            of(code),
            (vec![], vec![reasons::NOT_ALL_NAMES.to_string()]),
            "{code}"
        );
    }
}

#[test]
fn a_check_whether_there_is_a_query_makes_it_no_other_one() {
    let code = |column: &str| {
        format!(
            "function open() {{
                const base = supabase.from('orders').select('id') as any;
                if (typeof base?.neq !== 'function' || typeof base?.limit !== 'function') return null;
                return base.eq('status', 'new');
            }}
            export async function a() {{
                const query = open();
                if (!query || typeof query.gt !== 'function') return;
                if (query && typeof query.gt === 'function') await query.gt('{column}', 0);
            }}
            export const b = (id) => isNaN(id) ? Promise.resolve({{ data: [] }}) : open().eq('id', id);"
        )
    };
    assert_eq!(of(&code("total")), (vec![], vec![]));
    assert_eq!(
        of(&code("sum")),
        (vec!["column orders.sum (never made)".to_string()], vec![])
    );
}

#[test]
fn a_query_file_with_a_parameter_called_into_hides_nothing() {
    let query = [(
        "src/queries/count.sql",
        "select count(*) from orders where id = any(:into::int[]);",
    )];
    let found = compared_with(
        &[ORDERS],
        "supabase.from('orders').select('colour');",
        &query,
    );
    assert_eq!(differences(&found), ["column orders.colour (never made)"]);
}

#[test]
fn a_query_that_a_condition_goes_on_with_is_followed() {
    let code = |column: &str| {
        format!(
            "async function a(id) {{
                let query = supabase.from('orders').update({{ status: 'new' }}).eq('id', id);
                query = id === null ? query.is('note', null) : query.eq('{column}', id);
                await query.select('id');
            }}"
        )
    };
    assert_eq!(of(&code("total")), (vec![], vec![]));
    assert_eq!(
        of(&code("sum")),
        (vec!["column orders.sum (never made)".to_string()], vec![])
    );
}

#[test]
fn a_column_from_a_list_in_the_code_is_every_name_of_the_list() {
    let code = |list: &str| {
        format!(
            "const NAMES = {list};
            async function a() {{
                for (const name of NAMES) {{
                    let query = supabase.from('orders').select('id').eq(name, true);
                    await query;
                }}
            }}"
        )
    };
    assert_eq!(of(&code("['status', 'note'] as const")), (vec![], vec![]));
    assert_eq!(
        of(&code("['status', 'colour']")),
        (
            vec!["column orders.colour (never made)".to_string()],
            vec![]
        )
    );
    assert_eq!(of(&code("['status', more]")).1, [reasons::NOT_ALL_NAMES]);
}

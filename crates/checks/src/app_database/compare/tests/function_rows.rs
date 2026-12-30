//! What a query asks of the rows that a function gives back.

use super::*;

const SHOP: &str = "create table orders (id int, note text);
create function newest() returns setof orders language sql as $$ select * from orders $$;
create function totals(from_day date) returns table (day date, total numeric(10, 2))
  language sql as $$ select now(), 1 $$;
create function counted() returns integer language sql as $$ select 1 $$;
create function anything() returns setof record language sql as $$ select 1 $$;";

#[test]
fn rows_of_a_table() {
    let code = "supabase.rpc('newest').select('id, note').eq('id', 1);";
    let found = compared(&[SHOP], code);
    assert_eq!((found.differences.len(), found.not_compared.len()), (0, 0));

    let code = "supabase.rpc('newest').select('id, sum').order('made_at');";
    assert_eq!(
        differences(&compared(&[SHOP], code)),
        [
            "column orders.made_at (never made)",
            "column orders.sum (never made)"
        ]
    );
}

#[test]
fn rows_that_the_function_writes_down_itself() {
    let code = "supabase.rpc('totals', { from_day }).select('day, total').order('total');";
    let found = compared(&[SHOP], code);
    assert_eq!((found.differences.len(), found.not_compared.len()), (0, 0));

    let code = "supabase.rpc('totals', { from_day }).select('day, sum');";
    assert_eq!(
        differences(&compared(&[SHOP], code)),
        ["column totals.sum (never made)"]
    );
}

/// A later file replaces the function, and its rows go with it.
#[test]
fn the_last_file_decides() {
    let later = "drop function totals(date);
create function totals(from_day date) returns table (day date, amount numeric)
  language sql as $$ select now(), 1 $$;";
    let code = "supabase.rpc('totals', { from_day }).select('day, total');";
    assert_eq!(
        differences(&compared(&[SHOP, later], code)),
        ["column totals.total (never made)"]
    );
}

#[test]
fn rows_that_no_file_shows_stay_open() {
    for function in ["counted", "anything"] {
        let code = format!("supabase.rpc('{function}').select('id');");
        let found = compared(&[SHOP], &code);
        assert_eq!(differences(&found), Vec::<String>::new());
        let why: Vec<&str> = found.not_compared.iter().map(|n| &*n.reason).collect();
        assert_eq!(why, [reasons::OF_A_FUNCTION], "{function}");
    }
}

#[test]
fn two_functions_of_one_name_with_other_rows_stay_open() {
    let second = "create function totals(from_day date, shop int) returns table (day date)
  language sql as $$ select now() $$;";
    let code = "supabase.rpc('totals', { from_day }).select('day, sum');";
    let found = compared(&[SHOP, second], code);
    // Neither of the two has it.
    assert_eq!(differences(&found), ["column totals.sum (never made)"]);
    let code = "supabase.rpc('totals', { from_day }).select('day, total');";
    let found = compared(&[SHOP, second], code);
    assert_eq!(differences(&found), Vec::<String>::new());
}

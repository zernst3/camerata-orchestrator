//! Names of columns that the code chooses, joins or puts into a longer text.

use super::*;

#[test]
fn a_pair_that_a_condition_chooses() {
    let asked = asked(
        "const [by, value] = mail ? ['email', mail] : ['id', id];
         supabase.from('users').select('name').eq(by, value);",
    );
    assert_eq!(asked, ["users reads[email, id, name]"]);
}

#[test]
fn a_list_that_is_joined() {
    let asked = asked(
        "const SHORT = ['id', 'note'];
         const LONG = [...SHORT, 'due_on'];
         supabase.from('orders').select(LONG.join(', '));",
    );
    assert_eq!(asked, ["orders reads[due_on, id, note]"]);
}

#[test]
fn a_list_with_an_unknown_part_is_not_all() {
    let asked = asked(
        "const LONG = ['id', ...more()];
         supabase.from('orders').select(LONG.join(', '));",
    );
    assert_eq!(asked.len(), 1);
    assert!(asked[0].contains('*'), "{asked:?}");
}

#[test]
fn a_parameter_with_the_names_in_its_type() {
    let asked = asked(
        "function dates(field: 'made_at' | 'sent_at') {
           return supabase.from('orders').select(`id, ${field}`);
         }",
    );
    assert_eq!(asked, ["orders reads[id, made_at, sent_at]"]);
}

#[test]
fn a_parameter_of_any_text_stays_open() {
    let asked = asked(
        "export function dates(field: string) {
           return supabase.from('orders').select(`id, ${field}`);
         }",
    );
    assert!(asked[0].contains('*'), "{asked:?}");
}

#[test]
fn a_quoted_name_at_the_end_keeps_its_quotes() {
    let asked = asked("supabase.from('orders').select('id, \"userId\"');");
    assert_eq!(asked, ["orders reads[id, userId]"]);
}

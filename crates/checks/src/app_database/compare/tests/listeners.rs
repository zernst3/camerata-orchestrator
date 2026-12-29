//! `channel.on("postgres_changes", ...)` against what the migrations make.

use super::*;

const SHOP: &str = "create table orders (id int, team_id int); create table notes (id int);";

fn heard(options: &str) -> Comparison {
    compared(&[SHOP], &listener(options))
}

fn listener(options: &str) -> String {
    format!("supabase.channel('a').on('postgres_changes', {options}, f).subscribe();")
}

/// How many places are said as not read or not compared.
fn open(code: &str) -> usize {
    let files = [
        (
            "supabase/migrations/0001_a.sql".to_string(),
            SHOP.to_string(),
        ),
        ("src/a.ts".to_string(), format!("{CLIENT}{code}")),
    ];
    let repo = read(&files, &readers());
    let not_read = repo.queries_not_read.len();
    not_read
        + compare(&BTreeMap::from([("shop".to_string(), repo)]))
            .not_compared
            .len()
}

#[test]
fn a_listener_names_a_table_and_the_column_of_its_filter() {
    let found = heard("{ event: '*', schema: 'public', table: 'coupons' }");
    assert_eq!(differences(&found), ["table coupons (never made)"]);
    let found = heard("{ event: '*', table: 'orders', filter: `teamId=eq.${id}` }");
    assert_eq!(differences(&found), ["column orders.teamId (never made)"]);
}

#[test]
fn a_right_one_and_one_on_every_table_say_nothing() {
    for options in [
        "{ event: '*', schema: 'public', table: 'orders', filter: `team_id=eq.${id}` }",
        "{ event: '*', schema: 'public' }",
        "{ event: 'INSERT', schema: '*' }",
        "{ event: 'INSERT', schema: 'public', table: '*' }",
    ] {
        let found = heard(options);
        assert!(differences(&found).is_empty(), "{options}");
        assert!(
            found.not_compared.is_empty(),
            "{options}: {:?}",
            found.not_compared
        );
    }
}

#[test]
fn what_the_code_does_not_show_stays_open() {
    for options in [
        "{ event: '*', schema: 'public', table: pick() }",
        "{ event: '*', schema: pick(), table: 'orders' }",
        "{ event: '*', table: 'orders', filter: pick() }",
        "options",
    ] {
        let found = heard(options);
        assert!(differences(&found).is_empty(), "{options}");
        assert_eq!(open(&listener(options)), 1, "{options}");
    }
}

/// One hook that takes the table from its callers, with a listener for each event.
#[test]
fn a_hook_is_read_with_the_tables_that_its_callers_give() {
    let hook = "export function useChanges({ table }) {
  const channel = supabase.channel('a');
  channel.on('postgres_changes', { event: 'INSERT', schema: 'public', table }, f);
  channel.on('postgres_changes', { event: 'UPDATE', schema: 'public', table }, f);
}
";
    let calls = |second: &str| {
        format!("{hook}useChanges({{ table: 'orders' }}); useChanges({{ table: '{second}' }});")
    };
    let found = compared(&[SHOP], &calls("notes"));
    assert!(differences(&found).is_empty() && found.not_compared.is_empty());
    let found = compared(&[SHOP], &calls("coupons"));
    assert_eq!(differences(&found), ["table coupons (never made)"]);
    // Nobody calls it: one open point for the two listeners.
    assert_eq!(open(hook), 1);
}

#[test]
fn a_channel_of_something_else_is_said() {
    let code = "other.channel('a').on('postgres_changes', { table: 'coupons' }, f);";
    assert!(differences(&compared(&[SHOP], code)).is_empty());
    assert_eq!(open(code), 1);
}

//! For which files of a folder the place in the order is clear.

use super::*;

const MAKE: &str = "create table a (id int, x int, y int);";
const DROP: &str = "alter table a drop column x;";
const BACK: &str = "alter table a add column x int;";

/// The names in `supabase/migrations/`, each with what the file says.
fn ran(all: &[(&str, &str)]) -> Schema {
    let paths: Vec<(String, &str)> = all
        .iter()
        .map(|(name, text)| (format!("supabase/migrations/{name}"), *text))
        .collect();
    let own: Vec<(&str, &str)> = paths.iter().map(|(p, t)| (p.as_str(), *t)).collect();
    one(&files(&own))
}

fn is_open(schema: &Schema) -> bool {
    !schema.may_be_gone.is_empty()
}

fn has_x(schema: &Schema) -> bool {
    columns(schema, "a").contains(&"x".to_string())
}

#[test]
fn one_odd_number_leaves_the_other_files_clear() {
    for odd in ["00201_f.sql", "20260110_f.sql"] {
        let is_date = odd.starts_with("20");
        let of = |number: &str| match is_date {
            true => format!("202601{number}120000_n.sql"),
            false => format!("0{number}_n.sql"),
        };
        let (first, near, later) = (of("01"), of("02"), of("30"));
        let schema = ran(&[
            (&first, MAKE),
            (&near, "create table b (id int);"),
            (odd, "create table c (id int);"),
            (&later, DROP),
        ]);
        assert!(!is_open(&schema) && !has_x(&schema), "{odd}");
    }
}

/// As text `00201_` stands before `002_`, and its author meant it behind.
#[test]
fn a_number_put_between_two_others_is_unclear_against_its_neighbour_only() {
    let near = ran(&[
        ("001_a.sql", MAKE),
        ("00201_b.sql", BACK),
        ("002_c.sql", DROP),
        ("003_d.sql", "create table d (id int);"),
    ]);
    assert!(has_x(&near) && is_open(&near));
    let far = ran(&[
        ("001_a.sql", MAKE),
        ("00201_b.sql", BACK),
        ("002_c.sql", "create table c (id int);"),
        ("003_d.sql", DROP),
    ]);
    assert!(!has_x(&far) && !is_open(&far));
}

/// The time of the day is not known for the one of them.
#[test]
fn a_day_without_a_time_is_unclear_within_its_day_only() {
    let of = |time: &str| {
        ran(&[
            ("20260101000000_a.sql", MAKE),
            (time, DROP),
            ("20260117_c.sql", BACK),
        ])
    };
    let same = of("20260117120000_b.sql");
    assert!(has_x(&same) && is_open(&same));
    let before = of("20260116120000_b.sql");
    assert!(has_x(&before) && !is_open(&before));
    let after = of("20260118120000_b.sql");
    assert!(!has_x(&after) && !is_open(&after));
}

/// `10_` runs before `2_` with one tool and behind it with another one.
#[test]
fn numbers_without_zeros_stay_unclear() {
    let schema = ran(&[
        ("1_a.sql", MAKE),
        ("2_b.sql", BACK),
        ("10_c.sql", DROP),
        ("3_d.sql", "create table d (id int);"),
    ]);
    assert!(has_x(&schema) && is_open(&schema));
}

/// Any mix of names has one order, whatever stands first in the list.
#[test]
fn every_mix_of_names_can_be_sorted() {
    let names = [
        "001_a.sql",
        "00201_a.sql",
        "2_a.sql",
        "10_a.sql",
        "20260117_a.sql",
        "20260117120000_a.sql",
        "202601171200_a.sql",
        "99999999_a.sql",
        "a.sql",
        "fix_2.sql",
        "fix_10.sql",
        "20260117.sql",
    ];
    let made: Vec<String> = (0..names.len())
        .map(|n| format!("create table t{n} (id int);"))
        .collect();
    for start in 0..names.len() {
        let all: Vec<(&str, &str)> = (0..names.len())
            .map(|n| (n * 5 + start) % names.len())
            .map(|n| (names[n], made[n].as_str()))
            .collect();
        assert_eq!(tables_of(&ran(&all)).len(), names.len());
    }
}

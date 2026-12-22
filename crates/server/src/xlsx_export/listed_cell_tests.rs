//! A list the release gate reads back (Row ids, Fix ids, framework references) is cut in one form
//! that the sheet and the gate share, well under Excel's 32,767 characters.

use super::listed_cell;

#[test]
fn a_short_list_is_the_cell_as_it_stands() {
    let ids = ["P-1".to_string(), "P-2".to_string()];
    assert_eq!(listed_cell(&ids, ", ", "rows"), "P-1, P-2");
}

#[test]
fn a_long_list_shows_what_fits_says_how_many_are_left_and_names_the_json_file() {
    for (separator, noun) in [(", ", "rows"), ("\n", "Fix ids"), ("\n", "references")] {
        let items: Vec<String> = (0..6_000).map(|i| format!("ID-{i:07}")).collect();
        let cell = listed_cell(&items, separator, noun);
        assert!(cell.chars().count() <= 8_000, "{noun}: {}", cell.len());
        let shown = cell.matches("ID-").count();
        let left = crate::report_export::counts_prose::n(6_000 - shown);
        let pointer = format!("and {left} more {noun}, see json/inspection.json");
        assert!(
            cell.ends_with(&pointer),
            "{noun}: {}",
            &cell[cell.len() - 80..]
        );
    }
}

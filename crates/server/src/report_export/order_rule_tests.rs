//! The one order rule (single counts D, round 1): the owner's table of severity by effort.

use super::*;

/// Critical is always First. High is First at low effort or with no estimate (owner ruling
/// 2026-11-16), Next at medium or high effort. Medium and low are Later. A reviewer's do-now and
/// do-later decisions override.
#[test]
fn the_order_table_is_exactly_the_owners() {
    use Disposition::{TechDebtLater, TechDebtNow, Unresolved};
    let efforts = [None, Some("low"), Some("medium"), Some("high")];
    let expect = |severity: &str, row: [&str; 4]| {
        for (effort, want) in efforts.iter().zip(row) {
            assert_eq!(
                matrix_bucket(Unresolved, severity, *effort),
                want,
                "{severity} with effort {effort:?}"
            );
        }
    };
    expect("critical", ["do_now"; 4]);
    expect("high", ["do_now", "do_now", "do_next", "do_next"]);
    expect("medium", ["plan"; 4]);
    expect("low", ["plan"; 4]);
    for effort in efforts {
        assert_eq!(matrix_bucket(TechDebtNow, "low", effort), "do_now");
        assert_eq!(matrix_bucket(TechDebtLater, "critical", effort), "plan");
    }
}

/// Every `.rs` file under `dir`, as (path, text).
fn sources_under(dir: &std::path::Path, out: &mut Vec<(String, String)>) {
    for entry in std::fs::read_dir(dir)
        .expect("the source directory reads")
        .flatten()
    {
        let path = entry.path();
        if path.is_dir() {
            sources_under(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            if let Ok(text) = std::fs::read_to_string(&path) {
                out.push((path.display().to_string(), text));
            }
        }
    }
}

/// Nothing outside the one function derives an order: the second rule (`sequence_of`,
/// `Sequence::of`) is gone, and only `review_tree/places.rs` builds a place class for action.
#[test]
fn no_code_outside_the_one_function_derives_an_order() {
    let mut sources = Vec::new();
    sources_under(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut sources,
    );
    assert!(
        sources.len() > 100,
        "anti-vacuity: the scan read the source"
    );
    let gone = [
        "fn sequence_of",
        "sequence_of(",
        "Sequence::of",
        "enum Sequence",
    ];
    let mut offenders = Vec::new();
    for (path, text) in &sources {
        if path.ends_with("order_rule_tests.rs") {
            continue;
        }
        for needle in gone {
            if text.contains(needle) {
                offenders.push(format!("{path} has `{needle}`"));
            }
        }
        let is_test = path.contains("test");
        if !is_test
            && !path.ends_with("review_tree/places.rs")
            && (text.contains("ForAction(FixOrder::") || text.contains("=> FixClass::Order("))
        {
            offenders.push(format!("{path} builds an order of its own"));
        }
    }
    assert!(offenders.is_empty(), "{}", offenders.join("\n"));
}

/// The production sources: every `.rs` file under `src` that is not a test file.
fn production_sources() -> Vec<(String, String)> {
    let mut sources = Vec::new();
    sources_under(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut sources,
    );
    assert!(
        sources.len() > 100,
        "anti-vacuity: the scan read the source"
    );
    sources
        .into_iter()
        .filter(|(path, _)| !path.contains("test"))
        .collect()
}

/// #285: a place and a Fix have one class type, and no producer code compares a class word: it
/// compares the typed class. The release gate reads the printed words from the package's files on
/// purpose and is not a producer.
#[test]
fn one_class_type_and_no_comparison_against_a_class_word() {
    let words = [
        "FIX_ORDER_FIRST",
        "FIX_ORDER_NEXT",
        "FIX_ORDER_LATER",
        "FIX_CLASS_NEEDS_DECISION",
        "FIX_CLASS_INFORMATION_ONLY",
        "FIX_CLASS_ACCEPTED",
    ];
    let mut offenders = Vec::new();
    for (path, text) in production_sources() {
        if text.contains("PlaceClass") {
            offenders.push(format!(
                "{path} names `PlaceClass`: a place's class is a `FixClass`"
            ));
        }
        if path.contains("release_gate") {
            continue;
        }
        for line in text.lines() {
            let compares = line.contains("==") || line.contains("!=");
            if compares && words.iter().any(|w| line.contains(w)) {
                offenders.push(format!("{path} compares a class word: {}", line.trim()));
            }
            if compares
                && ["\"First\"", "\"Next\"", "\"Later\""]
                    .iter()
                    .any(|w| line.contains(w))
            {
                offenders.push(format!("{path} compares a Fix order word: {}", line.trim()));
            }
        }
    }
    assert!(offenders.is_empty(), "{}", offenders.join("\n"));
}

/// #285: the PDF data's pattern carries its class typed, under a name that is not the deleted
/// rule's, and "open" names only a row with no closing ruling: the places still to fix are "to do".
#[test]
fn the_fields_named_for_a_deleted_rule_or_for_open_are_renamed() {
    let gone = [
        ("report_export/marking.rs", "pub sequence:"),
        ("report_export/marking.rs", "pub open_sites:"),
        ("xlsx_export/subgroups.rs", "pub open_site_total:"),
        ("xlsx_export/subgroups.rs", "pub open: Vec<SiteFact>"),
        ("xlsx_export/sheets.rs", "open_advisories"),
    ];
    let sources = production_sources();
    let mut offenders = Vec::new();
    for (file, needle) in gone {
        let (path, text) = sources
            .iter()
            .find(|(p, _)| p.ends_with(file))
            .unwrap_or_else(|| panic!("{file} is read"));
        if text.contains(needle) {
            offenders.push(format!("{path} still has `{needle}`"));
        }
    }
    for (path, text) in &sources {
        if text.contains("open_site_total") || text.contains(".open_sites") {
            offenders.push(format!("{path} reads the places to do under the name open"));
        }
    }
    assert!(offenders.is_empty(), "{}", offenders.join("\n"));
}

/// #285: one producer-side function groups rows into places. Nothing outside `review_tree/places.rs`
/// keeps a map keyed by the place key; the release gate keeps its own copy on purpose.
#[test]
fn one_producer_side_grouping_of_rows_into_places() {
    let mut offenders = Vec::new();
    for (path, text) in production_sources() {
        if path.contains("release_gate") || path.ends_with("review_tree/places.rs") {
            continue;
        }
        if text.contains(".entry(crate::review_tree::place_key(")
            || text.contains(".entry(place_key(")
        {
            offenders.push(format!("{path} groups rows by the place key on its own"));
        }
    }
    let places = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/review_tree/places.rs"),
    )
    .expect("places.rs reads");
    let maps = places.matches(".entry(").count();
    if maps != 1 {
        offenders.push(format!(
            "places.rs keeps {maps} maps by place where the one grouping keeps one"
        ));
    }
    assert!(offenders.is_empty(), "{}", offenders.join("\n"));
}

//! #1789: each of the nine areas, clicked through from the finding to the exported package.
//!
//! The app starts once, on an inspection with two findings in every area
//! (`tests/fixtures/nine-areas`), and is exported once: starting it and making the PDF take most of
//! the time. For each area the test picks the area above the table, sees its two findings alone,
//! confirms one of them. The area's number is the rows that come up under it: both under All, and
//! one less under Unresolved. Then the package must hold both findings, the confirmed one with its decision, under the same words in the workbook,
//! the data file and the coverage table, and the PDF names every area.

use std::collections::BTreeMap;

use super::framework_refs::zip_json;
use super::review_queue_parity::{pick_order, wait_flat};
use super::support::{get_json, js_str, Seed, Stack};
use super::{export_zip, pdf_text, workbook_sheet_rows};

/// Node id, words and rule of each area, in the order of the one list.
const AREAS: [(&str, &str, &str); 9] = [
    ("security", "Security", "ARCH-NO-SECRETS-IN-URL-1"),
    ("sign-in", "Sign-in and permissions", "ARCH-SERVER-AUTHZ-1"),
    ("database", "Database", "SQL-DB-INDEX-1"),
    ("api-server", "API and server", "ARCH-BOUNDED-LIST-READS-1"),
    ("architecture", "Architecture", "ARCH-DEAD-CODE-1"),
    ("ai", "AI", "AI-APP-DELETED-CONTENT-LEAVES-INDEX-1"),
    ("interface", "Interface", "UI-DOWNLOAD-NEEDED-CODE-1"),
    ("tests", "Tests", "TESTING-DETERMINISTIC-1"),
    ("build", "Build and delivery", "ARCH-TRUNK-SYNC-1"),
];

/// How the button of an area above the table is found.
fn button(area: &str) -> String {
    format!(".review-area[data-area=\"cat:{area}\"]")
}

/// Wait until the button of `area` says that `rows` rows come up under it.
fn says_rows(stack: &Stack, area: &str, rows: usize) {
    let sel = format!("{} .review-area-open", button(area));
    stack.wait_for(
        &format!("{area} to have {rows} rows"),
        &format!("T.has({}, '{rows}')", js_str(&sel)),
    );
}

/// The place of every row in the table, sorted.
fn places(stack: &Stack) -> Vec<String> {
    let text = "T.all('.site-row .col-loc').map(e => e.textContent.trim())";
    let shown = stack.js(&format!("JSON.stringify({text}.sort())"));
    serde_json::from_str(shown.as_str().expect("a list")).expect("valid JSON")
}

/// The places the server lists under `area`, as `path:line`.
fn places_of(stack: &Stack, area: &str) -> Vec<String> {
    let url = format!("{}/review/sites?node=cat:{area}&limit=500", stack.api);
    let page = get_json(&url);
    let rows = page["rows"].as_array().expect("rows").iter();
    rows.map(|r| format!("{}:{}", r["path"].as_str().unwrap(), r["line"]))
        .collect()
}

/// Pick `area`, confirm the first of its two findings and return its place and the other's.
fn decide_one_in(stack: &Stack, area: &str) -> [String; 2] {
    says_rows(stack, area, 2);
    stack.click(&button(area), "");
    // The button turns active before the rows change, so the wait is for this area's own places.
    let own = places_of(stack, area);
    assert_eq!(own.len(), 2, "{area}: {own:?}");
    stack.wait_for(
        "the area picked and its two findings alone",
        &format!(
            "T.count('.review-area.active') === 1 && T.count({}) === 1 && T.count('.site-row') === 2 \
             && {}.every(p => T.all('.site-row .col-loc').some(e => e.textContent.trim().endsWith(p)))",
            js_str(&format!("{}.active", button(area))),
            serde_json::to_string(&own).unwrap()
        ),
    );
    let [first, second]: [String; 2] = places(stack).try_into().expect("two findings");
    stack.click(".site-row .col-loc", &first);
    stack.wait_for(
        "the finding's pane",
        &format!(
            "T.has('.site-detail .site-detail-where', {})",
            js_str(&first)
        ),
    );
    stack.click("#site-detail-decide-confirmed", "Confirmed");
    stack.wait_for(
        "the finding confirmed",
        &format!(
            "T.all('.site-row').some(r => r.querySelector('.col-loc').textContent.trim() === {} \
             && r.textContent.includes('Confirmed'))",
            js_str(&first)
        ),
    );
    says_rows(stack, area, 2);
    [first, second]
}

/// The Unresolved tab and the picked area narrow the table together: the open finding alone.
fn tab_and_area_together(stack: &Stack, area: &str, open: &str) {
    stack.click(".review-tab[data-tab=\"unresolved\"]", "Unresolved");
    stack.wait_for("the open finding alone", "T.count('.site-row') === 1");
    assert_eq!(places(stack), [open]);
    says_rows(stack, area, 1);
    stack.click(".review-tab[data-tab=\"all\"]", "All");
    stack.wait_for("both findings again", "T.count('.site-row') === 2");
}

/// Rule id to the areas a worksheet names beside it.
fn areas_by_rule(zip: &[u8], sheet: &str) -> BTreeMap<String, Vec<String>> {
    let rows = workbook_sheet_rows(zip, sheet);
    let header = rows.iter().position(|r| r.iter().any(|c| c == "Area"));
    let header = header.unwrap_or_else(|| panic!("{sheet} has an Area column"));
    let area = rows[header].iter().position(|c| c == "Area").unwrap();
    let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for row in &rows[header + 1..] {
        for (_, _, rule) in AREAS {
            if row.iter().any(|c| c.contains(rule)) {
                out.entry(rule.to_string())
                    .or_default()
                    .push(row[area].clone());
            }
        }
    }
    out
}

#[test]
fn a_finding_of_each_area_goes_from_the_area_filter_to_the_exported_package() {
    let stack = Stack::open(Seed::variant("base").with_fixture("nine-areas"));
    stack.wait_for("the areas", "T.count('.review-area') === 10");
    let shown = "JSON.stringify(T.all('.review-area').map(e => e.dataset.area))";
    let shown: Vec<String> = serde_json::from_str(stack.js(shown).as_str().unwrap()).unwrap();
    let expected = AREAS.iter().map(|(id, _, _)| format!("cat:{id}"));
    let expected: Vec<String> = std::iter::once("all".to_string()).chain(expected).collect();
    assert_eq!(shown, expected, "every area, in the order of the one list");

    // In the flat order every row shows without opening its groups.
    pick_order(&stack, "flat");
    wait_flat(&stack);
    let mut decided = BTreeMap::new();
    for (id, words, rule) in AREAS {
        assert!(stack.text(&button(id)).starts_with(words), "{id}");
        let [done, open] = decide_one_in(&stack, id);
        if id == "ai" {
            tab_and_area_together(&stack, id, &open);
        }
        decided.insert(rule, done);
    }
    // While an area is picked, a line at the package button says that the package holds them all.
    let whole = "T.has('.export-holds-all', 'The package holds all findings')";
    stack.wait_for("the line at the package button", whole);
    // Clear filters brings every finding back.
    stack.click(".review-clear", "Clear filters");
    stack.wait_for(
        "every finding again",
        "T.has('.review-shown', '18 of 18 rows shown') && T.count('.export-holds-all') === 0",
    );

    let zip = export_zip(&stack);
    let problems = areas_by_rule(&zip, "All problems");
    let coverage = areas_by_rule(&zip, "Rules checked");
    let listed = zip_json(&zip, "json/all-findings.json");
    let pdf = pdf_text(&zip);
    let pdf = pdf.split_whitespace().collect::<Vec<_>>().join(" ");
    for (_, words, rule) in AREAS {
        assert_eq!(problems[rule], [words, words], "{rule} in the workbook");
        assert_eq!(coverage[rule], [words], "{rule} in the coverage table");
        let rows = listed.as_array().expect("the findings").iter();
        let rows: Vec<_> = rows.filter(|r| r["rule_id"] == rule).collect();
        assert_eq!(rows.len(), 2, "{rule} in the data file");
        assert!(
            rows.iter().all(|r| r["category"] == words),
            "{rule}: {rows:?}"
        );
        let place = &decided[rule];
        let of_place = rows.iter().find(|r| {
            let at = format!("{}:{}", r["path"].as_str().unwrap(), r["line"]);
            place.ends_with(&at)
        });
        let of_place = of_place.unwrap_or_else(|| panic!("{place} is in the package"));
        assert_eq!(of_place["disposition_kind"], "Confirmed", "{place}");
        assert!(pdf.contains(words), "the PDF names {words}");
    }
    stack.assert_no_model_calls();
}

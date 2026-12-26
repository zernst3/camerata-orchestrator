//! A word that would make the client's file sound like a certificate never stops an export: the
//! reviewer is warned, reads the texts in a window, and changes or accepts them there (Zach,
//! 2026-12-25). The seed is the clean project with such a word in the explanation of two rows.

use serde_json::json;

use super::support::{self, Seed, SeededProject, Stack};
use super::{export_zip, Model};

/// Two rows the clean project confirms.
const SITES: [&str; 2] = ["sql-04", "sql-03"];
const TEXTS: [&str; 2] = [
    "This is hard to explain to anyone checking compliance.",
    "The compliance team reads this table.",
];
const CHANGED: &str = "This is hard to explain to anyone who reviews the code.";

#[allow(non_upper_case_globals)]
impl Seed {
    /// The clean project with a word of the wording contract in the explanation of two rows.
    pub const CleanButTwoWords: Seed = Seed::variant("clean").then(write_the_words);
}

fn place(site: &str) -> (String, u64) {
    let model = Model::load();
    let site = model.site(site);
    let path = site["path"].as_str().expect("a path").to_string();
    (path, site["line"].as_u64().expect("a line"))
}

fn write_the_words(project: &SeededProject) {
    for (site, text) in SITES.into_iter().zip(TEXTS) {
        let (path, line) = place(site);
        let key = super::major_held::site_key(project.api, &path, line);
        project.post(
            &format!("/api/projects/{}/edits", project.project),
            &json!({
                "key": key, "field": "detail", "new": text, "reason": "clearer words", "by": "zach"
            }),
        );
    }
}

/// Every member of the package that is text, joined.
fn package_text(zip: &[u8]) -> String {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(zip)).expect("a zip");
    let mut text = String::new();
    for i in 0..archive.len() {
        let mut member = archive.by_index(i).expect("a member");
        let is_text = |name: &str| name.ends_with(".json") || name.ends_with(".csv");
        if member.name().is_ok_and(|name| is_text(&name)) {
            std::io::Read::read_to_string(&mut member, &mut text).expect("text");
        }
    }
    text
}

#[test]
fn the_reviewer_changes_one_text_accepts_the_other_and_the_package_holds_both() {
    let stack = Stack::open(Seed::CleanButTwoWords);
    stack.click(".export-clear .btn-run", "Export product");
    stack.wait_for("the warning", "T.has('#export-words', '2 texts hold')");
    stack.click(".export-words-review", "Review the texts");
    stack.wait_for(
        "both texts in the window",
        "T.count('#export-words-window .export-words-item') === 2",
    );
    for (site, text) in SITES.into_iter().zip(TEXTS) {
        let (path, line) = place(site);
        let window = stack.text("#export-words-window");
        for part in [format!("{path}:{line}"), text.to_string()] {
            assert!(window.contains(&part), "{part}: {window}");
        }
    }

    stack.click_in(".export-words-item", TEXTS[0], ".export-words-edit");
    stack.type_into(".export-words-input", "", CHANGED);
    stack.click(".export-words-save", "Save");
    stack.wait_for(
        "one text left",
        "T.count('#export-words-window .export-words-item') === 1",
    );
    stack.click_in(".export-words-item", TEXTS[1], ".export-words-accept");
    stack.wait_for("nothing left", "T.count('.export-words-export') === 1");
    stack.click("#export-words-window .rule-modal-close", "");
    stack.wait_for("the window closed", "T.count('#export-words-window') === 0");

    // The list is empty now, so the button exports at once, with nothing left to say.
    let text = package_text(&export_zip(&stack));
    assert!(text.contains(CHANGED), "the changed text is in the package");
    assert!(!text.contains(TEXTS[0]), "the text it replaced is not");
    assert!(text.contains(TEXTS[1]), "the accepted text is");
    stack.wait_for("no place left", "T.count('#export-words-left') === 0");
    stack.wait_for("no refusal", "T.count('#export-refusal') === 0");
    stack.assert_no_model_calls();
}

#[test]
fn the_package_comes_out_with_the_words_in_it_and_the_places_are_named() {
    let stack = Stack::open(Seed::CleanButTwoWords);
    stack.click(".export-clear .btn-run", "Export product");
    stack.wait_for("the warning", "T.has('#export-words', '2 texts hold')");
    let path = stack.data.path().join("anyway.zip");
    stack.script_platform(&json!({ "saves": [path] }));
    stack.click(".export-words-anyway", "Export anyway");
    stack.wait_for(
        "the places that are left",
        "T.has('#export-words-left', 'compliance')",
    );
    let zip = std::fs::read(&path).expect("the package");
    assert!(package_text(&zip).contains(TEXTS[0]));
    stack.assert_no_model_calls();
}

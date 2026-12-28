//! A word that would make the client's file sound like a certificate never stops an export: the
//! reviewer is warned, reads the texts in a window, and changes or accepts them there (Zach,
//! 2026-12-25). The seed is the clean project with such a word in the explanation of two rows.

use serde_json::json;

use super::support::{Seed, SeededProject, Stack};
use super::{export_zip, workbook_sheet_rows, Model};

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

/// The files that print a row's explanation, beside the workbook.
const FILES: [&str; 3] = [
    "json/inspection.json",
    "json/all-findings.json",
    "csv/all-findings.csv",
];

/// The text of every member of the package that is text, by name, and of the workbook's sheet of
/// problems.
fn package_texts(zip: &[u8]) -> Vec<(String, String)> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(zip)).expect("a zip");
    let mut texts = Vec::new();
    for i in 0..archive.len() {
        let mut member = archive.by_index(i).expect("a member");
        let name = member.name().expect("a name").to_string();
        if name.ends_with(".json") || name.ends_with(".csv") {
            let mut text = String::new();
            std::io::Read::read_to_string(&mut member, &mut text).expect("text");
            texts.push((name, text));
        }
    }
    let sheet = workbook_sheet_rows(zip, "All problems").concat().join("\n");
    texts.push(("the workbook".to_string(), sheet));
    texts
}

/// Each file that prints a row's explanation holds `text`.
fn assert_in_every_file(texts: &[(String, String)], text: &str) {
    for file in FILES.into_iter().chain(["the workbook"]) {
        let held = texts.iter().find(|(name, _)| name == file);
        let (_, held) = held.unwrap_or_else(|| panic!("{file} is in the package"));
        assert!(held.contains(text), "{file} does not hold: {text}");
    }
}

#[test]
fn the_reviewer_changes_one_text_accepts_the_other_and_the_package_holds_both() {
    let stack = Stack::open(Seed::CleanButTwoWords);
    stack.click(".export-clear .btn-run", "Export product");
    stack.wait_for("the warning", "T.has('#export-words', '2 texts need')");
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
    let texts = package_texts(&export_zip(&stack));
    assert_in_every_file(&texts, CHANGED);
    assert_in_every_file(&texts, TEXTS[1]);
    for (file, text) in &texts {
        assert!(
            !text.contains(TEXTS[0]),
            "{file} holds the text it replaced"
        );
    }
    stack.wait_for("no place left", "T.count('#export-words-left') === 0");
    stack.wait_for("no refusal", "T.count('#export-refusal') === 0");
    stack.assert_no_model_calls();
}

#[test]
fn the_package_comes_out_with_the_words_in_it_and_the_places_are_named() {
    let stack = Stack::open(Seed::CleanButTwoWords);
    stack.click(".export-clear .btn-run", "Export product");
    stack.wait_for("the warning", "T.has('#export-words', '2 texts need')");
    let path = stack.data.path().join("anyway.zip");
    stack.script_platform(&json!({ "saves": [path] }));
    stack.click(".export-words-anyway", "Export anyway");
    stack.wait_for(
        "the places that are left",
        "T.has('#export-words-left', 'compliance')",
    );
    let zip = std::fs::read(&path).expect("the package");
    assert_in_every_file(&package_texts(&zip), TEXTS[0]);
    stack.assert_no_model_calls();
}

/// The tester's point 26: the first line of the introduction was under the heading, and the second
/// click of a double click on Accept accepted the next text.
#[test]
fn the_window_shows_its_first_line_and_a_double_click_accepts_one_text() {
    let stack = Stack::open(Seed::CleanButTwoWords);
    stack.set_window(1280, 700);
    stack.click(".export-clear .btn-run", "Export product");
    stack.wait_for("the warning", "T.has('#export-words', '2 texts need')");
    stack.click(".export-words-review", "Review the texts");
    stack.wait_for(
        "both texts in the window",
        "T.count('#export-words-window .export-words-item') === 2",
    );
    let under_the_heading = "(() => { const w = document.getElementById('export-words-window'); \
         const head = w.querySelector('.rule-modal-head').getBoundingClientRect(); \
         const first = w.querySelector('.section-hint').getBoundingClientRect(); \
         return first.top - head.bottom; })()";
    let room = stack.js(under_the_heading).as_f64().expect("px");
    assert!(room >= -0.5, "the heading covers {} px of the text", -room);
    // The heading stands at the very top of the window, so no text shows above it.
    let gap = stack
        .js(
            "(() => { const w = document.getElementById('export-words-window'); w.scrollTop = 60; \
             const at = w.querySelector('.rule-modal-head').getBoundingClientRect().top \
               - w.getBoundingClientRect().top; w.scrollTop = 0; return at; })()",
        )
        .as_f64()
        .expect("px");
    assert!(gap.abs() <= 1.0, "{gap} px of text over the heading");

    stack.click_in(".export-words-item", TEXTS[0], ".export-words-accept");
    stack.wait_for(
        "one text left",
        "T.count('#export-words-window .export-words-item') === 1",
    );
    stack.js(
        "document.querySelector('.export-words-accept').dispatchEvent(\
         new MouseEvent('click', { bubbles: true, cancelable: true, detail: 2 }))",
    );
    stack.wait_frames(40);
    assert_eq!(
        stack.js("T.count('#export-words-window .export-words-item')"),
        1,
        "the second click accepts nothing"
    );
    stack.click(".export-words-accept", "Accept");
    stack.wait_for(
        "that nothing is left, in words",
        "T.count('.export-words-export') === 1 && T.has('#export-words-window .section-hint', 'Every text is changed or accepted')",
    );
    stack.assert_no_model_calls();
}

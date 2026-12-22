//! The client package text check (#1223). It reads the finished text of a full export, the PDF's
//! text, every workbook cell and every text file, and fails on a repeated phrase, a count that
//! does not agree with its noun and a code mark that was dropped.
//!
//! It runs in our tests, before a release. It never blocks an export.

#[path = "common/package_text_check.rs"]
mod package_text_check;
#[path = "common/package_text_fixture.rs"]
mod package_text_fixture;

use std::collections::BTreeSet;

use camerata_server::release_gate::{
    build_product_package_with_stem, read_zip_entries, release, xlsx_cells,
};
use camerata_server::report_export::{ReportOptions, ReviewedReport};
use package_text_check::{faults_in, lost_code_marks, Fault, Hit};
use package_text_fixture::{
    a_pass_failed_in_one_repo, everything, one_problem, only_a_dependency_is_due_first,
    saved_sample, Inspection, API, TAGGED_TEMPLATE_FIX, WEB,
};

/// Text the check would call a fault and that is right as it stands: words quoted from the
/// client's code or from a published title. Each entry is the exact words and the reason.
const EXCEPTIONS: [(&str, &str); 0] = [];

/// One finished text of the package: where a reader finds it, and what it says.
struct Printed {
    place: String,
    text: String,
}

/// The strings of a JSON value, keys left out: a key is a name for a program.
fn strings_of(value: &serde_json::Value, out: &mut Vec<String>) {
    match value {
        serde_json::Value::String(s) => out.push(s.clone()),
        serde_json::Value::Array(items) => items.iter().for_each(|v| strings_of(v, out)),
        serde_json::Value::Object(map) => map.values().for_each(|v| strings_of(v, out)),
        _ => {}
    }
}

/// A line of the PDF this long or longer is running text that goes on in the next line. A shorter
/// one is a heading, a cell or the end of a paragraph.
const WRAPPED_LINE: usize = 70;

/// Two cells of the PDF that stand apart on the page and that the extractor writes as one run of
/// text: two cells of the severity by effort grid, and the heading "Several repos" after the last
/// line of the list above it.
fn cells_apart(line: &str) -> String {
    let mut out = String::new();
    let words: Vec<&str> = line.split_whitespace().collect();
    for (i, word) in words.iter().enumerate() {
        let count_after_cell = i > 0
            && ["problem", "problems"].contains(&words[i - 1])
            && word.chars().all(|c| c.is_ascii_digit());
        if i > 0 {
            out.push(if count_after_cell { '\n' } else { ' ' });
        }
        out.push_str(word);
    }
    match out.strip_suffix("Several repos") {
        Some(before) if before.ends_with(char::is_alphabetic) => format!("{before}\nSeveral repos"),
        _ => out,
    }
}

/// The PDF's text as a reader reads it: a wrapped line joined to the next, so a count at the end
/// of one line meets its noun at the start of the other.
fn paragraphs(pdf_text: &str) -> String {
    let mut out = String::new();
    for line in pdf_text.lines() {
        let line = line.trim();
        out.push_str(&cells_apart(line));
        let wrapped = line.chars().count() >= WRAPPED_LINE;
        out.push(if wrapped { ' ' } else { '\n' });
    }
    out
}

/// Every text of one file of the package. A workbook cell is found by its sheet.
fn printed_in(file: &str, bytes: &[u8]) -> Vec<Printed> {
    let at = |text: String| Printed {
        place: file.to_string(),
        text,
    };
    match file.rsplit('.').next().unwrap_or_default() {
        "pdf" => {
            let text = pdf_extract::extract_text_from_mem(bytes).expect("the PDF has text");
            vec![at(paragraphs(&text))]
        }
        "xlsx" => xlsx_cells(bytes)
            .expect("the workbook reads")
            .into_iter()
            .map(|cell| Printed {
                place: format!("{file}, {}", cell.sheet),
                text: cell.text,
            })
            .collect(),
        "json" => {
            let doc = serde_json::from_slice(bytes).expect("a JSON file reads");
            let mut out = Vec::new();
            strings_of(&doc, &mut out);
            out.into_iter().map(at).collect()
        }
        "csv" => csv::ReaderBuilder::new()
            .has_headers(false)
            .flexible(true)
            .from_reader(bytes)
            .records()
            .flat_map(|row| {
                let row = row.expect("a CSV row reads");
                row.iter().map(ToString::to_string).collect::<Vec<_>>()
            })
            .map(at)
            .collect(),
        "txt" | "md" => vec![at(
            String::from_utf8(bytes.to_vec()).expect("a text file is UTF-8")
        )],
        other => panic!("{file}: the check does not know how to read a .{other} file"),
    }
}

/// The finished text of the package `i` exports, and the texts it was made from.
async fn export(i: &Inspection) -> (Vec<Printed>, Vec<String>) {
    let (corpus, errors) =
        camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
    assert!(errors.is_empty(), "the rule library loads: {errors:?}");
    let options = ReportOptions {
        client_name: "Example Client Ltd".to_string(),
        project_title: "Example Portal".to_string(),
        prepared_by: "Pat Example".to_string(),
        ..ReportOptions::default()
    };
    let reviewed = ReviewedReport::unreviewed(&i.report.clone().seal(), &i.dispositions);
    let package = build_product_package_with_stem(&reviewed, Some(&corpus), &options, "example")
        .await
        .unwrap_or_else(|e| panic!("the package assembles: {e}"));
    let zip = release(package)
        .unwrap_or_else(|e| panic!("the package clears the release gate: {e}"))
        .bytes;
    let files = read_zip_entries(&zip).expect("the package is a zip");
    let printed: Vec<Printed> = files
        .iter()
        .flat_map(|(file, bytes)| printed_in(file, bytes))
        .collect();
    for kind in [".pdf", ".xlsx", ".csv", ".json", ".txt"] {
        assert!(
            files.keys().any(|file| file.ends_with(kind)),
            "the package holds a {kind} file"
        );
    }
    let mut sources = Vec::new();
    let report = serde_json::to_value(&i.report).expect("the report serializes");
    strings_of(&report, &mut sources);
    for rule in corpus.iter() {
        let rule = serde_json::to_value(rule).expect("a rule serializes");
        strings_of(&rule, &mut sources);
    }
    (printed, sources)
}

/// Every fault of `printed` that is not an exact exception, with the file it is in.
fn check(printed: &[Printed], sources: &[String]) -> BTreeSet<(Fault, String, String)> {
    let mut out = BTreeSet::new();
    let mut keep = |place: &str, hits: BTreeSet<Hit>| {
        for hit in hits {
            if !EXCEPTIONS.iter().any(|(words, _)| *words == hit.words) {
                out.insert((hit.fault, hit.words, place.to_string()));
            }
        }
    };
    for p in printed {
        keep(&p.place, faults_in(&p.text));
    }
    let mut files: Vec<&str> = printed.iter().map(|p| p.place.as_str()).collect();
    files.dedup();
    for file in files {
        let all: Vec<&str> = printed
            .iter()
            .filter(|p| p.place == file)
            .map(|p| p.text.as_str())
            .collect();
        keep(file, lost_code_marks(sources, &all.join("\n")));
    }
    out
}

/// The faults one per line, for a person to read.
fn listed(faults: &BTreeSet<(Fault, String, String)>) -> String {
    faults
        .iter()
        .map(|(fault, words, file)| format!("  {fault:?} in {file}: {words}\n"))
        .collect()
}

async fn assert_clean(name: &str, i: Inspection) {
    camerata_test_env::require_typst(name);
    let (printed, sources) = export(&i).await;
    let faults = check(&printed, &sources);
    assert!(
        faults.is_empty(),
        "{name}: {} faults in the finished text:\n{}",
        faults.len(),
        listed(&faults)
    );
}

#[tokio::test]
async fn one_of_everything_reads_right_when_every_count_is_1() {
    assert_clean("one of everything", everything(&[WEB], 1)).await;
}

#[tokio::test]
async fn one_of_everything_in_each_of_two_repos_reads_right() {
    assert_clean("one of everything, two repos", everything(&[WEB, API], 1)).await;
}

#[tokio::test]
async fn three_of_everything_reads_right() {
    assert_clean("three of everything", everything(&[WEB, API], 3)).await;
}

/// The smoke test of #1223: a project with exactly one problem.
#[tokio::test]
async fn a_project_with_exactly_one_problem_reads_right() {
    assert_clean("one problem", one_problem()).await;
}

#[tokio::test]
async fn the_public_sample_reads_right() {
    assert_clean("the public sample", saved_sample()).await;
}

/// The sentences a client could read and find untrue, or could not understand, in one package that
/// holds one of everything. Each was wrong before #1223: the old words are gone, the new are there.
#[tokio::test]
async fn the_sentences_a_client_would_find_untrue_are_put_right() {
    camerata_test_env::require_typst("the_sentences_a_client_would_find_untrue_are_put_right");
    let mut i = everything(&[WEB], 1);
    i.report.provenance.audited_refs[0].dirty = true;
    let (printed, _) = export(&i).await;
    let all = printed
        .iter()
        .map(|p| p.text.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect::<Vec<_>>()
        .join("\n");
    for (old, new) in [
        // The owner's order table, which the Glossary contradicted.
        (
            "First is every critical and high fix",
            "First is every critical fix and each high fix that is quick or has no effort estimate. \
             Next is the rest of the high fixes. Later is the medium and low ones.",
        ),
        // Three places were reviewed in person; none was picked out for the list below that line.
        (
            "No place was sent for review in person",
            "No place was picked for this list in this inspection.",
        ),
        // Twelve rules, one of which could not be completed: counted once, not twice.
        (
            "We checked 12 rules",
            "We checked 11 rules against this codebase. 8 found something to look at; the other 3 \
             were checked and found clean. A further 1 could not be fully checked",
        ),
        // The Rules checked sheet has one row more than there are rules, for each repo.
        (
            "Every rule we ran and what it found.",
            "Every rule we set out to check and what came of it, then the rule groups applied to each repo.",
        ),
        // A ticket has no rows below its description.
        ("listed as rows below", "1 place, listed on the All problems sheet"),
        ("1 more rows", "and 1 more place, see the All problems sheet"),
        ("(dirty)", "abcdef1 on main, with uncommitted changes"),
        ("Cantus", "matched to a baseline record we wrote"),
        (
            "absorbed site",
            "1 place listed under another problem was not checked again against its file: it \
             describes an impact",
        ),
        (
            "did not honour them",
            "did not honour it, so every problem it covers is open.",
        ),
        ("re-audited", "2 files inspected again in this run."),
        ("bimodal", "Severity is rated in two ways."),
        ("SAST", "rules that find proven defects in the code"),
        (
            "marked needs-review",
            "say Low in the Confidence column of the All problems sheet.",
        ),
        ("Not performed in this engagement", "Limits of this engagement:"),
        ("Product Export", "Codebase Inspection: what is in this package"),
        (
            "the problems with their citations and fixes",
            "the critical and high tasks in the order to do them",
        ),
        (
            "One file for each table of the workbook, as CSV",
            "One file for each table of the workbook named here, as CSV and as JSON",
        ),
    ] {
        assert!(!all.contains(old), "the package still says {old:?}");
        assert!(all.contains(new), "the package does not say {new:?}");
    }
    // A note of the dependency check has one row on Not checked, not one for each list it is in.
    let note = "Dependency manifests not audited";
    let rows = printed
        .iter()
        .filter(|p| p.place.ends_with(", Not checked"))
        .filter(|p| p.text.to_lowercase().contains(&note.to_lowercase()))
        .count();
    assert_eq!(rows, 1, "one row for the dependency note");
}

/// A rule that found something in one repo and could not be completed in another is one rule: Start
/// here counts it once and says that it was not completed everywhere, and Rules checked counts its
/// problem and not the row that says it could not be completed.
#[tokio::test]
async fn a_rule_not_completed_in_one_of_two_repos_is_counted_once() {
    camerata_test_env::require_typst("a_rule_not_completed_in_one_of_two_repos_is_counted_once");
    for (found, summary) in [
        (
            1,
            "We checked 2 rules against these services. 1 found something to look at; the other 1 \
             was checked and found clean. A further 1 could not be fully checked in this \
             inspection and is named on the Not checked sheet, with the reason. 1 of the rules \
             that found something could not be completed everywhere and is also named on the Not \
             checked sheet.",
        ),
        (
            2,
            "We checked 3 rules against these services. 2 found something to look at; the other 1 \
             was checked and found clean. A further 1 could not be fully checked in this \
             inspection and is named on the Not checked sheet, with the reason. 2 of the rules \
             that found something could not be completed everywhere and are also named on the Not \
             checked sheet.",
        ),
    ] {
        let inspection = a_pass_failed_in_one_repo(found);
        let (printed, sources) = export(&inspection).await;
        let said: Vec<&str> = printed
            .iter()
            .filter(|p| p.text.starts_with("We checked "))
            .map(|p| p.text.as_str())
            .collect();
        assert_eq!(said, [summary]);
        let results: Vec<&str> = printed
            .iter()
            .filter(|p| p.place.ends_with(", Rules checked"))
            .filter(|p| p.text.starts_with("Found ") || p.text.starts_with("Could not be"))
            .map(|p| p.text.lines().next().unwrap_or_default())
            .collect();
        let one_place = results.iter().filter(|r| **r == "Found 1 place").count();
        assert_eq!(one_place, found, "{results:?}");
        assert!(results.contains(&"Could not be completed"), "{results:?}");
        assert_eq!(results.len(), found + 1, "{results:?}");
        let faults = check(&printed, &sources);
        assert!(faults.is_empty(), "{}", listed(&faults));
    }
}

/// With no code problem due first, the PDF names the dependency fixes that are, and a run whose
/// record does not say which rules ran on which repo does not claim that none did.
#[tokio::test]
async fn an_empty_priorities_box_and_a_missing_record_say_what_is_true() {
    camerata_test_env::require_typst(
        "an_empty_priorities_box_and_a_missing_record_say_what_is_true",
    );
    let (printed, _) = export(&only_a_dependency_is_due_first()).await;
    let pdf = printed
        .iter()
        .find(|p| p.place.ends_with(".pdf"))
        .map(|p| p.text.split_whitespace().collect::<Vec<_>>().join(" "))
        .expect("the PDF");
    assert!(
        pdf.contains(
            "No code problem is due first this run. 1 dependency fix is due first; see \
             Dependencies."
        ),
        "{pdf}"
    );
    assert!(!pdf.contains("none ran on this"), "{pdf}");
    assert!(
        pdf.contains("Rules applied: not recorded for each repo in this inspection."),
        "{pdf}"
    );
}

fn words_of(faults: &BTreeSet<Hit>) -> Vec<(Fault, &str)> {
    faults.iter().map(|h| (h.fault, h.words.as_str())).collect()
}

/// The three real faults an outside reader found in the public sample.
#[test]
fn the_check_catches_the_three_real_errors() {
    assert_eq!(
        words_of(&faults_in("About 12 to 24 hours total in total")),
        [(Fault::Repeated, "About 12 to 24 hours total in total")]
    );
    assert_eq!(
        words_of(&faults_in("1 more fixes with places read by hand")),
        [(Fault::WrongPlural, "1 more fixes")]
    );
    let source = [TAGGED_TEMPLATE_FIX.to_string()];
    let printed = "Pass the values as parameters: await sqlselect id, title from posts";
    assert_eq!(
        words_of(&lost_code_marks(&source, printed)),
        [(Fault::LostCodeMark, "sqlselect")]
    );
    let kept = "Pass the values as parameters: await sql`select id, title from posts";
    assert!(lost_code_marks(&source, kept).is_empty());
}

/// Planted in a real package, each of the three is found where it was put.
#[tokio::test]
async fn an_error_planted_in_a_real_package_is_found() {
    camerata_test_env::require_typst("an_error_planted_in_a_real_package_is_found");
    let (mut printed, sources) = export(&everything(&[WEB], 1)).await;
    let before = check(&printed, &sources);
    let planted = [
        (Fault::Repeated, "About 12 to 24 hours total in total"),
        (Fault::WrongPlural, "1 more fixes"),
        (Fault::LostCodeMark, "sqlselect"),
    ];
    let file = printed[0].place.clone();
    for text in [
        "About 12 to 24 hours total in total",
        "1 more fixes with places read by hand",
        "await sqlselect id, title",
    ] {
        printed.push(Printed {
            place: file.clone(),
            text: text.to_string(),
        });
    }
    let found: Vec<(Fault, String)> = check(&printed, &sources)
        .difference(&before)
        .map(|(fault, words, _)| (*fault, words.clone()))
        .collect();
    let want: Vec<(Fault, String)> = planted
        .iter()
        .map(|(fault, words)| (*fault, (*words).to_string()))
        .collect();
    assert_eq!(found, want);
}

#[test]
fn the_check_catches_each_kind_of_wrong_text() {
    for (text, fault) in [
        ("the the report", Fault::Repeated),
        ("read by hand read by hand", Fault::Repeated),
        ("in the workbook in the workbook", Fault::Repeated),
        ("1 problems", Fault::WrongPlural),
        ("1 more medium problems", Fault::WrongPlural),
        ("1 widgets", Fault::WrongPlural),
        ("1 rule were not run", Fault::WrongPlural),
        ("2,793 file", Fault::WrongPlural),
        ("0 problem", Fault::WrongPlural),
    ] {
        let faults = faults_in(text);
        assert!(
            faults.iter().any(|h| h.fault == fault),
            "{text:?}: {faults:?}"
        );
    }
}

#[test]
fn the_check_passes_text_that_is_right() {
    for text in [
        "1 problem at 1 place",
        "0 problems, 2 problems and 2,793 files",
        "1 of 3 rules",
        "3 problem rows at 1 place",
        "1 rule was not run",
        "line 1 has a secret",
        "about 12 to 24 hours in total",
        "First, First",
    ] {
        assert!(
            faults_in(text).is_empty(),
            "{text:?}: {:?}",
            faults_in(text)
        );
    }
}

/// An exception is exact, has its reason and still names something the check would flag.
#[test]
fn every_exception_has_a_reason_and_is_still_needed() {
    for (words, reason) in EXCEPTIONS {
        assert!(!reason.trim().is_empty(), "{words:?} has no reason");
        assert!(!faults_in(words).is_empty(), "{words:?} is no fault");
    }
}

/// The places of `code` that choose a plural by hand: `if n == 1 {` or `1 =>` with a text after
/// it, and a printed number with a counted noun written right behind it ("{n} places").
fn plurals_made_by_hand(code: &str) -> Vec<String> {
    let mut out = Vec::new();
    let opens_text = |rest: &str| {
        let rest = rest.trim_start();
        ["\"", "format!(", "(\""]
            .iter()
            .any(|t| rest.starts_with(t))
    };
    for lead in ["== 1 {", " 1 => ", "Some(1) => "] {
        for (at, _) in code.match_indices(lead) {
            if opens_text(&code[at + lead.len()..]) {
                out.push(line_at(code, at));
            }
        }
    }
    for (at, _) in code.match_indices("} ") {
        let word: String = code[at + 2..]
            .chars()
            .take_while(|c| c.is_ascii_alphabetic())
            .collect();
        if package_text_check::is_plural_noun(&word) {
            out.push(line_at(code, at));
        }
    }
    out
}

fn line_at(code: &str, at: usize) -> String {
    let start = code[..at].rfind('\n').map_or(0, |i| i + 1);
    let end = code[at..].find('\n').map_or(code.len(), |i| at + i);
    code[start..end].trim().to_string()
}

/// Lines the scan of the source would flag and that are right as they stand, with the reason.
const NOT_A_PLURAL: [(&str, &str); 10] = [
    (
        "1 => \"High\",",
        "a severity's rank and its word, not a count",
    ),
    (
        "\"This report covers {} of {total} repositories, so it cannot be packaged as the \\",
        "a message to the operator that refuses an export of part of a project",
    ),
    (
        "\"{} reached the {limit}-file limit, so the inspection read the first {limit} files in \\",
        "the limit is 20,000 and is never 1",
    ),
    (
        "let mut label = format!(\"Roughly {lo_sum} to {hi_sum} hours total (rough estimate)\");",
        "a range of hours, whose upper end is never 1",
    ),
    (
        "format!(\"Closes {} rules: {}\", rules.len(), rules.join(\", \"))",
        "printed only for two rules or more",
    ),
    (
        "\"{low} to {high} hours in total for {} in {}\",",
        "a range of hours, whose upper end is never 1",
    ),
    (
        "\"typst compile timed out after {secs}s on a report of {sites} sites: that is the \\",
        "a message to the operator, not in the package",
    ),
    (
        "\"typst compile timed out after {secs}s on a report of {sites} sites (the time \\",
        "a message to the operator, not in the package",
    ),
    (
        "\"The client name is longer than {CLIENT_NAME_MAX_CHARS} characters. Shorten it in \\",
        "a message to the operator, not in the package",
    ),
    (
        "{EXCEL_FOOTER_MAX_CHARS} characters there and this name needs {used} (each \\",
        "a message to the operator, not in the package",
    ),
];

/// Every count of the package text goes through `counts_prose::noun` and `counts_prose::word`.
#[test]
fn no_plural_of_the_package_text_is_made_by_hand() {
    let src = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src"));
    let mut files = vec![src.join("report_export.rs"), src.join("xlsx_export.rs")];
    for folder in ["report_export", "xlsx_export"] {
        for entry in std::fs::read_dir(src.join(folder)).expect("the folder reads") {
            files.push(entry.expect("an entry").path());
        }
    }
    let mut read = 0;
    let mut found = Vec::new();
    for path in files {
        let name = path.display().to_string();
        // counts_prose.rs holds the helper.
        if !name.ends_with(".rs")
            || name.ends_with("_tests.rs")
            || name.ends_with("counts_prose.rs")
        {
            continue;
        }
        let text = std::fs::read_to_string(&path).expect("the source reads");
        let code = text
            .split("\n#[cfg(test)]\nmod tests {")
            .next()
            .unwrap_or_default();
        let code: String = code
            .lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .map(|l| format!("{l}\n"))
            .collect();
        read += 1;
        for line in plurals_made_by_hand(&code) {
            if !NOT_A_PLURAL.iter().any(|(known, _)| *known == line) {
                found.push(format!("{name}: {line}"));
            }
        }
    }
    assert!(read > 15, "anti-vacuity: the scan read the source: {read}");
    assert!(found.is_empty(), "{}", found.join("\n"));
}

#[test]
fn the_scan_of_the_source_sees_a_plural_made_by_hand() {
    for code in [
        "if n == 1 { \"place\" } else { \"places\" }",
        "if n == 1 {\n    \"place\"\n}",
        "match n { 1 => \"1 place\".to_string() }",
        "format!(\"{n} places\")",
    ] {
        assert_eq!(plurals_made_by_hand(code).len(), 1, "{code}");
    }
    assert!(plurals_made_by_hand("noun(n, \"place\", \"places\")").is_empty());
}

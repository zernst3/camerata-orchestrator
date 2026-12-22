//! #725: the AI coverage statement. Every case builds the run record the way an inspection does
//! (the real stack detection, the real model call extractor) and reads the statement through the
//! export's own assembly ([`crate::report_export::build_report_json`] and the workbook), so a
//! figure typed anywhere but the record fails here.

use std::collections::HashMap;

use camerata_checks::ai_app::inventory::{Reason, UnreadFile};
use camerata_checks::extract::highlight_budget::HighlightBudget;
use camerata_checks::model_calls::NOT_FOLLOWED;

use super::{ai_coverage, AiCoverageJson, AiCoverageState};
use crate::ai_inventory::{repo_map, MapRead};
use crate::onboard::propose::detect_stack;
use crate::onboard::{AiSignalKind, RepoAiMapState, ScanReport};
use crate::scan_ledger::RuleTier;
use crate::xlsx_export::vocabulary as v;

const REPO: &str = "owner/repo";
const BROWSER_RULE: &str = "AI-APP-NO-BROWSER-PROVIDER-CALLS-1";
/// The sentence after the signals checked on a repo with no AI use: what those signals do not see.
const NOT_DETECTED: &str = "These signals do not detect a model reached through a host the \
                            provider table does not list, an AI library imported in source with \
                            no dependency file entry, an AI library named only in a Gradle \
                            version catalog or a provider host named only in a shell script, \
                            notebook, YAML or .env file.";
/// The sentence after "No AI use found ..." when files of the repo were not read.
const NOT_READ: &str = "Files of this repository were not read (listed under Not checked), so AI \
                        use in them is not ruled out.";
const READ_ONLY: &str = "This is a read-only inspection. It finds the paths. It does not try to \
                         exploit them.";

/// Three calls to a model: two name their model, one takes it from a parameter.
const CHAT: &str = "import OpenAI from \"openai\";\n\
                    const client = new OpenAI();\n\
                    export function a(messages) {\n\
                      return client.chat.completions.create({ model: \"acme-large-2\", messages });\n\
                    }\n\
                    export function b(messages) {\n\
                      return client.chat.completions.create({ model: \"acme-small-1\", messages });\n\
                    }\n\
                    export function c(model, messages) {\n\
                      return client.chat.completions.create({ model, messages });\n\
                    }\n";

fn owned(files: &[(&str, &str)]) -> Vec<(String, String)> {
    files
        .iter()
        .map(|(p, c)| (p.to_string(), c.to_string()))
        .collect()
}

/// A report of one repo holding `files`, with the stack the real detection gives them.
fn report_of(files: &[(&str, &str)]) -> ScanReport {
    let mut report = crate::report_export::tests::report_with(Vec::new(), Vec::new());
    report.stacks = vec![detect_stack(REPO, &owned(files))];
    report
}

fn whole_read() -> MapRead<'static> {
    MapRead {
        walk_skipped: 0,
        code_left_out: 0,
        stopped_at_limit: false,
        repo: REPO,
        highlight_budget: HighlightBudget::unhurried(),
    }
}

/// A report of a repo that uses AI, with the map the inspection's own entry point records.
fn mapped_report(files: &[(&str, &str)]) -> ScanReport {
    recorded_report(files, whole_read())
}

/// [`mapped_report`], for an inspection that read the repo as `read` says.
fn recorded_report(files: &[(&str, &str)], read: MapRead<'_>) -> ScanReport {
    let mut report = report_of(files);
    let map = repo_map(&report.stacks[0], &owned(files), read).expect("the repo uses AI");
    report
        .ai_call_map
        .record(RepoAiMapState::Armed(Box::new(map)));
    report
}

/// The same repo, its record with no map and the reason.
fn not_saved_report() -> ScanReport {
    let mut report = report_of(&ai_app_files());
    report.ai_call_map.record(RepoAiMapState::Armed(Box::new(
        crate::ai_inventory::tests::not_saved(REPO),
    )));
    report
}

/// The record with these files named as not read for model calls.
fn set_unread(report: &mut ScanReport, files: &[(&str, &str)]) {
    let mut map = report.ai_call_map.armed()[0].clone();
    map.unread = files
        .iter()
        .map(|(file, reason)| UnreadFile {
            file: file.to_string(),
            reason: Reason::new(*reason).unwrap(),
        })
        .collect();
    report
        .ai_call_map
        .record(RepoAiMapState::Armed(Box::new(map)));
}

fn ai_app_files() -> Vec<(&'static str, &'static str)> {
    vec![
        ("package.json", r#"{"dependencies":{"openai":"^4.0.0"}}"#),
        ("src/chat.ts", CHAT),
    ]
}

/// The statement as the PDF data carries it (the export's own assembly), with the rule library.
fn statement(report: &ScanReport) -> Vec<AiCoverageJson> {
    let json = crate::report_export::build_report_json(
        &crate::report_export::ReviewedReport::unreviewed(&report.clone().seal(), &HashMap::new()),
        Some(crate::export_rules::test_support::bundled_rules()),
        &crate::report_export::ReportOptions::default(),
    );
    json.coverage_gaps.ai_coverage
}

fn one(report: &ScanReport) -> AiCoverageJson {
    let mut all = statement(report);
    assert_eq!(all.len(), 1, "{all:#?}");
    all.remove(0)
}

fn figure<'a>(s: &'a AiCoverageJson, field: &str) -> &'a super::AiFieldFigureJson {
    s.fields
        .iter()
        .find(|f| f.field == field)
        .unwrap_or_else(|| panic!("no {field} figure: {:#?}", s.fields))
}

fn workbook(report: &ScanReport) -> Vec<u8> {
    crate::xlsx_export::build_workbook(
        &crate::report_export::ReviewedReport::unreviewed(&report.clone().seal(), &HashMap::new()),
        Some(crate::export_rules::test_support::bundled_rules()),
        &crate::report_export::ReportOptions::default(),
    )
    .unwrap()
}

/// The rows of `sheet` whose first cell is the AI coverage label.
fn ai_rows(bytes: &[u8], sheet: &str) -> Vec<Vec<String>> {
    crate::release_gate::xlsx_sheet_grid(bytes, sheet)
        .unwrap()
        .into_iter()
        .filter(|r| r.first().is_some_and(|c| c == v::AI_COVERAGE_AREA))
        .collect()
}

/// Every string of a statement, for the text rules.
fn every_string(s: &AiCoverageJson) -> Vec<String> {
    let value = serde_json::to_value(s).unwrap();
    let mut out = Vec::new();
    fn walk(v: &serde_json::Value, out: &mut Vec<String>) {
        match v {
            serde_json::Value::String(s) => out.push(s.clone()),
            serde_json::Value::Array(a) => a.iter().for_each(|x| walk(x, out)),
            serde_json::Value::Object(o) => o.values().for_each(|x| walk(x, out)),
            _ => {}
        }
    }
    walk(&value, &mut out);
    out
}

// ── No AI use ───────────────────────────────────────────────────────────────────────────────

#[test]
fn a_repo_with_no_ai_use_shows_no_ai_use_found_and_the_signals_checked() {
    let report = report_of(&[
        ("package.json", r#"{"dependencies":{"react":"^18"}}"#),
        ("src/app.ts", "export const a = 1;\n"),
    ]);
    let s = one(&report);
    assert_eq!(s.state, AiCoverageState::NoAiUse);
    assert_eq!(
        s.headline,
        format!(
            "No AI use found in the files this inspection read. Signals checked: AI libraries \
             named in dependency files, AI libraries named as dev dependencies, model SDK \
             imports in Deno code and calls to known model provider hosts. {NOT_DETECTED}"
        )
    );
    // One line, nothing else: no figure, no rule list, no read-only line.
    assert_eq!(s.found_in, "");
    assert_eq!(s.call_sites, None);
    assert!(s.fields.is_empty() && s.rules_applied.is_empty() && s.not_covered.is_empty());
    assert_eq!(s.read_only, "");

    // The workbook carries that one line on Rules checked, and nothing on Not checked.
    let bytes = workbook(&report);
    let checked = ai_rows(&bytes, v::RULES_CHECKED);
    assert_eq!(checked.len(), 1, "{checked:?}");
    assert_eq!(checked[0][1], REPO);
    assert_eq!(checked[0][2], s.headline);
    assert!(ai_rows(&bytes, v::NOT_CHECKED).is_empty());
}

#[test]
fn the_signals_checked_are_read_from_the_record() {
    let mut report = report_of(&[("src/app.ts", "export const a = 1;\n")]);
    report.stacks[0].ai_signals_checked =
        vec![AiSignalKind::Dependency, AiSignalKind::ProviderHost];
    assert_eq!(
        one(&report).headline,
        format!(
            "No AI use found in the files this inspection read. Signals checked: AI libraries \
             named in dependency files and calls to known model provider hosts. {NOT_DETECTED}"
        )
    );
}

/// Must-fix 2 of round 1: detection only saw the files the inspection read. A file of the repo
/// the inspection did not read is said after "No AI use found", from the record; clearing it from
/// the saved record takes the sentence away.
#[test]
fn a_file_of_the_repo_not_read_is_said_after_no_ai_use_found() {
    use crate::scan_ledger::{ScanInputFacts, SkipReason, SkippedFile};
    let mut report = report_of(&[("src/app.ts", "export const a = 1;\n")]);
    report.ledger.record_input(ScanInputFacts {
        skipped_files: vec![SkippedFile {
            repo: REPO.to_string(),
            path: "src/huge.ts".to_string(),
            reason: SkipReason::Oversize,
            bytes: Some(2_000_000),
        }],
        ..ScanInputFacts::default()
    });
    let s = one(&report);
    assert_eq!(s.state, AiCoverageState::NoAiUse);
    assert!(
        s.headline
            .starts_with("No AI use found in the files this inspection read. Signals checked: "),
        "{}",
        s.headline
    );
    assert!(
        s.headline.ends_with(&format!("{NOT_DETECTED} {NOT_READ}")),
        "{}",
        s.headline
    );

    // The record changes, the text changes.
    let mut saved = serde_json::to_value(&report).unwrap();
    let skipped = saved["ledger"]["input"]["skipped_files"]
        .as_array_mut()
        .expect("the skipped files in the saved record");
    skipped.clear();
    let cleared: ScanReport = serde_json::from_value(saved).unwrap();
    let after = one(&cleared);
    assert!(!after.headline.contains(NOT_READ), "{}", after.headline);
    assert!(after.headline.ends_with(NOT_DETECTED), "{}", after.headline);
}

/// A skipped file of another repo says nothing about this one; each other class the record keeps
/// of files not read does: the file limit, a type nothing reads and files counted but not named
/// (which the record does not give per repo, so every repo of the run says it).
#[test]
fn each_class_of_files_not_read_in_the_record_is_said() {
    use crate::scan_ledger::{
        FileCapHit, ScanInputFacts, SkipReason, SkippedFile, UnrecognizedTypeCount,
    };
    let with = |input: ScanInputFacts| {
        let mut report = report_of(&[("src/app.ts", "export const a = 1;\n")]);
        report.ledger.record_input(input);
        one(&report).headline
    };
    let other_repo = with(ScanInputFacts {
        skipped_files: vec![SkippedFile {
            repo: "acme/other".to_string(),
            path: "src/huge.ts".to_string(),
            reason: SkipReason::Oversize,
            bytes: None,
        }],
        ..ScanInputFacts::default()
    });
    assert!(!other_repo.contains(NOT_READ), "{other_repo}");
    for (class, input) in [
        (
            "the file limit",
            ScanInputFacts {
                file_cap_hits: vec![FileCapHit {
                    repo: REPO.to_string(),
                    not_scanned: 4,
                    limit: 20_000,
                }],
                ..ScanInputFacts::default()
            },
        ),
        (
            "a type nothing reads",
            ScanInputFacts {
                unrecognized_types: vec![UnrecognizedTypeCount {
                    repo: REPO.to_string(),
                    extension: ".zzz".to_string(),
                    files: 2,
                    binary: false,
                    compiled: false,
                }],
                ..ScanInputFacts::default()
            },
        ),
        (
            "files counted but not named",
            ScanInputFacts {
                skipped_beyond_cap_total: 3,
                ..ScanInputFacts::default()
            },
        ),
    ] {
        let headline = with(input);
        assert!(headline.ends_with(NOT_READ), "{class}: {headline}");
    }
}

/// Must-fix 2 (b): a dependency file stack detection could not open is named on the stack by the
/// reader, and the statement names it and says the repo's files were not all read.
#[test]
fn a_dependency_file_ai_detection_could_not_open_is_named() {
    let dir = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(
        outside.path().join("go.mod"),
        "require github.com/openai/openai-go v1\n",
    )
    .unwrap();
    std::os::unix::fs::symlink(outside.path().join("go.mod"), dir.path().join("go.mod")).unwrap();
    std::fs::write(
        dir.path().join("Pipfile"),
        "x".repeat(crate::onboard::files::MAX_FILE_BYTES + 1),
    )
    .unwrap();
    let paths = vec!["Pipfile".to_string(), "go.mod".to_string()];
    let read = crate::onboard::files::read_ai_detection_files(dir.path(), &paths);
    assert!(read.read.is_empty(), "{read:?}");

    let mut report = report_of(&[("src/app.ts", "export const a = 1;\n")]);
    report.stacks[0].ai_files_not_read = read.left_out;
    let s = one(&report);
    assert_eq!(s.state, AiCoverageState::NoAiUse);
    assert!(s.headline.ends_with(NOT_READ), "{}", s.headline);
    let texts: Vec<&str> = s.files_not_read.iter().map(|f| f.text.as_str()).collect();
    assert_eq!(
        texts,
        [
            "Pipfile was not read for AI detection: it is over the 1 MB read limit.",
            "go.mod was not read for AI detection: it is reached through a link, which the \
             inspection does not follow.",
        ]
    );
    // Each is a row of Not checked, with its repo.
    let rows = ai_rows(&workbook(&report), v::NOT_CHECKED);
    for file in ["Pipfile", "go.mod"] {
        assert!(
            rows.iter().any(|r| r[1] == file && r[3] == REPO),
            "{file}: {rows:?}"
        );
    }
}

#[test]
fn a_stack_saved_before_the_signals_were_recorded_never_says_no_ai_use_found() {
    let mut report = report_of(&[("src/app.ts", "export const a = 1;\n")]);
    report.stacks[0].ai_signals_checked.clear();
    let s = one(&report);
    assert_eq!(s.state, AiCoverageState::NotRecorded);
    assert_eq!(
        s.headline,
        "AI use: not stated, because this inspection did not record which AI signals it checked."
    );
    assert!(!s.headline.contains("No AI use found"));
}

#[test]
fn a_report_with_no_stack_recorded_states_nothing_about_ai() {
    let report = crate::report_export::tests::report_with(Vec::new(), Vec::new());
    assert!(statement(&report).is_empty());
}

// ── AI use with no map ──────────────────────────────────────────────────────────────────────

#[test]
fn ai_use_without_a_map_says_the_map_was_not_built_and_states_no_figure() {
    let report = report_of(&ai_app_files());
    assert!(report.ai_call_map.armed().is_empty());
    let s = one(&report);
    assert_eq!(s.state, AiCoverageState::MapNotBuilt);
    assert_eq!(
        s.headline,
        "AI use found. The map of model call sites was not built in this inspection, so no call \
         site is counted and no field is stated as determined."
    );
    assert_eq!(s.found_in, "Found in: package.json (openai)");
    assert_eq!(s.call_sites, None);
    assert!(s.fields.is_empty(), "{:#?}", s.fields);
    assert_eq!(s.read_only, READ_ONLY);
    // What no code inspection covers is named; what the map does not follow is not, since no map
    // was built.
    for line in [
        "Calls through a host or a wrapper library the inspection does not recognize.",
        "Which model runs when the code chooses it at runtime.",
        "Settings made at the model provider rather than in the code.",
        "Anything outside the inspected repos.",
    ] {
        assert!(
            s.not_covered.iter().any(|l| l == line),
            "{line}: {:#?}",
            s.not_covered
        );
    }
    assert!(
        !s.not_covered.iter().any(|l| l.contains(NOT_FOLLOWED[0])),
        "{:#?}",
        s.not_covered
    );
}

/// A Go app with a Go AI library: the map holds no call, and the statement says the Go files were
/// not read instead of reading as an app looked at in full (#1132).
#[test]
fn a_language_the_map_does_not_read_is_named_and_never_reads_as_no_call() {
    let report = mapped_report(&[
        (
            "go.mod",
            "module acme\n\nrequire github.com/sashabaranov/go-openai v1.36.0\n",
        ),
        (
            "main.go",
            "package main\n\nfunc main() {\n\tclient.CreateChatCompletion(ctx, req)\n}\n",
        ),
    ]);
    let s = one(&report);
    assert_eq!(s.state, AiCoverageState::Mapped);
    assert_eq!(s.call_sites, Some(0));
    assert_eq!(
        s.headline,
        "AI use found. The inspection found no call to a model in the files it read. Not every \
         file of the repository was read, as Not covered says."
    );
    assert_eq!(
        s.map_gaps,
        [format!(
            "{REPO}: the AI call map reads JavaScript, TypeScript and Python only, so these files \
             were not read for model calls: .go (1 file)."
        )]
    );
    assert!(s.has_gap());
}

// ── AI use with a map ───────────────────────────────────────────────────────────────────────

#[test]
fn every_figure_comes_from_the_map_in_the_record() {
    let report = mapped_report(&ai_app_files());
    let s = one(&report);
    assert_eq!(s.state, AiCoverageState::Mapped);
    assert_eq!(
        s.headline,
        "AI use found. The inspection found 3 model call sites."
    );
    assert_eq!(s.call_sites, Some(3));
    let model = figure(&s, "Model id");
    assert_eq!(
        (model.determined, model.not_determined),
        (2, 1),
        "{model:#?}"
    );
    assert_eq!(model.text, "Model id: 2 determined, 1 not determined.");
    assert_eq!(model.reasons.len(), 1, "{model:#?}");
    assert!(
        model.reasons[0].text.ends_with("(1 call site)"),
        "{model:#?}"
    );
    // A field no extractor fills yet is never stated as determined: it carries the map's reason.
    let output = figure(&s, "Output");
    assert_eq!(output.text, "Output: 0 determined, 3 not determined.");
    assert_eq!(
        output.reasons[0].text,
        "not extracted by this inspection (3 call sites)"
    );
    // The fields, in the order the AI section names them.
    let names: Vec<&str> = s.fields.iter().map(|f| f.field.as_str()).collect();
    assert_eq!(
        names,
        [
            "Provider",
            "Kind of call",
            "Model id",
            "Prompt",
            "Tools",
            "Vector stores",
            "Inputs",
            "Output",
            "Identity",
            "Runtime",
            "Endpoints",
            "Output limit",
            "Timeout",
            "Step limit",
        ]
    );
    for f in &s.fields {
        assert_eq!(f.determined + f.not_determined, 3, "{f:#?}");
    }
    // What the map does not follow is named, beside what no code inspection covers.
    for line in NOT_FOLLOWED {
        assert!(
            s.not_covered
                .iter()
                .any(|l| l == &format!("Not in the map of model call sites: {line}.")),
            "{line}: {:#?}",
            s.not_covered
        );
    }
    assert_eq!(s.read_only, READ_ONLY);
}

/// A prompt the code does not settle is not counted as determined, even where the list of the
/// call's prompts is whole: the caller of `a`, `b` and `c` passes the messages. A prompt written
/// at the call is.
#[test]
fn a_prompt_whose_kind_is_not_determined_is_never_stated_as_determined() {
    let passed = one(&mapped_report(&ai_app_files()));
    let prompt = figure(&passed, "Prompt");
    assert_eq!(prompt.text, "Prompt: 0 determined, 3 not determined.");
    assert!(!prompt.reasons.is_empty(), "{prompt:#?}");

    let written = one(&mapped_report(&[
        ("package.json", r#"{"dependencies":{"openai":"^4.0.0"}}"#),
        (
            "src/chat.ts",
            "import OpenAI from \"openai\";\n\
             const client = new OpenAI();\n\
             export const hello = () => client.chat.completions.create({ model: \"acme-large-2\", messages: [{ role: \"system\", content: \"Greet the user\" }] });\n",
        ),
    ]));
    assert_eq!(
        figure(&written, "Prompt").text,
        "Prompt: 1 determined, 0 not determined."
    );
}

/// The statement and the AI inventory (#463) read one map, so they never count different calls.
#[test]
fn the_statement_counts_the_calls_the_ai_inventory_lists() {
    let report = mapped_report(&ai_app_files());
    let sealed = report.clone().seal();
    let dispositions = HashMap::new();
    let reviewed = crate::report_export::ReviewedReport::unreviewed(&sealed, &dispositions);
    let section = crate::ai_inventory::section(&reviewed, None).expect("the AI inventory");
    assert_eq!(one(&report).call_sites, Some(section.call_sites.len()));
}

/// Acceptance: a test changes the record and sees the text change. The record is changed in its
/// saved form (the JSON an inspection is kept as), then read back.
#[test]
fn changing_the_saved_record_changes_the_text() {
    let report = mapped_report(&ai_app_files());
    let before = one(&report);
    assert_eq!(
        figure(&before, "Model id").text,
        "Model id: 2 determined, 1 not determined."
    );

    let mut saved = serde_json::to_value(&report).unwrap();
    let sites = saved["ai_call_map"]["repos"][0]["map"]["call_sites"]
        .as_array_mut()
        .expect("the map's call sites in the saved record");
    sites[0]["model"] = serde_json::json!({
        "status": "not determined",
        "reason": "the model id is read from a request field"
    });
    let changed: ScanReport = serde_json::from_value(saved).unwrap();
    let after = one(&changed);
    let model = figure(&after, "Model id");
    assert_eq!(model.text, "Model id: 1 determined, 2 not determined.");
    assert!(
        model
            .reasons
            .iter()
            .any(|r| r.text == "the model id is read from a request field (1 call site)"),
        "{model:#?}"
    );

    // One call site fewer in the record, one fewer in the text.
    let mut saved = serde_json::to_value(&changed).unwrap();
    saved["ai_call_map"]["repos"][0]["map"]["call_sites"]
        .as_array_mut()
        .unwrap()
        .pop();
    let fewer: ScanReport = serde_json::from_value(saved).unwrap();
    assert_eq!(
        one(&fewer).headline,
        "AI use found. The inspection found 2 model call sites."
    );

    // Two files not read in the record, then one: the count in the headline follows it.
    let mut saved = serde_json::to_value(&fewer).unwrap();
    saved["ai_call_map"]["repos"][0]["unread"] = serde_json::json!([
        {"file": "src/deep.ts", "reason": "the file is nested too deeply to walk safely"},
        {"file": "worker/jobs.py", "reason": "the extractor stopped unexpectedly"},
    ]);
    let two: ScanReport = serde_json::from_value(saved).unwrap();
    assert_eq!(
        one(&two).headline,
        "AI use found. The inspection found 2 model call sites in the files it read. 2 files \
         were not read for model calls and are listed under Not covered."
    );
    let mut saved = serde_json::to_value(&two).unwrap();
    saved["ai_call_map"]["repos"][0]["unread"]
        .as_array_mut()
        .unwrap()
        .pop();
    let one_unread: ScanReport = serde_json::from_value(saved).unwrap();
    assert_eq!(
        one(&one_unread).headline,
        "AI use found. The inspection found 2 model call sites in the files it read. 1 file \
         was not read for model calls and is listed under Not covered."
    );
}

#[test]
fn an_ai_library_with_no_call_says_no_call_to_a_model_was_found() {
    let report = mapped_report(&[
        ("package.json", r#"{"dependencies":{"openai":"^4.0.0"}}"#),
        ("src/app.ts", "export const a = 1;\n"),
    ]);
    let s = one(&report);
    assert_eq!(s.state, AiCoverageState::Mapped);
    assert_eq!(s.call_sites, Some(0));
    assert_eq!(
        s.headline,
        "AI use found, but the inspection found no call to a model."
    );
    assert!(
        s.fields.is_empty(),
        "no figure over no call site: {:#?}",
        s.fields
    );
}

/// Must-fix 1 of round 1: no call site and a file not read is never the clean negative.
#[test]
fn no_call_site_with_a_file_not_read_is_never_a_clean_negative() {
    let mut report = mapped_report(&[
        ("package.json", r#"{"dependencies":{"openai":"^4.0.0"}}"#),
        ("src/app.ts", "export const a = 1;\n"),
    ]);
    set_unread(
        &mut report,
        &[("src/app.ts", "the extractor stopped unexpectedly")],
    );
    let s = one(&report);
    assert_eq!(s.call_sites, Some(0));
    assert_ne!(
        s.headline,
        "AI use found, but the inspection found no call to a model."
    );
    assert_eq!(
        s.headline,
        "AI use found. The inspection found no call to a model in the files it read. 1 file was \
         not read for model calls and is listed under Not covered."
    );
}

/// An inspection that stopped at a file limit never reads as a whole answer: the headline is
/// bounded by the files read and the reason is named under Not covered and on Not checked.
#[test]
fn an_inspection_stopped_at_a_file_limit_is_never_a_whole_answer() {
    let stopped = MapRead {
        stopped_at_limit: true,
        ..whole_read()
    };
    let why = format!(
        "{REPO}: the inspection stopped at a file limit, so files past it were not read for model \
         calls."
    );
    for (files, found) in [
        (ai_app_files(), "3 model call sites"),
        (
            vec![("package.json", r#"{"dependencies":{"openai":"^4.0.0"}}"#)],
            "no call to a model",
        ),
    ] {
        let report = recorded_report(&files, stopped);
        let s = one(&report);
        assert_eq!(s.state, AiCoverageState::Mapped);
        assert_eq!(
            s.headline,
            format!(
                "AI use found. The inspection found {found} in the files it read. Not every file \
                 of the repository was read, as Not covered says."
            )
        );
        assert_eq!(s.map_gaps, std::slice::from_ref(&why));
        assert!(s.has_gap());
        let rows = ai_rows(&workbook(&report), v::NOT_CHECKED);
        assert!(rows.iter().any(|r| r[1] == why), "{rows:?}");
    }
}

/// A map that was not built says why, in the run's own words.
#[test]
fn a_map_not_built_names_the_reason_the_run_recorded() {
    let report = not_saved_report();
    let s = one(&report);
    assert_eq!(s.state, AiCoverageState::MapNotBuilt);
    assert!(s.headline.contains("was not built"), "{}", s.headline);
    assert_eq!(s.call_sites, None);
    assert_eq!(
        s.map_gaps,
        [format!(
            "{REPO}: the AI call map could not be saved with this inspection."
        )]
    );
    assert!(s.has_gap());
}

/// A map a newer build wrote is said to be unreadable, never to be missing, and the files the
/// record names as not read are still named.
#[test]
fn a_map_this_build_cannot_read_says_so_and_states_no_figure() {
    let mut report = mapped_report(&ai_app_files());
    set_unread(
        &mut report,
        &[(
            "src/deep.ts",
            "the file is nested too deeply to walk safely",
        )],
    );
    let mut saved = serde_json::to_value(&report).unwrap();
    saved["ai_call_map"]["repos"][0]["map"]["schema_version"] = serde_json::json!(999);
    let newer: ScanReport = serde_json::from_value(saved).unwrap();
    let s = one(&newer);
    assert_eq!(s.state, AiCoverageState::MapNotReadable);
    assert_eq!(
        s.headline,
        "AI use found. The map of model call sites saved with this inspection cannot be read by \
         this version of the app, so no call site is counted and no field is stated as determined."
    );
    assert_eq!(s.call_sites, None);
    assert!(s.fields.is_empty());
    assert_eq!(s.files_not_read.len(), 1);
    assert!(s.has_gap());
}

/// A file the map could not read is a gap: nothing reads the Coverage gaps as empty while one is
/// named.
#[test]
fn a_file_not_read_for_model_calls_is_a_coverage_gap() {
    let mut report = mapped_report(&ai_app_files());
    let gaps = |report: &ScanReport| {
        crate::report_export::build_report_json(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            Some(crate::export_rules::test_support::bundled_rules()),
            &crate::report_export::ReportOptions::default(),
        )
        .coverage_gaps
    };
    assert!(gaps(&report).is_empty(), "the control reads clean");
    set_unread(
        &mut report,
        &[(
            "src/deep.ts",
            "the file is nested too deeply to walk safely",
        )],
    );
    assert!(!gaps(&report).is_empty());
    // So is a map the run does not hold.
    assert!(!gaps(&report_of(&ai_app_files())).is_empty());
}

#[test]
fn every_file_the_map_could_not_read_is_named() {
    let mut report = mapped_report(&ai_app_files());
    set_unread(
        &mut report,
        &[
            (
                "src/deep.ts",
                "the file is nested too deeply to walk safely",
            ),
            ("worker/jobs.py", "the extractor stopped unexpectedly"),
        ],
    );
    let s = one(&report);
    let texts: Vec<&str> = s.files_not_read.iter().map(|f| f.text.as_str()).collect();
    assert_eq!(
        texts,
        [
            "src/deep.ts was not read for model calls: the file is nested too deeply to walk \
             safely.",
            "worker/jobs.py was not read for model calls: the extractor stopped unexpectedly.",
        ]
    );
    // The headline counts them, from the record, and so does the Rules checked row.
    let headline = "AI use found. The inspection found 3 model call sites in the files it read. \
                    2 files were not read for model calls and are listed under Not covered.";
    assert_eq!(s.headline, headline);
    let bytes = workbook(&report);
    assert_eq!(ai_rows(&bytes, v::RULES_CHECKED)[0][2], headline);
    // Each is a row of Not checked, with its repo and its reason.
    let rows = ai_rows(&bytes, v::NOT_CHECKED);
    for file in ["src/deep.ts", "worker/jobs.py"] {
        assert!(
            rows.iter()
                .any(|r| r[1] == file && r[3] == REPO && !r[2].is_empty()),
            "{file}: {rows:?}"
        );
    }
}

// ── The AI rules ────────────────────────────────────────────────────────────────────────────

#[test]
fn each_ai_rule_applied_is_named_with_its_sources() {
    let mut report = mapped_report(&ai_app_files());
    report.ledger.record_rule(
        REPO,
        BROWSER_RULE,
        RuleTier::Architectural,
        true,
        None,
        2,
        0,
    );
    let s = one(&report);
    let rule = crate::export_rules::test_support::bundled_rules()
        .get_by_id(BROWSER_RULE)
        .expect("the browser rule is in the library");
    assert_eq!(s.rules_applied.len(), 1, "{:#?}", s.rules_applied);
    let applied = &s.rules_applied[0];
    assert_eq!(applied.rule_id, BROWSER_RULE);
    assert_eq!(applied.title, crate::client_text::plain(&rule.title));
    let urls: Vec<&str> = applied.sources.iter().map(|x| x.url.as_str()).collect();
    let expected: Vec<&str> = rule.sources.iter().map(|x| x.url.as_str()).collect();
    assert_eq!(urls, expected);
    assert!(!expected.is_empty());
    assert_eq!(s.rules_applied_note, "");

    // The workbook row cites the sources.
    let rows = ai_rows(&workbook(&report), v::RULES_CHECKED);
    let row = rows
        .iter()
        .find(|r| r[2].starts_with("AI rule applied: "))
        .expect("the rule's row");
    assert!(row[4].contains(expected[0]), "{row:?}");
}

#[test]
fn an_ai_rule_that_did_not_run_is_named_with_why() {
    let mut report = mapped_report(&ai_app_files());
    report.ledger.record_rule(
        REPO,
        BROWSER_RULE,
        RuleTier::Architectural,
        false,
        Some("deterministic checks were turned off".to_string()),
        0,
        0,
    );
    let s = one(&report);
    assert!(s.rules_applied.is_empty());
    assert_eq!(
        s.rules_applied_note,
        "AI rules applied: none ran on this repository."
    );
    // The browser rule says why it did not run; every other AI rule of the library is named too.
    let of_browser: Vec<_> = s
        .rules_not_run
        .iter()
        .filter(|r| r.rule_id == BROWSER_RULE)
        .collect();
    assert_eq!(of_browser.len(), 1, "{:#?}", s.rules_not_run);
    for other in s.rules_not_run.iter().filter(|r| r.rule_id != BROWSER_RULE) {
        assert_eq!(
            other.why, "it was not selected for this inspection",
            "{other:?}"
        );
    }
    assert_eq!(of_browser[0].why, "deterministic checks were turned off");
    assert!(
        of_browser[0]
            .text
            .ends_with(": not run (deterministic checks were turned off)."),
        "{:#?}",
        s.rules_not_run
    );
    // Round 1 ruling: one row per fact. The rule's own "not run" row of Not checked says it; the
    // AI coverage rows do not repeat it.
    let bytes = workbook(&report);
    let ai = ai_rows(&bytes, v::NOT_CHECKED);
    assert!(
        !ai.iter().any(|r| r.iter().any(|c| c == BROWSER_RULE)),
        "{ai:?}"
    );
    let all = crate::release_gate::xlsx_sheet_grid(&bytes, v::NOT_CHECKED).unwrap();
    assert_eq!(
        all.iter()
            .filter(|r| r.iter().any(|c| c == BROWSER_RULE))
            .count(),
        1,
        "{all:?}"
    );
}

#[test]
fn an_ai_rule_of_the_library_never_recorded_is_named_as_not_selected() {
    let report = mapped_report(&ai_app_files());
    let s = one(&report);
    assert!(
        s.rules_not_run.iter().any(
            |r| r.rule_id == BROWSER_RULE && r.why == "it was not selected for this inspection"
        ),
        "{:#?}",
        s.rules_not_run
    );
}

#[test]
fn without_the_rule_library_the_rules_applied_are_not_stated() {
    let mut report = mapped_report(&ai_app_files());
    report.ledger.record_rule(
        REPO,
        BROWSER_RULE,
        RuleTier::Architectural,
        true,
        None,
        2,
        0,
    );
    let all = ai_coverage(&report, None);
    assert_eq!(
        all[0].rules_applied_note,
        "AI rules applied: not stated, because the rule library was not loaded for this export."
    );
    assert!(all[0].rules_applied.is_empty());
}

// ── Text ────────────────────────────────────────────────────────────────────────────────────

/// Every string any state can produce follows the client text rules: no em or en dash, never
/// "scan" and never a word that claims a standard is met. The statement's own words also have no
/// serial comma; a rule's title and its sources are the library's text, quoted as written (a
/// title may join two clauses with ", and"), so they are taken out before that check.
#[test]
fn every_string_follows_the_client_text_rules() {
    let mut mapped = mapped_report(&ai_app_files());
    mapped.ledger.record_rule(
        REPO,
        BROWSER_RULE,
        RuleTier::Architectural,
        true,
        None,
        2,
        0,
    );
    let mut not_recorded = report_of(&[("src/app.ts", "export const a = 1;\n")]);
    not_recorded.stacks[0].ai_signals_checked.clear();
    // A repo with no AI use whose files were not all read, and a map with a file it could not
    // read: the round 1 sentences.
    let mut not_all_read = report_of(&[("src/app.ts", "export const a = 1;\n")]);
    not_all_read.stacks[0].ai_files_not_read = vec![crate::onboard::AiFileNotRead {
        file: "go.mod".to_string(),
        reason: "it is not UTF-8 text".to_string(),
    }];
    let mut unread = mapped.clone();
    set_unread(
        &mut unread,
        &[("worker/jobs.py", "the extractor stopped unexpectedly")],
    );
    let reports = [
        report_of(&[("src/app.ts", "export const a = 1;\n")]),
        not_recorded,
        report_of(&ai_app_files()),
        mapped,
        not_all_read,
        unread,
        not_saved_report(),
        recorded_report(
            &ai_app_files(),
            MapRead {
                stopped_at_limit: true,
                ..whole_read()
            },
        ),
    ];
    let library: Vec<String> = crate::export_rules::test_support::bundled_rules()
        .iter()
        .filter(|r| r.domain == "ai-app")
        .flat_map(|r| {
            std::iter::once(crate::client_text::plain(&r.title).trim().to_string()).chain(
                r.sources
                    .iter()
                    .map(|x| crate::client_text::plain(&x.title).trim().to_string()),
            )
        })
        .collect();
    let mut seen = 0;
    for report in &reports {
        for s in statement(report).iter().chain(&ai_coverage(report, None)) {
            for text in every_string(s) {
                seen += 1;
                assert!(
                    crate::client_text::banned_in(&text).is_empty(),
                    "banned character: {text}"
                );
                let lower = text.to_lowercase();
                for word in ["scan", "compliant", "certified"] {
                    assert!(!lower.contains(word), "{word:?} in {text}");
                }
                let own = library
                    .iter()
                    .fold(text.clone(), |t, quoted| t.replace(quoted.as_str(), ""));
                for comma in [", and ", ", or "] {
                    assert!(!own.contains(comma), "serial comma {comma:?} in {text}");
                }
            }
        }
    }
    assert!(seen > 50, "anti-vacuity: {seen} strings");
}

/// The PDF data carries the statement the workbook prints: one assembly.
#[test]
fn the_pdf_data_and_the_workbook_print_the_same_statement() {
    let report = mapped_report(&ai_app_files());
    let s = one(&report);
    let json = crate::report_export::build_report_json(
        &crate::report_export::ReviewedReport::unreviewed(&report.clone().seal(), &HashMap::new()),
        Some(crate::export_rules::test_support::bundled_rules()),
        &crate::report_export::ReportOptions::default(),
    );
    let data = crate::report_export::render_data_json(&json).unwrap();
    assert!(
        data.contains(&s.headline),
        "the PDF data lacks the headline"
    );
    let checked: Vec<String> = ai_rows(&workbook(&report), v::RULES_CHECKED)
        .into_iter()
        .map(|r| r[2].clone())
        .collect();
    assert_eq!(checked[0], s.headline, "{checked:?}");
    for f in &s.fields {
        assert!(checked.contains(&f.text), "{}: {checked:?}", f.text);
    }
    assert!(checked.contains(&READ_ONLY.to_string()), "{checked:?}");
}

/// The PDF itself: the template prints the statement (the headline, each figure, each AI rule
/// with its sources, what is not covered and the read-only line), and a repo with no AI use prints
/// its one line. Typst-present-only, like the other PDF tests.
#[tokio::test]
async fn the_pdf_prints_the_statement() {
    if crate::report_export::tests::which_typst().is_none() {
        return;
    }
    let mut report = recorded_report(
        &ai_app_files(),
        MapRead {
            stopped_at_limit: true,
            ..whole_read()
        },
    );
    // A file the map could not read and an inspection stopped at a limit, so the template's lists
    // of them are compiled with data.
    set_unread(
        &mut report,
        &[("worker/jobs.py", "the extractor stopped unexpectedly")],
    );
    report.ledger.record_rule(
        REPO,
        BROWSER_RULE,
        RuleTier::Architectural,
        true,
        None,
        2,
        0,
    );
    let mut quiet = detect_stack(
        "acme/quiet",
        &owned(&[("src/app.ts", "export const a = 1;\n")]),
    );
    quiet.repo = "acme/quiet".to_string();
    report.repos.push("acme/quiet".to_string());
    report.stacks.push(quiet);
    let statements = statement(&report);
    let json = crate::report_export::build_report_json(
        &crate::report_export::ReviewedReport::unreviewed(&report.clone().seal(), &HashMap::new()),
        Some(crate::export_rules::test_support::bundled_rules()),
        &crate::report_export::ReportOptions::default(),
    );
    let data = crate::report_export::render_data_json(&json).unwrap();
    let pdf = crate::report_export::compile_pdf_from_data(
        &crate::release_gate::ReleaseAssembly::for_tests(),
        &data,
    )
    .await
    .expect("the PDF compiles");
    let text = pdf_extract::extract_text_from_mem(&pdf).expect("the PDF's text extracts");
    // The PDF wraps lines; compare with every run of whitespace as one space. A page break can
    // fall inside a line of the statement, and the extracted text then carries the page's footer
    // (and the draft banner) in the middle of it, so that furniture is taken out first.
    let flat = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ");
    let furniture = regex::Regex::new(concat!(
        r"Confidential, prepared on \d{1,2} \w+ \d{4} inspection report ",
        r"\(advisory, not a certification\), page \d+ ",
        r"(DRAFT: not yet reviewed by a human reviewer )?",
    ))
    .unwrap();
    let text = furniture.replace_all(&flat(&text), "").into_owned();
    let mapped = &statements[0];
    let mut expected = vec![
        format!("AI coverage, {REPO}: {}", mapped.headline),
        mapped.found_in.clone(),
        mapped.rules_applied[0].sources[0].title.clone(),
        READ_ONLY.to_string(),
        format!("AI coverage, acme/quiet: {}", statements[1].headline),
    ];
    expected.extend(mapped.fields.iter().map(|f| f.text.clone()));
    expected.extend(mapped.not_covered.iter().cloned());
    assert_eq!(mapped.map_gaps.len(), 1, "{:#?}", mapped.map_gaps);
    expected.extend(mapped.map_gaps.iter().cloned());
    assert_eq!(
        mapped.files_not_read.len(),
        1,
        "{:#?}",
        mapped.files_not_read
    );
    expected.push(mapped.files_not_read[0].text.clone());
    for line in expected {
        assert!(text.contains(&flat(&line)), "the PDF lacks {line:?}");
    }
}

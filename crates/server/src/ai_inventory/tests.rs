//! What the inspection records about the AI in a repo ([`repo_map`]) and the README paragraph
//! ([`readme_paragraph`]). The files are the made-up `acme-ai-sample` fixture of the extractor
//! (#458), read through the same entry point the inspection calls.

use camerata_api_types::ai_inventory::AiSection;

use super::*;

pub(crate) const LITERAL_JS: &str =
    include_str!("../../../checks/tests/fixtures/acme-ai-sample/js-service/src/literal.js");
pub(crate) const UNRESOLVED_JS: &str =
    include_str!("../../../checks/tests/fixtures/acme-ai-sample/js-service/src/unresolved.js");
pub(crate) const ENV_DEFAULT_JS: &str =
    include_str!("../../../checks/tests/fixtures/acme-ai-sample/js-service/src/env-default.js");
pub(crate) const CONSTANT_TS: &str =
    include_str!("../../../checks/tests/fixtures/acme-ai-sample/js-service/src/constant.ts");
pub(crate) const SETTINGS_TS: &str =
    include_str!("../../../checks/tests/fixtures/acme-ai-sample/js-service/src/settings.ts");

pub(crate) const AI_REPO: &str = "acme/helpdesk";

/// A stack whose detection armed the `ai-app` domain.
pub(crate) fn ai_stack(repo: &str) -> RepoStack {
    RepoStack {
        repo: repo.to_string(),
        languages: vec!["JavaScript".to_string()],
        frameworks: vec![AI_APP_FRAMEWORK.to_string()],
        ..RepoStack::default()
    }
}

/// The sample's call files, as the inspection would read them.
pub(crate) fn sample_files() -> Vec<(String, String)> {
    vec![
        ("src/literal.js".to_string(), LITERAL_JS.to_string()),
        ("src/unresolved.js".to_string(), UNRESOLVED_JS.to_string()),
        ("src/env-default.js".to_string(), ENV_DEFAULT_JS.to_string()),
        ("src/constant.ts".to_string(), CONSTANT_TS.to_string()),
        ("src/settings.ts".to_string(), SETTINGS_TS.to_string()),
    ]
}

pub(crate) fn read(repo: &str) -> MapRead<'_> {
    MapRead {
        walk_skipped: 0,
        code_left_out: 0,
        stopped_at_limit: false,
        repo,
        highlight_budget: HighlightBudget::unhurried(),
    }
}

/// The line of `needle` in `text`, 1-based.
pub(crate) fn line_of(text: &str, needle: &str) -> u32 {
    let at = text
        .lines()
        .position(|l| l.contains(needle))
        .unwrap_or_else(|| panic!("`{needle}` is in the sample"));
    u32::try_from(at + 1).expect("small")
}

#[test]
fn a_repo_the_domain_was_not_armed_on_records_nothing() {
    let stack = RepoStack {
        repo: AI_REPO.to_string(),
        frameworks: vec!["React".to_string()],
        ..RepoStack::default()
    };
    assert!(repo_map(&stack, &sample_files(), read(AI_REPO)).is_none());
}

#[test]
fn an_armed_repo_records_its_map_with_every_call_site() {
    let m = repo_map(&ai_stack(AI_REPO), &sample_files(), read(AI_REPO)).expect("armed");
    assert_eq!(m.repo, AI_REPO);
    assert!(m.incomplete.is_empty(), "{:?}", m.incomplete);
    let inventory = m.inventory().expect("the map reads back");
    let files: Vec<&str> = inventory
        .call_sites()
        .iter()
        .map(|s| s.location().file.as_str())
        .collect();
    for file in [
        "src/literal.js",
        "src/unresolved.js",
        "src/env-default.js",
        "src/constant.ts",
    ] {
        assert!(files.contains(&file), "{file} in {files:?}");
    }
    assert_eq!(m.call_lines.len(), inventory.call_sites().len());
}

#[test]
fn a_call_inside_a_function_links_by_the_whole_function() {
    let m = repo_map(&ai_stack(AI_REPO), &sample_files(), read(AI_REPO)).expect("armed");
    let inventory = m.inventory().expect("reads");
    let site = inventory
        .call_sites()
        .iter()
        .find(|s| s.location().file.as_str() == "src/literal.js")
        .expect("the literal call");
    let lines = m
        .call_lines
        .iter()
        .find(|l| l.entry_id == site.id().to_string())
        .expect("lines for the call");
    assert_eq!(
        lines.start_line,
        line_of(LITERAL_JS, "export async function reply")
    );
    assert!(lines.end_line > site.location().line, "{lines:?}");
    assert!(lines.start_line < site.location().line, "{lines:?}");
}

/// A record with no map, as a run leaves it when the map could not be saved.
pub(crate) fn not_saved(repo: &str) -> RepoAiMap {
    RepoAiMap {
        repo: repo.to_string(),
        incomplete: vec![format!(
            "{repo}: the AI call map could not be saved with this inspection."
        )],
        ..RepoAiMap::default()
    }
}

#[test]
fn a_record_with_no_map_reads_as_not_built() {
    let m = not_saved(AI_REPO);
    let why = m.inventory().expect_err("there is no map to read");
    assert!(why.contains("was not built"), "{why}");
    assert_eq!(m.gaps(), m.incomplete);
}

/// The map says how many files the inspection's walk left out (#1132): it cannot see them.
#[test]
fn the_saved_map_states_what_the_walk_left_out() {
    let m = repo_map(
        &ai_stack(AI_REPO),
        &sample_files(),
        MapRead {
            walk_skipped: 3,
            ..read(AI_REPO)
        },
    )
    .expect("armed");
    let map = m.inventory().expect("the map reads back");
    let coverage = map.coverage().stated().expect("the statement is saved");
    assert_eq!(coverage.walk_skipped_files, 3);
}

#[test]
fn a_file_that_may_hold_a_call_and_was_not_read_is_named() {
    let deep = format!(
        "import OpenAI from 'openai';\nconst x = {}1{};\n",
        "[".repeat(5000),
        "]".repeat(5000)
    );
    let mut files = sample_files();
    files.push(("src/deep.ts".to_string(), deep));
    let m = repo_map(&ai_stack(AI_REPO), &files, read(AI_REPO)).expect("armed");
    assert_eq!(m.unread.len(), 1, "{:?}", m.unread);
    assert_eq!(m.unread[0].file, "src/deep.ts");
    let gaps = m.gaps();
    assert_eq!(gaps.len(), 1, "{gaps:?}");
    assert!(
        gaps[0].starts_with(&format!(
            "{AI_REPO}: src/deep.ts may hold a model call and was not read ("
        )),
        "{gaps:?}"
    );
}

#[test]
fn an_inspection_stopped_at_a_file_limit_says_so() {
    let m = repo_map(
        &ai_stack(AI_REPO),
        &sample_files(),
        MapRead {
            stopped_at_limit: true,
            ..read(AI_REPO)
        },
    )
    .expect("armed");
    assert_eq!(
        m.incomplete,
        vec![format!(
            "{AI_REPO}: the inspection stopped at a file limit, so files past it were not read \
             for model calls."
        )]
    );
}

#[test]
fn a_map_a_newer_build_wrote_is_unreadable_not_a_broken_record() {
    let mut m = repo_map(&ai_stack(AI_REPO), &sample_files(), read(AI_REPO)).expect("armed");
    if let Some(serde_json::Value::Object(o)) = m.map.as_mut() {
        o.insert("schema_version".to_string(), serde_json::json!(999));
    }
    // The run record still reads back whole.
    let text = serde_json::to_string(&m).expect("writes");
    let back: RepoAiMap = serde_json::from_str(&text).expect("reads back");
    let err = back.inventory().expect_err("a newer map is refused");
    assert!(
        err.starts_with(&format!(
            "{AI_REPO}: the AI call map saved with this inspection cannot be read by this \
             version of the app"
        )),
        "{err}"
    );
}

#[test]
fn the_readme_paragraph_names_the_files_and_counts_the_calls() {
    let mut section = AiSection::default();
    let text = readme_paragraph(&section);
    assert!(text.starts_with("json/ai-inventory.json and csv/ai-inventory.csv\n"));
    assert!(text.contains("No call to a model was found."), "{text}");
    assert!(text.contains("never its text"), "{text}");
    // #464, #465: the README says where else the same rows are.
    assert!(
        text.contains(
            "the AI inventory sheet of the workbook and the AI inventory section of the PDF."
        ),
        "{text}"
    );
    section.call_sites = vec![Default::default()];
    assert!(readme_paragraph(&section).contains("1 call site."));
    section.call_sites = vec![Default::default(), Default::default()];
    assert!(readme_paragraph(&section).contains("2 call sites."));
}

#[test]
fn the_readme_paragraph_lists_what_the_inspection_could_not_read() {
    let section = AiSection {
        incomplete: vec![
            "acme/helpdesk: src/deep.ts may hold a model call and was not read (x).".to_string(),
        ],
        ..AiSection::default()
    };
    let text = readme_paragraph(&section);
    assert!(text.contains("these rows may not be every call"), "{text}");
    assert!(
        text.contains("  - acme/helpdesk: src/deep.ts may hold a model call and was not read (x)."),
        "{text}"
    );
}

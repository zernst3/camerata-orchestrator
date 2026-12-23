//! What an exported package says about a tool that did not run (#1726), checked against the rules
//! of the same run.

use std::collections::BTreeSet;
use std::path::Path;

use camerata_server::onboard::SelectedRule;
use camerata_server::scan_tools::group_by_tool;

/// The JSON file `name` of the export.
fn json_file(export: &Path, name: &str) -> serde_json::Value {
    let mut archive = zip::ZipArchive::new(std::fs::File::open(export).unwrap()).unwrap();
    let file = archive
        .by_name(name)
        .unwrap_or_else(|e| panic!("the export has {name}: {e}"));
    serde_json::from_reader(file).unwrap()
}

/// Every pass the export lists as failed or not run, in its order: `summary.failed_passes` of
/// `json/inspection.json`, where a line listed twice shows twice.
pub fn listed_gaps(export: &Path) -> Vec<String> {
    json_file(export, "json/inspection.json")["summary"]["failed_passes"]
        .as_array()
        .expect("summary.failed_passes is a list")
        .iter()
        .map(|line| line.as_str().expect("a line of text").to_string())
        .collect()
}

/// The selected rules that only `tool` checks by machine: from the rules this package lists, those
/// a run hands to `tool`, without the ones it lists as checked by our own code as well (that check
/// ran). Nothing here reads the line about the tool, so a rule missing there shows.
async fn rules_of(export: &Path, tool: &str) -> BTreeSet<String> {
    let (corpus, errors) =
        camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
    assert!(errors.is_empty(), "every rule file loads: {errors:?}");
    let selected: Vec<SelectedRule> = json_file(export, "json/coverage.json")
        .as_array()
        .expect("json/coverage.json is a list")
        .iter()
        .filter(|row| {
            let how = row["how_checked"]
                .as_str()
                .expect("how the rule was checked");
            !how.split(", ").any(|h| h == "Deterministic")
        })
        .map(|row| SelectedRule {
            id: row["rule_id"].as_str().expect("a rule id").to_string(),
            directive: String::new(),
            repos: Vec::new(),
        })
        .collect();
    let (by_tool, _) = group_by_tool(&selected, &|id| corpus.get_by_id(id), None);
    by_tool
        .into_iter()
        .filter(|(t, _)| t.name() == tool)
        .flat_map(|(_, rules)| rules)
        .map(|rule| rule.id.clone())
        .collect()
}

/// The export has exactly one line about `name` ("Semgrep"): that its check did not run on `repo`,
/// `why`, and every selected rule that only this tool checks by machine.
pub async fn assert_one_line_names_every_rule(export: &Path, name: &str, repo: &str, why: &str) {
    let lines = listed_gaps(export);
    let tool = name.to_lowercase();
    let about: Vec<&String> = lines
        .iter()
        .filter(|l| l.to_lowercase().contains(&tool))
        .collect();
    let [line] = about[..] else {
        panic!("one line about {name}: {lines:#?}");
    };
    let start = format!("The {name} check did not run on {repo}: {why}. It covers ");
    let rest = line
        .strip_prefix(&start)
        .unwrap_or_else(|| panic!("the line begins \"{start}\": {line}"));
    // "2 rules: A and B.", and maybe a sentence on what a model read.
    let (count, named) = rest
        .split_once('.')
        .and_then(|(covers, _)| covers.split_once(": "))
        .unwrap_or_else(|| panic!("the line names the rules: {line}"));
    let named: Vec<String> = named
        .split(", ")
        .flat_map(|part| part.split(" and "))
        .map(str::to_string)
        .collect();
    let expected = rules_of(export, &tool).await;
    assert!(!expected.is_empty(), "the run selected rules of {name}");
    assert_eq!(
        named,
        expected.iter().cloned().collect::<Vec<_>>(),
        "every selected rule of {name}, once: {line}"
    );
    let rules = if expected.len() == 1 { "rule" } else { "rules" };
    assert_eq!(count, format!("{} {rules}", expected.len()), "{line}");
}

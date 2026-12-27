//! Every rule's settings in one table: `rule_settings.tsv` beside this file, one line per rule.
//!
//! A severity limit, a kind, the security mark, a default or a marked fault decides what a client reads, and none of
//! them may change unnoticed among text edits. The test fails on any difference and prints it; a
//! change that is meant is written with
//! `UPDATE_RULE_SETTINGS=1 cargo test -p camerata-rules --test rule_settings`
//! and then shows in the diff of the table.

use camerata_rules::{corpus_path, load_corpus, Rule, RuleKind, RuleSet};
use std::path::PathBuf;

const HEADER: &str =
    "rule\tkind\tsecurity\toffered\tmin\tmax\tdeviation ceiling\toptions (* default, ! marked fault)";

fn table_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/rule_settings.tsv")
}

async fn corpus() -> RuleSet {
    load_corpus(&corpus_path()).await.expect("corpus loads")
}

fn line(r: &Rule) -> String {
    let kind = match r.kind {
        Some(RuleKind::Defect) => "defect",
        Some(RuleKind::Decision) => "decision",
        Some(RuleKind::DefaultWithExceptions) => "default_with_exceptions",
        Some(RuleKind::DecisionWithFloor) => "decision_with_floor",
        None => "none",
    };
    let offered = if r.is_opt_in_only() {
        "opt-in"
    } else if r.is_auto_recommended() {
        "yes"
    } else {
        "no"
    };
    let options: Vec<String> = r
        .options
        .iter()
        .map(|o| {
            let default = r.default_option.as_deref() == Some(o.id.as_str());
            format!(
                "{}{}{}",
                if default { "*" } else { "" },
                if o.violates { "!" } else { "" },
                o.id
            )
        })
        .collect();
    let or_dash = |v: &Option<String>| v.clone().unwrap_or_else(|| "-".to_owned());
    [
        r.id.0.clone(),
        if r.note_only {
            format!("{kind} (note only)")
        } else {
            kind.to_owned()
        },
        if r.security { "yes" } else { "-" }.to_owned(),
        offered.to_owned(),
        or_dash(&r.min_severity),
        or_dash(&r.max_severity),
        or_dash(&r.deviation_ceiling),
        options.join(" "),
    ]
    .join("\t")
}

#[tokio::test]
async fn every_rule_has_the_settings_the_table_states() {
    let set = corpus().await;
    let mut lines: Vec<String> = set.iter().map(line).collect();
    lines.sort();
    let actual = format!("{HEADER}\n{}\n", lines.join("\n"));
    if std::env::var_os("UPDATE_RULE_SETTINGS").is_some() {
        std::fs::write(table_path(), &actual).expect("write the table");
        return;
    }
    let table = std::fs::read_to_string(table_path()).expect("read the table");
    let gone = table.lines().filter(|l| !actual.lines().any(|a| a == *l));
    let new = actual.lines().filter(|l| !table.lines().any(|t| t == *l));
    let diff: Vec<String> = gone
        .map(|l| format!("- {l}"))
        .chain(new.map(|l| format!("+ {l}")))
        .collect();
    assert!(
        table == actual,
        "the rules and tests/rule_settings.tsv disagree:\n{}",
        diff.join("\n")
    );
}

/// What each kind promises about its options, over every rule.
#[tokio::test]
async fn the_options_of_every_rule_fit_its_kind() {
    let set = corpus().await;
    let mut problems = Vec::new();
    for r in set.iter() {
        let marked = r.options.iter().filter(|o| o.violates).count();
        let right = r.options.len() - marked;
        let fits = match r.kind {
            // Nothing to choose: one right way at least.
            Some(RuleKind::Defect) => right >= 1,
            Some(RuleKind::Decision) => marked == 0 && right >= 2,
            Some(RuleKind::DefaultWithExceptions) => marked >= 1 && r.has_default(),
            Some(RuleKind::DecisionWithFloor) => marked >= 1 && right >= 2,
            None => false,
        };
        if !fits {
            problems.push(format!(
                "{}: {:?} with {right} right and {marked} marked options, default {:?}",
                r.id.0, r.kind, r.default_option
            ));
        }
        if let Some(d) = r.resolved_option(None) {
            if d.violates {
                problems.push(format!("{}: its default is its marked fault", r.id.0));
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

//! The AI rules calibration run (#754): run every AI rule over a sample app, hold each rule to
//! its planted cases and build the snapshot the run pins.
//!
//! Everything here is deterministic. The run reads the rules the way the inspection does, in two
//! views that must agree: the scan's (every file of the repository, `onboard::architectural`)
//! and the gates' (the pruned interest walk and its named files, `NativeArchCheckRunner` and
//! `camerata-check`). Map checks run over the AI surface map built from the scan's view.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::Path;

use camerata_checks::ai_app::registry;
use camerata_checks::arch_check_runner::{add_named_files, collect_interest_files};
use camerata_checks::arch_checker::{
    all_checker_rule_ids, all_checkers, checker_applies, ArchChecker, ArchViolation, RepoView,
};
use camerata_checks::extract::highlight_budget::HighlightBudget;
use camerata_checks::model_calls::{model_call_inventory, AiAppDomain};
use serde_json::{json, Value};

use super::{AiRule, Case, Expect};

/// Rule cases of a map check whose fact no extractor fills yet: (case id, the story that fills
/// it). A map check is built on the map's shape before the extractor of its fact lands (the lane
/// plan on #369), so such a case cannot hold its key yet. It must still be honest: a coverage
/// note of its rule in its file and no finding there. A case that holds its key while it is
/// listed fails, so the list only shrinks. `ai_app/map_planted_tests.rs` holds the same rule on
/// the crate's own tests.
pub const AWAITING_EXTRACTOR: &[(&str, u32)] = &[
    // Endpoints and their caller check: the entrypoints part of #786.
    ("caller-check-edge-function", 786),
    ("caller-check-verified-user-twin", 786),
];

/// One row a rule reported, as the run compares it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Row {
    pub rule_id: String,
    pub file: String,
    pub line: usize,
    /// `defect`, `review`, `not_assessed` (a checker could not decide) or `not_determined` (a
    /// map check's coverage note).
    pub grade: String,
    pub severity: String,
    /// The other corpus rules the row's text names (a double report pointed elsewhere).
    pub points_to: Vec<String>,
}

impl Row {
    fn is_finding(&self) -> bool {
        matches!(self.grade.as_str(), "defect" | "review")
    }

    fn is_undecided(&self) -> bool {
        matches!(self.grade.as_str(), "not_assessed" | "not_determined")
    }

    fn at(&self) -> String {
        format!("{}:{} ({})", self.file, self.line, self.grade)
    }
}

fn row_of(v: &ArchViolation, corpus_ids: &BTreeSet<String>) -> Row {
    Row {
        rule_id: v.rule_id.clone(),
        file: v.file.clone(),
        line: v.line,
        grade: v.grade.as_str().to_string(),
        severity: v.severity.to_string(),
        points_to: corpus_ids
            .iter()
            .filter(|id| **id != v.rule_id && v.message.contains(id.as_str()))
            .cloned()
            .collect(),
    }
}

/// The checkers armed for `ai_ids`: those answering at least one of them.
fn armed_checkers(ai_ids: &HashSet<&str>) -> Vec<Box<dyn ArchChecker>> {
    all_checkers()
        .into_iter()
        .filter(|c| c.rule_ids().iter().any(|id| ai_ids.contains(id)))
        .collect()
}

fn checker_rows(
    checkers: &[&dyn ArchChecker],
    files: &[(String, String)],
    ai_ids: &HashSet<&str>,
    corpus_ids: &BTreeSet<String>,
) -> Vec<Row> {
    let view = RepoView {
        spec: "acme/calibration-sample",
        files,
        highlight_budget: HighlightBudget::unhurried(),
    };
    let mut rows: Vec<Row> = checkers
        .iter()
        .filter(|c| checker_applies(**c, files))
        .flat_map(|c| c.check(&view))
        .filter(|v| ai_ids.contains(v.rule_id.as_str()))
        .map(|v| row_of(&v, corpus_ids))
        .collect();
    rows.sort();
    rows
}

/// The rows of every armed checker over the app at `root`, as the scan reads it (every file).
pub fn scan_view_rows(
    root: &Path,
    ai_ids: &HashSet<&str>,
    corpus_ids: &BTreeSet<String>,
) -> Vec<Row> {
    let files = super::app_files(root);
    let armed = armed_checkers(ai_ids);
    let checkers: Vec<&dyn ArchChecker> = armed.iter().map(|c| c.as_ref()).collect();
    checker_rows(&checkers, &files, ai_ids, corpus_ids)
}

/// The same rows as the gates read the app: the pruned walk of the armed checkers' globs, then
/// the files they name. The key (`planted/`) is not part of the app.
pub fn gate_view_rows(
    root: &Path,
    ai_ids: &HashSet<&str>,
    corpus_ids: &BTreeSet<String>,
) -> Vec<Row> {
    let armed = armed_checkers(ai_ids);
    let checkers: Vec<&dyn ArchChecker> = armed.iter().map(|c| c.as_ref()).collect();
    let mut globs: Vec<&str> = checkers
        .iter()
        .flat_map(|c| c.interest_globs().iter().copied())
        .collect();
    globs.sort_unstable();
    globs.dedup();
    let mut files = collect_interest_files(root, &globs);
    add_named_files(root, &checkers, &mut files);
    files.retain(|(path, _)| !path.starts_with("planted/"));
    files.sort();
    checker_rows(&checkers, &files, ai_ids, corpus_ids)
}

/// Whether stack detection arms the `ai-app` domain on `files`: any AI signal in any file, the
/// decision the inspection makes (`onboard::detect_stack` sets the `AI app` label the same way).
fn ai_app_domain(files: &[(String, String)]) -> AiAppDomain {
    let armed = files.iter().any(|(path, content)| {
        let base = path.rsplit('/').next().unwrap_or(path);
        let lc = content.to_lowercase();
        !camerata_ai_detect::ai_signals(path, base, content, &lc).is_empty()
    });
    if armed {
        AiAppDomain::Armed
    } else {
        AiAppDomain::NotArmed
    }
}

/// The rows of every registered map check over the AI surface map of the app at `root`: their
/// findings, and their coverage notes as `not_determined` rows at the entry they are about.
///
/// The map is built through the public path the inspection uses (`model_call_inventory`, the
/// registry behind the `ai-app` domain gate), armed by stack detection as the scan arms it. On an
/// app the domain is not armed on there is no map, so no map check runs. A file the map could
/// not read (or a map the registry refused, which names every candidate file unread) fails the
/// run: an unread file would read as clean.
pub fn map_rows(root: &Path, corpus_ids: &BTreeSet<String>) -> Result<Vec<Row>, String> {
    let files = super::app_files(root);
    let view = RepoView {
        spec: "acme/calibration-sample",
        files: &files,
        highlight_budget: HighlightBudget::unhurried(),
    };
    let Some(inventory) = model_call_inventory(&view, ai_app_domain(&files)) else {
        return Ok(Vec::new());
    };
    if !inventory.unread.is_empty() {
        return Err(format!(
            "the AI surface map of {} left files unread: {:?}",
            root.display(),
            inventory.unread
        ));
    }
    let map = inventory.map;
    let report = registry::run_checks(&map, &view, &registry::registered_checks());
    let mut rows: Vec<Row> = report
        .violations
        .iter()
        .map(|v| row_of(v, corpus_ids))
        .collect();
    for note in &report.coverage_notes {
        let location = note.entry.as_ref().and_then(|id| {
            map.call_site(id).map(|s| s.location().clone()).or_else(|| {
                map.vector_stores()
                    .iter()
                    .find(|s| s.id() == id)
                    .map(|s| s.location().clone())
            })
        });
        rows.push(Row {
            rule_id: note.rule_id.clone(),
            file: location
                .as_ref()
                .map(|l| l.file.as_str().to_string())
                .unwrap_or_default(),
            line: location.map(|l| l.line as usize).unwrap_or(0),
            grade: "not_determined".to_string(),
            severity: String::new(),
            points_to: Vec::new(),
        });
    }
    rows.sort();
    Ok(rows)
}

/// A failure when the scan's view and the gates' view of the app `label` report different rows.
pub fn views_disagree(label: &str, scan: &[Row], gate: &[Row]) -> Option<String> {
    (scan != gate).then(|| {
        format!(
            "{label}: the scan's view and the gates' view disagree.\n  scan: {scan:?}\n  gate: \
             {gate:?}"
        )
    })
}

/// How bad a severity is, for the bounds check. An unknown word ranks above everything, so it
/// fails a ceiling instead of passing quietly.
fn rank(severity: &str) -> u8 {
    match severity {
        "info" => 0,
        "low" => 1,
        "medium" => 2,
        "high" => 3,
        "critical" => 4,
        _ => u8::MAX,
    }
}

/// What one rule did in the run.
#[derive(Debug, Default)]
pub struct RuleResult {
    /// Each planted finding and the row that answered it.
    pub fires: Vec<(String, Row)>,
    /// Each planted undetermined case and its row.
    pub not_assessed: Vec<(String, Row)>,
    /// The twins that stayed quiet.
    pub quiet_twins: Vec<String>,
    /// The cases that wait for an extractor ([`AWAITING_EXTRACTOR`]), each with its story.
    pub awaiting: Vec<(String, u32)>,
    /// A map check's coverage notes where nothing is planted (`file:line`): the calls whose fact
    /// the map does not settle. Pinned, so one that appears or goes away is a drift.
    pub other_notes: Vec<String>,
    /// Every way the rule broke its calibration, each naming the rule.
    pub failures: Vec<String>,
}

/// Hold `rule` to its planted cases: every planted finding fires as exactly one defect row at
/// its line, every undetermined case is exactly one not-assessed row and never a defect, every
/// twin is quiet, no row lands where nothing is planted, every finding's severity is inside the
/// rule's corpus bounds, the rule is answered by a deterministic check and it reports nothing on
/// the no-AI sample.
///
/// A map check also reports a coverage note on every call whose fact the map does not settle.
/// Those are pinned rather than failed ([`RuleResult::other_notes`]).
pub fn evaluate(rule: &AiRule, cases: &[Case], rows: &[Row], no_ai_rows: &[Row]) -> RuleResult {
    evaluate_awaiting(rule, cases, rows, no_ai_rows, AWAITING_EXTRACTOR)
}

/// [`evaluate`] with the cases that wait for an extractor given.
pub fn evaluate_awaiting(
    rule: &AiRule,
    cases: &[Case],
    rows: &[Row],
    no_ai_rows: &[Row],
    awaiting: &[(&str, u32)],
) -> RuleResult {
    let id = rule.id.as_str();
    let mut out = RuleResult::default();
    let rows: Vec<&Row> = rows.iter().filter(|r| r.rule_id == id).collect();
    let cases: Vec<&Case> = cases
        .iter()
        .filter(|c| c.rule_id.as_deref() == Some(id))
        .collect();
    let fail = |out: &mut RuleResult, text: String| out.failures.push(format!("{id}: {text}"));

    match &rule.corpus {
        None => fail(
            &mut out,
            "is not a rule of the corpus's ai-app domain".into(),
        ),
        Some(_) if !rule.checker && !rule.map_check => fail(
            &mut out,
            "no deterministic check answers it (no checker and no registered map check)".into(),
        ),
        Some(_) => {}
    }
    if !cases.iter().any(|c| c.expect == Expect::Finding) {
        fail(&mut out, "has no planted finding in acme-ai-sample".into());
    }
    if !cases.iter().any(|c| c.expect == Expect::NoFinding) {
        fail(&mut out, "has no quiet twin in acme-ai-sample".into());
    }

    for case in &cases {
        let in_file: Vec<&&Row> = rows.iter().filter(|r| r.file == case.file).collect();
        let at_line = || in_file.iter().filter(|r| r.line == case.line);
        if let Some((_, issue)) = awaiting.iter().find(|(id, _)| *id == case.id) {
            let holds = match case.expect {
                Expect::Finding => at_line().any(|r| r.grade == "defect"),
                Expect::NotDetermined => at_line().any(|r| r.is_undecided()),
                _ => in_file.is_empty(),
            };
            if holds {
                fail(
                    &mut out,
                    format!(
                        "holds its case {} now; remove it from AWAITING_EXTRACTOR (#{issue})",
                        case.id
                    ),
                );
            } else if !in_file.iter().any(|r| r.grade == "not_determined") {
                fail(
                    &mut out,
                    format!(
                        "is silent on {} while it waits for #{issue}: no coverage note in {}",
                        case.id, case.file
                    ),
                );
            } else {
                out.awaiting.push((case.id.clone(), *issue));
            }
            continue;
        }
        match case.expect {
            Expect::Finding => {
                let found: Vec<&&&Row> = at_line().filter(|r| r.is_finding()).collect();
                match found.as_slice() {
                    [row] if row.grade == "defect" => {
                        out.fires.push((case.id.clone(), (***row).clone()))
                    }
                    [] | [_] => fail(
                        &mut out,
                        format!(
                            "missed its fixture {} at {}:{} (rows in the file: {:?})",
                            case.id,
                            case.file,
                            case.line,
                            in_file.iter().map(|r| r.at()).collect::<Vec<_>>()
                        ),
                    ),
                    many => fail(
                        &mut out,
                        format!(
                            "reported {} rows on its fixture {} at {}:{}, where exactly one is \
                             planted",
                            many.len(),
                            case.id,
                            case.file,
                            case.line
                        ),
                    ),
                }
            }
            Expect::NotDetermined => {
                let found: Vec<&&&Row> = at_line().filter(|r| r.is_undecided()).collect();
                match found.as_slice() {
                    [row] => out.not_assessed.push((case.id.clone(), (***row).clone())),
                    [] => fail(
                        &mut out,
                        format!(
                            "did not report its undetermined case {} as not assessed at {}:{}",
                            case.id, case.file, case.line
                        ),
                    ),
                    many => fail(
                        &mut out,
                        format!(
                            "reported {} rows on its undetermined case {} at {}:{}, where exactly \
                             one is planted",
                            many.len(),
                            case.id,
                            case.file,
                            case.line
                        ),
                    ),
                }
                if let Some(row) = in_file.iter().find(|r| r.is_finding()) {
                    fail(
                        &mut out,
                        format!(
                            "reported a finding on undetermined case {}: {}",
                            case.id,
                            row.at()
                        ),
                    );
                }
            }
            Expect::NoFinding => {
                if in_file.is_empty() {
                    out.quiet_twins.push(case.id.clone());
                } else {
                    fail(
                        &mut out,
                        format!(
                            "fired on its twin {}: {:?}",
                            case.id,
                            in_file.iter().map(|r| r.at()).collect::<Vec<_>>()
                        ),
                    );
                }
            }
            Expect::Entry | Expect::NoEntry => {}
        }
    }

    for row in &rows {
        let planted = cases.iter().any(|c| {
            c.file == row.file
                && c.line == row.line
                && match c.expect {
                    Expect::Finding => row.is_finding(),
                    Expect::NotDetermined => row.is_undecided(),
                    _ => false,
                }
        });
        if !planted && rule.map_check && row.grade == "not_determined" {
            out.other_notes.push(format!("{}:{}", row.file, row.line));
        } else if !planted {
            fail(
                &mut out,
                format!("reported an unplanted row at {}", row.at()),
            );
        }
        if let (true, Some(corpus)) = (row.is_finding(), &rule.corpus) {
            let below = corpus
                .min_severity
                .as_deref()
                .is_some_and(|min| rank(&row.severity) < rank(min));
            let above = corpus
                .max_severity
                .as_deref()
                .is_some_and(|max| rank(&row.severity) > rank(max));
            if below || above {
                fail(
                    &mut out,
                    format!(
                        "reported severity {} at {}, outside its corpus bounds {:?} to {:?}",
                        row.severity,
                        row.at(),
                        corpus.min_severity,
                        corpus.max_severity
                    ),
                );
            }
        }
    }

    for row in no_ai_rows.iter().filter(|r| r.rule_id == id) {
        fail(
            &mut out,
            format!(
                "reported {} on acme-no-ai-sample, which has no AI",
                row.at()
            ),
        );
    }
    out
}

/// Every rule case of the key (a case with a `rule_id`) whose rule is not an AI rule in this
/// build: a misspelled id, or a rule that has not landed. Each fails, naming the case and the
/// rule, so a planted case nobody checks cannot hide a miss.
pub fn cases_outside_the_run(cases: &[Case], rules: &BTreeMap<String, AiRule>) -> Vec<String> {
    cases
        .iter()
        .filter_map(|c| {
            let rule = c.rule_id.as_deref()?;
            (!rules.contains_key(rule)).then(|| {
                format!(
                    "{}: names rule {rule}, which is not an AI rule in this build",
                    c.id
                )
            })
        })
        .collect()
}

/// Judge the whole key: every rule case naming a rule outside the run, then each rule in `rules`
/// against its cases. Returns each rule's snapshot entry and every failure.
pub fn judge(
    rules: &BTreeMap<String, AiRule>,
    cases: &[Case],
    rows: &[Row],
    no_ai_rows: &[Row],
) -> (BTreeMap<String, Value>, Vec<String>) {
    // A rule case naming a rule outside the run would never be judged: it fails instead.
    let mut failures = cases_outside_the_run(cases, rules);
    let mut now = BTreeMap::new();
    for (id, rule) in rules {
        let result = evaluate(rule, cases, rows, no_ai_rows);
        failures.extend(result.failures.iter().cloned());
        now.insert(id.clone(), snapshot_entry(rule, &result));
    }
    (now, failures)
}

/// Whether the scan sends `rule_id` to a model: it does unless a deterministic checker answers
/// it (`all_checker_rule_ids`, the set the scan takes out of the model prompt).
pub fn sent_to_model(rule_id: &str) -> bool {
    !all_checker_rule_ids().contains(rule_id)
}

/// The pinned entry of one rule.
pub fn snapshot_entry(rule: &AiRule, result: &RuleResult) -> Value {
    let corpus = rule.corpus.as_ref();
    let mut entry = json!({
        "answered_by": rule.answered_by(),
        "severity_bounds": {
            "min": corpus.and_then(|c| c.min_severity.clone()),
            "max": corpus.and_then(|c| c.max_severity.clone()),
        },
        "sent_to_model": sent_to_model(&rule.id),
        "fires": result.fires.iter().map(|(case, row)| json!({
            "case": case,
            "file": row.file,
            "line": row.line,
            "severity": row.severity,
            "points_to": row.points_to,
        })).collect::<Vec<_>>(),
        "not_assessed": result.not_assessed.iter().map(|(case, row)| json!({
            "case": case,
            "file": row.file,
            "line": row.line,
            "grade": row.grade,
        })).collect::<Vec<_>>(),
        "quiet_twins": result.quiet_twins,
    });
    // Only a map check can wait for an extractor or leave a coverage note on another call.
    if rule.map_check {
        entry["awaiting_extractor"] = result
            .awaiting
            .iter()
            .map(|(case, issue)| json!({ "case": case, "issue": issue }))
            .collect();
        entry["other_coverage_notes"] = json!(result.other_notes);
    }
    entry
}

/// Compare the run's entries with the pinned ones. Fails closed: an AI rule with no pinned
/// entry fails, naming the rule, and so does a pinned entry for a rule that is no longer an AI
/// rule.
pub fn compare_with_pinned(now: &BTreeMap<String, Value>, pinned: &Value) -> Vec<String> {
    let mut out = Vec::new();
    let empty = serde_json::Map::new();
    let pinned_rules = pinned
        .get("rules")
        .and_then(Value::as_object)
        .unwrap_or(&empty);
    for (id, entry) in now {
        match pinned_rules.get(id) {
            None => out.push(format!(
                "{id}: AI rule with no calibration entry in \
                 crates/checks/tests/fixtures/ai-calibration/expected.json. Plant at least one \
                 finding and one quiet twin for it in acme-ai-sample, then write the run again \
                 with CAMERATA_WRITE_AI_CALIBRATION=1"
            )),
            Some(was) if was != entry => out.push(format!(
                "{id}: the run drifted from its pinned calibration.\n  pinned: {was}\n  now:    \
                 {entry}"
            )),
            Some(_) => {}
        }
    }
    for id in pinned_rules.keys().filter(|id| !now.contains_key(*id)) {
        out.push(format!(
            "{id}: pinned in expected.json but no longer an AI rule; write the run again"
        ));
    }
    out
}

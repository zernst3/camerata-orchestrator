//! #1635: **Rescan changes** says when the code is the same and the rules are not. It compares the
//! rules the inspection ran with, by id and content, with the library as it is now: a rule the
//! inspection did not use is no news, a record it cannot read is said (never "Nothing changed")
//! and nothing on the saved inspection changes.
//!
//! In the light cases the live library is the bundled one and the inspection's own record holds an
//! older text of a rule. The two cases that start from a real inspection (the fake model of the
//! rescan tests) edit a rule file in a copy of the library, as a correction would.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use camerata_api_types::rescan::{ChangedRule, RescanRules, MOST_LISTED};
use camerata_rules::RuleSet;
use camerata_test_env::EnvGuard;
use http_body_util::BodyExt;
use tower::ServiceExt;

use super::rescan::{rescan_changes, RescanOutcome};
use super::rescan_tests::{first_inspection, rig, wait_for_job, RULE as RIG_RULE};
use super::test_support::{fixture, report_at, Fx, REPO};
use crate::export_rules::test_support::{attach_rules, bundled_rules};
use crate::onboard::Finding;
use crate::test_git::{commit_all, write_file};

const USED: &str = "ARCH-CURRENCY-CONSISTENCY-1";
const ALSO_USED: &str = "ARCH-EXACT-DECIMALS-1";
const QUIET: &str = "ARCH-NAMING-ONE-CONCEPT-1";
const NOT_USED: &str = "ARCH-DEAD-CODE-1";
/// A rule nobody selected that the always-on checks reported under.
const ALWAYS_ON: &str = "ARCH-NO-SECRETS-IN-URL-1";

fn finding(rule: &str, line: usize) -> Finding {
    Finding {
        repo: REPO.to_string(),
        path: "src/main.rs".to_string(),
        line,
        rule_id: rule.to_string(),
        severity: "high".to_string(),
        snippet: "let total = 1;".to_string(),
        detail: "made up".to_string(),
        ..Finding::default()
    }
}

/// The bundled library with an older text for each of `older`.
fn library_with_older(older: &[&str]) -> RuleSet {
    let mut set = RuleSet::default();
    for rule in bundled_rules().iter() {
        let mut rule = rule.clone();
        if older.contains(&rule.id.0.as_str()) {
            rule.summary = format!("An older text. {}", rule.summary);
        }
        set.push(rule);
    }
    set
}

/// An inspection at the checkout's own commit that ran with [`USED`], [`ALSO_USED`] and
/// [`QUIET`], with `findings` and (when given) the rules it kept.
fn inspected(findings: Vec<Finding>, ran_with: Option<&RuleSet>) -> Fx {
    let fx = fixture();
    let mut report = report_at(REPO, &fx.head);
    report.provenance.audited_rule_ids = [USED, ALSO_USED, QUIET].map(str::to_string).to_vec();
    report.findings = findings;
    fx.state.set_last_scan(fx.project_id.clone(), report);
    if let Some(rules) = ran_with {
        attach_rules(&fx.state, &fx.project_id, rules);
    }
    fx
}

async fn rescan(fx: &Fx) -> RescanOutcome {
    rescan_changes(&fx.state, &fx.project_id, REPO)
        .await
        .expect("the rescan is allowed")
}

fn rules_of(outcome: RescanOutcome) -> RescanRules {
    match outcome {
        RescanOutcome::RulesDiffer(rules) => rules,
        other => panic!("expected the rules to be named, got {other:?}"),
    }
}

/// The saved inspections of the project, as they would be written.
fn saved(fx: &Fx) -> String {
    serde_json::to_string(&fx.state.inspections.list(&fx.project_id)).unwrap()
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_same_code_and_the_same_rules_is_nothing_changed() {
    let fx = inspected(vec![finding(USED, 1)], Some(bundled_rules()));
    let outcome = rescan(&fx).await;
    assert!(
        matches!(outcome, RescanOutcome::NothingChanged),
        "{outcome:?}"
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_same_code_and_changed_rules_says_so_and_lists_the_rules_with_findings() {
    let mut merged = finding(USED, 3);
    // The row names its own rule twice and another rule once: one finding under each.
    merged.also_matches = vec![USED.to_string(), ALSO_USED.to_string()];
    let mut set_aside = finding(USED, 5);
    set_aside.status = "waived-inline".to_string();
    let fx = inspected(
        vec![finding(USED, 1), merged, finding(USED, 4), set_aside],
        Some(&library_with_older(&[USED, ALSO_USED, QUIET])),
    );
    let before = saved(&fx);

    let rules = rules_of(rescan(&fx).await);

    assert!(rules.compared);
    assert_eq!(rules.changed, 3);
    assert_eq!(
        rules.message,
        "The code hasn't changed since the last inspection, but 3 rules have. Run a full \
         inspection to use them."
    );
    let title = |id: &str| bundled_rules().get_by_id(id).unwrap().title.clone();
    assert_eq!(
        rules.with_findings,
        [
            ChangedRule {
                rule_id: USED.to_string(),
                title: title(USED),
                findings: 3,
            },
            ChangedRule {
                rule_id: ALSO_USED.to_string(),
                title: title(ALSO_USED),
                findings: 1,
            },
        ],
        "the changed rule with no finding is counted, not listed"
    );
    assert!(
        !fx.state.jobs.has_running_for_project(&fx.project_id),
        "nothing starts by itself"
    );
    assert_eq!(saved(&fx), before, "the saved inspection is as it was");
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn one_changed_rule_reads_as_one() {
    let fx = inspected(Vec::new(), Some(&library_with_older(&[QUIET])));
    let rules = rules_of(rescan(&fx).await);
    assert_eq!(rules.changed, 1);
    assert!(rules.with_findings.is_empty(), "{rules:?}");
    assert_eq!(
        rules.message,
        "The code hasn't changed since the last inspection, but 1 rule has. Run a full \
         inspection to use it."
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_changed_rule_the_inspection_did_not_use_is_not_news() {
    let fx = inspected(
        vec![finding(USED, 1)],
        Some(&library_with_older(&[NOT_USED])),
    );
    let outcome = rescan(&fx).await;
    assert!(
        matches!(outcome, RescanOutcome::NothingChanged),
        "{outcome:?}"
    );
}

/// The checks that always run report under rules the project never selected. A finding rests on
/// such a rule all the same.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_changed_rule_that_was_not_selected_and_has_a_finding_is_named() {
    let fx = inspected(
        vec![finding(ALWAYS_ON, 1)],
        Some(&library_with_older(&[ALWAYS_ON])),
    );
    let rules = rules_of(rescan(&fx).await);
    assert_eq!(rules.changed, 1);
    assert_eq!(rules.with_findings[0].rule_id, ALWAYS_ON);
}

/// A new version number or review date on the same text is not a change to the rule.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_new_version_number_on_the_same_text_is_not_a_change() {
    let mut older = RuleSet::default();
    for rule in bundled_rules().iter() {
        let mut rule = rule.clone();
        rule.version = Some(rule.version.unwrap_or(1) + 7);
        rule.last_reviewed = None;
        older.push(rule);
    }
    let fx = inspected(vec![finding(USED, 1)], Some(&older));
    let outcome = rescan(&fx).await;
    assert!(
        matches!(outcome, RescanOutcome::NothingChanged),
        "{outcome:?}"
    );
}

/// A rule the library no longer holds is a rule that changed.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_rule_the_library_no_longer_holds_has_changed() {
    const GONE: &str = "MADE-UP-WITHDRAWN-1";
    let mut older = library_with_older(&[]);
    let mut gone = bundled_rules().get_by_id(USED).unwrap().clone();
    gone.id = camerata_core::RuleId(GONE.to_string());
    gone.title = "A made up rule since withdrawn".to_string();
    older.push(gone);
    let fx = inspected(vec![finding(GONE, 1)], Some(&older));
    let rules = rules_of(rescan(&fx).await);
    assert_eq!(rules.changed, 1);
    assert_eq!(rules.with_findings[0].rule_id, GONE);
    assert_eq!(
        rules.with_findings[0].title,
        "A made up rule since withdrawn"
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_rule_record_that_was_never_kept_is_said_and_is_not_nothing_changed() {
    let fx = inspected(vec![finding(USED, 1)], None);
    let rules = rules_of(rescan(&fx).await);
    assert!(!rules.compared);
    assert_eq!(rules.changed, 0);
    assert!(rules.with_findings.is_empty());
    assert_eq!(
        rules.message,
        "The code hasn't changed since the last inspection, but the rules it ran with can't be \
         compared with today's: it has no saved run. Run a full inspection to use today's rules."
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_damaged_rule_record_is_said_and_is_not_nothing_changed() {
    let fx = inspected(vec![finding(USED, 1)], Some(bundled_rules()));
    let digest = fx
        .state
        .inspections
        .latest(&fx.project_id)
        .and_then(|e| e.rule_digest)
        .expect("the rules are kept");
    fx.state
        .inspections
        .keep_rule_snapshot(&digest, b"not a rule record")
        .unwrap();

    let rules = rules_of(rescan(&fx).await);
    assert!(!rules.compared);
    assert!(
        rules.message.contains("can't be compared with today's: ")
            && rules.message.contains("the saved copy can't be read"),
        "{}",
        rules.message
    );
}

/// What a client reads says "inspection", and has no dashes and no serial commas.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_words_are_plain() {
    let changed = inspected(Vec::new(), Some(&library_with_older(&[USED, QUIET])));
    let unread = inspected(Vec::new(), None);
    for fx in [changed, unread] {
        let message = rules_of(rescan(&fx).await).message;
        assert!(message.contains("inspection"), "{message}");
        assert!(!message.to_lowercase().contains("scan"), "{message}");
        for banned in ["\u{2013}", "\u{2014}", " - ", ", and ", ", or "] {
            assert!(!message.contains(banned), "{banned:?} in {message}");
        }
    }
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_route_answers_with_the_rules_and_no_job() {
    let fx = inspected(vec![finding(USED, 1)], Some(&library_with_older(&[USED])));
    let answer = crate::router(fx.state.clone())
        .oneshot(
            Request::post(format!(
                "/api/projects/{}/repos/acme%2Fapp/rescan-changes",
                fx.project_id
            ))
            .body(Body::empty())
            .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(answer.status(), StatusCode::OK);
    let bytes = answer.into_body().collect().await.unwrap().to_bytes();
    let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(body["ok"], true, "{body}");
    assert_eq!(body["nothing_changed"], false, "{body}");
    assert_eq!(body["job_id"], serde_json::Value::Null, "{body}");
    assert_eq!(body["rules"]["compared"], true, "{body}");
    assert_eq!(body["rules"]["changed"], 1, "{body}");
    assert_eq!(body["rules"]["with_findings"][0]["rule_id"], USED, "{body}");
    assert_eq!(body["rules"]["with_findings"][0]["findings"], 1, "{body}");
}

/// A copy of the bundled library in `dir` that a test can edit, and the folder to load it from.
fn library_copy(dir: &std::path::Path) -> std::path::PathBuf {
    fn copy(from: &std::path::Path, to: &std::path::Path) {
        std::fs::create_dir_all(to).unwrap();
        for entry in std::fs::read_dir(from).unwrap() {
            let entry = entry.unwrap();
            let target = to.join(entry.file_name());
            if entry.file_type().unwrap().is_dir() {
                copy(&entry.path(), &target);
            } else {
                std::fs::copy(entry.path(), target).unwrap();
            }
        }
    }
    let to = dir.join("principles");
    copy(&camerata_rules::corpus_path(), &to);
    to
}

const RIG_RULE_FILE: &str = "api-layer/arch-currency-consistency-1.toml";
const ALWAYS_ON_FILE: &str = "universal/arch-no-secrets-in-url-1.toml";

/// Correct the title of [`RIG_RULE`] in the library copy, as a corrected rule file would.
fn correct_the_rule(library: &std::path::Path) {
    correct(library, RIG_RULE_FILE);
}

fn correct(library: &std::path::Path, file: &str) {
    let file = library.join(file);
    let text = std::fs::read_to_string(&file).unwrap();
    let corrected = text.replacen("\ntitle = \"", "\ntitle = \"Corrected: ", 1);
    assert_ne!(text, corrected, "the rule file was edited");
    std::fs::write(&file, corrected).unwrap();
}

/// The brief's smoke test: inspect a project, change the text of a rule it uses and press
/// **Rescan changes**. No model is called and the saved inspection is as it was.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_rule_corrected_after_a_real_inspection_is_named() {
    let folder = tempfile::TempDir::new().unwrap();
    let library = library_copy(folder.path());
    let _library = EnvGuard::set("CAMERATA_CORPUS_PATH", &library);
    let rig = rig();
    first_inspection(&rig).await;
    let outcome = rescan(&rig.fx).await;
    assert!(
        matches!(outcome, RescanOutcome::NothingChanged),
        "before the correction: {outcome:?}"
    );
    let before = saved(&rig.fx);
    correct_the_rule(&library);
    rig.forget_prompts();

    let rules = rules_of(rescan(&rig.fx).await);

    assert_eq!(rules.changed, 1, "{rules:?}");
    assert_eq!(rules.with_findings.len(), 1, "{rules:?}");
    assert_eq!(rules.with_findings[0].rule_id, RIG_RULE);
    assert!(rules.with_findings[0].findings >= 1, "{rules:?}");
    assert!(
        !rules.with_findings[0].title.starts_with("Corrected: "),
        "the title is the one the inspection read"
    );
    assert_eq!(rig.prompts(), "", "no model was called");
    assert_eq!(saved(&rig.fx), before, "the saved inspection is as it was");
}

/// Changed code and changed rules: the rescan starts as before (and reads every file again, since
/// nothing found under the old rules is carried forward) and its answer says so about the rules.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn changed_code_and_changed_rules_starts_as_before_and_says_the_rules_changed() {
    let folder = tempfile::TempDir::new().unwrap();
    let library = library_copy(folder.path());
    let _library = EnvGuard::set("CAMERATA_CORPUS_PATH", &library);
    let rig = rig();
    first_inspection(&rig).await;
    correct_the_rule(&library);
    write_file(&rig.fx.checkout, "src/changed.ts", "export const n = 2;\n");
    commit_all(&rig.fx.checkout, "edit");
    rig.forget_prompts();

    let RescanOutcome::Started { job_id, rules, .. } = rescan(&rig.fx).await else {
        panic!("the rescan starts as before");
    };

    let rules = rules.expect("the answer says the rules changed too");
    assert!(rules.compared);
    assert_eq!(rules.changed, 1);
    assert_eq!(rules.with_findings[0].rule_id, RIG_RULE);
    assert_eq!(
        rules.message,
        "1 rule has also changed since the last inspection. Every file is inspected again."
    );
    assert_eq!(wait_for_job(&rig.fx, &job_id).await, "done");
    assert!(
        rig.prompts().contains(super::rescan_tests::STABLE_MARKER),
        "the file that did not change was read again too"
    );
}

/// Changed code with the same rules says nothing about them.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn changed_code_and_the_same_rules_says_nothing_about_the_rules() {
    let rig = rig();
    first_inspection(&rig).await;
    write_file(&rig.fx.checkout, "src/changed.ts", "export const n = 2;\n");
    commit_all(&rig.fx.checkout, "edit");
    let RescanOutcome::Started { job_id, rules, .. } = rescan(&rig.fx).await else {
        panic!("the rescan starts");
    };
    assert_eq!(rules, None);
    assert_eq!(wait_for_job(&rig.fx, &job_id).await, "done");
}

const KEPT: &str = "1 rule has also changed since the last inspection. Only the files of this \
                    rescan are read again: the AI reviewer's findings in the other files stay as \
                    they are. Run a full inspection to have every file read again.";
const ALL_READ: &str =
    "1 rule has also changed since the last inspection. Every file is inspected again.";

/// An inspection that was asked for [`RIG_RULE`] and also holds a finding of a check that always
/// runs ([`ALWAYS_ON`]). Then `prepare` changes something, one file is edited and the rescan
/// starts. Returns what it says about the rules and whether the file that did not change was read
/// again.
async fn rescan_after(
    prepare: impl FnOnce(&super::rescan_tests::Rig, &std::path::Path),
) -> (Option<RescanRules>, bool) {
    let folder = tempfile::TempDir::new().unwrap();
    let library = library_copy(folder.path());
    let _library = EnvGuard::set("CAMERATA_CORPUS_PATH", &library);
    let rig = rig();
    write_file(
        &rig.fx.checkout,
        "src/link.ts",
        concat!(
            "export const link = \"https://api.example.test/v1?api",
            "_key=made0up0value0123456789\";\n"
        ),
    );
    commit_all(&rig.fx.checkout, "a link");
    let entry = first_inspection(&rig).await;
    assert!(
        entry.report.findings.iter().any(|f| f.rule_id == ALWAYS_ON),
        "a check that always runs reported: {:?}",
        entry.report.findings
    );
    assert!(!entry
        .report
        .provenance
        .audited_rule_ids
        .contains(&ALWAYS_ON.to_string()));
    prepare(&rig, &library);
    write_file(&rig.fx.checkout, "src/changed.ts", "export const n = 2;\n");
    commit_all(&rig.fx.checkout, "edit");
    rig.forget_prompts();
    let RescanOutcome::Started { job_id, rules, .. } = rescan(&rig.fx).await else {
        panic!("the rescan starts");
    };
    assert_eq!(wait_for_job(&rig.fx, &job_id).await, "done");
    let read_again = rig.prompts().contains(super::rescan_tests::STABLE_MARKER);
    (rules, read_again)
}

/// The review of PR 1699: a rule nobody selected changed, so the engine keeps what it found in
/// the files that did not change, and the sentence says that.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_changed_rule_that_was_not_selected_leaves_unchanged_files_as_they_are_and_says_so() {
    let (rules, read_again) = rescan_after(|_, library| correct(library, ALWAYS_ON_FILE)).await;
    let rules = rules.expect("the changed rule has a finding");
    assert_eq!(rules.with_findings[0].rule_id, ALWAYS_ON);
    assert!(!read_again, "the unchanged file was not sent to the model");
    assert_eq!(rules.message, KEPT);
}

/// Its twin: the same project with a selected rule corrected.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_changed_rule_that_was_selected_reads_every_file_again_and_says_so() {
    let (rules, read_again) = rescan_after(|_, library| correct(library, RIG_RULE_FILE)).await;
    assert!(read_again, "the unchanged file was sent to the model again");
    assert_eq!(rules.expect("the rule changed").message, ALL_READ);
}

/// The engine also reads every file again when the model changed, whichever rule did.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_new_model_reads_every_file_again_whichever_rule_changed() {
    let (rules, read_again) = rescan_after(|rig, library| {
        correct(library, ALWAYS_ON_FILE);
        rig.fx
            .state
            .projects
            .set_step_model(
                &rig.fx.project_id,
                crate::project::StepKind::Audit,
                "claude-haiku-4-5".to_string(),
            )
            .unwrap();
    })
    .await;
    assert!(read_again, "the unchanged file was sent to the model again");
    assert_eq!(rules.expect("the rule changed").message, ALL_READ);
}

/// A record that cannot be read: the sentence still says what happens to the other files.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_damaged_record_with_changed_code_says_what_happens_to_the_other_files() {
    let (rules, read_again) = rescan_after(|rig, _| {
        let inspections = &rig.fx.state.inspections;
        let digest = inspections
            .latest(&rig.fx.project_id)
            .and_then(|e| e.rule_digest)
            .expect("the rules are kept");
        inspections
            .keep_rule_snapshot(&digest, b"not a rule record")
            .unwrap();
    })
    .await;
    let rules = rules.expect("nothing was compared, and that is said");
    assert!(!rules.compared);
    assert!(!read_again);
    assert!(
        rules.message.ends_with(
            "read. Only the files of this rescan are read again: the AI reviewer's \
                        findings in the other files stay as they are. Run a full inspection to \
                        have every file read again."
        ),
        "{}",
        rules.message
    );
}

/// With no way to run the AI review, nothing is claimed about files being read.
#[test]
fn without_an_ai_review_the_sentence_claims_no_reading() {
    let mut report = report_at(REPO, "0123456789012345678901234567890123456789");
    report.provenance.audited_rule_ids = vec![USED.to_string()];
    let rules = super::rescan_rules::compare(
        &report,
        Ok(library_with_older(&[USED])),
        bundled_rules(),
        super::rescan_rules::Code::Changed(super::rescan_rules::UnchangedFiles::NoReview),
    )
    .unwrap();
    assert_eq!(
        rules.message,
        "1 rule has also changed since the last inspection."
    );
}

/// The library changes between two presses: each answer is about the library at its own press.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn each_press_compares_with_the_library_as_it_is_then() {
    let folder = tempfile::TempDir::new().unwrap();
    let library = library_copy(folder.path());
    let _library = EnvGuard::set("CAMERATA_CORPUS_PATH", &library);
    let fx = inspected(vec![finding(USED, 1)], Some(bundled_rules()));
    let file = library.join(RIG_RULE_FILE);
    let as_it_was = std::fs::read_to_string(&file).unwrap();
    let before = saved(&fx);
    assert!(matches!(rescan(&fx).await, RescanOutcome::NothingChanged));
    correct_the_rule(&library);
    assert_eq!(rules_of(rescan(&fx).await).changed, 1);
    std::fs::write(&file, as_it_was).unwrap();
    assert!(matches!(rescan(&fx).await, RescanOutcome::NothingChanged));
    assert_eq!(saved(&fx), before, "the saved inspection is as it was");
}

/// Real size: 13 repositories, 8,500 findings and every rule of the library corrected. The answer
/// lists [`MOST_LISTED`] rules, counts the rest and stays small, and the comparison is done well
/// inside a press.
#[test]
fn a_large_correction_at_real_size_lists_a_few_rules_and_counts_the_rest() {
    let ids: Vec<String> = bundled_rules().iter().map(|r| r.id.0.clone()).collect();
    let older = library_with_older(&ids.iter().map(String::as_str).collect::<Vec<_>>());
    let mut report = report_at(REPO, "0123456789012345678901234567890123456789");
    report.provenance.audited_rule_ids = ids.clone();
    report.findings = (0..8_500)
        .map(|i| Finding {
            repo: format!("acme/app-{}", i % 13),
            ..finding(&ids[i % 200], i + 1)
        })
        .collect();
    let started = std::time::Instant::now();
    let rules = super::rescan_rules::compare(
        &report,
        Ok(older),
        bundled_rules(),
        super::rescan_rules::Code::Same,
    )
    .unwrap();
    let took = started.elapsed();
    assert_eq!(rules.changed, ids.len());
    assert_eq!(rules.with_findings.len(), MOST_LISTED);
    assert_eq!(rules.more_with_findings, 200 - MOST_LISTED);
    let size = serde_json::to_string(&rules).unwrap().len();
    assert!(size < 8_000, "the answer is {size} bytes");
    println!("compared in {took:?}, {size} bytes");
    assert!(took < std::time::Duration::from_secs(2), "{took:?}");
}

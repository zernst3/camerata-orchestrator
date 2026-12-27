//! Can the engine give each rule's finding the highest severity that the rule's own text names?
//!
//! The rules are written as prose, and a severity can be cut later in several places: by the
//! rule's fields, by a cap in code for some ids, by words in the finding, by counting places (a
//! place that differs from two thirds of the app is a departure and ends at medium) and by the
//! fixed severity of a check that isn't an AI. Each rule goes through the real code here, and what
//! the text names and the engine can't reach stands in the tables of
//! `docs/design/next-rules/severity-reach.md`. A new contradiction turns this test red until it is
//! fixed or listed there with a proposal. No model is asked.
//!
//! `UPDATE_SEVERITY_REACH=1 cargo test -p camerata-server --lib severity_reach` writes the tables.

use std::collections::BTreeMap;

use camerata_api_types::audit::{
    CensusPlace, DeviationKind, FindingKind, OptionCensus, RuleConvention, StandardSource,
    StandardState,
};
use camerata_rules::{Rule, RuleSet};

use crate::ai_audit::agent_finder::reply::FINDER_PROBLEM_CAPTURE;
use crate::onboard::Finding;
use crate::rated_text::{highest_in, names, SEVERITIES};

/// The checks that aren't an AI and give a rule's rows one severity that lies under what its text
/// names: the rule, the most serious severity the check gives and the file. The numbers are read
/// from the file again below.
const CHECKS: &[(&str, &str, &str)] = &[
    (
        "ARCH-RESOURCE-LIFECYCLE-1",
        "medium",
        "checks/src/resource_lifecycle_checker.rs",
    ),
    (
        "FIREBASE-FUNCTIONS-AUTH-1",
        "medium",
        "checks/src/firebase/functions_checker.rs",
    ),
    (
        "SEC-NO-AI-REVIEWER-INSTRUCTIONS-1",
        "medium",
        "checks/src/ai_reviewer_injection_checker.rs",
    ),
    (
        "SUPABASE-FUNC-DEFINER-CROSS-TENANT-READ-1",
        "high",
        "checks/src/supabase/cross_tenant_definer_read_checker.rs",
    ),
    (
        "SUPABASE-FUNC-PRIVILEGED-NO-AUTHZ-1",
        "high",
        "checks/src/supabase/privileged_no_authz_checker.rs",
    ),
];

fn rank(severity: &str) -> usize {
    SEVERITIES
        .iter()
        .position(|s| *s == severity)
        .unwrap_or(SEVERITIES.len())
}

/// The sentences of `text` that name a severity, each with the most serious one. A short one, such
/// as "That is medium.", stands behind the sentence it speaks of.
fn rated_sentences(text: &str) -> Vec<(usize, String)> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = Vec::new();
    let mut start = 0;
    let mut before = String::new();
    let bytes = text.as_bytes();
    for end in 0..bytes.len() {
        let ends =
            end + 1 == bytes.len() || (matches!(bytes[end], b'.' | b':') && bytes[end + 1] == b' ');
        if !ends {
            continue;
        }
        let sentence = text[start..=end].trim().to_string();
        start = end + 1;
        if let Some(best) = highest_in(&sentence) {
            let words = if sentence.len() < 60 && !before.is_empty() {
                format!("{before} {sentence}")
            } else {
                sentence.clone()
            };
            out.push((best, words));
        }
        before = sentence;
    }
    out
}

/// The highest severity the rule's options name, with the first sentence that names it.
fn named(rule: &Rule) -> Option<(usize, String)> {
    let mut best: Option<(usize, String)> = None;
    for option in &rule.options {
        for (severity, sentence) in rated_sentences(&option.directive) {
            if best.as_ref().is_none_or(|(b, _)| severity < *b) {
                best = Some((severity, sentence));
            }
        }
    }
    best
}

/// A finding of the rule at a place of its own, rated as its text says.
fn row(rule: &Rule, severity: &str, path: &str, detail: &str) -> Finding {
    Finding {
        repo: "o/r".to_string(),
        path: path.to_string(),
        line: 7,
        rule_id: rule.id.0.clone(),
        severity: severity.to_string(),
        detail: detail.to_string(),
        located: true,
        kind: Some(FindingKind::Defect),
        ..Finding::default()
    }
}

/// `f` as a departure from the way that two thirds of the app use. A rule with a lower limit of its
/// own and a way marked as a fault gets `f` at a place of that way, through the engine's own step:
/// the limit is for the mere habit, and a marked way is none. Any other rule gets the bare
/// departure, as for a finding whose way is not known.
fn departing(rule: &Rule, mut f: Finding) -> Finding {
    let marked = rule.options.iter().find(|o| o.violates);
    let usual = rule.options.iter().find(|o| !o.violates);
    if let (Some(_), Some(marked), Some(usual)) = (&rule.deviation_ceiling, marked, usual) {
        let way = |id: &str, count: usize, places: Vec<CensusPlace>| OptionCensus {
            option_id: id.to_string(),
            violates: id == marked.id,
            count: Some(count),
            places,
            ..OptionCensus::default()
        };
        let place = CensusPlace {
            path: f.path.clone(),
            line: f.line,
            checked: true,
            ..CensusPlace::default()
        };
        let mut conventions = [RuleConvention {
            repo: f.repo.clone(),
            rule_id: f.rule_id.clone(),
            judged_option_id: Some(usual.id.clone()),
            options: vec![
                way(&usual.id, 8, Vec::new()),
                way(&marked.id, 1, vec![place]),
            ],
            standard: StandardState {
                option_id: Some(usual.id.clone()),
                source: StandardSource::Observed,
                ..StandardState::default()
            },
            ..RuleConvention::default()
        }];
        f.captures
            .insert(FINDER_PROBLEM_CAPTURE.to_string(), "1".to_string());
        let mut rows = [f];
        crate::conventions::tag(&mut rows, &mut conventions);
        assert_eq!(conventions[0].standard.departing_places, 1);
        let [f] = rows;
        return f;
    }
    f.kind = Some(FindingKind::Deviation(DeviationKind {
        deviating_sites: 1,
        assessed_sites: Some(9),
        convention_option_id: None,
        convention_label: "the usual way".to_string(),
        standard_source: None,
        differs_from_default: None,
        following_sites: None,
    }));
    f
}

/// The severity `f` ends with: the caps in code, then the rule's own fields.
fn ends_at(f: Finding, corpus: &RuleSet) -> usize {
    let f = crate::ai_audit::apply_severity_ceiling_rules(vec![f]).remove(0);
    rank(&crate::severity_bounds::bounded_severity(&f, Some(corpus)))
}

/// One contradiction, as a line of a table.
struct Gap {
    rule: String,
    words: String,
    named: usize,
    ends: usize,
    cap: String,
    file: String,
    proposal: String,
}

/// What the engine does with an AI's finding of one rule.
fn gaps_of(rule: &Rule, corpus: &RuleSet) -> Vec<Gap> {
    let Some((highest, words)) = named(rule) else {
        return Vec::new();
    };
    let severity = SEVERITIES[highest];
    let mut out = Vec::new();
    let mut add = |ends: usize, cap: &str, file: &str, proposal: String| {
        out.push(Gap {
            rule: rule.id.0.clone(),
            words: words.clone(),
            named: highest,
            ends,
            cap: cap.to_string(),
            file: file.to_string(),
            proposal,
        });
    };
    // The rule's fields and the caps for some ids.
    let plain = || row(rule, severity, "src/a.ts", "The place breaks the rule.");
    let own = rank(&crate::severity_bounds::bounded_severity(
        &plain(),
        Some(corpus),
    ));
    let whole = ends_at(plain(), corpus);
    if own > highest {
        add(
            own,
            "`max_severity` of the rule",
            "the rule's file",
            format!("Raise `max_severity` to {severity}."),
        );
    }
    if whole > own {
        add(
            whole,
            "a cap for some rule ids",
            "`crates/server/src/ai_audit/severity_rules.rs`",
            format!("Take the rule out of the cap, so that {severity} can stand."),
        );
    }
    // A place that differs from two thirds of the app. A finding whose words name a security fault or
    // lost data stays a fault, but not every finding uses those words, so none are lent here.
    if rule.options.len() >= 2 && !rule.is_defect_kind() && !rule.note_only {
        let f = departing(rule, plain());
        let ends = ends_at(f, corpus);
        if ends > whole {
            add(
                ends,
                "the row counts as a departure from the app's usual way",
                "`crates/rules/src/severity_bounds.rs`",
                format!("Set `deviation_ceiling = \"{severity}\"` in the rule."),
            );
        }
    }
    // A rule about tests finds its faults in test files.
    if camerata_rules::rule_names::is_about_tests(&rule.id.0) {
        let ends = ends_at(
            row(
                rule,
                severity,
                "tests/a.test.ts",
                "The place breaks the rule.",
            ),
            corpus,
        );
        if ends > whole {
            add(
                ends,
                "every finding in a test file ends at low",
                "`crates/server/src/ai_audit/severity_rules.rs`",
                "Decided already: pull request 1840 takes the rules about tests out of this cap, and \
                 the row goes when that work is merged."
                    .to_string(),
            );
        }
    }
    // A finding that is told in the rule's own words.
    let fault = rule
        .options
        .iter()
        .filter(|o| o.violates)
        .map(|o| format!("{}. {}", o.label, o.directive))
        .collect::<Vec<_>>()
        .join(" ");
    let told = format!("{fault}. {words}");
    let ends = ends_at(row(rule, severity, "src/a.ts", &told), corpus);
    if ends > whole {
        add(
            ends,
            "a cap by the words of the finding",
            "`crates/server/src/ai_audit/severity_rules.rs`",
            format!(
                "Don't apply the cap to a finding of this rule: its text decides ({severity})."
            ),
        );
    }
    out
}

/// The most serious severity that the code of a check gives, without its tests.
fn most_serious_in(source: &str) -> usize {
    let code = source
        .split("#[cfg(test)]\nmod tests {")
        .next()
        .unwrap_or("");
    ["CRITICAL", "HIGH", "MEDIUM", "LOW"]
        .iter()
        .position(|s| code.contains(&format!("SEVERITY_{s}")))
        .expect("a check names its severities")
}

/// The rows of the checks that are no AI, whose severity is fixed.
fn gaps_of_checks(corpus: &RuleSet) -> Vec<Gap> {
    let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the crates folder");
    let mut out = Vec::new();
    let mut add = |id: &str, given: usize, file: String| {
        let rule = corpus.get_by_id(id).expect("the rule is in the library");
        let Some((highest, words)) = named(rule) else {
            return;
        };
        let ends = ends_at(
            row(
                rule,
                SEVERITIES[given],
                "src/a.ts",
                "The place breaks the rule.",
            ),
            corpus,
        );
        if ends > highest {
            out.push(Gap {
                rule: id.to_string(),
                words,
                named: highest,
                ends,
                cap: "the check gives its rows a fixed severity".to_string(),
                file,
                proposal: String::new(),
            });
        }
    };
    for (id, given, file) in CHECKS {
        let source = std::fs::read_to_string(crates.join(file)).expect("the check's file");
        assert_eq!(
            most_serious_in(&source),
            rank(given),
            "{file} gives another severity now: correct the list in this test"
        );
        add(id, rank(given), format!("`crates/{file}`"));
    }
    // The bundled Semgrep patterns: a tool's "error" is high and never critical.
    let mut patterns: BTreeMap<&str, (usize, &str)> = BTreeMap::new();
    for (file, text) in [
        (
            "security.yml",
            include_str!("../assets/semgrep-rules/security.yml"),
        ),
        (
            "taint-security.yml",
            include_str!("../assets/semgrep-rules/taint-security.yml"),
        ),
    ] {
        let mut id = "";
        for line in text.lines().map(str::trim) {
            if let Some(v) = line.strip_prefix("- id:") {
                id = v.trim();
            } else if let Some(v) = line.strip_prefix("severity:") {
                let given = match v.trim() {
                    "ERROR" => "high",
                    "WARNING" => "medium",
                    _ => "low",
                };
                if let Some(rule) = crate::semgrep_floor_category(id) {
                    let entry = patterns.entry(rule).or_insert((SEVERITIES.len(), file));
                    if rank(given) < entry.0 {
                        *entry = (rank(given), file);
                    }
                }
            }
        }
    }
    assert!(patterns.len() > 5, "the patterns are read");
    for (id, (given, file)) in patterns {
        if corpus.get_by_id(id).is_some() {
            add(
                id,
                given,
                format!("`crates/server/assets/semgrep-rules/{file}`"),
            );
        }
    }
    out.sort_by(|a, b| (&a.rule, &a.file).cmp(&(&b.rule, &b.file)));
    out
}

/// One table in Markdown. The words of a rule may hold a pipe.
fn table(gaps: &[Gap], with_proposal: bool) -> String {
    let mut out = String::from("| Rule | The text's words | Names | Ends at | The cap | File |");
    if with_proposal {
        out.push_str(" Proposal |");
    }
    out.push_str("\n| --- | --- | --- | --- | --- | --- |");
    if with_proposal {
        out.push_str(" --- |");
    }
    out.push('\n');
    for g in gaps {
        out.push_str(&format!(
            "| {} | {} | {} | {} | {} | {} |",
            g.rule,
            g.words.replace('|', "\\|"),
            SEVERITIES[g.named],
            SEVERITIES[g.ends.min(3)],
            g.cap,
            g.file
        ));
        if with_proposal {
            out.push_str(&format!(" {} |", g.proposal));
        }
        out.push('\n');
    }
    out
}

/// `doc` with the part between the two marks of `name` replaced by `body`.
fn with_part(doc: &str, name: &str, body: &str) -> String {
    let (open, close) = (
        format!("<!-- {name}: written by the test -->\n"),
        format!("<!-- end of {name} -->"),
    );
    let start = doc.find(&open).expect("the part begins") + open.len();
    let end = start + doc[start..].find(&close).expect("the part ends");
    format!("{}{body}{}", &doc[..start], &doc[end..])
}

async fn library() -> RuleSet {
    camerata_rules::load_corpus(&camerata_rules::corpus_path())
        .await
        .expect("the library loads")
}

#[tokio::test]
async fn every_severity_a_rules_text_names_can_be_reached_or_is_listed() {
    let corpus = library().await;
    let rules: Vec<&Rule> = corpus.iter().collect();
    let rating = rules.iter().filter(|r| named(r).is_some()).count();
    let mut gaps: Vec<Gap> = rules.iter().flat_map(|r| gaps_of(r, &corpus)).collect();
    gaps.sort_by(|a, b| (&a.rule, &a.cap).cmp(&(&b.rule, &b.cap)));
    let held_back: std::collections::BTreeSet<&str> =
        gaps.iter().map(|g| g.rule.as_str()).collect();
    let counts = format!(
        "{} rules were read. The text of {rating} names a severity. For {} of them the engine\n\
         holds a finding below the highest one, in the cases of the first table.\n",
        rules.len(),
        held_back.len(),
    );
    let checks = gaps_of_checks(&corpus);

    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/design/next-rules/severity-reach.md");
    let doc = std::fs::read_to_string(&path).expect("the document");
    let mut fresh = with_part(&doc, "counts", &counts);
    fresh = with_part(&fresh, "findings of the AI", &table(&gaps, true));
    fresh = with_part(&fresh, "rows of checks", &table(&checks, false));
    if std::env::var_os("UPDATE_SEVERITY_REACH").is_some() {
        std::fs::write(&path, fresh).expect("the document is written");
        return;
    }
    assert!(
        doc == fresh,
        "A rule's text names a severity that the engine can't reach, or one that it reaches now \
         is still listed. Fix it, or write the tables with UPDATE_SEVERITY_REACH=1 and add a \
         proposal for the owner to docs/design/next-rules/severity-reach.md.\n{}",
        table(&gaps, true)
    );
}

/// The engine's own row at a place of a way that is always wrong starts at the highest severity of
/// the text, for each rule that has such a way, and no cap takes it down again.
#[tokio::test]
async fn the_engines_own_row_at_a_wrong_way_reaches_the_highest_severity() {
    let corpus = library().await;
    let mut seen = 0;
    for rule in corpus.iter() {
        let is_wrong = |o: &&camerata_rules::RuleOption| {
            crate::choice_rules::is_fault(rule.id_str(), &o.id, o.violates)
        };
        let severity = crate::rated_text::wrong_way_severity(rule);
        let (Some(wrong), Some(usual)) = (
            rule.options.iter().find(is_wrong),
            rule.options.iter().find(|o| !is_wrong(o)),
        ) else {
            assert_eq!(severity, None, "{}", rule.id.0);
            continue;
        };
        let expect = named(rule).map(|n| SEVERITIES[n.0].to_string());
        assert_eq!(severity, expect, "{}", rule.id.0);
        let place = CensusPlace {
            path: "src/a.ts".into(),
            line: 7,
            text: "the place".into(),
            checked: true,
            ..CensusPlace::default()
        };
        let way = |id: &str, places: Vec<CensusPlace>| OptionCensus {
            option_id: id.to_string(),
            violates: id == wrong.id,
            count: Some(places.len()),
            places,
            ..OptionCensus::default()
        };
        let mut conventions = [RuleConvention {
            repo: "o/r".into(),
            rule_id: rule.id.0.clone(),
            options: vec![way(&usual.id, vec![]), way(&wrong.id, vec![place])],
            standard: StandardState {
                option_id: Some(usual.id.clone()),
                source: StandardSource::Observed,
                ..StandardState::default()
            },
            wrong_way_severity: severity.clone(),
            ..RuleConvention::default()
        }];
        let mut rows = crate::conventions::departure_rows(&conventions[0], &[]);
        crate::conventions::tag(&mut rows, &mut conventions);
        let [f] = &rows[..] else {
            panic!("{}: {rows:?}", rule.id.0)
        };
        assert_eq!(f.needs_review, severity.is_some(), "{}", rule.id.0);
        if let Some(severity) = severity {
            assert_eq!(
                ends_at(f.clone(), &corpus),
                rank(&severity),
                "{}",
                rule.id.0
            );
            seen += 1;
        }
    }
    assert!(seen > 100, "{seen}");
}

/// What the owner decided is reached and stands in no table.
#[tokio::test]
async fn the_decided_severities_are_reached() {
    let corpus = library().await;
    for (id, highest) in [
        ("ARCH-OBSERVABILITY-SILENT-FAILURE-1", "medium"),
        ("PYTHON-FASTAPI-DI-SESSION-1", "high"),
        ("FIREBASE-RULES-OPEN-1", "critical"),
        ("FIREBASE-RULES-AUTH-ONLY-1", "critical"),
        ("FIREBASE-RTDB-RULES-OPEN-1", "critical"),
        ("FIREBASE-STORAGE-RULES-OPEN-1", "critical"),
        ("AI-APP-NO-BROWSER-PROVIDER-CALLS-1", "critical"),
        // As a departure from the app's usual way too (December 26, 2026).
        ("ARCH-API-DTOS-1", "high"),
        ("ARCH-DESTRUCTIVE-MIGRATION-1", "high"),
        ("ARCH-FILTER-IN-DATABASE-1", "high"),
        ("ARCH-STATUS-TRANSITION-1", "high"),
        ("ARCH-WEBHOOK-EVENT-DEDUP-1", "high"),
        ("ARCH-WORKFLOW-ONE-PATH-1", "high"),
        ("CICD-PRIVILEGED-DEPLOY-GATE-1", "high"),
        ("JAVASCRIPT-NEST-DTOS-VALIDATION-PIPE-1", "high"),
        ("JAVASCRIPT-NEST-GUARDS-FOR-AUTH-1", "critical"),
        ("JAVASCRIPT-NEXT-ROUTE-PLACEMENT-1", "critical"),
        ("PYTHON-FASTAPI-AUTH-DEPENDENCY-1", "critical"),
        ("PYTHON-NO-BARE-EXCEPT-1", "high"),
    ] {
        let rule = corpus.get_by_id(id).expect("the rule is in the library");
        assert_eq!(named(rule).map(|n| SEVERITIES[n.0]), Some(highest), "{id}");
        assert!(gaps_of(rule, &corpus).is_empty(), "{id}");
    }
    let checks = gaps_of_checks(&corpus);
    assert!(!checks.iter().any(|g| g.rule.starts_with("AI-APP-")));
}

/// The clamp on CORS gives way to a rule that rates the fault itself, so the list of those that
/// don't has to follow the texts.
#[tokio::test]
async fn the_cors_rules_that_rate_nothing_are_the_listed_ones() {
    let corpus = library().await;
    let silent: Vec<&str> = corpus
        .iter()
        .filter(|r| r.id.0.split('-').any(|w| w == "CORS") && named(r).is_none())
        .map(|r| r.id.0.as_str())
        .collect();
    assert_eq!(silent, crate::ai_audit::CORS_RULES_THAT_RATE_NOTHING);
}

/// The clamp lifts no finding to medium only where the rule's text names a low case, so that list
/// has to follow the texts too.
#[tokio::test]
async fn the_cors_rules_that_name_low_are_the_listed_ones() {
    let corpus = library().await;
    let low: Vec<&str> = corpus
        .iter()
        .filter(|r| r.id.0.split('-').any(|w| w == "CORS"))
        .filter(|r| {
            r.options
                .iter()
                .flat_map(|o| rated_sentences(&o.directive))
                .any(|(_, sentence)| names(&sentence, "low"))
        })
        .map(|r| r.id.0.as_str())
        .collect();
    assert_eq!(low, crate::ai_audit::CORS_RULES_THAT_NAME_LOW);
}

#[test]
fn a_word_that_rates_nothing_is_no_severity() {
    let of = |s: &str| highest_in(s).map(|n| SEVERITIES[n]);
    assert_eq!(
        of("It is medium when a save fails, low otherwise."),
        Some("medium")
    );
    assert_eq!(of("At most a low note is due."), Some("low"));
    assert_eq!(of("Run high-volume mechanical work cheaply."), None);
    assert_eq!(of("A critical section must be short."), None);
    assert_eq!(
        of("A critical section is short, and holding it is high."),
        Some("high")
    );
    assert_eq!(of("The highest number is allowed."), None);
}

//! #921: the due soon report for framework mappings and registry entries.
//!
//! Every test runs on a fake clock (`TODAY`) and builds its `confirmed` dates from it with chrono,
//! an oracle independent of the crate's own date arithmetic. The windows come from a
//! `CORPUS_FRESHNESS.toml` text written here: 90 days with the default 14 day lead unless a test
//! says otherwise.

use camerata_rules::{
    format_framework_due, framework_due_report, load_corpus, rules_with_stale_framework_refs,
    CorpusFreshness, FrameworkDueReport, FrameworkDueSubject, FrameworkRegistry, RuleSet,
};
use chrono::{Datelike, Duration, NaiveDate};

/// The fake clock.
const TODAY: (i64, u32, u32) = (2026, 12, 10);

fn today() -> NaiveDate {
    NaiveDate::from_ymd_opt(TODAY.0 as i32, TODAY.1, TODAY.2).expect("a real day")
}

/// `YYYY-MM-DD`, `days` before `TODAY` (a negative number is after it).
fn days_ago(days: i64) -> String {
    (today() - Duration::days(days))
        .format("%Y-%m-%d")
        .to_string()
}

/// `YYYY-MM-DD`, `days` after `TODAY`.
fn days_ahead(days: i64) -> String {
    days_ago(-days)
}

fn ymd(date: NaiveDate) -> (i64, u32, u32) {
    (i64::from(date.year()), date.month(), date.day())
}

fn freshness(text: &str) -> CorpusFreshness {
    CorpusFreshness::parse(text).expect("the watermark parses")
}

fn ninety() -> CorpusFreshness {
    freshness("warn_after_days = 90\n")
}

/// A registry with one entry, `acme-fw`, confirmed on `confirmed` (left out when `None`).
fn registry_confirmed(confirmed: Option<&str>) -> FrameworkRegistry {
    let line = confirmed
        .map(|c| format!("confirmed = {c:?}\n"))
        .unwrap_or_default();
    FrameworkRegistry::parse(&format!(
        "[frameworks.acme-fw]\nname = \"Acme Framework\"\nedition = \"1\"\n\
         hosts = [\"acme.example\"]\nforms = [\"A{{n}}\"]\n{line}"
    ))
    .expect("the fixture registry parses")
}

/// A registry whose one entry is fresh, so only mappings show.
fn quiet_registry() -> FrameworkRegistry {
    registry_confirmed(Some(&days_ago(0)))
}

fn mapping(confirmed: &str) -> String {
    format!(
        "\n[[frameworks]]\nframework = \"eu-ai-act\"\nreference = \"Article 15(1)\"\n\
         title = \"Accuracy, robustness and cybersecurity\"\n\
         url = \"https://eur-lex.europa.eu/eli/reg/2024/1689/oj\"\nrelation = \"evidence for\"\n\
         confirmed = {confirmed:?}\n"
    )
}

fn rule_toml(id: &str, mappings: &str) -> String {
    format!(
        r#"
id = "{id}"
version = 1
title = "Synthetic due soon fixture"
enforcement = "structured"
kind = "defect"
inspectable = true
default = true
verification = "grounded"

[[option]]
id = "do-it"
label = "Do it"
directive = "Do the correct thing."
why = "The natural fit."
{mappings}
"#
    )
}

/// A corpus of rules under `universal/`, each with the given mapping blocks.
async fn corpus_of(rules: &[(&str, String)]) -> RuleSet {
    let dir = tempfile::tempdir().expect("temp dir");
    let domain = dir.path().join("universal");
    std::fs::create_dir_all(&domain).expect("mkdir");
    for (i, (id, mappings)) in rules.iter().enumerate() {
        std::fs::write(
            domain.join(format!("fixture-{i}.toml")),
            rule_toml(id, mappings),
        )
        .expect("write");
    }
    load_corpus(dir.path()).await.expect("the fixture loads")
}

/// The report for one rule with one mapping confirmed `age` days before `TODAY`.
async fn one_mapping_aged(age: i64, fresh: &CorpusFreshness) -> FrameworkDueReport {
    let set = corpus_of(&[("FW-DUE-1", mapping(&days_ago(age)))]).await;
    framework_due_report(&set, &quiet_registry(), fresh, TODAY)
}

const MAPPING_ID: &str = "FW-DUE-1: [[frameworks]][0] \"Article 15(1)\" of \"eu-ai-act\"";

// ── The acceptance cases ──────────────────────────────────────────────────────

#[tokio::test]
async fn a_mapping_due_in_13_days_is_listed() {
    let report = one_mapping_aged(77, &ninety()).await;
    assert_eq!(report.due_soon.len(), 1, "{report:#?}");
    let due = &report.due_soon[0];
    assert_eq!(due.subject.id(), MAPPING_ID);
    assert_eq!(due.confirmed, days_ago(77));
    assert_eq!(due.days_remaining, 13);
    assert_eq!(due.window_days, 90);
    // Confirmed 77 days ago on a 90 day window: still fresh for 13 more days, the gate fails on
    // the 14th.
    assert_eq!(due.past_window_on, days_ahead(14));
    assert!(report.overdue.is_empty() && report.not_aged.is_empty());

    let text = format_framework_due(&report).expect("something to say");
    for needle in [MAPPING_ID, &days_ago(77), "Due in 13 days", &days_ahead(14)] {
        assert!(text.contains(needle), "{needle:?} in:\n{text}");
    }
    assert!(text.contains("the build gate fails on"), "{text}");
}

#[tokio::test]
async fn a_mapping_due_in_15_days_is_not_listed() {
    let report = one_mapping_aged(75, &ninety()).await;
    assert!(report.is_empty(), "{report:#?}");
    assert_eq!(format_framework_due(&report), None);
}

#[tokio::test]
async fn the_lead_is_14_days_inclusive_and_the_last_day_still_counts() {
    let at_14 = one_mapping_aged(76, &ninety()).await;
    assert_eq!(at_14.due_soon.len(), 1, "14 days left is due soon");
    assert_eq!(at_14.due_soon[0].days_remaining, 14);

    let today = one_mapping_aged(90, &ninety()).await;
    assert_eq!(today.due_soon.len(), 1, "the last day of the window");
    assert_eq!(today.due_soon[0].days_remaining, 0);
    assert_eq!(today.due_soon[0].past_window_on, days_ahead(1));
    assert!(format_framework_due(&today)
        .expect("listed")
        .contains("Due today"));
}

#[tokio::test]
async fn an_already_stale_mapping_still_fails_the_gate_and_the_report_says_overdue() {
    let set = corpus_of(&[("FW-DUE-1", mapping(&days_ago(91)))]).await;
    // The gate is unchanged: one day past the window, it fails.
    let stale = rules_with_stale_framework_refs(&set, &ninety(), TODAY);
    assert_eq!(stale.len(), 1, "{stale:#?}");
    assert!(stale[0].starts_with("FW-DUE-1: [[frameworks]][0] "));

    let report = framework_due_report(&set, &quiet_registry(), &ninety(), TODAY);
    assert!(
        report.due_soon.is_empty(),
        "past the window is not due soon"
    );
    assert_eq!(report.overdue.len(), 1, "{report:#?}");
    let over = &report.overdue[0];
    assert_eq!(over.days_remaining, -1);
    assert_eq!(over.past_window_on, days_ago(0), "it went past today");
    let text = format_framework_due(&report).expect("listed");
    assert!(text.contains("OVERDUE"), "{text}");
    assert!(text.contains("the build gate fails since"), "{text}");
    assert!(text.contains(MAPPING_ID), "{text}");
}

#[tokio::test]
async fn the_report_and_the_gate_agree_on_every_day() {
    // One mapping, aged from 0 to 120 days: overdue in the report exactly when the gate fails,
    // and the day the report names is the first day the gate fails.
    let confirmed = days_ago(0);
    let set = corpus_of(&[("FW-DUE-1", mapping(&confirmed))]).await;
    let mut first_failing = None;
    for offset in 0..=120 {
        let day = today() + Duration::days(offset);
        let gate_fails = !rules_with_stale_framework_refs(&set, &ninety(), ymd(day)).is_empty();
        let report = framework_due_report(&set, &quiet_registry(), &ninety(), ymd(day));
        let mapping_overdue = report.overdue.iter().any(|o| o.subject.is_mapping());
        assert_eq!(mapping_overdue, gate_fails, "day +{offset}");
        if gate_fails && first_failing.is_none() {
            first_failing = Some(day.format("%Y-%m-%d").to_string());
        }
        if let Some(due) = report.due_soon.iter().find(|d| d.subject.is_mapping()) {
            assert_eq!(Some(&due.past_window_on), Some(&days_ahead(91)));
        }
    }
    assert_eq!(first_failing, Some(days_ahead(91)));
}

// ── Windows ───────────────────────────────────────────────────────────────────

#[tokio::test]
async fn a_mapping_uses_its_rules_domain_window_and_lead() {
    let tight = freshness(
        "warn_after_days = 90\n[warn_after_days_overrides]\nuniversal = 30\n\
         [warn_lead_days_overrides]\nuniversal = 5\n",
    );
    // 24 days into a 30 day window: 6 left, outside a 5 day lead.
    assert!(one_mapping_aged(24, &tight).await.is_empty());
    let due = one_mapping_aged(25, &tight).await;
    assert_eq!(due.due_soon.len(), 1);
    assert_eq!(due.due_soon[0].window_days, 30);
    assert_eq!(due.due_soon[0].days_remaining, 5);
    // Another domain's override does not apply.
    let other = freshness("warn_after_days = 90\n[warn_after_days_overrides]\nrust = 30\n");
    assert!(one_mapping_aged(25, &other).await.is_empty());
}

// ── Registry entries ──────────────────────────────────────────────────────────

#[tokio::test]
async fn a_registry_entry_confirmed_80_days_ago_is_due_in_10_days() {
    let set = corpus_of(&[]).await;
    let registry = registry_confirmed(Some(&days_ago(80)));
    let report = framework_due_report(&set, &registry, &ninety(), TODAY);
    assert_eq!(report.due_soon.len(), 1, "{report:#?}");
    let due = &report.due_soon[0];
    assert_eq!(
        due.subject,
        FrameworkDueSubject::Registry {
            framework: "acme-fw".to_string()
        }
    );
    assert_eq!(due.days_remaining, 10);
    assert_eq!(due.past_window_on, days_ahead(11));
    let text = format_framework_due(&report).expect("listed");
    for needle in [
        "FRAMEWORKS.toml [frameworks.acme-fw]",
        &days_ago(80),
        "Due in 10 days",
        "it is past its window on",
        &days_ahead(11),
    ] {
        assert!(text.contains(needle), "{needle:?} in:\n{text}");
    }
}

#[tokio::test]
async fn a_registry_entry_uses_the_default_window_not_a_domain_override() {
    let set = corpus_of(&[]).await;
    let fresh = freshness(
        "warn_after_days = 60\nwarn_lead_days = 7\n[warn_after_days_overrides]\nuniversal = 365\n",
    );
    assert!(
        framework_due_report(
            &set,
            &registry_confirmed(Some(&days_ago(52))),
            &fresh,
            TODAY
        )
        .is_empty(),
        "8 days left, outside the 7 day lead"
    );
    let report = framework_due_report(
        &set,
        &registry_confirmed(Some(&days_ago(53))),
        &fresh,
        TODAY,
    );
    assert_eq!(report.due_soon.len(), 1);
    assert_eq!(report.due_soon[0].window_days, 60);
    assert_eq!(report.due_soon[0].days_remaining, 7);
}

#[tokio::test]
async fn a_registry_entry_past_its_window_is_named() {
    let set = corpus_of(&[]).await;
    let registry = registry_confirmed(Some(&days_ago(100)));
    let report = framework_due_report(&set, &registry, &ninety(), TODAY);
    assert_eq!(report.overdue.len(), 1, "{report:#?}");
    let text = format_framework_due(&report).expect("listed");
    assert!(
        text.contains("FRAMEWORKS.toml [frameworks.acme-fw]"),
        "{text}"
    );
    assert!(text.contains("Past it by 10 days"), "{text}");
    assert!(
        text.contains(&format!("it is past its window since {}", days_ago(9))),
        "{text}"
    );
}

// ── What cannot be aged is never called fresh ────────────────────────────────

#[tokio::test]
async fn a_registry_entry_with_no_confirmed_date_is_listed_as_not_aged() {
    let set = corpus_of(&[]).await;
    let report = framework_due_report(&set, &registry_confirmed(None), &ninety(), TODAY);
    assert_eq!(report.not_aged.len(), 1, "{report:#?}");
    assert!(!report.is_empty());
    let text = format_framework_due(&report).expect("listed");
    assert!(
        text.contains("FRAMEWORKS.toml [frameworks.acme-fw]: has no confirmed date."),
        "{text}"
    );
}

#[tokio::test]
async fn a_future_or_unreal_date_is_listed_as_not_aged() {
    let set = corpus_of(&[
        ("FW-DUE-1", mapping(&days_ahead(3))),
        ("FW-DUE-2", mapping("someday")),
    ])
    .await;
    let registry = registry_confirmed(Some(&days_ahead(1)));
    let report = framework_due_report(&set, &registry, &ninety(), TODAY);
    assert!(report.overdue.is_empty() && report.due_soon.is_empty());
    let ids: Vec<String> = report.not_aged.iter().map(|n| n.subject.id()).collect();
    assert_eq!(
        ids,
        vec![
            "FRAMEWORKS.toml [frameworks.acme-fw]".to_string(),
            MAPPING_ID.to_string(),
            "FW-DUE-2: [[frameworks]][0] \"Article 15(1)\" of \"eu-ai-act\"".to_string(),
        ],
        "in id order"
    );
    let text = format_framework_due(&report).expect("listed");
    assert!(text.contains("is in the future"), "{text}");
    assert!(
        text.contains("\"someday\" is not a real YYYY-MM-DD date"),
        "{text}"
    );
}

// ── Order ─────────────────────────────────────────────────────────────────────

#[tokio::test]
async fn groups_are_ordered_least_time_left_first() {
    let set = corpus_of(&[
        ("FW-DUE-A", mapping(&days_ago(80))),
        ("FW-DUE-B", mapping(&days_ago(88))),
        ("FW-DUE-C", mapping(&days_ago(95))),
        ("FW-DUE-D", mapping(&days_ago(120))),
    ])
    .await;
    let report = framework_due_report(&set, &quiet_registry(), &ninety(), TODAY);
    let left = |v: &[camerata_rules::FrameworkDue]| -> Vec<i64> {
        v.iter().map(|d| d.days_remaining).collect()
    };
    assert_eq!(left(&report.due_soon), vec![2, 10]);
    assert_eq!(left(&report.overdue), vec![-30, -5]);
}

#[test]
fn the_bundled_registry_has_a_confirmed_date_on_every_entry() {
    // So the real report can age every entry: a missing date would show as NOT AGED.
    let registry = FrameworkRegistry::load(&camerata_rules::frameworks_registry_path())
        .expect("the bundled registry loads");
    for id in registry.ids() {
        assert!(
            registry
                .get(id)
                .and_then(|e| e.confirmed.as_ref())
                .is_some(),
            "{id} has no confirmed date"
        );
    }
}

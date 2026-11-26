//! Fix text in the report data and the PDF: the rule TOML's hard line wraps never reach a card,
//! blank lines still split paragraphs, and backtick spans reach Typst as inline raw (mono).

use std::collections::HashMap;

use super::tests::{empty_opts, finding, report_with, which_typst};
use super::*;

const SERVICE_ROLE: &str = "SUPABASE-KEY-SERVICE-ROLE-CLIENT-1";

async fn corpus() -> camerata_rules::RuleSet {
    let (corpus, errors) =
        camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
    assert!(errors.is_empty(), "{errors:?}");
    corpus
}

/// The shipped rule's remediation is hard-wrapped in its TOML, with backtick spans.
#[tokio::test]
async fn resolve_fix_returns_the_authored_remediation_as_one_paragraph() {
    let corpus = corpus().await;
    let f = finding(SERVICE_ROLE, "apps/web/.env.production", 3, "critical");
    let fix = resolve_fix(SERVICE_ROLE, Some(&corpus), &f, None).expect("authored remediation");
    assert!(!fix.contains('\n'), "hard wraps must be joined: {fix:?}");
    // Backtick spans survive for the PDF to set as mono; the placeholder is filled first.
    assert!(fix.contains("`apps/web/.env.production`"), "{fix:?}");
    assert!(fix.contains("`VITE_`, `REACT_APP_`"), "{fix:?}");
}

#[tokio::test]
async fn the_pdf_data_joins_a_hard_wrapped_specific_fix_and_keeps_paragraph_breaks() {
    let corpus = corpus().await;
    let mut f = finding(SERVICE_ROLE, "apps/web/.env.production", 3, "critical");
    f.fix_specific = Some(
        "Move the key out of `apps/web/.env.production`\nand treat it as\ncompromised.\n\nRedeploy."
            .to_string(),
    );
    let report = report_with(vec![f], vec![SERVICE_ROLE]).seal();
    let json = build_report_json(
        &crate::report_export::ReviewedReport::unreviewed(&report, &HashMap::new()),
        Some(&corpus),
        &empty_opts(),
    );
    let site = &json.curated_findings[0].sites[0];
    assert_eq!(
        site.fix_for_this_finding.as_deref(),
        Some("Move the key out of `apps/web/.env.production` and treat it as compromised.\n\nRedeploy.")
    );
    let generic = site.fix.as_deref().expect("generic guidance");
    assert!(!generic.contains('\n'), "{generic:?}");
}

/// A specific fix that is just the rule's own text (the give-up path) is still suppressed from
/// "General guidance" when the two are the same sentence, even if the model text was wrapped.
#[tokio::test]
async fn an_identical_wrapped_specific_fix_is_not_repeated_as_general_guidance() {
    let corpus = corpus().await;
    let f0 = finding(SERVICE_ROLE, "apps/web/.env.production", 3, "critical");
    let generic = resolve_fix(SERVICE_ROLE, Some(&corpus), &f0, None).unwrap();
    let mut f = f0.clone();
    f.fix_specific = Some(generic.replace(". ", ".\n"));
    let report = report_with(vec![f], vec![SERVICE_ROLE]).seal();
    let json = build_report_json(
        &crate::report_export::ReviewedReport::unreviewed(&report, &HashMap::new()),
        Some(&corpus),
        &empty_opts(),
    );
    let site = &json.curated_findings[0].sites[0];
    assert_eq!(site.fix, None, "{:?}", site.fix);
}

/// The PDF prints a fix only for an escalated place, in two sentences, as plain text (the rows the
/// PDF is built from carry `fix_text::plain`, the form the workbook prints): the backticks of a
/// code span never reach the document.
#[tokio::test]
async fn a_code_span_in_fix_text_prints_without_its_backticks() {
    if which_typst().is_none() {
        eprintln!("skipping: typst is not on PATH");
        return;
    }
    let corpus = corpus().await;
    let mut f = finding(SERVICE_ROLE, "apps/web/.env.production", 3, "critical");
    f.fix_specific = Some(
        "Move the key out of `apps/web/.env.production` and rename `VITE_KEY`.\n\nRedeploy afterwards."
            .to_string(),
    );
    f.review.escalation_state = camerata_api_types::review::EscalationState::Escalated;
    let report = report_with(vec![f], vec![SERVICE_ROLE]).seal();
    let json = build_report_json(
        &crate::report_export::ReviewedReport::unreviewed(&report, &HashMap::new()),
        Some(&corpus),
        &empty_opts(),
    );
    assert_eq!(
        json.escalations.items[0].what_to_do,
        "Move the key out of apps/web/.env.production and rename VITE_KEY. Redeploy afterwards."
    );
    let data = render_data_json(&json).unwrap();
    let pdf = crate::report_export::compile_pdf_from_data(&data)
        .await
        .expect("the PDF compiles");
    let text = pdf_extract::extract_text_from_mem(&pdf).expect("the PDF's text extracts");
    let flat: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        !flat.contains('`'),
        "a literal backtick reached the document"
    );
    assert!(
        flat.contains("rename VITE_KEY. Redeploy afterwards."),
        "the fix is printed in two sentences: {flat}"
    );
}

const REAL_SQL: &str = "Replace the sql.unsafe call with a tagged template so the search term is sent as bound parameters, for example: const rows = await sql`select id, title, price_cents, category from public.listings where status = 'active' and (title ilike ${'%' + q + '%'} or category ilike ${'%' + q + '%'}) order by created_at desc limit 30`; also escape percent and underscore characters in q as in the other search route.";

/// Raw fix strings (prepared text, backticks intact) and the plain text every renderer must show.
/// The first two are the stored shapes of the sample report; the rest are the shapes #391 names.
const BACKTICK_CASES: &[(&str, &str)] = &[
    // The REAL stored text of the sample SQL finding (from the sample package's PDF): exactly
    // one backtick after "sql" and one after "limit 30". Both must survive.
    (REAL_SQL, REAL_SQL),
    // The stored tagged template: single backticks glued to an identifier. Nothing is dropped.
    (
        "Replace it with const rows = await sql`select id, title from posts where owner = ${owner} limit 30`; and verify.",
        "Replace it with const rows = await sql`select id, title from posts where owner = ${owner} limit 30`; and verify.",
    ),
    // Stored single-backtick prose spans: delimiters go, the code stays whole.
    (
        "set it to private (`update storage.buckets set public = false where id = 'member-documents'`) and add policies",
        "set it to private (update storage.buckets set public = false where id = 'member-documents') and add policies",
    ),
    (
        "for example `using (auth.uid() = user_id)` instead of `using (true)` and `NEXT_PUBLIC_`, `VITE_`.",
        "for example using (auth.uid() = user_id) instead of using (true) and NEXT_PUBLIC_, VITE_.",
    ),
    // Ordinary prose.
    ("set `x` to 1", "set x to 1"),
    // A shell command substitution, wrapped in a longer run.
    ("Run `` echo `date` `` to stamp it", "Run echo `date` to stamp it"),
    // A Markdown example, wrapped in a longer run.
    ("Open with `` ```rust `` as the fence", "Open with ```rust as the fence"),
    // Unmatched runs print literally and later spans still work.
    ("a ``` b `c` d", "a ``` b c d"),
    ("a ` b", "a ` b"),
];

#[test]
fn plain_keeps_every_backtick_that_belongs_to_code() {
    for (raw, want) in BACKTICK_CASES {
        assert_eq!(&fix_text::plain(raw), want, "raw: {raw}");
    }
}

#[test]
fn plain_never_loses_a_backtick_inside_code() {
    // Backtick count out = backticks in the input minus the span delimiters only.
    let raw = "x `` a`b `` y `c` z sql`q`";
    assert_eq!(fix_text::plain(raw), "x a`b y c z sql`q`");
}

/// The Typst path and `plain()` agree: the same raw text, rendered by `fix_runs` in the template
/// and by `plain()`, reads the same in the PDF's text layer (code text, backticks and all).
#[tokio::test]
async fn the_pdf_and_plain_agree_on_every_backtick_case() {
    if which_typst().is_none() {
        eprintln!("skipping: typst is not on PATH");
        return;
    }
    let corpus = corpus().await;
    for (raw, want) in BACKTICK_CASES {
        let mut f = finding(SERVICE_ROLE, "apps/web/.env.production", 3, "critical");
        f.review.escalation_state = camerata_api_types::review::EscalationState::Escalated;
        let report = report_with(vec![f], vec![SERVICE_ROLE]).seal();
        let mut json = build_report_json(
            &crate::report_export::ReviewedReport::unreviewed(&report, &HashMap::new()),
            Some(&corpus),
            &empty_opts(),
        );
        // The raw (prepared) text reaches the template's `fix_body`.
        json.escalations.items[0].what_to_do = fix_text::prepare(raw);
        let data = render_data_json(&json).unwrap();
        let pdf = crate::report_export::compile_pdf_from_data(&data)
            .await
            .expect("the PDF compiles");
        let text = pdf_extract::extract_text_from_mem(&pdf).expect("the PDF's text extracts");
        let squash = |s: &str| s.split_whitespace().collect::<Vec<_>>().join("");
        let flat = squash(&text);
        assert!(
            flat.contains(&squash(want)),
            "PDF text lacks {want:?} (raw {raw:?}): {flat}"
        );
    }
}

#[test]
fn plain_keeps_both_backticks_of_the_real_sql_template() {
    let out = fix_text::plain(REAL_SQL);
    assert_eq!(out.matches('`').count(), 2, "{out}");
    assert!(out.contains("await sql`select id, title"), "{out}");
    assert!(out.contains("limit 30`; also escape"), "{out}");
}

/// The escalation section cuts a fix to two sentences and 400 characters
/// (`first_sentences`, as `xlsx_export/subgroups.rs` calls it). The cut must not land inside the
/// tagged template: the "." in sql.unsafe and the ";" after it are not sentence ends.
#[test]
fn the_escalation_cut_keeps_the_real_sql_template_whole() {
    let cut = crate::report_export::first_sentences(REAL_SQL, 2, 400);
    assert!(cut.contains("await sql`select id, title"), "{cut}");
    assert!(cut.contains("limit 30`;"), "{cut}");
    assert_eq!(cut.matches('`').count(), 2, "{cut}");
    // The same text after plain(), as the escalation rows carry it, keeps the template too.
    let after_plain = crate::report_export::first_sentences(&fix_text::plain(REAL_SQL), 2, 400);
    assert_eq!(after_plain.matches('`').count(), 2, "{after_plain}");
}

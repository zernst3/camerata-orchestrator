//! #727 over hand-made maps and made-up notices. Its three outcomes: a notice that names no
//! model provider and no AI use while personal data reaches a model is a finding citing both;
//! a notice that names either is quiet; no notice found is a coverage note, never a finding.

use super::*;
use crate::ai_app::inventory::{CallSite, Fact, Traced};
use crate::ai_app::map_fixtures::{call, complete, files, input, map_of, reason};
use crate::arch_checker::{ViolationGrade, SEVERITY_MEDIUM};

const CALL_FILE: &str = "web/app/api/support/route.ts";

const NOTICE_NO_AI: &str = "# Privacy notice\n\nWe collect your name and email address to answer support requests.\nWe share personal data with our hosting company and our email service.\n";

const NOTICE_NAMES_PROVIDER: &str = "# Privacy notice\n\nWe collect your name and email address to answer support requests.\nWe send the text of your request to OpenAI to draft a reply.\n";

/// A call that sends `customer_email` (hinted as personal data) and `title` to a model.
fn personal_call(file: &str, line: u32) -> CallSite {
    let mut site = call(file, line);
    site.provider = Fact::determined("openai".to_string());
    site.inputs = complete(vec![
        input("customer_email", file, line - 2, true),
        input("title", file, line - 1, false),
    ]);
    site
}

/// A call that sends only a product title, the inputs fully traced.
fn plain_call(file: &str, line: u32) -> CallSite {
    let mut site = call(file, line);
    site.inputs = complete(vec![input("title", file, line - 1, false)]);
    site
}

fn run(sites: Vec<CallSite>, repo_files: &[(&str, &str)]) -> AiCheckReport {
    let map = map_of(sites);
    let files = files(repo_files);
    let repo = RepoView {
        spec: "acme/acme-ai-sample",
        files: &files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    };
    PrivacyNoticeCheck.check(&map, &repo)
}

#[test]
fn the_slot_registers_the_check_for_its_rule() {
    let check = register().expect("#727 fills its slot");
    assert_eq!(check.rule_ids(), &[RULE_PRIVACY_NOTICE]);
}

/// Outcome 1: the notice is found and does not mention AI: a finding citing the call site and
/// the notice.
#[test]
fn a_notice_with_no_ai_mention_while_personal_data_reaches_a_model_is_a_finding_citing_both() {
    let report = run(
        vec![personal_call(CALL_FILE, 14)],
        &[("web/legal/privacy.md", NOTICE_NO_AI)],
    );
    assert_eq!(report.violations.len(), 1, "{report:?}");
    let v = &report.violations[0];
    assert_eq!(v.rule_id, RULE_PRIVACY_NOTICE);
    assert_eq!(v.grade, ViolationGrade::Defect);
    assert_eq!(v.severity, SEVERITY_MEDIUM);
    assert_eq!((v.file.as_str(), v.line), ("web/legal/privacy.md", 1));
    assert!(v.message.contains("web/legal/privacy.md"), "{}", v.message);
    assert!(
        v.message.contains(&format!("{CALL_FILE}:14")),
        "{}",
        v.message
    );
    assert!(v.message.contains("customer_email"), "{}", v.message);
    assert!(
        !v.message.contains("title"),
        "only hinted names: {}",
        v.message
    );
    assert!(v.message.contains("not legal advice"), "{}", v.message);
    assert!(v.message.contains("counsel"), "{}", v.message);
    assert!(
        v.message.contains("does not read the notice for meaning"),
        "{}",
        v.message
    );
    assert!(report.coverage_notes.is_empty(), "{report:?}");
}

/// Outcome 2: the notice names a provider or uses AI terms: quiet.
#[test]
fn a_notice_that_names_a_provider_or_uses_ai_terms_is_quiet() {
    let mentions = [
        NOTICE_NAMES_PROVIDER.to_string(),
        format!("{NOTICE_NO_AI}We use artificial intelligence to suggest replies.\n"),
        format!("{NOTICE_NO_AI}Our AI assistant reads your request.\n"),
        format!("{NOTICE_NO_AI}A large language model drafts the first reply.\n"),
        format!("{NOTICE_NO_AI}Replies are drafted with Anthropic's Claude.\n"),
        format!("{NOTICE_NO_AI}We use AI-powered tools.\n"),
        format!("{NOTICE_NO_AI}Some features use machine learning.\n"),
    ];
    for notice in &mentions {
        let report = run(
            vec![personal_call(CALL_FILE, 14)],
            &[("web/legal/privacy.md", notice)],
        );
        assert_eq!(report, AiCheckReport::default(), "{notice}");
    }
}

/// Near misses: words that hold an AI term's letters, or the term in lower case where only the
/// capitalized abbreviation counts, are not a mention.
#[test]
fn look_alike_words_are_not_a_mention() {
    for extra in [
        "We maintain your account and said so by email.\n",
        "Our team will be in touch via email.\n",
        "We may aim to reply within a day.\n",
        "Generated invoices are emailed to you.\n",
    ] {
        let notice = format!("{NOTICE_NO_AI}{extra}");
        let report = run(
            vec![personal_call(CALL_FILE, 14)],
            &[("web/legal/privacy.md", &notice)],
        );
        assert_eq!(report.violations.len(), 1, "{extra}: {report:?}");
    }
}

/// The provider the map shows for the call counts as a mention even when it is not on the
/// reviewed list.
#[test]
fn naming_the_provider_the_code_calls_is_a_mention() {
    let mut site = personal_call(CALL_FILE, 14);
    site.provider = Fact::determined("acmemodels".to_string());
    let notice = format!("{NOTICE_NO_AI}Request text is processed by AcmeModels.\n");
    let report = run(vec![site], &[("web/legal/privacy.md", &notice)]);
    assert_eq!(report, AiCheckReport::default());
}

/// Outcome 3: no notice in the repository: not determined, in the coverage statement, never a
/// finding.
#[test]
fn no_notice_found_is_a_coverage_note_never_a_finding() {
    let report = run(
        vec![personal_call(CALL_FILE, 14)],
        &[(CALL_FILE, "export async function POST() {}\n")],
    );
    assert!(report.violations.is_empty(), "{report:?}");
    assert_eq!(report.coverage_notes.len(), 1, "{report:?}");
    let note = &report.coverage_notes[0];
    assert_eq!(note.rule_id, RULE_PRIVACY_NOTICE);
    assert!(
        note.reason
            .as_str()
            .contains("no privacy notice or terms page"),
        "{}",
        note.reason
    );
    assert!(note.reason.as_str().contains(CALL_FILE), "{}", note.reason);
}

/// A notice page whose text is not in the file (it loads the notice from elsewhere) cannot be
/// read for a mention: not determined, naming the page.
#[test]
fn a_notice_page_without_notice_text_is_a_coverage_note() {
    let page =
        "export default function Privacy() {\n  return <Markdown src={cmsUrl('privacy')} />;\n}\n";
    let report = run(
        vec![personal_call(CALL_FILE, 14)],
        &[("web/app/privacy/page.tsx", page)],
    );
    assert!(report.violations.is_empty(), "{report:?}");
    assert_eq!(report.coverage_notes.len(), 1, "{report:?}");
    assert!(
        report.coverage_notes[0]
            .reason
            .as_str()
            .contains("web/app/privacy/page.tsx"),
        "{}",
        report.coverage_notes[0].reason
    );
}

/// No input hinted as personal data, every input traced: the rule's condition does not hold.
#[test]
fn no_personal_data_reaching_a_model_is_quiet() {
    let report = run(
        vec![plain_call(CALL_FILE, 14)],
        &[("web/legal/privacy.md", NOTICE_NO_AI)],
    );
    assert_eq!(report, AiCheckReport::default());
    // And a repository with no model call at all.
    let report = run(Vec::new(), &[("web/legal/privacy.md", NOTICE_NO_AI)]);
    assert_eq!(report, AiCheckReport::default());
}

/// Inputs the map has not fully traced: whether personal data reaches the model is not
/// determined, so a notice with no mention is a coverage note, not a finding.
#[test]
fn untraced_inputs_with_a_silent_notice_are_a_coverage_note() {
    let mut site = call(CALL_FILE, 14);
    site.inputs = Traced::partial(
        vec![input("title", CALL_FILE, 13, false)],
        reason("inputs not traced beyond this function"),
    );
    let report = run(vec![site], &[("web/legal/privacy.md", NOTICE_NO_AI)]);
    assert!(report.violations.is_empty(), "{report:?}");
    assert_eq!(report.coverage_notes.len(), 1, "{report:?}");
    assert!(report.coverage_notes[0]
        .reason
        .as_str()
        .contains("inputs not traced beyond this function"));

    // Today's map: inputs not extracted at all. Same answer, never silence.
    let report = run(
        vec![call(CALL_FILE, 14)],
        &[("web/legal/privacy.md", NOTICE_NO_AI)],
    );
    assert!(report.violations.is_empty());
    assert_eq!(report.coverage_notes.len(), 1, "{report:?}");

    // A notice that mentions AI settles the rule whatever the inputs are.
    let report = run(
        vec![call(CALL_FILE, 14)],
        &[("web/legal/privacy.md", NOTICE_NAMES_PROVIDER)],
    );
    assert_eq!(report, AiCheckReport::default());
}

/// Recipients belong in the privacy notice, so a terms page is read only where no privacy page
/// is found.
#[test]
fn a_terms_page_is_read_only_when_there_is_no_privacy_page() {
    let terms_with_ai = "# Terms of service\n\nBy using the service you agree to these terms. We collect personal data as the privacy notice says. Replies are drafted with AI.\n";
    let terms_silent = "# Terms of service\n\nBy using the service you agree to these terms. We collect personal data as the privacy notice says.\n";

    let report = run(
        vec![personal_call(CALL_FILE, 14)],
        &[("web/legal/terms.md", terms_silent)],
    );
    assert_eq!(report.violations.len(), 1, "{report:?}");
    assert_eq!(report.violations[0].file, "web/legal/terms.md");

    let report = run(
        vec![personal_call(CALL_FILE, 14)],
        &[
            ("web/legal/privacy.md", NOTICE_NO_AI),
            ("web/legal/terms.md", terms_with_ai),
        ],
    );
    assert_eq!(report.violations.len(), 1, "{report:?}");
    assert_eq!(report.violations[0].file, "web/legal/privacy.md");
}

/// In a repository holding two apps, each call is held to the notices nearest it.
#[test]
fn each_call_is_held_to_the_notices_nearest_it() {
    let report = run(
        vec![
            personal_call("shop/app/api/chat/route.ts", 20),
            personal_call("clinic/app/api/chat/route.ts", 20),
        ],
        &[
            ("shop/app/privacy/page.mdx", NOTICE_NAMES_PROVIDER),
            ("clinic/PRIVACY.md", NOTICE_NO_AI),
        ],
    );
    let at: Vec<&str> = report.violations.iter().map(|v| v.file.as_str()).collect();
    assert_eq!(at, vec!["clinic/PRIVACY.md"], "{report:?}");
    assert!(report.violations[0]
        .message
        .contains("clinic/app/api/chat/route.ts:20"));
    assert!(!report.violations[0].message.contains("shop/"));
}

/// Test code, fixtures and vendored code are not the app's notice; a code module named after
/// privacy is not a notice page.
#[test]
fn test_vendored_and_code_files_are_not_a_notice() {
    let report = run(
        vec![personal_call(CALL_FILE, 14)],
        &[
            ("web/tests/fixtures/privacy.md", NOTICE_NO_AI),
            ("node_modules/acme-ui/PRIVACY.md", NOTICE_NO_AI),
            (
                "web/src/lib/privacy.ts",
                "// Redacts personal data. We collect nothing here.\nexport const redact = (s: string) => s;\n",
            ),
        ],
    );
    assert!(report.violations.is_empty(), "{report:?}");
    assert_eq!(
        report.coverage_notes.len(),
        1,
        "no notice found: {report:?}"
    );
}

/// Two calls under one silent notice: one finding at the notice, citing both calls.
#[test]
fn one_finding_per_notice_cites_every_call_it_covers() {
    let report = run(
        vec![
            personal_call(CALL_FILE, 14),
            personal_call("web/app/api/intake/route.ts", 30),
        ],
        &[("web/legal/privacy.md", NOTICE_NO_AI)],
    );
    assert_eq!(report.violations.len(), 1, "{report:?}");
    let message = &report.violations[0].message;
    assert!(message.contains(&format!("{CALL_FILE}:14")), "{message}");
    assert!(
        message.contains("web/app/api/intake/route.ts:30"),
        "{message}"
    );
}

#[test]
fn the_text_a_client_reads_follows_the_rule_text_style() {
    let mut texts = Vec::new();
    let finding = run(
        vec![
            personal_call(CALL_FILE, 14),
            personal_call("web/app/api/intake/route.ts", 30),
            personal_call("web/app/api/refund/route.ts", 40),
        ],
        &[("web/legal/privacy.md", NOTICE_NO_AI)],
    );
    texts.extend(finding.violations.iter().map(|v| v.message.clone()));
    let none = run(vec![personal_call(CALL_FILE, 14)], &[]);
    texts.extend(none.coverage_notes.iter().map(|n| n.reason.to_string()));
    let untraced = run(
        vec![call(CALL_FILE, 14)],
        &[("web/legal/privacy.md", NOTICE_NO_AI)],
    );
    texts.extend(untraced.coverage_notes.iter().map(|n| n.reason.to_string()));
    assert_eq!(texts.len(), 3, "{texts:?}");
    for text in texts {
        assert!(!text.contains('\u{2014}'), "no em dash: {text}");
        assert!(!text.contains(", and "), "no serial comma: {text}");
        let lower = text.to_lowercase();
        assert!(!lower.contains("camerata"), "{text}");
        assert!(!lower.contains("scan"), "{text}");
        assert!(
            !lower.contains("complian"),
            "never implies compliance: {text}"
        );
        assert!(!lower.contains("certif"), "{text}");
    }
}

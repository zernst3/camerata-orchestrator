//! #726 over hand-made maps: an endpoint that reaches a model call with no caller check is a
//! finding at the endpoint; the same endpoint with a verified caller check is quiet; an
//! endpoint the map cannot settle is a coverage note with its reason, never a finding and
//! never silence.

use super::*;
use crate::ai_app::inventory::{
    CallSite, EntrypointKind, Fact, Runtime, Setting, Traced, NOT_EXTRACTED,
};
use crate::ai_app::map_fixtures::{call, complete, endpoint, files, map_of, reason};
use crate::arch_checker::{ViolationGrade, SEVERITY_HIGH};

const FN_FILE: &str = "supabase/functions/ask/index.ts";

/// The planted shape from the issue: an edge function that forwards the request body to a
/// provider, with the caller check as given.
fn edge_call(caller_check: Fact<bool>) -> CallSite {
    let mut site = call(FN_FILE, 9);
    site.context.runtime = Fact::determined(Runtime::EdgeFunction);
    site.context.entrypoint = complete(vec![endpoint(
        EntrypointKind::EdgeFunction,
        FN_FILE,
        3,
        caller_check,
    )]);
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
    EndpointCallerCheck.check(&map, &repo)
}

#[test]
fn the_slot_registers_the_check_for_its_rule() {
    let check = register().expect("#726 fills its slot");
    assert_eq!(check.rule_ids(), &[RULE_ENDPOINT_CALLER_CHECK]);
}

#[test]
fn an_edge_function_that_calls_a_model_with_no_caller_check_is_a_high_finding_at_the_endpoint() {
    let map = map_of(vec![edge_call(Fact::determined(false))]);
    let report = run(vec![edge_call(Fact::determined(false))], &[]);
    assert_eq!(report.violations.len(), 1, "{report:?}");
    let v = &report.violations[0];
    assert_eq!(v.rule_id, RULE_ENDPOINT_CALLER_CHECK);
    assert_eq!(v.grade, ViolationGrade::Defect);
    assert_eq!(v.severity, SEVERITY_HIGH);
    assert_eq!((v.file.as_str(), v.line), (FN_FILE, 3), "at the endpoint");
    assert_eq!(
        v.object.as_deref(),
        Some(map.call_sites()[0].id().as_str()),
        "keyed on the call site"
    );
    assert!(v.message.contains("edge function"), "{}", v.message);
    assert!(
        v.message.contains(&format!("{FN_FILE}:9")),
        "the call line is cited: {}",
        v.message
    );
    assert!(report.coverage_notes.is_empty(), "{report:?}");
}

#[test]
fn the_same_edge_function_with_a_verified_caller_check_is_quiet() {
    let report = run(vec![edge_call(Fact::determined(true))], &[]);
    assert_eq!(report, AiCheckReport::default());
}

#[test]
fn an_http_route_with_no_caller_check_is_a_finding_and_names_the_route() {
    let mut site = call("web/app/api/ask/route.ts", 12);
    site.context.entrypoint = complete(vec![endpoint(
        EntrypointKind::HttpRoute,
        "web/app/api/ask/route.ts",
        4,
        Fact::determined(false),
    )]);
    let report = run(vec![site], &[]);
    assert_eq!(report.violations.len(), 1, "{report:?}");
    assert_eq!(report.violations[0].line, 4);
    assert!(
        report.violations[0].message.contains("HTTP route"),
        "{}",
        report.violations[0].message
    );
}

#[test]
fn a_caller_check_the_map_cannot_settle_is_a_coverage_note_with_its_reason() {
    let why = "the user lookup is in a helper in another file";
    let report = run(vec![edge_call(Fact::not_determined(reason(why)))], &[]);
    assert!(report.violations.is_empty(), "never a guessed finding");
    assert_eq!(report.coverage_notes.len(), 1, "never silence: {report:?}");
    let note = &report.coverage_notes[0];
    assert_eq!(note.rule_id, RULE_ENDPOINT_CALLER_CHECK);
    assert!(note.entry.is_some());
    assert!(note.reason.as_str().contains(why), "{}", note.reason);
    assert!(note.reason.as_str().contains(FN_FILE), "{}", note.reason);
}

#[test]
fn endpoints_the_map_has_not_traced_are_a_coverage_note_not_a_pass() {
    // Today's map: no extractor fills the endpoints yet, so every call is "not extracted".
    let report = run(vec![call("web/app/api/ask/route.ts", 12)], &[]);
    assert!(report.violations.is_empty());
    assert_eq!(report.coverage_notes.len(), 1, "{report:?}");
    assert!(
        report.coverage_notes[0]
            .reason
            .as_str()
            .contains(NOT_EXTRACTED),
        "{}",
        report.coverage_notes[0].reason
    );

    // A partial list: the checked endpoint seen is not the whole answer.
    let mut site = edge_call(Fact::determined(true));
    site.context.entrypoint = Traced::partial(
        site.context.entrypoint.items.clone(),
        reason("a router built at run time was not followed"),
    );
    let report = run(vec![site], &[]);
    assert!(report.violations.is_empty());
    assert_eq!(report.coverage_notes.len(), 1, "{report:?}");
    assert!(report.coverage_notes[0]
        .reason
        .as_str()
        .contains("a router built at run time was not followed"));
}

#[test]
fn a_shared_helper_is_reported_once_for_each_unchecked_endpoint_only() {
    let mut site = call("web/src/lib/ask.ts", 20);
    site.context.entrypoint = complete(vec![
        endpoint(
            EntrypointKind::HttpRoute,
            "web/app/api/admin/route.ts",
            5,
            Fact::determined(true),
        ),
        endpoint(
            EntrypointKind::HttpRoute,
            "web/app/api/public/route.ts",
            7,
            Fact::determined(false),
        ),
    ]);
    let report = run(vec![site], &[]);
    let at: Vec<(&str, usize)> = report
        .violations
        .iter()
        .map(|v| (v.file.as_str(), v.line))
        .collect();
    assert_eq!(at, vec![("web/app/api/public/route.ts", 7)]);
}

#[test]
fn browser_code_and_calls_no_endpoint_reaches_are_not_this_rule() {
    // A browser call is #371's: it has no endpoint of its own.
    let mut browser = call("web/src/components/Ask.tsx", 8);
    browser.context.runtime = Fact::determined(Runtime::Browser);
    // A batch job: the map shows no endpoint reaches it.
    let mut job = call("scripts/nightly.ts", 4);
    job.context.runtime = Fact::determined(Runtime::Worker);
    job.context.entrypoint = complete(Vec::new());
    let report = run(vec![browser, job], &[]);
    assert_eq!(report, AiCheckReport::default());
}

/// #726 and #382 split one question: an unauthenticated endpoint is this rule's (high); an
/// authenticated but unbounded one is #382's, so this rule stays quiet on it however few
/// limits the call has.
#[test]
fn an_authenticated_but_unbounded_endpoint_is_left_to_the_bounded_use_rule() {
    let mut site = edge_call(Fact::determined(true));
    site.limits.output_cap = Fact::determined(Setting::NotSet);
    site.limits.timeout = Fact::determined(Setting::NotSet);
    let report = run(vec![site.clone()], &[]);
    assert_eq!(report, AiCheckReport::default());

    let entry = &site.context.entrypoint.items[0];
    assert!(!leaves_caller_unchecked(entry));
    let mut open = entry.clone();
    open.caller_check = Fact::determined(false);
    assert!(leaves_caller_unchecked(&open));
    open.caller_check = Fact::not_determined(reason("not settled"));
    assert!(
        !leaves_caller_unchecked(&open),
        "a note is not a report, so #382 still owns the endpoint's limit"
    );
}

/// The Supabase rule reports the switched-off JWT setting in the config. This rule reports the
/// model use it opens, and its text names that rule instead of reading as a second, unrelated
/// problem (the #371 precedent).
#[test]
fn a_switched_off_jwt_check_in_the_config_is_named_as_the_supabase_rules_finding() {
    let config = "[functions.greeting]\nverify_jwt = true\n\n[functions.ask]\n# public demo\nverify_jwt = false # off\n";
    let report = run(
        vec![edge_call(Fact::determined(false))],
        &[("supabase/config.toml", config), (FN_FILE, "")],
    );
    assert_eq!(report.violations.len(), 1);
    assert!(
        report.violations[0]
            .message
            .contains("SUPABASE-AUTH-EDGE-JWT-1"),
        "{}",
        report.violations[0].message
    );

    // The setting on another function, or no config, does not name it.
    for config in [
        "[functions.ask]\nverify_jwt = true\n[functions.other]\nverify_jwt = false\n",
        "",
    ] {
        let report = run(
            vec![edge_call(Fact::determined(false))],
            &[("supabase/config.toml", config)],
        );
        assert!(
            !report.violations[0]
                .message
                .contains("SUPABASE-AUTH-EDGE-JWT-1"),
            "{config}: {}",
            report.violations[0].message
        );
    }

    // A quoted function name in a monorepo package's own config.
    let mut site = edge_call(Fact::determined(false));
    let nested = "apps/api/supabase/functions/ask-v2/index.ts";
    site.context.entrypoint.items[0].at.file = crate::ai_app::map_fixtures::path(nested);
    let report = run(
        vec![site],
        &[(
            "apps/api/supabase/config.toml",
            "[functions.\"ask-v2\"]\nverify_jwt=false\n",
        )],
    );
    assert!(
        report.violations[0]
            .message
            .contains("SUPABASE-AUTH-EDGE-JWT-1"),
        "{}",
        report.violations[0].message
    );
}

#[test]
fn the_text_a_client_reads_follows_the_rule_text_style() {
    let mut sites = vec![edge_call(Fact::determined(false))];
    sites.push({
        let mut s = call("web/app/api/ask/route.ts", 12);
        s.context.entrypoint = Traced::partial(Vec::new(), reason("not followed"));
        s
    });
    let report = run(
        sites,
        &[(
            "supabase/config.toml",
            "[functions.ask]\nverify_jwt = false\n",
        )],
    );
    let texts: Vec<&str> = report
        .violations
        .iter()
        .map(|v| v.message.as_str())
        .chain(report.coverage_notes.iter().map(|n| n.reason.as_str()))
        .collect();
    assert_eq!(texts.len(), 2);
    for text in texts {
        assert!(!text.contains('\u{2014}'), "no em dash: {text}");
        assert!(!text.contains(", and "), "no serial comma: {text}");
        assert!(!text.to_lowercase().contains("camerata"), "{text}");
        assert!(!text.to_lowercase().contains("scan"), "{text}");
        assert!(!text.to_lowercase().contains("complian"), "{text}");
    }
}

//! Test 1: stack detection gives the app every domain the page relies on, through the real
//! phase-one entry point (`onboard::scan_repos`), with no model call. The proposal that follows
//! suggests every site check for the app, so each is on by default.

use super::key::{site_check_rules, sources, staged_app, SPEC};
use camerata_server::onboard::{self, propose::domains_for_stack, scope::ScanScope};

/// The domains #853 names for React plus `@supabase/`, and `ai-app` for the browser provider
/// check (armed by the app's model provider call). The `supabase:*` part is every Supabase
/// domain of the rule library. `universal` is not among them: stack detection never returns it,
/// because the proposal binds every universal rule to every repository whatever its stack
/// ([`every_site_check_is_suggested_for_the_app_and_on_by_default`] holds that for the universal
/// site check).
const DOMAINS: [&str; 14] = [
    "supabase:auth",
    "supabase:database-functions",
    "supabase:exposure",
    "supabase:realtime",
    "supabase:rls",
    "supabase:secrets",
    "supabase:storage",
    "javascript:react",
    "javascript:typescript",
    "fullstack",
    "ui",
    "api-layer",
    "permissions",
    "ai-app",
];

async fn phase_one() -> onboard::ScanReport {
    let dir = staged_app();
    onboard::scan_repos(&sources(dir.path()), Vec::new(), &ScanScope::default()).await
}

#[tokio::test]
async fn the_app_gets_every_domain_the_page_relies_on() {
    let report = phase_one().await;
    assert_eq!(report.stacks.len(), 1, "{:?}", report.message);
    let stack = &report.stacks[0];
    assert_eq!(stack.repo, SPEC);
    for framework in ["React", "Supabase", "AI app"] {
        assert!(
            stack.frameworks.iter().any(|f| f == framework),
            "{framework} not detected: {stack:?}"
        );
    }
    let domains = domains_for_stack(stack);
    let missing: Vec<&str> = DOMAINS
        .into_iter()
        .filter(|d| !domains.iter().any(|got| got == d))
        .collect();
    assert!(
        missing.is_empty(),
        "missing domains {missing:?}: {domains:?}"
    );
}

/// The Supabase list above is the library's whole `supabase:*` family, so a Supabase domain
/// added to the library is added to the proof too.
#[tokio::test]
async fn the_supabase_domains_are_the_librarys_whole_family() {
    let (corpus, errors) =
        camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
    assert!(errors.is_empty(), "the rule library loads: {errors:?}");
    let mut library: Vec<String> = corpus
        .iter()
        .map(|r| r.domain.clone())
        .filter(|d| d.starts_with("supabase:"))
        .collect();
    library.sort();
    library.dedup();
    let listed: Vec<String> = DOMAINS
        .iter()
        .filter(|d| d.starts_with("supabase:"))
        .map(|d| d.to_string())
        .collect();
    assert_eq!(library, listed);
}

/// Each site check is in the library with an adopted default, and the proposal for this app
/// suggests it, pre-checks it and binds it to the app: it runs unless the architect turns it off.
#[tokio::test]
async fn every_site_check_is_suggested_for_the_app_and_on_by_default() {
    let report = phase_one().await;
    let (corpus, errors) =
        camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
    assert!(errors.is_empty(), "the rule library loads: {errors:?}");
    for id in site_check_rules() {
        let id = id.as_str();
        let rule = corpus
            .get_by_id(id)
            .unwrap_or_else(|| panic!("{id} is not in the rule library"));
        assert!(
            rule.default_option.is_some(),
            "{id} ships no adopted default option"
        );
        let proposed = report
            .proposed_rules
            .iter()
            .find(|p| p.id == id)
            .unwrap_or_else(|| panic!("{id} is not proposed"));
        assert!(proposed.recommended, "{id} is not suggested for the app");
        assert!(
            proposed.is_auto_recommended,
            "{id} is not pre-checked for the app"
        );
        assert!(
            proposed.repos.iter().any(|r| r == SPEC),
            "{id} is not bound to the app: {:?}",
            proposed.repos
        );
    }
}

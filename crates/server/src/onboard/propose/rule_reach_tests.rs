//! Which language is handed which of the inspection's cross-language rules. A rule reaches a
//! language when a plain repository of that language is suggested the rule and the rule's
//! `applies_to` lets a source file of that language through. Every gap has its reason here.

use super::{detect_stack, domains_for_stack, propose_rules_from_library};

/// The language, one source file of it and the manifest of a plain repository.
const LANGUAGES: &[(&str, &str, &str, &str)] = &[
    ("JavaScript", "src/app.js", "package.json", "{}"),
    ("TypeScript", "src/app.ts", "package.json", "{}"),
    ("Python", "app/main.py", "requirements.txt", ""),
    ("C#", "src/Orders.cs", "Shop.csproj", "<Project />"),
    ("Go", "internal/orders.go", "go.mod", "module acme/svc\n"),
    (
        "Java",
        "src/main/java/Orders.java",
        "pom.xml",
        "<project />",
    ),
    ("Ruby", "app/orders.rb", "Gemfile", ""),
    ("Rust", "src/orders.rs", "Cargo.toml", "[package]\n"),
];

const RULES: &[&str] = &[
    "ARCH-SLOW-WORK-OUT-OF-REQUEST-1",
    "ARCH-ATOMIC-UPDATE-1",
    "ARCH-DB-CONNECTION-REUSE-1",
    "ARCH-EXTERNAL-EFFECT-RECORDED-1",
    "ARCH-INSTANCE-STATE-1",
    "ARCH-JOB-SAFE-RERUN-1",
    "ARCH-MESSAGE-BOTH-ENDS-1",
    "ARCH-MULTI-WRITE-ATOMIC-1",
    "ARCH-OPTIONAL-SERVICE-FAILURE-1",
    "ARCH-OUTBOUND-TIMEOUT-1",
    "ARCH-RETRY-BOUNDED-1",
    "ARCH-STATUS-TRANSITION-1",
    "ARCH-PARALLEL-INDEPENDENT-1",
    "ARCH-NO-BLOCKING-IN-ASYNC-1",
    "ARCH-FAILED-CALL-HANDLED-1",
    "ARCH-APP-DATABASE-AGREE-1",
    "ARCH-APP-SERVER-AGREE-1",
    "ARCH-DESTRUCTIVE-MIGRATION-1",
    "ARCH-SERVER-ENFORCED-RULES-1",
    "ARCH-CACHE-SCOPE-1",
    "ARCH-ERROR-REPORTING-1",
    "ARCH-EXTERNAL-SERVICE-ONE-PLACE-1",
    "ARCH-FILTER-IN-DATABASE-1",
    "ARCH-MAIN-PATH-COMPLETE-1",
    "ARCH-OUTBOUND-ADDRESS-CHECKED-1",
    "ARCH-PATH-STAYS-IN-FOLDER-1",
    "ARCH-PAYMENT-MATCHES-ORDER-1",
    "ARCH-PRIVILEGED-FIELD-WRITE-1",
    "ARCH-BOUNDED-WORK-1",
    "ARCH-CANCEL-ABANDONED-WORK-1",
    "ARCH-CONFIG-CHECKED-AT-START-1",
    "ARCH-GENERATED-CODE-1",
    "ARCH-GRACEFUL-SHUTDOWN-1",
    "ARCH-MISSING-VALUE-1",
    "ARCH-NO-IMPORT-CYCLES-1",
    "ARCH-NO-SURPRISE-MUTATION-1",
    "ARCH-NO-TEST-BRANCH-1",
    "ARCH-OBSERVABILITY-LOG-LEVELS-1",
    "ARCH-READ-NEEDED-COLUMNS-1",
    "ARCH-REQUEST-DATA-ISOLATION-1",
    "ARCH-REQUEST-LIMITS-1",
    "ARCH-TYPES-SAY-WHAT-1",
];

/// The rules a language is not handed, each with the reason.
const NOT_OFFERED: &[(&str, &str, &str)] = &[(
    "ARCH-NO-BLOCKING-IN-ASYNC-1",
    "Go",
    "the Go runtime runs other goroutines while one blocks",
)];

#[tokio::test]
async fn each_language_is_handed_the_cross_language_rules_or_the_table_says_why_not() {
    let (set, errors) = camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
    assert!(errors.is_empty(), "{errors:?}");
    let mut wrong = Vec::new();
    for (language, path, manifest, body) in LANGUAGES {
        let files = [
            (path.to_string(), String::new()),
            (manifest.to_string(), body.to_string()),
        ];
        let domains = domains_for_stack(&detect_stack("acme/app", &files));
        let proposed = propose_rules_from_library(&set, &[("acme/app".to_string(), domains)]);
        for id in RULES {
            let rule = set
                .iter()
                .find(|r| r.id.0 == *id)
                .unwrap_or_else(|| panic!("{id} is in the corpus"));
            let suggested = proposed.iter().any(|p| p.id == *id && p.recommended);
            let admitted = rule.applies_to.as_ref().is_none_or(|scope| {
                scope.paths.iter().any(|glob| {
                    camerata_checks::arch_checker::glob_match(
                        &glob.to_ascii_lowercase(),
                        &path.to_ascii_lowercase(),
                    )
                })
            });
            let excused = NOT_OFFERED
                .iter()
                .any(|(rule, lang, _)| rule == id && lang == language);
            if (suggested && admitted) == excused {
                wrong.push(format!(
                    "{language} {id}: suggested {suggested}, file admitted {admitted}"
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// One plain repository for each stack that lost a rule of its own to a merge (December 2026).
type Stack = (&'static str, &'static [(&'static str, &'static str)]);

const EXPRESS: Stack = (
    "src/routes/orders.js",
    &[("package.json", r#"{"dependencies":{"express":"4.19.0"}}"#)],
);
const NEST: Stack = (
    "src/orders.controller.ts",
    &[(
        "package.json",
        r#"{"dependencies":{"@nestjs/core":"10.0.0"}}"#,
    )],
);
const DJANGO: Stack = ("shop/views.py", &[("requirements.txt", "Django==5.1\n")]);
const FLASK: Stack = ("app/views.py", &[("requirements.txt", "Flask==3.0\n")]);
const PYTHON: Stack = ("app/main.py", &[("requirements.txt", "")]);
const JAVASCRIPT: Stack = ("src/app.js", &[("package.json", "{}")]);
const REACT: Stack = (
    "src/App.jsx",
    &[("package.json", r#"{"dependencies":{"react":"19.0.0"}}"#)],
);
const SUPABASE: Stack = (
    "supabase/migrations/0001_init.sql",
    &[("supabase/config.toml", "project_id = \"acme\"\n")],
);
const SQL: Stack = ("db/migrations/0001_init.sql", &[("package.json", "{}")]);

/// The merged rule and the stack whose repositories it was offered to.
const MERGED_REACH: &[(&str, Stack)] = &[
    ("ARCH-EXPLICIT-TX-1", JAVASCRIPT),
    ("ARCH-EXPLICIT-TX-1", PYTHON),
    ("ARCH-HANDLER-NO-DB-1", JAVASCRIPT),
    ("ARCH-HANDLER-NO-DB-1", PYTHON),
    ("ARCH-SERVER-CLIENT-PROJECTION-1", JAVASCRIPT),
    ("INTEGRATION-API-CONTRACT-1", JAVASCRIPT),
    ("INTEGRATION-AUTH-SEAM-1", JAVASCRIPT),
    ("INTEGRATION-EVENT-WIRING-1", JAVASCRIPT),
    ("JAVASCRIPT-EXPRESS-THIN-CONTROLLERS-1", EXPRESS),
    ("JAVASCRIPT-EXPRESS-VALIDATE-INPUT-1", EXPRESS),
    ("JAVASCRIPT-NEST-THIN-CONTROLLERS-DELEGATE-1", NEST),
    ("JAVASCRIPT-REACT-KEYED-LISTS-1", REACT),
    ("JAVASCRIPT-TESTING-AAA-STRUCTURE-1", JAVASCRIPT),
    ("JAVASCRIPT-TESTING-DETERMINISTIC-1", JAVASCRIPT),
    ("JAVASCRIPT-TESTING-NAMING-1", JAVASCRIPT),
    ("PYTHON-DJANGO-FAT-MODEL-SERVICE-1", DJANGO),
    ("PYTHON-DJANGO-FORMS-SERIALIZERS-VALIDATE-1", DJANGO),
    ("PYTHON-DJANGO-ORM-PARAMETERIZED-1", DJANGO),
    ("PYTHON-DJANGO-SELECT-RELATED-1", DJANGO),
    ("PYTHON-DJANGO-SETTINGS-FROM-ENV-1", DJANGO),
    ("PYTHON-FLASK-CONFIG-FROM-ENV-1", FLASK),
    ("PYTHON-FLASK-PARAMETERIZED-SQL-1", FLASK),
    ("PYTHON-FLASK-REQUEST-VALIDATION-1", FLASK),
    ("PYTHON-FLASK-SERVICE-LAYER-1", FLASK),
    ("PYTHON-ORM-EAGER-LOAD-1", PYTHON),
    ("PYTHON-PARAMETERIZED-SQL-1", PYTHON),
    ("PYTHON-SERVICE-LAYER-1", PYTHON),
    ("PYTHON-SETTINGS-FROM-ENV-1", PYTHON),
    ("PYTHON-TESTING-AAA-STRUCTURE-1", PYTHON),
    ("PYTHON-TESTING-NO-FLAKY-1", PYTHON),
    ("SQL-MONEY-FLOAT-1", SQL),
    ("SUPABASE-AUTH-REDIRECT-ALLOWLIST-1", SUPABASE),
    ("SUPABASE-RLS-DISABLED-NOT-RESTORED-1", SUPABASE),
    ("SUPABASE-RLS-POLICY-DISABLED-1", SUPABASE),
    ("TESTING-ONE-ASSERTION-PER-TEST-1", JAVASCRIPT),
    ("TESTING-ONE-ASSERTION-PER-TEST-1", PYTHON),
];

/// Merging two rules must not take a fault out of an inspection: a repository that was offered the
/// old rule is offered the rule that covers it now, on by default, for the same file.
#[tokio::test]
async fn a_stack_that_had_a_merged_rule_is_offered_the_rule_that_covers_it() {
    let (set, errors) = camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
    assert!(errors.is_empty(), "{errors:?}");
    for (old, _) in camerata_rules::merged_ids::MERGED {
        assert!(
            MERGED_REACH.iter().any(|(id, _)| id == old),
            "{old} needs a line in MERGED_REACH"
        );
    }
    let mut lost = Vec::new();
    for (old, (path, manifests)) in MERGED_REACH {
        let mut files = vec![(path.to_string(), String::new())];
        files.extend(
            manifests
                .iter()
                .map(|(p, body)| (p.to_string(), body.to_string())),
        );
        let domains = domains_for_stack(&detect_stack("acme/app", &files));
        let proposed = propose_rules_from_library(&set, &[("acme/app".to_string(), domains)]);
        let now = camerata_rules::merged_ids::current_id(old);
        let rule = set.get_by_id(now).expect("the covering rule is there");
        let on = proposed
            .iter()
            .any(|p| p.id == now && p.is_auto_recommended && !p.repos.is_empty());
        let admitted = rule.applies_to.as_ref().is_none_or(|scope| {
            scope.paths.iter().any(|glob| {
                camerata_checks::arch_checker::glob_match(
                    &glob.to_ascii_lowercase(),
                    &path.to_ascii_lowercase(),
                )
            })
        });
        if !on || !admitted {
            lost.push(format!(
                "{old} -> {now} for {path}: on by default {on}, file admitted {admitted}"
            ));
        }
    }
    assert!(lost.is_empty(), "{lost:#?}");
}

/// The rules on how a page behaves. They need a frontend framework.
const PAGE_RULES: &[&str] = &[
    "ARCH-CACHE-REFRESH-1",
    "ARCH-LOAD-IN-STEPS-1",
    "UI-DOUBLE-SUBMIT-1",
    "UI-OPTIMISTIC-UNDO-1",
    "UI-STALE-RESPONSE-1",
];

/// Only React takes its whole page off the screen when nothing catches an error.
const REACT_ONLY: &str = "UI-ERROR-BOUNDARY-1";

/// One page, the manifest of its app and whether the app uses React.
const PAGES: &[(&str, &str, bool)] = &[
    (
        "src/App.jsx",
        r#"{"dependencies":{"react":"19.0.0"}}"#,
        true,
    ),
    (
        "src/App.tsx",
        r#"{"dependencies":{"react":"19.0.0"}}"#,
        true,
    ),
    (
        "app/layout.tsx",
        r#"{"dependencies":{"next":"16.0.0","react":"19.0.0"}}"#,
        true,
    ),
    ("src/App.vue", r#"{"dependencies":{"vue":"3.5.0"}}"#, false),
    (
        "src/routes/+page.svelte",
        r#"{"dependencies":{"svelte":"5.0.0"}}"#,
        false,
    ),
];

#[tokio::test]
async fn a_repository_with_pages_is_offered_the_page_rules_and_a_plain_server_is_not() {
    let (set, errors) = camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
    assert!(errors.is_empty(), "{errors:?}");
    // On by default for the repository, and the rule's scope lets the file through.
    let handed = |id: &str, path: &str, manifest: (&str, &str)| {
        let files = [
            (path.to_string(), String::new()),
            (manifest.0.to_string(), manifest.1.to_string()),
        ];
        let domains = domains_for_stack(&detect_stack("acme/app", &files));
        let proposed = propose_rules_from_library(&set, &[("acme/app".to_string(), domains)]);
        let scope = &set.get_by_id(id).expect(id).applies_to;
        let admitted = scope.as_ref().is_none_or(|scope| {
            scope.paths.iter().any(|glob| {
                camerata_checks::arch_checker::glob_match(
                    &glob.to_ascii_lowercase(),
                    &path.to_ascii_lowercase(),
                )
            })
        });
        let on = proposed
            .iter()
            .any(|p| p.id == id && p.is_auto_recommended && !p.repos.is_empty());
        (on, admitted)
    };
    for (path, manifest, react) in PAGES {
        for id in PAGE_RULES {
            assert_eq!(
                handed(id, path, ("package.json", manifest)),
                (true, true),
                "{id} for {path}"
            );
        }
        let (on, admitted) = handed(REACT_ONLY, path, ("package.json", manifest));
        assert_eq!(on && admitted, *react, "{REACT_ONLY} for {path}");
    }
    for (path, manifest) in [
        ("src/app.js", ("package.json", "{}")),
        ("app/main.py", ("requirements.txt", "")),
    ] {
        for id in PAGE_RULES.iter().chain([&REACT_ONLY]) {
            assert!(!handed(id, path, manifest).0, "{id} for {path}");
        }
    }
}

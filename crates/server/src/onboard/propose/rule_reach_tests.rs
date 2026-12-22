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
    "ARCH-DESTRUCTIVE-MIGRATION-1",
    "ARCH-SERVER-ENFORCED-RULES-1",
];

/// The rules a language is not handed, each with the reason.
const NOT_OFFERED: &[(&str, &str, &str)] = &[
    (
        "ARCH-SLOW-WORK-OUT-OF-REQUEST-1",
        "Ruby",
        "its `applies_to` leaves Ruby files out, because on Rails RUBY-RAILS-BACKGROUND-JOBS-1 \
         reports it. A Ruby app without Rails gets neither",
    ),
    (
        "ARCH-NO-BLOCKING-IN-ASYNC-1",
        "Python",
        "PYTHON-NO-BLOCKING-IO-ASYNC-1 reports it",
    ),
    (
        "ARCH-NO-BLOCKING-IN-ASYNC-1",
        "Go",
        "the Go runtime runs other goroutines while one blocks",
    ),
];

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

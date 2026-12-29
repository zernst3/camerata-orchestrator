//! Every text of the rule library, printed for repositories of several stacks: no gap is left, no
//! framework is named that the repository does not use, and each text still reads as whole sentences.

use super::fix_fit::{names_unused, Stack};
use super::*;

const PLACE: &str = "src/orders.ts";

async fn corpus() -> camerata_rules::RuleSet {
    let (corpus, errors) =
        camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
    assert!(errors.is_empty(), "{errors:?}");
    corpus
}

/// Each text of the library with the id and the title of its rule, filled for a row that holds no
/// value for any token.
fn texts(corpus: &camerata_rules::RuleSet) -> Vec<(String, String)> {
    corpus
        .iter()
        .flat_map(|r| {
            r.options
                .iter()
                .filter_map(|o| o.remediation.as_deref())
                .filter(|text| !text.trim().is_empty())
                .map(|text| {
                    (
                        format!("{} {}", r.id.0, r.title),
                        fix_text::prepare(&instantiate_remediation(
                            text,
                            PLACE,
                            &Default::default(),
                        )),
                    )
                })
        })
        .collect()
}

const STACKS: &[&[&str]] = &[
    &[
        "TypeScript",
        "React",
        "Next.js",
        "Supabase",
        "GitHub Actions",
    ],
    &["JavaScript", "Vue", "Express", "Prisma"],
    &["Python", "Django"],
    &["Go"],
    &["Rust", "Axum"],
    &["Ruby", "Rails"],
    &["C#", "ASP.NET"],
    &["PHP", "Laravel"],
    &["Java", "Spring Boot"],
];

#[tokio::test]
async fn no_text_of_the_library_leaves_a_gap() {
    let corpus = corpus().await;
    let texts = texts(&corpus);
    assert!(texts.len() > 400, "{}", texts.len());
    for (rule, text) in &texts {
        assert!(leftover(text).is_none(), "{rule}: {text}");
        assert!(!text.contains("the affected resource"), "{rule}: {text}");
        for (at, _) in text.match_indices('<') {
            let token = text[at + 1..].split('>').next().unwrap_or_default();
            assert!(!is_placeholder_token(token), "{rule}: <{token}> in {text}");
        }
    }
}

#[tokio::test]
async fn the_advice_names_only_what_the_repository_uses_and_stays_whole() {
    let corpus = corpus().await;
    let texts = texts(&corpus);
    let count = |text: &str, c: char| text.matches(c).count();
    for labels in STACKS {
        let stack = Stack::of(labels.iter().copied());
        let mut cut = 0;
        for (rule, text) in &texts {
            let fitted = stack.fit(rule, text);
            let at = format!("{rule} for {labels:?}: {fitted}");
            assert!(!fitted.trim().is_empty(), "{at}");
            if fitted == *text {
                // Nothing to cut, or nothing else would be left of it.
                continue;
            }
            cut += 1;
            // What still names something unused is a whole sentence of the text: it says something
            // else too.
            for kept in fitted.split("\n\n").flat_map(fix_fit::sentences) {
                assert!(
                    names_unused(&stack, rule, kept).is_empty() || text.contains(kept),
                    "{kept:?} in {at}"
                );
            }
            assert_eq!(count(&fitted, '`') % 2, 0, "{at}");
            let open = |t: &str| count(t, '(') as i64 - count(t, ')') as i64;
            assert_eq!(open(&fitted), open(text), "{at}");
            for broken in [" ,", " .", "( ", ",,", ", .", ":.", ": .", "()."] {
                assert!(
                    !fitted.contains(broken) || text.contains(broken),
                    "{broken:?} in {at}"
                );
            }
            assert!(fitted.ends_with(['.', ')', '!', '`']), "{at}");
        }
        assert!(cut > 20, "{labels:?}: {cut}");
    }
}

/// The advice of a rule about a framework names it, whatever the detection found.
#[test]
fn a_rule_about_a_framework_keeps_its_framework() {
    let stack = Stack::of(["TypeScript"].into_iter());
    let text = "Add the check to the Django view.";
    assert_eq!(
        stack.fit("PYTHON-DJANGO-X-1 Django views check it", text),
        text
    );
}

#[test]
fn a_repository_nothing_was_detected_for_gets_the_whole_text() {
    let stack = Stack::of(std::iter::empty());
    let text = "Use the framework: `x` in Django or `y` in Flask.";
    assert_eq!(stack.fit("ARCH-X-1 A rule", text), text);
}

#[test]
fn a_text_file_is_no_code_to_change() {
    let at = |path: &str| {
        let f = Finding {
            path: path.to_string(),
            ..Finding::default()
        };
        fix_fit::for_row(
            &f,
            "SEC-X-1 No secrets",
            &format!("Store it. Change the code at {path} to read it from there."),
        )
    };
    let notes = at("BILLING_NOTES.md");
    assert!(!notes.contains("Change the code"), "{notes}");
    assert!(
        notes.contains("Take the value out of BILLING_NOTES.md"),
        "{notes}"
    );
    assert!(at("src/a.ts").contains("Change the code at src/a.ts"));
}

#[test]
fn a_command_gets_a_name_to_put_in_and_says_so_once() {
    let text = instantiate_remediation(
        "Write the entry beside `<privileged action>`. Run `git ls-remote https://github.com/<owner>/<repo>`.",
        PLACE,
        &Default::default(),
    );
    assert_eq!(
        text,
        "Write the entry beside the privileged action. Run `git ls-remote \
         https://github.com/your_owner/your_repo`. In the code above, put your own names where a \
         name starts with your_."
    );
}

/// The advice of the rule `id`, filled as [`texts`] fills it.
fn text_of(texts: &[(String, String)], id: &str) -> (String, String) {
    let one = texts
        .iter()
        .find(|(rule, _)| rule.split(' ').next() == Some(id));
    one.unwrap_or_else(|| panic!("no text of {id}")).clone()
}

/// A sentence that says something besides the foreign example stays: this one warns that a key
/// passes the policies, and names Prisma on the way.
#[tokio::test]
async fn a_warning_that_names_a_foreign_library_on_the_way_stays() {
    let texts = texts(&corpus().await);
    let stack = Stack::of(["TypeScript", "React", "Supabase"].into_iter());
    for id in ["ARCH-REPO-PER-AGGREGATE-1", "ARCH-STRICT-LAYERING-1"] {
        let (rule, text) = text_of(&texts, id);
        let fitted = stack.fit(&rule, &text);
        assert!(fitted.contains("with a secret key"), "{fitted}");
        assert!(fitted.contains("bypasses the policies"), "{fitted}");
    }
}

/// The item for the library in use stays when another one begins the sentence.
#[tokio::test]
async fn the_line_of_the_library_in_use_stays() {
    let texts = texts(&corpus().await);
    let (rule, text) = text_of(&texts, "ARCH-READ-NEEDED-COLUMNS-1");
    let stack = Stack::of(["TypeScript", "React", "Supabase"].into_iter());
    let fitted = stack.fit(&rule, &text);
    let line = "with Supabase the names of the columns in `select('id, title, created_at')`";
    assert!(fitted.contains(line), "{fitted}");
    // The list stays whole, so the sentence on the others still has its others.
    assert!(!fitted.contains("In Django, and in SQLAlchemy"), "{fitted}");
    assert!(
        fitted.contains("In the other libraries the field is missing."),
        "{fitted}"
    );
}

/// The detection misses things. What the row itself names is in use, in its text, its code or its
/// path.
#[tokio::test]
async fn a_name_in_the_row_counts_as_used() {
    let texts = texts(&corpus().await);
    let (rule, text) = text_of(&texts, "SQL-DB-NPLUSONE-1");
    let advice = |f: Finding| {
        let mut report = crate::release_gate::tests::scan_report();
        report.findings = vec![f];
        report.stacks = vec![serde_json::from_value(serde_json::json!({
            "repo": "", "languages": ["Python"], "frameworks": []
        }))
        .expect("a stack")];
        fix_fit::note_the_stack(&mut report);
        fix_fit::for_row(&report.findings[0], &rule, &text)
    };
    let named = Finding {
        detail: "The Django view asks once per order".to_string(),
        path: "shop/views.py".to_string(),
        ..Finding::default()
    };
    let in_code = Finding {
        snippet: "from django.db import models".to_string(),
        path: "shop/models.py".to_string(),
        ..Finding::default()
    };
    let in_the_path = Finding {
        path: "shop_django/views.py".to_string(),
        ..Finding::default()
    };
    for f in [named, in_code, in_the_path] {
        let said = advice(f);
        assert!(said.contains("`select_related`"), "{said}");
        assert!(!said.contains("joinedload"), "{said}");
    }
}

/// What speaks of the ones before it goes with them, and stays while one of them does.
#[test]
fn a_word_on_the_others_stays_only_beside_them() {
    let fit = |labels: &[&str], text: &str| Stack::of(labels.iter().copied()).fit("X-1 A", text);
    let text = "In Django the field loads later. In the other libraries the field is missing.";
    assert_eq!(fit(&["Ruby"], text), "The field is missing.");
    assert_eq!(fit(&["Django"], text), text);
}

/// Code that only another language has goes with the sentence it stands in.
#[tokio::test]
async fn a_typescript_app_gets_no_python_code() {
    let texts = texts(&corpus().await);
    let stack = Stack::of(["TypeScript", "React", "Supabase"].into_iter());
    for id in ["SQL-DB-NPLUSONE-1", "ARCH-OBSERVABILITY-LOG-LEVELS-1"] {
        let (rule, text) = text_of(&texts, id);
        let fitted = stack.fit(&rule, &text);
        for foreign in ["joinedload", "getLogger", "logger.exception"] {
            assert!(!fitted.contains(foreign), "{foreign} in {fitted}");
        }
    }
}

/// Only the tokens of the library are filled, and never after a letter: that is a type.
#[test]
fn a_type_and_an_element_are_no_gap() {
    let text = "Return `Promise<string>` or Map<name>, keep the <ul> and enter <table>.";
    assert_eq!(
        instantiate_remediation(text, PLACE, &Default::default()),
        "Return `Promise<string>` or Map<name>, keep the <ul> and enter the affected table."
    );
    assert!(leftover("It returns Promise<bucket>.").is_none());
}

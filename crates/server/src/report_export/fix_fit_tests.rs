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
            assert!(
                !is_placeholder_token_shape(token),
                "{rule}: <{token}> in {text}"
            );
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
            assert_eq!(
                names_unused(&stack, rule, &fitted),
                Vec::<&str>::new(),
                "{at}"
            );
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

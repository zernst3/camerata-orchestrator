//! The three rules on saved data (#1664): `ARCH-MULTI-WRITE-ATOMIC-1`, `ARCH-ATOMIC-UPDATE-1` and
//! `ARCH-STATUS-TRANSITION-1`.
//!
//! What is proven here: a repository with such code gets the rule by default, the finder is sent
//! the sentence that settles each case, and an answer about it reaches the report as one problem
//! under one rule. No model is called, so how well a real model judges the samples is NOT proven
//! here (that is the test apps' job, #1663).

use std::collections::{BTreeMap, BTreeSet};

use super::super::super::checklist::{self, Checklist};
use super::*;
use crate::onboard::propose::{detect_stack, domains_for_stack, propose_rules_from_library};
use crate::scan_routing::audit_rules;

const MULTI_WRITE: &str = "ARCH-MULTI-WRITE-ATOMIC-1";
const ATOMIC_UPDATE: &str = "ARCH-ATOMIC-UPDATE-1";
const STATUS_STEP: &str = "ARCH-STATUS-TRANSITION-1";
const NEW_RULES: [&str; 3] = [MULTI_WRITE, ATOMIC_UPDATE, STATUS_STEP];

macro_rules! bundle {
    ($name:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/data_kept_together/",
            $name
        ))
    };
}

/// A rule, its TypeScript and its Python samples, and for each case the words of the rule's text
/// that settle it (a "reported" line or a "not reported" line of the brief).
struct Samples {
    rule: &'static str,
    bundles: [&'static str; 2],
    settled_by: &'static [(&'static str, &'static str)],
}

const SAMPLES: [Samples; 3] = [
    Samples {
        rule: MULTI_WRITE,
        bundles: [bundle!("multi_write.ts.txt"), bundle!("multi_write.py.txt")],
        settled_by: &[
            ("separate-calls", "no transaction, no single database function and no step that repairs the rest"),
            ("supabase-calls", "several Supabase client calls in a row"),
            ("single-write", "a single write"),
            ("nested-write", "a nested write or a single save that the library runs in one transaction"),
            ("log-or-counter", "a second write that is only a log entry or a counter"),
            ("repair-step", "a repair step that really runs"),
        ("unrelated-writes", "writes that don't depend on each other"),
            ("passed-transaction", "handed to each call"),
            ("surrounding-transaction", "held in the surrounding context"),
            ("declared-transaction", "declared by a decorator or an annotation"),
        ],
    },
    Samples {
        rule: ATOMIC_UPDATE,
        bundles: [bundle!("atomic_update.ts.txt"), bundle!("atomic_update.py.txt")],
        settled_by: &[
            ("read-then-write", "reads such a value, decides in the app and writes the result in a separate step"),
            ("look-then-create", "looks whether a record exists and then creates it with no unique constraint behind it"),
            ("conditional-update", "one conditional update"),
            ("row-lock", "a row lock held from the read to the write"),
            ("version-check", "a version check in the write"),
            ("unique-constraint", "a unique constraint whose error is handled"),
            ("isolation-level", "a transaction at an isolation level that stops the conflict and is retried when it fails"),
            ("owner-field", "a field that only its owner edits, where the last change may win"),
        ],
    },
    Samples {
        rule: STATUS_STEP,
        bundles: [bundle!("status_transition.ts.txt"), bundle!("status_transition.py.txt")],
        settled_by: &[
            ("from-the-request", "a status written straight from the request"),
            ("several-places", "written from several places, with no check of the status it comes from"),
            ("two-values", "a status with two values and no order between them"),
            ("database-check", "a check in the database"),
            ("one-function", "one function that every change goes through"),
        ],
    },
];

type Files = Vec<(String, String)>;

/// Each case of a bundle with its planted and its right files.
fn cases(bundle: &str) -> BTreeMap<String, [Files; 2]> {
    let mut out: BTreeMap<String, [Files; 2]> = BTreeMap::new();
    // A header starts a line; `=== 0` inside the code does not.
    for part in format!("\n{bundle}").split("\n=== ").skip(1) {
        let (header, text) = part.split_once('\n').expect("a header line");
        let fields: Vec<&str> = header.split(" | ").map(str::trim).collect();
        let [case, side, path] = fields[..] else {
            panic!("a header holds case, side and path: {header}");
        };
        let side = match side {
            "planted" => 0,
            "right" => 1,
            other => panic!("unknown side {other}"),
        };
        out.entry(case.to_string()).or_default()[side]
            .push((path.to_string(), format!("{text}\n")));
    }
    out
}

async fn shipped() -> camerata_rules::RuleSet {
    let (corpus, errors) =
        camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
    assert!(errors.is_empty(), "{errors:?}");
    corpus
}

/// The rules an inspection of `files` arms with nothing changed by hand, as the finder gets them.
fn armed_by_default(corpus: &camerata_rules::RuleSet, files: &Files) -> Vec<AuditRule> {
    let domains = domains_for_stack(&detect_stack(REPO, files));
    let pairs: Vec<(String, String)> =
        propose_rules_from_library(corpus, &[(REPO.to_string(), domains)])
            .into_iter()
            .filter(|p| p.recommended && p.is_auto_recommended)
            .filter_map(|p| {
                let chosen = p.default_option.as_deref()?;
                let option = p.options.iter().find(|o| o.id == chosen)?;
                Some((p.id.clone(), option.directive.clone()))
            })
            .collect();
    audit_rules(&pairs, Some(corpus))
}

fn block_of(list: &Checklist, rule: &str) -> String {
    let text = list.render();
    let start = text
        .find(&format!("\n## {rule}: "))
        .unwrap_or_else(|| panic!("{rule} is not on the finder's checklist"));
    let rest = &text[start + 1..];
    let end = rest.find("\n## ").unwrap_or(rest.len());
    rest[..end].to_string()
}

/// The rules named, with the directive of the default option (the first one when a rule leaves the
/// choice open).
fn rules_named(corpus: &camerata_rules::RuleSet, ids: &[&str]) -> Vec<AuditRule> {
    let pairs: Vec<(String, String)> = ids
        .iter()
        .map(|id| {
            let rule = corpus.get_by_id(id).unwrap_or_else(|| panic!("{id} ships"));
            let option = rule.resolved_option(None).unwrap_or(&rule.options[0]);
            (id.to_string(), option.directive.clone())
        })
        .collect();
    audit_rules(&pairs, Some(corpus))
}

fn answer_problem(rule: &str) -> Value {
    json!({"rule": rule, "answer": "problems", "problems": [1]})
}

/// A scripted review of `files`: the reads, `problems`, `citations` and `answers`.
async fn review(
    corpus: &camerata_rules::RuleSet,
    rules: &[AuditRule],
    files: &Files,
    problems: Vec<Value>,
    citations: Vec<Value>,
    answers: Vec<Value>,
) -> FinderResult {
    let sizes: Vec<(&str, usize)> = files
        .iter()
        .map(|(path, text)| (path.as_str(), text.lines().count()))
        .collect();
    let agent = ScriptedAgent::new(full_script(&sizes, problems, citations, answers));
    run_with(&agent, files, rules, corpus, &options()).await
}

/// A problem at `line` of the first file, quoting that line, with a place in every further file
/// of the same language.
fn problem_in(files: &Files) -> Value {
    let (path, text) = &files[0];
    let (at, code) = text
        .lines()
        .enumerate()
        .filter(|(_, l)| {
            ["update", "insert", "create", "add(", "save(", "status ="]
                .iter()
                .any(|w| l.to_lowercase().contains(w))
        })
        .last()
        .unwrap_or_else(|| panic!("{path} has a write"));
    let mut p = problem(1, path, at + 1, "medium", code.trim());
    let ending = path.rsplit('.').next().unwrap();
    let places: Vec<Value> = files[1..]
        .iter()
        .filter(|(other, _)| other.ends_with(&format!(".{ending}")))
        .filter_map(|(other, text)| {
            let line = text.lines().position(|l| l.contains(".update"))? + 1;
            Some(json!({"path": other, "line": line, "end_line": line}))
        })
        .collect();
    p["places"] = Value::Array(places);
    p
}

#[test]
fn every_line_of_the_brief_has_a_planted_case_and_a_right_twin_in_both_languages() {
    for s in &SAMPLES {
        let expected: BTreeSet<&str> = s.settled_by.iter().map(|(case, _)| *case).collect();
        for bundle in s.bundles {
            let cases = cases(bundle);
            assert_eq!(
                cases.keys().map(String::as_str).collect::<BTreeSet<_>>(),
                expected,
                "{}",
                s.rule
            );
            for (case, [planted, right]) in &cases {
                assert!(!planted.is_empty() && !right.is_empty(), "{case}");
                assert_ne!(planted, right, "{case}: the twin differs");
                for (path, text) in planted.iter().chain(right) {
                    let shown = format!("{path}\n{text}")
                        .to_lowercase()
                        .replace("default", "");
                    for hint in [
                        "planted", "race", "atomic-", "fault", "arch-", "unsafe", "twin",
                    ] {
                        assert!(
                            !shown.contains(hint),
                            "{case}: {path} gives it away: {hint}"
                        );
                    }
                }
            }
        }
    }
}

#[tokio::test]
async fn the_finder_is_sent_the_words_that_settle_each_case_by_default() {
    let corpus = shipped().await;
    for s in &SAMPLES {
        for bundle in s.bundles {
            for (case, sides) in cases(bundle) {
                let (_, words) = s.settled_by.iter().find(|(c, _)| *c == case).unwrap();
                for files in &sides {
                    let armed = armed_by_default(&corpus, files);
                    let list = checklist::build(&armed, &corpus, files, true);
                    let block = block_of(&list, s.rule);
                    assert!(block.contains(words), "{case}: missing: {words}\n{block}");
                    assert!(
                        block.contains("the answer is \"not determined\""),
                        "{case}: what to do when the code does not settle it\n{block}"
                    );
                }
            }
        }
    }
}

#[tokio::test]
async fn a_planted_case_is_one_problem_under_its_rule_and_the_right_twin_is_none() {
    let corpus = shipped().await;
    for s in &SAMPLES {
        let rules = rules_named(&corpus, &[s.rule]);
        for bundle in s.bundles {
            for (case, [planted, right]) in cases(bundle) {
                let (rows, _, _, failed, _, _) = review(
                    &corpus,
                    &rules,
                    &planted,
                    vec![problem_in(&planted)],
                    vec![json!({"n": 1, "rule": s.rule})],
                    vec![answer_problem(s.rule)],
                )
                .await;
                assert!(failed.is_empty(), "{case}: {failed:?}");
                assert!(!rows.is_empty(), "{case}");
                assert!(rows.iter().all(|r| r.rule_id == s.rule), "{case}: {rows:?}");
                assert!(rows.iter().all(|r| !r.needs_review), "{case}: {rows:?}");
                assert_eq!(
                    one_row::fix_ids_of(rows, |_| true).len(),
                    1,
                    "{case}: one problem for one cause, with its places"
                );

                let (rows, _, _, failed, _, _) = review(
                    &corpus,
                    &rules,
                    &right,
                    vec![],
                    vec![],
                    vec![answer_clean(s.rule, &right[0].0, 1)],
                )
                .await;
                assert!(failed.is_empty(), "{case}: {failed:?}");
                assert!(
                    rows.is_empty(),
                    "{case}: the right twin is silent: {rows:?}"
                );
            }
        }
    }
}

#[tokio::test]
async fn a_case_the_code_does_not_settle_is_held_and_never_asserted() {
    let corpus = shipped().await;
    // The schema is not in the inspected code, so nobody can say whether a constraint is there.
    let ts = cases(SAMPLES[1].bundles[0]);
    let without_schema: Files = ts["look-then-create"][0][..1].to_vec();
    let mut p = problem_in(&without_schema);
    p["sure"] = json!("unsure");
    p["unsure_why"] = json!("The table's definition is not in the code.");
    let (rows, _, _, failed, _, _) = review(
        &corpus,
        &rules_named(&corpus, &[ATOMIC_UPDATE]),
        &without_schema,
        vec![p],
        vec![json!({"n": 1, "rule": ATOMIC_UPDATE})],
        vec![answer_problem(ATOMIC_UPDATE)],
    )
    .await;
    assert!(failed.is_empty(), "{failed:?}");
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert!(rows[0].needs_review, "held for a person, not asserted");
}

/// Each older rule the brief names, the new rule it overlaps, the words that send the finder to
/// the older one and a made-up file of its stack.
const OVERLAPS: [(&str, &str, &str, &str, &str); 6] = [
    (
        "GO-GORM-TRANSACTIONS-MULTI-WRITE-1",
        MULTI_WRITE,
        "GORM",
        "internal/orders/create.go",
        "package orders\n\nfunc Create(db *gorm.DB, o *Order, items []Item) error {\n\tif err := db.Create(o).Error; err != nil {\n\t\treturn err\n\t}\n\treturn db.Create(&items).Error\n}\n",
    ),
    (
        "RUST-SQLX-TRANSACTIONS-MULTI-WRITE-1",
        MULTI_WRITE,
        "sqlx",
        "src/orders.rs",
        "pub async fn create(pool: &PgPool, o: &Order) -> sqlx::Result<()> {\n    sqlx::query(\"insert into orders values ($1)\").bind(o.id).execute(pool).await?;\n    sqlx::query(\"insert into items values ($1)\").bind(o.id).execute(pool).await?;\n    Ok(())\n}\n",
    ),
    (
        "RUST-SEAORM-INTRA-AGGREGATE-TX-1",
        MULTI_WRITE,
        "SeaORM",
        "src/orders.rs",
        "pub async fn create(db: &DatabaseConnection, o: order::ActiveModel, i: item::ActiveModel) -> Result<(), DbErr> {\n    o.insert(db).await?;\n    i.insert(db).await?;\n    Ok(())\n}\n",
    ),
    (
        "CSHARP-EFCORE-EXPLICIT-TRANSACTIONS-1",
        MULTI_WRITE,
        "Entity Framework Core",
        "src/Orders/CreateOrder.cs",
        "public async Task Create(Order order, Item item)\n{\n    _db.Orders.Add(order);\n    await _db.SaveChangesAsync();\n    _db.Items.Add(item);\n    await _db.SaveChangesAsync();\n}\n",
    ),
    (
        "JAVA-SPRING-TRANSACTIONAL-SERVICE-LAYER-1",
        MULTI_WRITE,
        "Spring",
        "src/main/java/acme/OrderService.java",
        "@Service\nclass OrderService {\n    void create(Order order, Item item) {\n        orders.save(order);\n        items.save(item);\n    }\n}\n",
    ),
    (
        "ARCH-WEBHOOK-EVENT-DEDUP-1",
        ATOMIC_UPDATE,
        "payment provider's event that is delivered twice",
        "src/webhooks/payments.ts",
        "export async function onPaid(event: PaymentEvent) {\n  const seen = await db.event.findFirst({ where: { eventId: event.id } });\n  if (seen) return;\n  await db.event.create({ data: { eventId: event.id } });\n  await addCredits(event);\n}\n",
    ),
];

#[tokio::test]
async fn where_an_older_rule_covers_the_place_only_the_older_rule_reports() {
    let corpus = shipped().await;
    for (older, newer, words, path, text) in OVERLAPS {
        let files: Files = vec![(path.to_string(), text.to_string())];
        let rules = rules_named(&corpus, &[older, newer]);
        let block = block_of(&checklist::build(&rules, &corpus, &files, true), newer);
        assert!(
            block.contains(words),
            "{newer} leaves {older} its places\n{block}"
        );

        // A model that still cites both rules, in either order, and counts the place under the
        // violating option of both.
        for cited in [[older, newer], [newer, older]] {
            let line = text.lines().count() - 1;
            let code = text.lines().nth(line - 1).unwrap().trim();
            let answer = |id: &str| {
                let bad: Vec<Value> = corpus
                    .get_by_id(id)
                    .unwrap()
                    .options
                    .iter()
                    .filter(|o| o.violates)
                    .take(1)
                    .map(|o| json!({"id": o.id, "count": 1, "places": [format!("{path}:{line}")]}))
                    .collect();
                json!({"rule": id, "answer": "problems", "problems": [1], "options": bad})
            };
            let (rows, _, _, failed, _, _) = review(
                &corpus,
                &rules,
                &files,
                vec![problem(1, path, line, "high", code)],
                cited.iter().map(|r| json!({"n": 1, "rule": r})).collect(),
                cited.iter().map(|r| answer(r)).collect(),
            )
            .await;
            assert!(failed.is_empty(), "{older}: {failed:?}");
            let ids: Vec<&str> = rows.iter().map(|r| r.rule_id.as_str()).collect();
            assert_eq!(ids, vec![older], "only the older rule reports: {rows:#?}");
        }
    }
}

#[tokio::test]
async fn a_place_only_the_new_rule_was_cited_for_is_not_lost_in_an_older_rules_stack() {
    let corpus = shipped().await;
    for (older, newer, _, path, text) in OVERLAPS {
        let files: Files = vec![(path.to_string(), text.to_string())];
        let line = text.lines().count() - 1;
        let code = text.lines().nth(line - 1).unwrap().trim();
        let (rows, _, _, failed, _, _) = review(
            &corpus,
            &rules_named(&corpus, &[older, newer]),
            &files,
            vec![problem(1, path, line, "high", code)],
            vec![json!({"n": 1, "rule": newer})],
            vec![answer_problem(newer), answer_clean(older, path, 1)],
        )
        .await;
        assert!(failed.is_empty(), "{older}: {failed:?}");
        assert_eq!(rows.len(), 1, "{rows:?}");
        assert_eq!(rows[0].rule_id, newer);
    }
}

/// The checklist is sent with every part, so its length is paid for again and again: at 13
/// repositories a long rule is read hundreds of times.
#[tokio::test]
async fn the_three_rules_stay_short_enough_to_send_with_every_part() {
    let corpus = shipped().await;
    let files: Files = vec![("src/a.ts".into(), "export {};\n".into())];
    let list = checklist::build(&rules_named(&corpus, &NEW_RULES), &corpus, &files, true);
    let size: usize = NEW_RULES.iter().map(|r| block_of(&list, r).len()).sum();
    assert!(size <= 7_500, "{size} characters");
}

//! When a finding may be rated lower, and what its text says once a question is settled.

use serde_json::{json, Value};

use super::super::record::Traced;
use super::support::*;
use crate::ai_audit::agent_finder::reply::FINDER_WHY_CAPTURE;
use crate::cost_cap::RunControls;
use crate::onboard::Finding;

const RULE: &str = "NO-FREE-PATH-1";
const SAYS: &str = "A path from outside is critical without a login and high otherwise. \
                    A value that is taken without a look at it is medium or low. \
                    Look at every place that takes a path from a caller. \
                    Keep the number of open places low.";
const LEFT: &str = "A value that is taken without a look at it is medium or low.";

fn library() -> camerata_rules::RuleSet {
    library_that(SAYS)
}

fn library_that(says: &str) -> camerata_rules::RuleSet {
    let mut rule = camerata_rules::bare_rule(RULE, "test");
    rule.options = vec![camerata_rules::RuleOption {
        id: "look".to_string(),
        label: "Look at it".to_string(),
        directive: says.to_string(),
        why: String::new(),
        remediation: None,
        finding_headline: None,
        finding_detail: None,
        escalation: None,
        effort: None,
        violates: false,
    }];
    rule.default_option = Some("look".to_string());
    let mut library = camerata_rules::RuleSet::default();
    library.push(rule);
    library
}

const EMPTY: &str = "src/jobs/empty.ts";
const READS: &str = "export async function emptyFolder(id: string) {
  const { data } = await db.from('orders').select('order_number').eq('id', id).single();
  await storage.empty(`orders/${data.order_number}`);
}
";
const WRITES: &str = "export async function POST(req: Request) {
  const body = await req.json();
  await db.from('orders').insert({ order_number: body.orderNumber });
}
";
const START: &str = "db/migrations/1_start.sql";
const UUID: &str = "create table orders (
  id bigint primary key,
  order_number uuid not null
);
";
const FILES: Files<'_> = &[(EMPTY, READS), ("src/orders.ts", WRITES), (START, UUID)];
const EFFECT: &str = "a user can have the folder of somebody else emptied";
const DOUBT: &str = "Where the order number is written is not in this part.";

pub fn high_row() -> Finding {
    let mut row = open_at(EMPTY, 3, DOUBT);
    row.rule_id = RULE.to_string();
    row.severity = "high".to_string();
    row.detail = format!(
        "The job empties a folder named after stored text \u{2014} The number is taken as it is \
         stored. With two dots in it {EFFECT}. {DOUBT}"
    );
    let why = format!("The number is taken as it is, and who writes it could not be seen. {DOUBT}");
    row.captures.insert(FINDER_WHY_CAPTURE.to_string(), why);
    row
}

/// The column takes only a uuid, so nothing a user writes becomes a path.
fn behind_the_column(severity: &str) -> Value {
    let mut writer = supplier("1-shop/src/orders.ts", 3, "body.orderNumber", "outside");
    writer["between"] = json!([{ "kind": "column", "path": format!("1-shop/{START}"), "line": 3,
                                 "quote": "order_number uuid not null" }]);
    let by = json!([{ "kind": "table", "name": "orders" }]);
    let why = "anybody can send any number";
    let answer = with(fault(&[writer], severity), "why", json!(why));
    with(answer, "reached_by", by)
}

fn rating() -> Value {
    json!({
        "effect": EFFECT,
        "disproved_by": { "path": format!("1-shop/{START}"), "line": 3,
                          "quote": "order_number uuid not null" },
        "left": "the job still trusts the column to stay as it is",
        "rule_says": LEFT,
    })
}

async fn after(files: Files<'_>, answer: Value) -> After {
    let library = library();
    let controls = RunControls::default();
    let (repos, rows) = ([(SHOP, files)], vec![high_row()]);
    run_with(&repos, rows, says(&[answer]), controls, Some(&library), 0.0).await
}

#[tokio::test]
async fn a_rule_that_names_no_severity_lowers_nothing() {
    let says = "Look at every place that takes a path from a caller.";
    let library = library_that(says);
    let mut rating = rating();
    rating["rule_says"] = json!(says);
    let answer = with(behind_the_column("low"), "rating", rating);
    let repos = [(SHOP, FILES)];
    let controls = RunControls::default();
    let agent = super::support::says(&[answer]);
    let after = run_with(
        &repos,
        vec![high_row()],
        agent,
        controls,
        Some(&library),
        0.0,
    )
    .await;
    assert_eq!(after.findings[0].severity, "high", "{:?}", after.lines);
    assert!(after.findings[0].detail.contains(EFFECT));
}

/// A finding that is rated lower with everything that takes.
pub async fn a_lower_one() -> After {
    after(FILES, with(behind_the_column("low"), "rating", rating())).await
}

#[tokio::test]
async fn a_rating_falls_when_the_effect_it_rests_on_is_disproved() {
    let after = a_lower_one().await;
    let row = &after.findings[0];
    assert_eq!(row.severity, "low", "{:?}", after.lines);
    // What was disproved, and what was only a doubt, is gone from the text and kept beside it.
    assert!(!row.detail.contains("somebody else"), "{}", row.detail);
    assert!(!row.detail.contains("not in this part"), "{}", row.detail);
    assert!(row.detail.contains("as it is stored."), "{}", row.detail);
    let end = "The job still trusts the column to stay as it is.";
    assert!(row.detail.ends_with(end), "{}", row.detail);
    assert_eq!(
        row.captures[FINDER_WHY_CAPTURE],
        "The number is taken as it is, and who writes it could not be seen."
    );
    let traced = Traced::of(row).unwrap();
    assert_eq!(
        traced.text_before.as_deref(),
        Some(high_row().detail.as_str())
    );
    let lowered = traced.lowered.unwrap();
    assert_eq!((lowered.path.as_str(), lowered.line), (START, 3));
    assert_eq!(lowered.rule_says, LEFT);
}

#[tokio::test]
async fn a_rating_stays_when_any_part_of_the_proof_is_missing() {
    let changed = |key: &str, value: Value| {
        let mut rating = rating();
        rating[key] = value;
        with(behind_the_column("low"), "rating", rating)
    };
    let nowhere =
        json!({ "path": format!("1-shop/{START}"), "line": 3, "quote": "order_number int" });
    let of_the_rule = "A path from outside is critical without a login and high otherwise.";
    for (what, answer) in [
        // Only the doubt was cleared: the missing look at the value stays a fault.
        ("no word on the effect", behind_the_column("low")),
        (
            "an effect of its own",
            changed("effect", json!("a user can read every order there is")),
        ),
        ("the doubt as the effect", changed("effect", json!(DOUBT))),
        (
            "a quote that is not there",
            changed("disproved_by", nowhere),
        ),
        ("nothing left", changed("left", json!(""))),
        (
            "a sentence that only has the word",
            changed("rule_says", json!("Keep the number of open places low.")),
        ),
        (
            "no words of the rule",
            changed("rule_says", json!("Such a value is always low.")),
        ),
        (
            "words for another rating",
            changed("rule_says", json!(of_the_rule)),
        ),
        (
            "words for no rating",
            changed(
                "rule_says",
                json!("Look at every place that takes a path from a caller."),
            ),
        ),
    ] {
        let after = after(FILES, answer).await;
        let row = &after.findings[0];
        assert_eq!(row.severity, "high", "{what}");
        // The fault itself is confirmed.
        let traced = Traced::of(row).unwrap_or_else(|| panic!("{what}: {:?}", after.lines));
        assert!(traced.keeps_rating.is_some(), "{what}");
        assert!(row.detail.contains(EFFECT), "{what}: {}", row.detail);
        assert!(!row.detail.contains("not in this part"), "{what}");
    }
}

#[tokio::test]
async fn a_headline_that_says_the_effect_needs_a_new_one() {
    let mut row = high_row();
    row.detail = format!("Any {EFFECT} \u{2014} The number is taken as it is stored.");
    let library = library();
    let of = |rating: Value| {
        let answer = with(behind_the_column("low"), "rating", rating);
        let (row, library) = (row.clone(), &library);
        async move {
            let controls = RunControls::default();
            let repos = [(SHOP, FILES)];
            run_with(
                &repos,
                vec![row],
                says(&[answer]),
                controls,
                Some(library),
                0.0,
            )
            .await
        }
    };
    let kept = of(rating()).await;
    assert_eq!(kept.findings[0].severity, "high");
    let mut titled = rating();
    titled["title"] = json!("The job trusts a stored number.");
    let lowered = of(titled).await;
    let row = &lowered.findings[0];
    assert_eq!(row.severity, "low", "{:?}", lowered.lines);
    let start = "The job trusts a stored number \u{2014} The number is taken";
    assert!(row.detail.starts_with(start), "{}", row.detail);
}

#[tokio::test]
async fn a_doubt_lowers_no_rating() {
    let low = || with(behind_the_column("low"), "rating", rating());
    let later = "alter table orders alter column order_number type text;\n";
    let other =
        "export const a = (req) => db.from('orders').upsert({ order_number: req.body.n });\n";
    let mut more = FILES.to_vec();
    more.push(("db/migrations/2_later.sql", later));
    more.push(("src/again.ts", other));
    let mut request = low();
    let read = supplier("1-shop/src/orders.ts", 3, "body.orderNumber", "app");
    request["suppliers"] = json!([read]);
    for (what, files, answer) in [
        (
            "others can send it",
            FILES,
            with(low(), "others_can_send", json!("yes")),
        ),
        (
            "others may send it",
            FILES,
            with(low(), "others_can_send", json!("unknown")),
        ),
        ("a later change and another writer", more.as_slice(), low()),
        ("a request said to be the app", FILES, request),
    ] {
        let after = after(files, answer).await;
        assert_eq!(after.findings, [high_row()], "{what}: {:?}", after.lines);
    }
}

#[tokio::test]
async fn a_rating_nobody_looked_at_is_asked_about_once_and_keeps_nothing_open() {
    let agent = says(&[behind_the_column("high")]);
    let asked = agent.clone();
    let library = library();
    let controls = RunControls::default();
    let (repos, rows) = ([(SHOP, FILES)], vec![high_row()]);
    let after = run_with(&repos, rows, agent, controls, Some(&library), 0.0).await;
    assert_eq!(after.findings[0].severity, "high");
    assert!(
        Traced::of(&after.findings[0]).is_some(),
        "{:?}",
        after.lines
    );
    let asked = asked.messages().join("");
    assert!(asked.contains("the finding stays high"), "{asked}");
    // The sheet has the rule sentence by sentence, to copy from.
    let once = asked.matches("does not").count();
    assert!(once > 0);
}

#[tokio::test]
async fn an_answer_takes_no_sentence_of_the_problem_away() {
    let mut answer = behind_the_column("high");
    // A key of an earlier form of the answer, which took sentences out.
    answer["outdated"] = json!(["The number is taken as it is stored."]);
    let after = after(FILES, answer).await;
    let row = &after.findings[0];
    assert!(row.detail.contains("as it is stored"), "{}", row.detail);
    assert!(row.detail.contains(EFFECT), "{}", row.detail);
    let new = "Anybody can send any number.";
    assert!(row.detail.ends_with(new), "{}", row.detail);
    let before = Traced::of(row).unwrap().text_before;
    assert_eq!(before.as_deref(), Some(high_row().detail.as_str()));
}

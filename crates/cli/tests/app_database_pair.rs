//! An app and its database, compared in a whole inspection with no model (#1776): the review agents
//! find nothing, so every row under the rule comes from the comparison. The app has six faults, a
//! renamed, a dropped and a missing column, a missing table, a wrong and a missing argument, and
//! each is one row. Its twin has the correct forms and is silent.
#![allow(clippy::unwrap_used)]

mod arch_proof_kit;
mod rehearsal;

use std::path::{Path, PathBuf};
use std::time::Duration;

use arch_proof_kit::{play_compared, Compared, Played};
use camerata_api_types::app_database::{AppDatabase, Comparison};
use serde_json::{json, Value};

const RULE: &str = "ARCH-APP-DATABASE-AGREE-1";
const START: &str = "supabase/migrations/20260105090000_start.sql";
const HAND_OVER: &str = "supabase/migrations/20260119090000_hand_over.sql";
const SHIPPED: &str = "supabase/migrations/20260202090000_shipped.sql";

fn apps() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/app-database")
}

/// The table or function of a query, its names, the lines of the schema, and the reason.
type Fault = (
    &'static str,
    &'static [&'static str],
    Option<(&'static str, usize, usize)>,
    &'static str,
);

/// What a reviewer that reads the code writes about each fault, in the order of the questions.
fn answers() -> Vec<Value> {
    let all: [Fault; 6] = [
        (
            "depots",
            &["id", "name"],
            None,
            "no migration makes a table depots",
        ),
        (
            "hand_over",
            &["p_parcel", "p_courier", "p_note"],
            Some((HAND_OVER, 1, 6)),
            "the function takes p_parcel and p_courier and no p_note",
        ),
        (
            "hand_over",
            &["p_parcel"],
            Some((HAND_OVER, 1, 6)),
            "p_courier has no default and the call leaves it out",
        ),
        (
            "parcels",
            &["id", "receiver", "sent_at", "created_at"],
            Some((SHIPPED, 1, 1)),
            "the last migration renames sent_at to shipped_at",
        ),
        (
            "parcels",
            &["id", "receiver", "gate_code"],
            Some((SHIPPED, 2, 2)),
            "the last migration drops gate_code",
        ),
        (
            "parcels",
            &["receiver", "weight"],
            Some((START, 6, 13)),
            "no migration gives parcels a column weight",
        ),
    ];
    let one = |(n, (of, names, schema, why)): (usize, Fault)| {
        let schema = schema.map(|(path, line, end_line)| {
            json!({ "path": format!("1-acme-parcels/{path}"), "line": line, "end_line": end_line })
        });
        json!({
            "n": n + 1, "query": { "of": of, "names": names, "all": true }, "schema": schema,
            "answer": "differ", "why": why, "severity": "high",
        })
    };
    all.into_iter().enumerate().map(one).collect()
}

struct Saved {
    report: Value,
    done: Comparison,
}

/// The saved report of a played inspection of `app`.
async fn inspected(app: &str, compared: Compared) -> (Saved, Played) {
    let state = tempfile::tempdir().unwrap();
    let _guards = rehearsal::zero_token_env(state.path());
    let played = play_compared(&apps(), &[app], Vec::new(), compared).await;
    let report = std::fs::read_to_string(played.run.join("report.json")).unwrap();
    let report: Value = serde_json::from_str(&report).unwrap();
    let both: AppDatabase = serde_json::from_value(report["app_database"].clone()).unwrap();
    let done = both.comparison.unwrap().read().unwrap().clone();
    (Saved { report, done }, played)
}

#[test]
#[serial_test::serial(process_env)]
fn the_six_faults_are_six_rows() {
    rehearsal::on_a_big_stack(async move {
        let _span = camerata_server::run_health::OutageSpanGuard::set(Duration::ZERO);
        let flag = "CAMERATA_FEATURE_COMPARE_APP_AND_DATABASE";
        let _flag = camerata_test_env::EnvGuard::set(flag, "true");
        let words = [
            "depots",
            "p_note",
            "p_courier",
            "sent_at",
            "gate_code",
            "weight",
        ];
        let compared = Compared {
            database: answers(),
            database_names: words.map(str::to_string).into(),
            ..Compared::default()
        };
        let (app, _played) = inspected("acme-parcels", compared).await;
        let rows = app.report["findings"].as_array().unwrap().iter();
        let rows: Vec<&Value> = rows.filter(|f| f["rule_id"] == RULE).collect();
        let place = |of: &Value| (of["path"].to_string(), of["line"].as_u64());
        let mut places: Vec<_> = rows
            .iter()
            .map(|row| (place(row), place(&row["compared_with"])))
            .collect();
        places.sort();
        let at = |path: &str, line: u64| (format!("{path:?}"), Some(line));
        let none = ("null".to_string(), None);
        assert_eq!(
            places,
            [
                (at("lib/couriers.ts", 4), none),
                (at("lib/couriers.ts", 10), at(HAND_OVER, 1)),
                (at("lib/couriers.ts", 15), at(HAND_OVER, 1)),
                (at("lib/parcels.ts", 5), at(SHIPPED, 1)),
                (at("lib/parcels.ts", 15), at(SHIPPED, 2)),
                (at("lib/parcels.ts", 24), at(START, 6)),
            ],
            "{:#?} {:#?}",
            app.done,
            app.report["failed_passes"]
        );
        for row in &rows {
            let detail = row["detail"].as_str().unwrap();
            assert!(detail.contains("The live database may differ"), "{detail}");
        }
        let look = app.done.second_look.unwrap();
        assert_eq!((look.asked, look.left_open), (6, 0));
    });
}

/// The twin alone: nothing of the app with the faults ran before it.
#[test]
#[serial_test::serial(process_env)]
fn the_correct_twin_is_silent_on_its_own() {
    rehearsal::on_a_big_stack(async move {
        let _span = camerata_server::run_health::OutageSpanGuard::set(Duration::ZERO);
        let flag = "CAMERATA_FEATURE_COMPARE_APP_AND_DATABASE";
        let _flag = camerata_test_env::EnvGuard::set(flag, "true");
        let (twin, _played) = inspected("acme-parcels-right", Compared::default()).await;
        assert!(!twin.report["findings"].to_string().contains(RULE));
        assert_eq!(twin.done.differences, []);
        assert_eq!(twin.done.not_compared, []);
        assert_eq!((twin.done.queries, twin.done.compared), (6, 6));
        assert_eq!(twin.done.second_look, None, "nobody was asked");
    });
}

//! An inspection saved before findings stood in areas (#1789) opens with every decision kept.
//!
//! `tests/fixtures/before_areas` was written by the app as it was before: `store/` is its data
//! folder, `before.json` what its screens said about it. The inspection has two findings of a rule
//! in every folder of the library, names the model made up, rows of tools, thrown-out rows, eight
//! answered cards of the Engine Check, two edits, two decisions on a finding, one on a Fix and one
//! on each of three groups that do not exist any more (`cat:injection`, `cat:arch-conformance`,
//! `cat:uncategorised`).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use axum::body::Body;
use axum::http::{Request, StatusCode};
use camerata_api_types::areas::{self, Area};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

const PROJECT: &str = "/api/projects/proj-1";

/// The rows the older build showed outside their rule's limits: the rule, the severity shown then
/// and the one its limits give.
const SETTLED: [(&str, &str, &str); 22] = [
    ("AI-APP-ENDPOINT-CALLER-CHECK-1", "low", "medium"),
    ("ARCH-CACHE-REFRESH-1", "high", "medium"),
    ("ARCH-DEAD-CODE-1", "medium", "low"),
    ("ARCH-LOAD-IN-STEPS-1", "high", "medium"),
    ("ARCH-ONE-IMPORT-PATH-1", "medium", "low"),
    ("ARCH-PARALLEL-INDEPENDENT-1", "critical", "medium"),
    ("FIREBASE-ADMIN-CLAIMS-1", "medium", "high"),
    ("FIREBASE-ADMIN-SDK-CLIENT-1", "low", "high"),
    ("JAVASCRIPT-EXPRESS-SECURITY-HEADERS-1", "high", "medium"),
    ("JAVASCRIPT-NEXT-DUAL-API-1", "medium", "low"),
    ("JAVASCRIPT-REACT-EFFECT-CLEANUP-1", "high", "medium"),
    ("JAVASCRIPT-TESTING-AAA-STRUCTURE-1", "critical", "medium"),
    (
        "JAVASCRIPT-VUE-COMPUTED-OVER-METHODS-1",
        "critical",
        "medium",
    ),
    ("PYTHON-TESTING-FIXTURES-CONFTEST-1", "critical", "medium"),
    ("SUPABASE-EXPOSURE-MATVIEW-1", "low", "medium"),
    ("SUPABASE-KEY-SERVICE-ROLE-CLIENT-1", "medium", "high"),
    ("SUPABASE-REALTIME-AUTHORIZATION-1", "low", "medium"),
    ("SUPABASE-RLS-INITPLAN-1", "high", "medium"),
    ("SUPABASE-STORAGE-DOWNLOAD-OWNERSHIP-1", "medium", "high"),
    ("SUPABASE-STORAGE-KEY-SANITIZATION-1", "low", "medium"),
    ("TESTING-ARRANGE-ACT-ASSERT-1", "medium", "low"),
    ("TESTING-AS-DOCUMENTATION-1", "critical", "low"),
];

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/before_areas")
}

fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).expect("a folder");
    for entry in std::fs::read_dir(from).expect("the fixture") {
        let entry = entry.expect("an entry");
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).expect("a copy");
        }
    }
}

async fn get(app: &axum::Router, path: &str) -> (StatusCode, Value) {
    let request = Request::builder()
        .uri(format!("{PROJECT}/{path}"))
        .body(Body::empty())
        .expect("a request");
    let reply = app.clone().oneshot(request).await.expect("a reply");
    let status = reply.status();
    let bytes = reply.into_body().collect().await.expect("a body");
    let value = serde_json::from_slice(&bytes.to_bytes()).unwrap_or(Value::Null);
    (status, value)
}

async fn rows_of(app: &axum::Router, node: &str) -> Vec<Value> {
    let (status, page) = get(app, &format!("review/sites?node={node}&limit=500")).await;
    assert_eq!(status, StatusCode::OK, "{node}: {page}");
    assert_eq!(page["next"], Value::Null, "one page holds {node}");
    page["rows"].as_array().expect("rows").clone()
}

/// What the screens say today, in the shape of `before.json`, and each finding's area.
async fn today(app: &axum::Router) -> (Value, BTreeMap<String, String>) {
    let (_, tree) = get(app, "review/tree").await;
    let (_, lane) = get(app, "review/engine-check").await;
    let (_, gate) = get(app, "review/export-gate").await;
    let (_, log) = get(app, "decisions").await;
    let nodes = tree["nodes"].as_array().expect("nodes");
    let (mut rows, mut place) = (serde_json::Map::new(), BTreeMap::new());
    let mut counts: BTreeMap<String, u64> = BTreeMap::new();
    for root in nodes.iter().filter(|n| n["level"] == "category") {
        for (what, n) in root["counts"].as_object().expect("counts") {
            // How many findings are open is new, and so is the mark, which counts nothing.
            if what != "open" && what != "shown_mark" {
                *counts.entry(what.clone()).or_default() += n.as_u64().expect("a number");
            }
        }
        let id = root["id"].as_str().expect("an id");
        for row in rows_of(app, id).await {
            let key = row["site_key"].as_str().expect("a key").to_string();
            place.insert(key.clone(), id.to_string());
            rows.insert(key, summary(&row));
        }
    }
    let cards = lane["cards"].as_array().expect("cards").iter();
    let cards: Vec<Value> = cards
        .map(|c| json!([c["site"]["site_key"], c["stratum"], c["verdict"]["right"]]))
        .collect();
    let said = json!({
        "rows": rows,
        "counts": counts,
        "cards": cards,
        "decisions": log["decisions"],
        "gate": gate,
    });
    (said, place)
}

/// What a reviewer reads about one finding, without the area.
fn summary(row: &Value) -> Value {
    json!({
        "rule": row["rule_id"],
        "place": [row["path"], row["line"]],
        "severity": row["severity"],
        "category": row["category"],
        "groups": row["group_path"].as_array().expect("a path")[1..],
        "fix": row["fix_id"],
        "decision": row["decision"],
        "edits": row["edits"],
        "held": row["held"],
        "stale": row["stale_decision"],
        "carried_by": row["carried_by"],
    })
}

fn open_the_saved_inspection() -> (tempfile::TempDir, axum::Router) {
    let dir = tempfile::tempdir().expect("a folder");
    copy(&fixture().join("store"), dir.path());
    let app = crate::router(crate::AppState::from_data_dir(dir.path()));
    (dir, app)
}

#[tokio::test]
async fn an_inspection_from_before_the_areas_opens_with_every_finding_and_every_decision() {
    let (_dir, app) = open_the_saved_inspection();
    let text = std::fs::read_to_string(fixture().join("before.json")).expect("before.json");
    let before: Value = serde_json::from_str(&text).expect("valid JSON");
    let (now, place) = today(&app).await;

    let rows = |v: &Value| v["rows"].as_object().expect("rows").clone();
    let (was, is) = (rows(&before), rows(&now));
    assert!(was.len() > 100, "{}", was.len());
    assert_eq!(was.len(), is.len(), "no finding is lost and none is new");
    // The rules' limits are applied when the inspection is loaded, so a row outside its rule's
    // limits shows the severity the package always gave it, and is held (or not) at that one.
    let mut let_go = BTreeSet::new();
    let mut settled = Vec::new();
    for (key, row) in &was {
        let mut row = row.clone();
        let rule = row["rule"].as_str().expect("a rule").to_string();
        if let Some((_, from, to)) = SETTLED.iter().find(|(r, _, _)| *r == rule) {
            assert_eq!(row["severity"], *from, "{rule}");
            row["severity"] = json!(to);
            if !row["held"].is_null() && *to != "high" {
                row["held"] = Value::Null;
                let_go.insert(key.as_str());
            }
            settled.push(rule);
        }
        assert_eq!(Some(&row), is.get(key), "{key:?}");
    }
    assert_eq!(settled.len(), SETTLED.len(), "one row of each: {settled:?}");
    let decided = was.values().filter(|r| !r["decision"].is_null()).count();
    assert!(
        decided > 20,
        "the group decisions reach their rows: {decided}"
    );
    let mut counts = before["counts"].clone();
    let held = counts["held"].as_u64().expect("a number");
    counts["held"] = json!(held - let_go.len() as u64);
    assert_eq!(counts, now["counts"], "counts");
    for part in ["cards", "decisions"] {
        assert_eq!(before[part], now[part], "{part}");
    }
    // The gate holds the same rows for the same reasons. Each Fix it lists is under an area now.
    let gate = |v: &Value| {
        let mut gate = v["gate"].as_object().expect("a gate").clone();
        let homes = gate.remove("fix_homes").expect("the Fixes' areas");
        (gate, homes.as_object().expect("a map").clone())
    };
    let ((mut held, old_homes), (held_now, homes)) = (gate(&before), gate(&now));
    let stays = |key: &Value| !let_go.contains(key.as_str().expect("a key"));
    let list = |held: &mut serde_json::Map<String, Value>, name: &str| {
        std::mem::take(held[name].as_array_mut().expect("a list"))
    };
    let rows = list(&mut held, "held");
    held["held"] = rows.into_iter().filter(|r| stays(&r["key"])).collect();
    let keys = list(&mut held, "needs_own_decision");
    held["needs_own_decision"] = keys.into_iter().filter(stays).collect();
    let fixes = held["fixes"].as_object_mut().expect("a map");
    fixes.retain(|key, _| !let_go.contains(key.as_str()));
    let fixes: BTreeSet<&str> = fixes.values().filter_map(Value::as_str).collect();
    let old_homes = old_homes.keys().map(String::as_str);
    assert!(
        old_homes
            .filter(|fix| fixes.contains(fix))
            .eq(homes.keys().map(String::as_str)),
        "the same Fixes"
    );
    assert_eq!(held, held_now, "gate");
    for (fix, home) in &homes {
        let area = home.as_str().expect("an id");
        assert!(areas::of_node_id(area).is_some(), "{fix}: {area}");
    }

    // Every finding stands in an area, and only names that no rule and no word can place, and rows
    // of a tool's own checks, stand under Other.
    for (key, area) in &place {
        let known = areas::of_node_id(area).unwrap_or_else(|| panic!("{area} is not an area"));
        let rule = is[key]["rule"].as_str().expect("a rule");
        let nobody_knows = ["XYZ-NOT-IN-THE-LIBRARY-1", "no-such-lint"];
        assert_eq!(
            known.is_none(),
            nobody_knows.contains(&rule),
            "{rule}: {area}"
        );
    }
    let shown: std::collections::BTreeSet<&str> = place.values().map(String::as_str).collect();
    for area in Area::ALL {
        assert!(
            shown.contains(areas::node_id(Some(area)).as_str()),
            "{area:?}"
        );
    }
}

/// The groups of before are gone. Nothing opens under their ids, so a decision on one can never
/// reach other rows than those it was made for.
#[tokio::test]
async fn a_group_from_before_the_areas_does_not_come_back_as_another_one() {
    let (_dir, app) = open_the_saved_inspection();
    let (_, tree) = get(&app, "review/tree").await;
    let nodes = tree["nodes"].as_array().expect("nodes");
    for old in ["cat:injection", "cat:arch-conformance", "cat:uncategorised"] {
        assert!(nodes.iter().all(|n| n["id"] != old), "{old}");
    }
}

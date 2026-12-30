use camerata_api_types::app_database::{
    AppDatabase, Difference, Hides, NotCompared, NotRead, Place,
};

use super::*;
use crate::onboard::ScanReport;

const APP: &str = "import { createClient } from '@supabase/supabase-js';
const db = createClient(url, key);
export const a = () => db.from('orders').select('id, sent_at');
";
const SCHEMA: &str = "create table orders (id int, sent_at date);
alter table orders rename column sent_at to shipped_at;
";

fn files(of: &[(&str, &str)]) -> Vec<(String, String)> {
    let pairs = of.iter();
    pairs.map(|(p, t)| (p.to_string(), t.to_string())).collect()
}

async fn report(schema_left_out: bool, repo_missing: bool) -> ScanReport {
    let mut report = ScanReport::gated(&["acme/shop".to_string()]);
    let all = files(&[
        ("src/a.ts", APP),
        ("supabase/migrations/0001_a.sql", SCHEMA),
    ]);
    let none = Vec::new();
    let paths = vec!["supabase/migrations/0002_b.sql".to_string()];
    let big = if schema_left_out { &paths } else { &none };
    let rest = ("excluded by agreement", &none);
    let left_out = LeftOut {
        files: [
            ("it is too large to read", big),
            rest,
            rest,
            rest,
            rest,
            rest,
            rest,
        ],
        read_here: Vec::new(),
    };
    let read = of_repo(&all, &[], &left_out).await;
    report.app_database = Some(AppDatabase {
        repos: BTreeMap::from([("acme/shop".to_string(), read)]),
        comparison: None,
    });
    if repo_missing {
        let gone = ("acme/api".to_string(), "the folder is gone".to_string());
        report.repos_not_inspected.push(gone);
    }
    if report.repos_not_inspected.is_empty() {
        compare(report.app_database.as_mut().unwrap());
    }
    report
}

fn differences(report: &ScanReport) -> Option<Vec<Difference>> {
    let both = report.app_database.as_ref()?;
    let done = both.comparison.as_ref()?.read()?;
    Some(done.differences.clone())
}

#[tokio::test]
async fn a_renamed_column_is_a_note_for_the_operator_and_no_finding() {
    let mut report = report(false, false).await;
    assert_eq!(differences(&report).map(|d| d.len()), Some(1));
    assert!(report.findings.is_empty());
    let lines = note_in_scan(&mut report);
    assert_eq!(lines.len(), 3, "{lines:?}");
    assert!(lines[0].starts_with("App and database: 1 queries read, 1 compared in full"));
    assert!(lines[1].contains("1 tables used, 0 made by no file"));
    assert_eq!(
        lines[2],
        "App and database, not checked by a reviewer: acme/shop src/a.ts line 3: the column \
         `sent_at` of `orders` is now `shipped_at` (acme/shop supabase/migrations/0001_a.sql \
         line 2)."
    );
}

#[tokio::test]
async fn a_migration_that_was_not_read_may_make_the_name() {
    let report = report(true, false).await;
    assert_eq!(differences(&report), Some(Vec::new()));
    let both = report.app_database.as_ref().unwrap();
    let done = both.comparison.as_ref().unwrap().read().unwrap();
    assert!(
        done.not_compared[0].reason.contains("too large"),
        "{done:?}"
    );
}

/// A tool writes the file again, so its queries are no problem of the app, and they are not lost.
#[tokio::test]
async fn a_query_in_a_generated_file_is_never_a_difference() {
    let app = APP.replace("url, key", "process.env.SUPABASE_URL, key");
    let own = files(&[
        ("src/a.ts", &app),
        ("supabase/migrations/0001_a.sql", SCHEMA),
    ]);
    let wrong = app.replace("sent_at", "colour");
    let generated = files(&[("src/generated/queries.ts", &wrong)]);
    let none = Vec::new();
    let left_out = LeftOut {
        files: [("not read", &none); 7],
        read_here: Vec::new(),
    };
    let mut both = AppDatabase::default();
    let read = of_repo(&own, &generated, &left_out).await;
    both.repos.insert("acme/shop".to_string(), read);
    compare(&mut both);
    let done = both.comparison.as_ref().unwrap().read().unwrap();
    let paths: Vec<&str> = done.differences.iter().map(|d| &*d.place.path).collect();
    assert_eq!(paths, ["src/a.ts"]);
    assert_eq!(done.queries, 1);
    let read = both.repos["acme/shop"].read().unwrap();
    let [left] = &read.queries_not_read[..] else {
        panic!("{:?}", read.queries_not_read);
    };
    assert_eq!(
        (left.place.path.as_str(), left.place.line),
        ("src/generated/queries.ts", 3)
    );
    assert!(left.reason.contains("a tool wrote this file"), "{left:?}");
}

#[tokio::test]
async fn with_a_repository_missing_nothing_is_compared() {
    let mut report = report(false, true).await;
    assert_eq!(differences(&report), None);
    assert_eq!(
        note_in_scan(&mut report),
        ["App and database: not compared, because a repository was not read."]
    );
}

#[test]
fn an_inspection_without_the_comparison_is_saved_as_before() {
    let mut report = ScanReport::gated(&["acme/shop".to_string()]);
    let before = serde_json::to_string(&report).unwrap();
    assert!(!before.contains("app_database"));
    assert!(note_in_scan(&mut report).is_empty());
    assert_eq!(serde_json::to_string(&report).unwrap(), before);
}

/// Each reason is a line of its own with every place and name, and a list that is cut says so.
#[tokio::test]
async fn what_was_left_out_is_named_with_its_place_and_reason() {
    let mut report = report(false, false).await;
    let place = |line| Place {
        path: "src/b.ts".to_string(),
        line,
        end_line: line,
    };
    let both = report.app_database.as_mut().unwrap();
    let Some(Saved::Read(done)) = &mut both.comparison else {
        panic!("it was compared");
    };
    let open = |line, name: Option<&str>, reason: &str| NotCompared {
        repo: "acme/shop".to_string(),
        place: place(line),
        name: name.map(str::to_string),
        reason: reason.to_string(),
        more: usize::from(name.is_some()),
    };
    done.not_compared = (1..=43)
        .map(|n| open(n, None, "it is put together"))
        .collect();
    done.not_compared
        .push(open(50, Some("orders.due"), "it is a view"));
    let Some(Saved::Read(repo)) = both.repos.get_mut("acme/shop") else {
        panic!("it was read");
    };
    repo.queries_not_read.push(NotRead {
        more: 0,
        place: place(60),
        reason: "a listener".to_string(),
        hides: Hides::Nothing,
    });
    let lines = note_in_scan(&mut report);
    let view = "App and database, not compared: it is a view: acme/shop src/b.ts line 50 \
                `orders.due` and 1 more place.";
    assert!(lines.iter().any(|l| l == view), "{lines:?}");
    let listener = "App and database, not read: a listener: acme/shop src/b.ts line 60.";
    assert!(lines.iter().any(|l| l == listener), "{lines:?}");
    let many = lines.iter().find(|l| l.contains("put together")).unwrap();
    assert!(
        many.contains("line 40;") && !many.contains("line 41;"),
        "{many}"
    );
    assert!(
        many.ends_with("and 3 more, 40 is the most listed here."),
        "{many}"
    );
}

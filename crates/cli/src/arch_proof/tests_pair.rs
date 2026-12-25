//! An app and its server in two repositories (#1663, part 2): a key with a `with` pair, places
//! in either repository, a place the check cannot follow and a run made of two inspections.

use std::path::Path;

use serde_json::{json, Value};

use super::judge::*;
use super::key::*;
use super::rows::{run_from_path, Row, RunInput};
use super::tests_judge::row;
use super::tests_key::app;
use super::ProofError;

pub(super) const PAIR: &str = r#"
app = "acme-w"
twin = "acme-w-right"

[with]
app = "acme-s"
twin = "acme-s-right"

[[rule]]
id = "ARCH-EXAMPLE-1"
story = 1640
severity = ["medium", "high"]

[[case]]
id = "removed-address"
rule = "ARCH-EXAMPLE-1"
expect = "finding"
shape = "across parts"
area = "app and server"
note = "The page calls an address the server no longer has."
places = [
  { file = "src/orders.ts", marker = "fetch(\"/api/orders/list\")" },
  { repo = "acme-s", file = "routes/orders.js", marker = "router.get(\"/api/orders\"" },
]
twin = [{ file = "src/orders.ts", marker = "fetch(\"/api/orders\")" }]

[[case]]
id = "field-never-sent"
rule = "ARCH-EXAMPLE-1"
expect = "finding"
shape = "plain"
note = "The server sends amount; the page reads total."
places = [{ repo = "acme-s", file = "routes/orders.js", marker = "amount: order.amount" }]
twin = [{ repo = "acme-s-right", file = "routes/orders.js", marker = "total: order.amount" }]

[[case]]
id = "address-made-at-run-time"
rule = "ARCH-EXAMPLE-1"
expect = "not followed"
note = "The address is put together while the app runs."
places = [{ file = "src/report.ts", marker = "fetch(settings.base + path)" }]

[[case]]
id = "right-address"
rule = "ARCH-EXAMPLE-1"
expect = "no finding"
note = "The address the server has."
places = [{ file = "src/items.ts", marker = "fetch(\"/api/items\")" }]
"#;

/// The four repositories `PAIR` describes.
pub(super) fn pair_apps(root: &Path) {
    app(
        root,
        "acme-w",
        &[
            (
                "src/orders.ts",
                "import x\nawait fetch(\"/api/orders/list\")\n",
            ),
            (
                "src/report.ts",
                "const r = await fetch(settings.base + path)\n",
            ),
            ("src/items.ts", "await fetch(\"/api/items\")\n"),
        ],
    );
    app(
        root,
        "acme-w-right",
        &[("src/orders.ts", "await fetch(\"/api/orders\")\n")],
    );
    let server = "const router = x\n\n\nrouter.get(\"/api/orders\", list)\nreturn { amount: order.amount }\n";
    app(root, "acme-s", &[("routes/orders.js", server)]);
    let right =
        "const router = x\n\n\nrouter.get(\"/api/orders\", list)\nreturn { total: order.amount }\n";
    app(root, "acme-s-right", &[("routes/orders.js", right)]);
}

fn key_problem(text: &str) -> String {
    match parse_key(text, "k.toml") {
        Err(ProofError::Key { problem, .. }) => problem,
        other => panic!("expected a key error, got {other:?}"),
    }
}

fn resolved() -> (tempfile::TempDir, ResolvedKey) {
    let dir = tempfile::tempdir().unwrap();
    pair_apps(dir.path());
    let key = resolve(&parse_key(PAIR, "k.toml").unwrap(), dir.path()).expect("resolves");
    (dir, key)
}

// ── The key ────────────────────────────────────────────────────────────────────────────────

#[test]
fn a_key_with_a_server_reads_its_pair_and_finds_each_place_in_its_repository() {
    let (_dir, key) = resolved();
    assert_eq!(
        key.with,
        Some(Pair {
            app: "acme-s".into(),
            twin: "acme-s-right".into()
        })
    );
    assert_eq!(key.apps(), ["acme-w", "acme-s"]);
    assert_eq!(key.twins(), ["acme-w-right", "acme-s-right"]);
    let removed = &key.cases[0];
    assert_eq!(
        (removed.places[0].app.as_str(), removed.places[0].first),
        ("acme-w", 2)
    );
    assert_eq!(
        (removed.places[1].app.as_str(), removed.places[1].first),
        ("acme-s", 4)
    );
    assert_eq!(
        removed.twin[0].app, "acme-w-right",
        "a twin place is in the twin by default"
    );
    assert_eq!(key.cases[1].twin[0].app, "acme-s-right");
    assert_eq!(key.cases[2].expect, Expect::NotFollowed);
    assert!(key.cases[2].twin.is_empty() && key.cases[2].shape.is_none());
}

#[test]
fn a_key_without_a_server_has_one_app_and_one_twin() {
    let key = parse_key(super::tests_key::GOOD, "k.toml").unwrap();
    assert!(key.with.is_none());
}

#[test]
fn a_place_in_a_repository_the_key_does_not_pair_fails_naming_the_case() {
    let text = PAIR.replacen("repo = \"acme-s\"", "repo = \"acme-elsewhere\"", 1);
    let problem = key_problem(&text);
    assert!(
        problem.contains("removed-address") && problem.contains("acme-elsewhere"),
        "{problem}"
    );
    // A planted place in a twin, and a twin place in the app.
    let text = PAIR.replacen("repo = \"acme-s\"", "repo = \"acme-s-right\"", 1);
    assert!(key_problem(&text).contains("removed-address"));
    let text = PAIR.replace("repo = \"acme-s-right\"", "repo = \"acme-s\"");
    assert!(key_problem(&text).contains("field-never-sent"));
}

#[test]
fn a_server_that_is_the_app_or_its_twin_fails() {
    for (from, to) in [
        ("app = \"acme-s\"", "app = \"acme-w\""),
        ("twin = \"acme-s-right\"", "twin = \"acme-w-right\""),
        ("twin = \"acme-s-right\"", "twin = \"acme-s\""),
    ] {
        let text = PAIR.replacen(from, to, 1);
        assert!(!key_problem(&text).is_empty(), "{from} to {to}");
    }
}

#[test]
fn a_place_not_followed_has_no_twin_shape_severity_or_area() {
    let with_shape = PAIR.replace(
        "expect = \"not followed\"",
        "expect = \"not followed\"\nshape = \"plain\"",
    );
    assert!(key_problem(&with_shape).contains("address-made-at-run-time"));
    let with_twin = PAIR.replace(
        "places = [{ file = \"src/report.ts\", marker = \"fetch(settings.base + path)\" }]",
        "places = [{ file = \"src/report.ts\", marker = \"fetch(settings.base + path)\" }]\ntwin = [{ file = \"src/orders.ts\", marker = \"fetch(\" }]",
    );
    assert!(key_problem(&with_twin).contains("address-made-at-run-time"));
}

#[test]
fn two_keys_sharing_a_repository_clash() {
    let (dir, key) = resolved();
    let mut other = key.clone();
    other.app = "acme-v".into();
    other.twin = "acme-v-right".into();
    for case in &mut other.cases {
        case.id = format!("other-{}", case.id);
    }
    let clash = clashes(&[key, other]);
    assert!(clash.contains("acme-s"), "{clash:?}");
    drop(dir);
}

// ── One run ────────────────────────────────────────────────────────────────────────────────

fn all_four(rows: Vec<Row>) -> RunInput {
    RunInput {
        rows,
        repos: ["acme-w", "acme-w-right", "acme-s", "acme-s-right"]
            .map(|r| format!("acme/{r}"))
            .to_vec(),
        ..RunInput::default()
    }
}

fn not_assessed(repo: &str, path: &str, line: usize, reason: &str) -> Row {
    let mut r = row(repo, path, line, "ARCH-EXAMPLE-1", "info");
    r.kind = "not_assessed".into();
    r.reason = reason.into();
    r
}

fn perfect_pair_rows() -> Vec<Row> {
    vec![
        row(
            "acme/acme-s",
            "routes/orders.js",
            4,
            "ARCH-EXAMPLE-1",
            "high",
        ),
        row(
            "acme/acme-s",
            "routes/orders.js",
            5,
            "ARCH-EXAMPLE-1",
            "medium",
        ),
        not_assessed(
            "acme/acme-w",
            "src/report.ts",
            1,
            "the address is put together while the app runs",
        ),
    ]
}

fn rule_of(result: &RunResult) -> &RuleRun {
    &result.rules[0]
}

#[test]
fn a_row_on_the_server_finds_a_case_planted_across_the_two_repositories() {
    let (_dir, key) = resolved();
    let result = judge_run("r", &all_four(perfect_pair_rows()), &[key], 0);
    let rule = rule_of(&result);
    assert!(rule.judged);
    let found: Vec<_> = rule.found.iter().map(|f| f.case.as_str()).collect();
    assert_eq!(found, ["removed-address", "field-never-sent"]);
    assert!(rule.missed.is_empty() && rule.wrong.is_empty(), "{rule:?}");
    assert_eq!(rule.said, ["address-made-at-run-time"]);
    assert!(rule.silent.is_empty());
}

#[test]
fn a_row_in_the_server_twin_is_wrong() {
    let (_dir, key) = resolved();
    let mut rows = perfect_pair_rows();
    rows.push(row(
        "acme/acme-s-right",
        "routes/orders.js",
        5,
        "ARCH-EXAMPLE-1",
        "medium",
    ));
    let result = judge_run("r", &all_four(rows), &[key], 0);
    let wrong = &rule_of(&result).wrong;
    assert_eq!(wrong.len(), 1);
    assert_eq!(
        (wrong[0].app.as_str(), wrong[0].at.clone()),
        ("acme-s-right", WrongAt::Twin)
    );
}

#[test]
fn a_row_in_the_app_at_the_path_and_line_of_a_server_place_finds_nothing() {
    // An app and its server often share paths (two `src/index.ts`): the place is the server's.
    let (_dir, key) = resolved();
    let rows = vec![row(
        "acme/acme-w",
        "routes/orders.js",
        5,
        "ARCH-EXAMPLE-1",
        "medium",
    )];
    let result = judge_run("r", &all_four(rows), &[key], 0);
    let rule = rule_of(&result);
    assert!(rule.found.is_empty(), "{rule:?}");
    assert_eq!(rule.wrong.len(), 1, "{rule:?}");
    assert_eq!(rule.wrong[0].app, "acme-w");
}

#[test]
fn a_run_without_the_server_or_its_twin_does_not_judge_the_key() {
    let (_dir, key) = resolved();
    let mut input = all_four(perfect_pair_rows());
    input.repos.retain(|r| r != "acme/acme-s-right");
    let result = judge_run("r", &input, &[key], 0);
    assert!(!rule_of(&result).judged);
    assert_eq!(result.apps_not_in_run, ["acme-w"]);
}

#[test]
fn saying_a_place_was_not_followed_is_the_answer_and_counts_the_run() {
    let (_dir, key) = resolved();
    let result = judge_run(
        "run-1",
        &all_four(perfect_pair_rows()),
        std::slice::from_ref(&key),
        0,
    );
    assert!(rule_of(&result).not_assessed.is_empty(), "{result:?}");
    let v = verdicts(&[result], &[key], &Default::default(), 1).remove(0);
    assert_eq!(v.verdict, Verdict::Passes, "{v:?}");
}

#[test]
fn a_rule_not_assessed_elsewhere_in_the_pair_does_not_count_the_run() {
    let (_dir, key) = resolved();
    for line in [
        // At the place not followed, but with no reason: it says nothing.
        not_assessed("acme/acme-w", "src/report.ts", 1, " "),
        // In the server twin.
        not_assessed(
            "acme/acme-s-right",
            "routes/orders.js",
            9,
            "too long to read",
        ),
    ] {
        let mut rows = perfect_pair_rows();
        rows.push(line);
        let result = judge_run("run-1", &all_four(rows), std::slice::from_ref(&key), 0);
        assert_eq!(rule_of(&result).not_assessed.len(), 1, "{result:?}");
        let v = verdicts(
            &[result],
            std::slice::from_ref(&key),
            &Default::default(),
            1,
        )
        .remove(0);
        assert!(matches!(v.verdict, Verdict::NotEnoughRuns { .. }), "{v:?}");
    }
}

#[test]
fn a_place_not_followed_without_its_line_is_silent_and_below_the_bar() {
    let (_dir, key) = resolved();
    let rows = perfect_pair_rows()[..2].to_vec();
    let result = judge_run("run-1", &all_four(rows), std::slice::from_ref(&key), 0);
    let rule = rule_of(&result);
    let silent: Vec<_> = rule.silent.iter().map(|m| m.case.as_str()).collect();
    assert_eq!(silent, ["address-made-at-run-time"]);
    assert_eq!(rule.silent[0].at, "src/report.ts:1");
    let v = verdicts(&[result], &[key], &Default::default(), 1).remove(0);
    let Verdict::Below(reasons) = &v.verdict else {
        panic!("{:?}", v.verdict)
    };
    assert!(
        reasons
            .iter()
            .any(|r| r.contains("address-made-at-run-time said nothing in 1 of 1 run")),
        "{reasons:?}"
    );
}

#[test]
fn a_not_assessed_line_without_a_reason_or_at_another_place_is_still_silent() {
    let (_dir, key) = resolved();
    for line in [
        not_assessed("acme/acme-w", "src/report.ts", 1, "  "),
        not_assessed("acme/acme-w", "src/items.ts", 1, "could not follow it"),
    ] {
        let mut rows = perfect_pair_rows()[..2].to_vec();
        rows.push(line);
        let result = judge_run("r", &all_four(rows), std::slice::from_ref(&key), 0);
        assert_eq!(rule_of(&result).silent.len(), 1);
    }
}

/// What the comparison of an app with its server could not follow is no row a client gets. It
/// answers a place the key marks as not followed and counts for nothing else.
#[test]
fn a_call_that_was_not_compared_answers_a_place_not_followed_and_nothing_else() {
    let (_dir, key) = resolved();
    let judged = |line: Row| {
        let mut input = all_four(perfect_pair_rows()[..2].to_vec());
        input.not_compared.push(line);
        judge_run("r", &input, std::slice::from_ref(&key), 0)
    };
    let why = "the address is put together while the app runs";
    let said = judged(not_assessed("acme/acme-w", "src/report.ts", 1, why));
    assert_eq!(rule_of(&said).said, ["address-made-at-run-time"]);
    assert!(rule_of(&said).silent.is_empty());

    let mut other_rule = not_assessed("acme/acme-w", "src/report.ts", 1, why);
    other_rule.rules = vec!["ARCH-EXAMPLE-2".into()];
    for (line, what) in [
        (not_assessed("acme/acme-w", "src/items.ts", 1, why), "place"),
        (not_assessed("acme/acme-s", "src/report.ts", 1, why), "side"),
        (
            not_assessed("acme/acme-w", "src/report.ts", 1, " "),
            "reason",
        ),
        (other_rule, "rule"),
    ] {
        let result = judged(line);
        let rule = rule_of(&result);
        assert_eq!(rule.silent.len(), 1, "{what}");
        assert!(rule.not_assessed.is_empty(), "{what}: it is no gap either");
        assert_eq!((rule.found.len(), rule.wrong.len()), (2, 0), "{what}");
    }
}

#[test]
fn a_saved_run_gives_the_calls_it_could_not_compare() {
    let report = |format: u32| {
        json!({ "repos": ["acme/acme-w"], "findings": [], "app_server": {
            "repos": {},
            "comparison": { "format": format, "calls": 1, "compared": 0, "outside": 0,
                "fields_compared": 0, "fields_not_compared": [], "differences": [],
                "not_compared": [{
                "repo": "acme/acme-w", "path": "src/report.ts", "line": 1, "end_line": 1,
                "reason": "the address is put together while the app runs"
            }] }
        } })
        .to_string()
    };
    let input = super::rows::rows_from_report(&report(1), "r").unwrap();
    assert!(input.rows.is_empty());
    let [line] = &input.not_compared[..] else {
        panic!("{:?}", input.not_compared)
    };
    assert_eq!(line.rules, ["ARCH-APP-SERVER-AGREE-1"]);
    assert_eq!((line.path.as_str(), line.line), ("src/report.ts", 1));
    assert_eq!(
        line.reason,
        "the address is put together while the app runs"
    );
    // A difference that nobody confirmed is said too, when it is about the address.
    let open = |what: &str| {
        let mut saved: Value = serde_json::from_str(&report(1)).unwrap();
        saved["app_server"]["comparison"]["not_compared"] = json!([]);
        saved["app_server"]["comparison"]["second_look"] = json!({
            "asked": 1, "agree": [], "left_open": 1, "corrected": [],
            "not_confirmed": [{ "why": "the reviewer could not tell", "difference": {
                "what": what, "repo": "acme/acme-w", "path": "src/a.ts", "line": 2, "end_line": 2,
                "method": "GET", "address": "/a", "server": "acme/acme-s", "names": [],
            } }],
        });
        super::rows::rows_from_report(&saved.to_string(), "r")
            .unwrap()
            .not_compared
    };
    let [line] = &open("missing_address")[..] else {
        panic!("it is said");
    };
    assert_eq!(line.reason, "the reviewer could not tell");
    assert!(open("not_given").is_empty());
    // From a newer build: nothing is taken from it, so the place stays silent.
    let newer = super::rows::rows_from_report(&report(99), "r").unwrap();
    assert!(newer.not_compared.is_empty());
}

#[test]
fn a_problem_reported_on_a_place_not_followed_is_wrong_and_names_it() {
    let (_dir, key) = resolved();
    let mut rows = perfect_pair_rows();
    rows.push(row(
        "acme/acme-w",
        "src/report.ts",
        1,
        "ARCH-EXAMPLE-1",
        "high",
    ));
    let result = judge_run("r", &all_four(rows), &[key], 0);
    let wrong = &rule_of(&result).wrong;
    assert_eq!(wrong.len(), 1);
    assert_eq!(
        wrong[0].at,
        WrongAt::Trap("address-made-at-run-time".into())
    );
}

// ── Reading rows and runs ──────────────────────────────────────────────────────────────────

#[test]
fn a_not_assessed_row_keeps_its_reason_from_the_export_and_from_a_saved_run() {
    let exported = json!([{
        "repo": "acme/acme-w", "path": "src/report.ts", "line": 1,
        "rule_id": "ARCH-EXAMPLE-1", "severity": "info", "kind": "not_assessed",
        "reason": "model_declined", "reason_detail": "the address is made at run time"
    }]);
    let rows = super::rows::rows_from_json(&exported.to_string(), "r").unwrap();
    assert_eq!(rows[0].reason, "the address is made at run time");

    let finding = camerata_server::onboard::Finding {
        repo: "acme/acme-w".into(),
        path: "src/report.ts".into(),
        line: 1,
        rule_id: "ARCH-EXAMPLE-1".into(),
        severity: "info".into(),
        kind: Some(camerata_api_types::audit::FindingKind::NotAssessed(
            camerata_api_types::audit::NotAssessedKind {
                reason: camerata_api_types::audit::NotAssessedReason::ModelDeclined,
                reason_detail: "the address is made at run time".into(),
            },
        )),
        ..Default::default()
    };
    let report = json!({ "repos": ["acme/acme-w"], "findings": [finding] }).to_string();
    let input = super::rows::rows_from_report(&report, "r").unwrap();
    assert_eq!(input.rows[0].kind, "not_assessed");
    assert_eq!(input.rows[0].reason, "the address is made at run time");
}

fn findings_file(dir: &Path, name: &str, repo: &str) -> std::path::PathBuf {
    let path = dir.join(name);
    let rows = json!([{
        "repo": repo, "path": "a.ts", "line": 1, "rule_id": "R-1", "severity": "high",
        "kind": "defect"
    }]);
    std::fs::write(&path, rows.to_string()).unwrap();
    path
}

#[test]
fn a_run_named_with_a_plus_is_its_parts_read_as_one_run() {
    let dir = tempfile::tempdir().unwrap();
    let a = findings_file(dir.path(), "app.json", "acme/acme-w");
    let b = findings_file(dir.path(), "twin.json", "acme/acme-w-right");
    let joined = format!("{}+{}", a.display(), b.display());
    let input = run_from_path(Path::new(&joined)).expect("reads both parts");
    assert_eq!(input.rows.len(), 2);
    assert_eq!(input.repos, ["acme/acme-w", "acme/acme-w-right"]);
}

#[test]
fn a_missing_part_of_a_run_fails_naming_it() {
    let dir = tempfile::tempdir().unwrap();
    let a = findings_file(dir.path(), "app.json", "acme/acme-w");
    let joined = format!("{}+{}", a.display(), dir.path().join("gone.json").display());
    let err = run_from_path(Path::new(&joined)).unwrap_err();
    assert!(err.to_string().contains("gone.json"), "{err}");
}

#[test]
fn a_path_that_holds_a_plus_and_exists_is_read_as_it_is() {
    let dir = tempfile::tempdir().unwrap();
    let path = findings_file(dir.path(), "a+b.json", "acme/acme-w");
    let input = run_from_path(&path).expect("reads the file whose name holds a plus");
    assert_eq!(input.rows.len(), 1);
}

#[test]
fn the_report_names_each_place_where_a_run_said_nothing() {
    let (_dir, key) = resolved();
    let rows = perfect_pair_rows()[..2].to_vec();
    let runs = vec![judge_run(
        "run-1",
        &all_four(rows),
        std::slice::from_ref(&key),
        0,
    )];
    let judged = verdicts(&runs, &[key], &Default::default(), 1);
    let out = super::report::text(&runs, &judged, 1);
    assert!(
        out.contains("  said nothing: address-made-at-run-time in run-1 at acme-w src/report.ts:1"),
        "{out}"
    );
    let notes = super::report::json(&runs, &judged, &Bar::from(1));
    assert_eq!(
        notes["rules"]["ARCH-EXAMPLE-1"]["said_nothing"][0]["case"],
        json!("address-made-at-run-time")
    );
}

// ── The lines a real run is started with ───────────────────────────────────────────────────

#[test]
fn a_run_of_an_app_and_its_server_is_two_inspections_and_the_compare_joins_them() {
    let (_dir, key) = resolved();
    let lines = super::cli::inspect_commands(&key, Path::new("/built"), "/runs/1");
    assert_eq!(lines.len(), 2, "{lines:?}");
    let (app, twin) = (&lines[0], &lines[1]);
    assert!(
        app.starts_with(
            "CAMERATA_DATA_DIR=/runs/1/app/data CAMERATA_STATE_DIR=/runs/1/app/state camerata inspect "
        ),
        "{app}"
    );
    for part in [
        "--repo /built/acme-w ",
        "--repo-name acme/acme-w ",
        "--repo /built/acme-s ",
        "--repo-name acme/acme-s ",
        "--export /runs/1/app/inspection.zip",
    ] {
        assert!(app.contains(part), "{part}: {app}");
    }
    assert!(
        !app.contains("right"),
        "the app's project holds no twin: {app}"
    );
    assert!(
        twin.contains("CAMERATA_STATE_DIR=/runs/1/twin/state"),
        "{twin}"
    );
    for part in [
        "--repo-name acme/acme-w-right ",
        "--repo-name acme/acme-s-right ",
    ] {
        assert!(twin.contains(part), "{part}: {twin}");
    }
    assert_eq!(
        super::cli::compare_command_of(&key, &["/runs/1", "/runs/2"], "/notes/p.json"),
        "camerata arch-proof compare /runs/1/app/state+/runs/1/twin/state \
         /runs/2/app/state+/runs/2/twin/state --json /notes/p.json"
    );
}

#[test]
fn a_key_of_one_app_keeps_one_inspection_a_run() {
    let dir = tempfile::tempdir().unwrap();
    super::tests_key::good_apps(dir.path());
    let key = resolve(
        &parse_key(super::tests_key::GOOD, "k.toml").unwrap(),
        dir.path(),
    )
    .unwrap();
    let lines = super::cli::inspect_commands(&key, Path::new("/built"), "/runs/1");
    assert_eq!(
        lines,
        [super::cli::inspect_command(
            &key,
            Path::new("/built"),
            "/runs/1"
        )]
    );
    assert_eq!(
        super::cli::compare_command_of(&key, &["/runs/1"], "/n.json"),
        super::cli::compare_command(&["/runs/1"], "/n.json")
    );
}

// ── A rule two keys share ──────────────────────────────────────────────────────────────────

#[test]
fn a_case_counts_only_in_the_runs_that_inspected_its_key() {
    let (_dir, pair) = resolved();
    let one = super::tests_judge::key();
    let keys = [one, pair];
    // Run 1 inspected the pair only, run 2 the single app only; each found all of its own.
    let pair_run = judge_run("run-1", &all_four(perfect_pair_rows()), &keys, 0);
    let single = super::tests_judge::both(super::tests_judge::perfect_rows());
    let single_run = judge_run("run-2", &single, &keys, 3);
    let v = verdicts(&[pair_run, single_run], &keys, &Default::default(), 1)
        .into_iter()
        .find(|v| v.rule == "ARCH-EXAMPLE-1")
        .unwrap();
    assert_eq!(v.verdict, Verdict::Passes, "{v:?}");
    for c in &v.cases {
        assert_eq!((c.found, c.runs), (1, 1), "{c:?}");
    }
    // At a bar of two, each case was judged in one run only.
    let v = verdicts(
        &[
            judge_run("run-1", &all_four(perfect_pair_rows()), &keys, 0),
            judge_run("run-2", &single, &keys, 3),
        ],
        &keys,
        &Default::default(),
        2,
    )
    .into_iter()
    .find(|v| v.rule == "ARCH-EXAMPLE-1")
    .unwrap();
    assert_eq!(v.verdict, Verdict::NotEnoughRuns { judged: 1, bar: 2 });
}

#[test]
fn a_case_of_a_key_no_run_inspected_is_not_judged_and_does_not_hold_the_rule_back() {
    let (_dir, pair) = resolved();
    let keys = [super::tests_judge::key(), pair];
    let single = super::tests_judge::both(super::tests_judge::perfect_rows());
    let runs = [judge_run("run-1", &single, &keys, 3)];
    let v = verdicts(&runs, &keys, &Default::default(), 1)
        .into_iter()
        .find(|v| v.rule == "ARCH-EXAMPLE-1")
        .unwrap();
    assert_eq!(v.verdict, Verdict::Passes, "{v:?}");
    assert!(v.cases.iter().all(|c| c.case != "removed-address"), "{v:?}");
    assert_eq!(v.not_inspected, ["acme-w"]);
    let out = super::report::text(&runs, &[v], 1);
    assert!(out.contains("acme-w: not inspected in these runs"), "{out}");
}

#[test]
fn a_compare_judges_the_rules_of_the_keys_its_runs_inspected() {
    let dir = tempfile::tempdir().unwrap();
    let apps = dir.path().join("apps");
    super::tests_key::good_apps(&apps);
    pair_apps(&apps);
    let keys = dir.path().join("keys");
    std::fs::create_dir_all(&keys).unwrap();
    std::fs::write(keys.join("a.toml"), super::tests_key::GOOD).unwrap();
    std::fs::write(
        keys.join("b.toml"),
        PAIR.replace("ARCH-EXAMPLE-1", "ARCH-EXAMPLE-9"),
    )
    .unwrap();
    let run = dir.path().join("run.json");
    let rows = json!([
        { "repo": "acme/acme-x", "path": "src/a.ts", "line": 3, "rule_id": "ARCH-EXAMPLE-1",
          "severity": "high", "kind": "defect" },
        { "repo": "acme/acme-x-right", "path": "src/a.ts", "line": 1, "rule_id": "SEC-ONE-1",
          "severity": "low", "kind": "defect" },
    ]);
    std::fs::write(&run, rows.to_string()).unwrap();
    let done = super::cli::compare(
        &[run],
        &keys,
        &apps,
        &camerata_rules::RuleSet::default(),
        1,
        3,
    )
    .unwrap();
    assert!(done.all_pass, "{}", done.text);
    assert_eq!(
        done.json["rules"]["ARCH-EXAMPLE-9"]["verdict"], "not inspected",
        "{}",
        done.json
    );
    // The run is judged on the key it inspected only, so it is not said to have missed the other.
    assert!(!done.text.contains("did not inspect"), "{}", done.text);
    assert!(
        done.text.contains("acme-w: not inspected in these runs"),
        "{}",
        done.text
    );
}

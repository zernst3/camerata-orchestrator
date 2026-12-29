//! The example reports in `docs/design/inspection-after-fixes-example/`, made from made-up data
//! through the real checks and the real template. The test holds the committed data to what the
//! code makes today. To write the files again:
//!
//! `CAMERATA_WRITE_EXAMPLE=1 cargo test -p camerata-server --lib after_fixes::example_tests`

use std::path::PathBuf;

use super::evidence::{FileRead, Verdict};
use super::fixture::{decided, row, Case};
use super::gate::release;
use super::page::Names;
use super::review::{Action, ReviewEvent, Reviewed};
use crate::fix_record_agreement::RecordClaim;
use crate::reinspection::delivered::{DeliveredRow, Severity};

const CLEAN: &str = "checked and rewritten";

fn folder() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/design/inspection-after-fixes-example")
}

fn problem(n: usize, severity: Severity, headline: &str, at: (&str, usize)) -> DeliveredRow {
    let mut row = row(
        &format!("example-{n}"),
        severity,
        &format!("EXAMPLE-{n}"),
        at,
        &format!("example line {n} of the shop"),
    );
    row.headline = headline.to_string();
    row
}

/// The made-up original report: three critical, five high, three medium and two low problems.
fn original() -> Vec<DeliveredRow> {
    use Severity::{Critical, High, Low, Medium};
    let mut rows: Vec<DeliveredRow> = [
        (
            Critical,
            "Any signed-in user can read every order",
            "src/orders/read.ts",
            41,
        ),
        (
            Critical,
            "The product search builds SQL from the search term",
            "src/search/products.ts",
            18,
        ),
        (
            Critical,
            "The payment webhook accepts unsigned requests",
            "src/payments/webhook.ts",
            27,
        ),
        (
            High,
            "Passwords are written to the log at sign-in",
            "src/auth/login.ts",
            63,
        ),
        (
            High,
            "A refund can be sent twice",
            "src/payments/refund.ts",
            35,
        ),
        (
            High,
            "The admin page does not check the role",
            "src/admin/users.ts",
            12,
        ),
        (
            High,
            "The session cookie is not marked secure",
            "src/auth/session.ts",
            22,
        ),
        (
            High,
            "Uploads are stored without a size limit",
            "src/files/upload.ts",
            50,
        ),
        (
            Medium,
            "Prices are added as floating point numbers",
            "src/cart/total.ts",
            14,
        ),
        (
            Medium,
            "The order list loads every row",
            "src/orders/list.ts",
            9,
        ),
        (
            Medium,
            "Errors show the stack trace",
            "src/http/errors.ts",
            31,
        ),
        (Low, "Two date formats are in use", "src/util/dates.ts", 5),
        (
            Low,
            "An unused route is still served",
            "src/routes/old.ts",
            3,
        ),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, (severity, headline, path, line))| problem(i + 1, severity, headline, (path, line)))
    .collect();
    rows[9] = decided(rows[9].clone(), "TechDebtLater", "Fix later");
    rows
}

/// `case` with this row's place rewritten, read in full and checked: gone.
fn fix(case: Case, row: &DeliveredRow) -> Case {
    let (path, line) = (row.places[0].path.clone(), row.places[0].line);
    case.edited(&path, (line, 1, line, 1))
        .file(&path, FileRead::InFull, CLEAN)
        .answer(&row.id.0, 0, Verdict::NoLongerPresent, CLEAN)
        .recorded(&row.id.0, RecordClaim::FixedAndMerged)
}

/// `case` where the later inspection found this row again, at `at`.
fn again(case: Case, row: &DeliveredRow, at: (&str, usize)) -> Case {
    let mut found = row.clone();
    found.id.0 = format!("again-{}", row.id.0);
    found.places[0].path = at.0.to_string();
    found.places[0].line = at.1;
    case.found(found)
}

/// Every critical and high problem is fixed. Two smaller ones are left.
fn all_fixed() -> Case {
    let rows = original();
    let case = rows.iter().cloned().fold(Case::new(), Case::row);
    let case = rows
        .iter()
        .enumerate()
        .filter(|(i, _)| ![9, 12].contains(i))
        .fold(case, |case, (_, row)| fix(case, row));
    [9, 12].into_iter().fold(case, |case, i| {
        let at = (rows[i].places[0].path.clone(), rows[i].places[0].line);
        again(case, &rows[i], (&at.0, at.1)).recorded(&rows[i].id.0, RecordClaim::NotInMergedCode)
    })
}

/// One problem of each status, a new high one and a changed file that was read in part.
fn some_open() -> Case {
    let rows = original();
    let case = rows.iter().cloned().fold(Case::new(), Case::row);
    let case = [0, 1, 3, 5, 6, 8, 10]
        .into_iter()
        .fold(case, |case, i| fix(case, &rows[i]));
    let open = |case: Case, i: usize, claim| {
        let at = (rows[i].places[0].path.clone(), rows[i].places[0].line);
        again(case, &rows[i], (&at.0, at.1)).recorded(&rows[i].id.0, claim)
    };
    let case = open(case, 2, RecordClaim::NotInMergedCode);
    let case = open(case, 9, RecordClaim::NotInMergedCode);
    let case = open(case, 12, RecordClaim::NotInMergedCode);
    // The refund went to a new file with its fault. The upload fix came undone.
    let case = case.renamed("src/payments/refund.ts", "src/billing/refund.ts", &[]);
    let case = again(case, &rows[4], ("src/billing/refund.ts", 35))
        .recorded(&rows[4].id.0, RecordClaim::MergedNotVerified);
    let case = open(case, 7, RecordClaim::FixedAndMerged);
    let case = case
        .edited("src/util/dates.ts", (5, 1, 5, 1))
        .file("src/util/dates.ts", FileRead::InPart, CLEAN)
        .recorded(&rows[11].id.0, RecordClaim::MergedNotVerified);
    case.found(problem(
        20,
        Severity::High,
        "The new export route does not check who asks",
        ("src/orders/read.ts", 88),
    ))
}

fn confirmed(case: &Case) -> Reviewed {
    let verification = case.verify();
    let events: Vec<ReviewEvent> = Reviewed::of(&verification, &[])
        .waiting()
        .iter()
        .map(|p| ReviewEvent {
            row: p.found.row.clone(),
            action: Action::Confirm {
                mark: p.mark.clone(),
            },
            reason: "Read in person.".to_string(),
            by: "Example Reviewer".to_string(),
            at: "2026-12-21T08:00:00Z".to_string(),
        })
        .collect();
    Reviewed::of(&verification, &events)
}

async fn example(name: &str, case: Case) {
    let names = Names {
        client_name: "Example Shop Ltd".to_string(),
        brand: Some("Example Agency".to_string()),
        prepared_by: "Example Reviewer".to_string(),
    };
    let now = chrono::DateTime::parse_from_rfc3339("2026-12-21T09:30:00Z").expect("a time");
    let report = release(&confirmed(&case), &case.delivered, &names, now.into(), true)
        .await
        .unwrap_or_else(|why| panic!("{name}: {why}"));
    let json = folder().join(format!("{name}.json"));
    if std::env::var_os("CAMERATA_WRITE_EXAMPLE").is_some() {
        std::fs::create_dir_all(folder()).expect("the folder");
        std::fs::write(folder().join(format!("{name}.pdf")), &report.pdf).expect("the PDF");
        std::fs::write(&json, [&report.json[..], b"\n"].concat()).expect("the data");
    }
    let kept = std::fs::read_to_string(&json).expect("the committed example");
    assert_eq!(
        kept.trim_end(),
        String::from_utf8_lossy(&report.json),
        "{name}.json is not what the code makes; write the examples again"
    );
}

#[tokio::test]
async fn the_committed_examples_are_what_the_code_makes() {
    if !camerata_test_env::typst_on_path_for("the_committed_examples") {
        return;
    }
    example("example-all-fixed", all_fixed()).await;
    example("example-some-open", some_open()).await;
}

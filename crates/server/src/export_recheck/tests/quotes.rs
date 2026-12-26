//! Quotes of several lines and quotes with left-out parts: the re-check of an export answers as the
//! scan did, for an inspection of today and for one that was saved before the scan found them.

use super::*;

const PATH: &str = "src/orders.ts";
/// The function stands on the lines 1 to 6, the export of it on the lines 8 and 9.
const CODE: &str = "\
export async function cancelOrder(id: string) {
  const order = await orders.find(id);
  await payments.refund(order);
  await stock.putBack(order);
  await orders.remove(id);
}

router.post(\"/orders/:id/cancel\", (req) => cancelOrder(req.params.id));
router.post(\"/orders/:id/refund\", (req) => cancelOrder(req.params.id));
";
const TWO_LINES: &str = "\
router.post(\"/orders/:id/cancel\", (req) => cancelOrder(req.params.id));
router.post(\"/orders/:id/refund\", (req) => cancelOrder(req.params.id));";
const LEFT_OUT: &str = "\
export async function cancelOrder(id: string) {
...
  await orders.remove(id);";

fn repository() -> (tempfile::TempDir, String) {
    let dir = tempfile::tempdir().expect("temp dir");
    let sha = crate::test_git::init_repo(dir.path(), &[(PATH, CODE)]);
    (dir, sha)
}

fn row_of(id: &str, line: usize, snippet: &str) -> Finding {
    Finding {
        rule_id: id.to_string(),
        ..model_row(PATH, line, snippet)
    }
}

/// The report of `rows`, without the finder coverage that would hold every row of the repository.
fn sealed(mut rows: Vec<Finding>, sha: &str) -> SealedReport {
    for f in &mut rows {
        f.captures.insert(
            evidence_check::MODEL_WRITTEN_CAPTURE.to_string(),
            "yes".to_string(),
        );
    }
    sealed_with(rows, Some(sha), false)
}

#[tokio::test]
async fn the_re_check_answers_as_the_scan_did() {
    let (dir, sha) = repository();
    let mut rows = vec![
        row_of("AI-TWO-LINES", 1, TWO_LINES),
        row_of("AI-LEFT-OUT", 9, LEFT_OUT),
        row_of("AI-ALTERED", 1, &LEFT_OUT.replace("remove(id)", "keep(id)")),
    ];
    let files = [(PATH.to_string(), CODE.to_string())];
    evidence_check::verify_evidence(&mut rows, &files, None);
    assert_eq!(rows.iter().map(|f| f.line).collect::<Vec<_>>(), [8, 1, 1]);

    let report = sealed(rows, &sha);
    let found = find_holds(&report, &report.findings, &clones(dir.path()))
        .await
        .expect("the clone is there");
    assert!(found.is_empty(), "no hold beside the scan's own: {found:?}");
    assert_eq!(hold_reason(&report, PATH, "AI-TWO-LINES"), None);
    assert_eq!(hold_reason(&report, PATH, "AI-LEFT-OUT"), None);
    assert_eq!(
        hold_reason(&report, PATH, "AI-ALTERED"),
        Some("the quoted snippet was not found within 3 lines of line 1")
    );
}

#[tokio::test]
async fn an_inspection_saved_before_the_scan_found_such_quotes_keeps_its_lines_and_holds() {
    let (dir, sha) = repository();
    let held = |id: &str, line: usize, snippet: &str| {
        let mut f = row_of(id, line, snippet);
        f.captures.insert(
            EVIDENCE_UNVERIFIED_CAPTURE.to_string(),
            evidence_check::quote_reason(line),
        );
        f
    };
    let rows = vec![
        held("AI-TWO-LINES", 1, TWO_LINES),
        held("AI-LEFT-OUT", 1, LEFT_OUT),
    ];
    let before = sealed(rows, &sha);
    // Written out and opened again.
    let text = serde_json::to_string(&*before).expect("written");
    let opened: ScanReport = serde_json::from_str(&text).expect("opened");
    let opened = opened.seal();
    let after = recheck_for_client_export(&opened, &clones(dir.path()))
        .await
        .expect("the clone is there");
    for id in ["AI-TWO-LINES", "AI-LEFT-OUT"] {
        let (old, new) = (row(&before, PATH, id), row(&after, PATH, id));
        assert_eq!(old, new, "nothing about the row changes");
        assert_eq!(finding_key(old), finding_key(new));
        assert!(new.captures.contains_key(EVIDENCE_UNVERIFIED_CAPTURE));
    }
}

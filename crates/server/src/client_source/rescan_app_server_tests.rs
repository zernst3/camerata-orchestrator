//! "Rescan changes" and the differences between an app and its server (#1839). Such a row is about two
//! files, and a rescan reads only the changed ones: it neither claims a difference that somebody has
//! repaired nor drops one that is still there. It asks.

use std::sync::Arc;

use super::rescan_judgment_tests::*;
use super::rescan_not_read_tests::cells_of;
use super::rescan_one_story_tests::*;
use super::rescan_stopped_tests::a_unit_of;
use super::rescan_tests::{inspect_in_full, rig, Rig};
use crate::ai_audit::agent_finder::run::with_agent_override;
use crate::ai_audit::title_and_explanation;
use crate::app_server::stage::RULE;
use crate::cockpit_stop_resume_tests::StandIn;
use crate::onboard::{Finding, ScanReport};
use crate::test_git::{commit_all, write_file};

const APP: &str = "// The calls of the app.
import { api } from \"./http\";

export const orders = () => api.get(\"/api/orders\");

// Remind the customer.
export const remind = () => api.post(\"/api/orders/remind\");
";
const SERVER: &str = "app.get(\"/api/orders\", list);\n";
const SAYS: &str = "The app calls an address the server does not have";
const ASKS: &str = "The app may call an address the server does not have";

pub(super) fn agent() -> Arc<StandIn> {
    Arc::new(StandIn::default().and_listing_both_ends())
}

/// The rows of the comparison.
pub(super) fn rows(report: &ScanReport) -> Vec<&Finding> {
    let rows = report.findings.iter();
    rows.filter(|f| f.rule_id == RULE).collect()
}

/// The file, the line, the title and whether it waits for a person.
pub(super) fn told(report: &ScanReport) -> Vec<(&str, usize, &str, bool)> {
    let rows = rows(report).into_iter();
    rows.map(|f| {
        let title = title_and_explanation(f).0;
        (f.path.as_str(), f.line, title, f.needs_review)
    })
    .collect()
}

/// An inspection of an app that calls an address its server doesn't have.
async fn inspected() -> Rig {
    let rig = rig();
    let dir = &rig.fx.checkout;
    write_file(dir, "src/api.ts", APP);
    write_file(dir, "src/server.js", SERVER);
    commit_all(dir, "an app and its server");
    select_with_the_agent(&rig, &[RULE]);
    with_agent_override(agent(), inspect_in_full(&rig)).await;
    assert_eq!(told(&latest(&rig)), [("src/api.ts", 7, SAYS, false)]);
    rig
}

async fn rescan_of(rig: &Rig, path: &str, text: &str) -> ScanReport {
    write_file(&rig.fx.checkout, path, text);
    commit_all(&rig.fx.checkout, "a change");
    with_agent_override(agent(), rescan(rig)).await
}

/// The server gets the address, and the file of the call stays as it was. The rescan does not say any
/// more that the address is missing, in the report and in the text a client reads. It asks, and so does
/// the next one, in the same words. A full inspection has no such row.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_repaired_difference_is_not_claimed_by_a_rescan() {
    let rig = inspected().await;
    let mended = format!("{SERVER}app.post(\"/api/orders/remind\", remind);\n");
    let after = rescan_of(&rig, "src/server.js", &mended).await;
    assert_eq!(told(&after), [("src/api.ts", 7, ASKS, true)]);
    let first = rows(&after)[0].clone();
    let said = title_and_explanation(&first).1;
    assert!(said.starts_with("An earlier inspection compared"), "{said}");
    assert!(said.contains("Check whether it is still so"), "{said}");
    let fix = first.fix_specific.as_deref().unwrap();
    assert!(fix.starts_with("When it is still so: "), "{fix}");
    let cells = cells_of(&after, RULE).await;
    assert!(!cells.iter().any(|c| c.contains("clean")), "{cells:?}");

    let next = rescan_of(&rig, "src/other.ts", "export const a = 1;\n").await;
    assert_eq!(told(&next), told(&after));
    let second = rows(&next)[0];
    assert_eq!(second.detail, first.detail);
    assert_eq!(second.fix_specific, first.fix_specific);
    assert_eq!(second.severity, first.severity);

    with_agent_override(agent(), inspect_in_full(&rig)).await;
    assert_eq!(told(&latest(&rig)), []);
}

/// The file of the call changes, and the call still stands there: the difference is still real, and the
/// rescan can't see that. It asks at the line where the call is now. A full inspection finds it again.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_real_difference_is_not_dropped_when_the_file_of_its_call_changes() {
    let other_words = APP.replace(
        "api.post(\"/api/orders/remind\")",
        "api.post(\"/api/orders/remind\", {})",
    );
    for (text, line) in [(format!("// Another line.\n{APP}"), 8), (other_words, 7)] {
        let rig = inspected().await;
        let after = rescan_of(&rig, "src/api.ts", &text).await;
        assert_eq!(told(&after), [("src/api.ts", line, ASKS, true)]);
        let row = rows(&after)[0];
        let quoted = text.lines().nth(line - 1).unwrap();
        assert_eq!(row.snippet, quoted);

        with_agent_override(agent(), inspect_in_full(&rig)).await;
        assert_eq!(told(&latest(&rig)), [("src/api.ts", line, SAYS, false)]);
    }
}

/// Let the reviewer of the groups answer. When it doesn't, the review has a failed part, and a unit
/// reads "not rechecked" for each finding that is not there.
pub(super) fn let_the_groups_be_read(rig: &Rig) {
    rig.answer(
        "'Rule group node: '",
        &serde_json::json!({
            "summary": "The calls and the server do not agree.",
            "subgroups": [{
                "label": "Addresses", "cause": "an address that is not there",
                "summary": "The app calls an address that the server does not have.",
            }],
            "outliers": [], "escalations": [], "disagreements": [],
        }),
    );
}

/// How many findings the cover says were carried on.
fn carried(report: &ScanReport) -> usize {
    report.ledger.incremental().unwrap().carried_findings
}

/// One commit mends the server and changes another line of the app's file. The rescan compared the two
/// places itself, so it neither asks nor says that nobody compared them, and the cover counts no
/// question.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_difference_that_the_rescan_compared_and_that_is_gone_is_not_asked_about() {
    let rig = inspected().await;
    let mended = format!("{SERVER}app.post(\"/api/orders/remind\", remind);\n");
    write_file(&rig.fx.checkout, "src/server.js", &mended);
    let after = rescan_of(&rig, "src/api.ts", &format!("// Another line.\n{APP}")).await;
    assert_eq!(told(&after), []);
    let cells = cells_of(&after, RULE).await;
    assert!(!cells.iter().any(|c| c.contains("clean")), "{cells:?}");
    assert_eq!(carried(&after), 0);

    with_agent_override(agent(), inspect_in_full(&rig)).await;
    assert_eq!(told(&latest(&rig)), []);
}

/// The same commit without the mended address. A rescan can't say that an address is missing, so the
/// question stays, and the cover counts it.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_real_difference_is_not_dropped_when_both_files_change() {
    let rig = inspected().await;
    let other = format!("{SERVER}app.get(\"/api/orders/late\", late);\n");
    write_file(&rig.fx.checkout, "src/server.js", &other);
    let after = rescan_of(&rig, "src/api.ts", &format!("// Another line.\n{APP}")).await;
    assert_eq!(told(&after), [("src/api.ts", 8, ASKS, true)]);
    assert_eq!(carried(&after), 1);

    with_agent_override(agent(), inspect_in_full(&rig)).await;
    assert_eq!(told(&latest(&rig)), [("src/api.ts", 8, SAYS, false)]);
}

/// The address stands in another file. The call's line is written anew, and nothing in it says so. The
/// list of the rescan has the call, so the question stands there. When the call is taken out, the list
/// of the file says that too.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_real_difference_is_not_dropped_when_its_new_line_shows_no_address() {
    let app = APP.replace("\"/api/orders/remind\"", "paths.remind");
    let anew = format!("//\n{}", app.replace("paths.remind", "paths.remind, {}"));
    let without = app.replace("api.post(paths.remind)", "undefined");
    let rig = rig();
    let dir = &rig.fx.checkout;
    write_file(dir, "src/api.ts", &app);
    let paths = "export const paths = { remind: \"/api/orders/remind\" };\n";
    write_file(dir, "src/paths.ts", paths);
    write_file(dir, "src/server.js", SERVER);
    commit_all(dir, "an app and its server");
    select_with_the_agent(&rig, &[RULE]);
    with_agent_override(agent(), inspect_in_full(&rig)).await;
    assert_eq!(told(&latest(&rig)), [("src/api.ts", 7, SAYS, false)]);

    let after = rescan_of(&rig, "src/api.ts", &anew).await;
    assert_eq!(told(&after), [("src/api.ts", 8, ASKS, true)]);
    assert_eq!(rows(&after)[0].snippet, anew.lines().nth(7).unwrap());
    let after = rescan_of(&rig, "src/api.ts", &without).await;
    assert_eq!(told(&after), []);
}

/// The page reads a name that the server doesn't send, and the call stands in another file or right
/// above. The row stands where the name is read. Its line is written anew, and nothing is mended: the
/// rescan asks at the new line, and the unit of the row doesn't say that it is gone. It is gone when
/// the page reads the name no more.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_name_that_is_read_away_from_its_call_is_not_dropped_when_its_line_is_written_anew() {
    const READS: &str = "The app reads what the server does not send";
    const MAY_READ: &str = "The app may read what the server does not send";
    const CALL: &str =
        "export const late = () => api.get(\"/api/orders/late\").then(({ id, due }) => ({ id, due }));\n";
    let server = "app.get(\"/api/orders/late\", (_, r) => r.json({ id }));\n";
    let page = |show: &str| format!("export const page = (order) => {{\n{show}\n}};\n");
    for (is_beside, before, now, line) in [
        (
            false,
            "  show(order.due);",
            "  show(order.due, \"EUR\");",
            2,
        ),
        (
            false,
            "  show(order.due);",
            "  show(\n    order.due,\n  );",
            3,
        ),
        (false, "  show(order.due);", "  show(order.id);", 0),
        // The line has an address, and it isn't the one of the call.
        (
            true,
            "  link(\"/orders/1\", order.due);",
            "  link(\"/orders/2\", order.due);",
            3,
        ),
    ] {
        let rig = rig();
        let dir = &rig.fx.checkout;
        let beside = if is_beside { CALL } else { "" };
        if !is_beside {
            write_file(dir, "src/api.ts", CALL);
        }
        write_file(dir, "src/page.ts", &format!("{beside}{}", page(before)));
        write_file(dir, "src/server.js", server);
        commit_all(dir, "a page, a call and a server");
        select_with_the_agent(&rig, &[RULE]);
        let_the_groups_be_read(&rig);
        with_agent_override(agent(), inspect_in_full(&rig)).await;
        let (state, project) = (&rig.fx.state, &rig.fx.project_id);
        let base = state.inspections.latest(project).unwrap();
        let at = 2 + usize::from(is_beside);
        assert_eq!(told(&base.report), [("src/page.ts", at, READS, false)]);
        let unit = a_unit_of(&rig, &base, rows(&base.report)[0]);

        let after = rescan_of(&rig, "src/page.ts", &format!("{beside}{}", page(now))).await;
        let result = state.uow.get(&unit).unwrap().retests.remove(0);
        assert!(!result.ai_incomplete, "{result:?}");
        let counts = (result.resolved.len(), result.not_rechecked.len());
        if line == 0 {
            assert_eq!((told(&after), counts), (vec![], (1, 0)), "{now}");
            continue;
        }
        let asked = vec![("src/page.ts", line, MAY_READ, true)];
        assert_eq!((told(&after), counts), (asked, (0, 1)), "{now}");
        with_agent_override(agent(), inspect_in_full(&rig)).await;
        assert_eq!(told(&latest(&rig)), [("src/page.ts", line, READS, false)]);
    }
}

/// The file of the call gets another name. The question goes with the call.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_real_difference_is_not_dropped_when_the_file_of_its_call_is_renamed() {
    let rig = inspected().await;
    std::fs::remove_file(rig.fx.checkout.join("src/api.ts")).unwrap();
    let after = rescan_of(&rig, "src/calls.ts", APP).await;
    assert_eq!(told(&after), [("src/calls.ts", 7, ASKS, true)]);
}

/// The look-alikes: the call is gone, or its file is. Then there is nothing to ask.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_difference_whose_call_is_gone_is_not_asked_about() {
    let rig = inspected().await;
    let without: String = APP.lines().take(5).map(|l| format!("{l}\n")).collect();
    let after = rescan_of(&rig, "src/api.ts", &without).await;
    assert_eq!(told(&after), []);

    let rig = inspected().await;
    std::fs::remove_file(rig.fx.checkout.join("src/api.ts")).unwrap();
    let after = rescan_of(&rig, "src/more.ts", "export const a = 1;\n").await;
    assert_eq!(told(&after), []);
}

/// The app calls a server whose address is a setting. Two servers could be the one, and `acme/lib`
/// answers more of the calls. It doesn't give the name that the app reads. A rescan reads only the
/// app's repository, so it holds the calls against the small server there, which gives it. That says
/// nothing about the earlier difference, and the question stays.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_difference_with_another_server_is_not_settled_by_the_one_that_was_read() {
    const LATE: &str = "app.get(\"/api/orders/late\", (_, r) => r.json({ id, due }));\n";
    let calls = ["orders", "customers", "invoices", "payments"];
    let call =
        |name: &str| format!("export const {name} = () => api.get(\"/api/{name}\", API_URL);\n");
    let route = |name: &str| format!("app.get(\"/api/{name}\", {name});\n");
    let app: String = calls.map(call).concat();
    let app = format!(
        "{app}export const late = () =>
  api.get(\"/api/orders/late\", API_URL).then(({{ id, due }}) => [id, due]);\n"
    );
    let small = format!(
        "{LATE}{}",
        calls[..3].iter().map(|c| route(c)).collect::<String>()
    );
    let main = LATE.replace("id, due", "id") + &calls.map(route).concat();

    let rig = rig();
    let lib = rig.fx.add_repo(LIB);
    write_file(&lib, "src/server.js", &main);
    commit_all(&lib, "the main server");
    write_file(&rig.fx.checkout, "src/api.ts", &app);
    write_file(&rig.fx.checkout, "src/server.js", &small);
    commit_all(&rig.fx.checkout, "an app and a small server");
    select_with_the_agent(&rig, &[RULE]);
    with_agent_override(agent(), inspect_in_full(&rig)).await;
    let says = "The app reads what the server does not send";
    let before = latest(&rig);
    assert_eq!(told(&before), [("src/api.ts", 6, says, false)]);
    let server = |report: &ScanReport| rows(report)[0].compared_with.clone().unwrap().repo;
    assert_eq!(server(&before), LIB);

    write_file(
        &rig.fx.checkout,
        "src/server.js",
        &format!("// Small.\n{small}"),
    );
    let after = rescan_of(&rig, "src/api.ts", &format!("// Calls.\n{app}")).await;
    let asks = "The app may read what the server does not send";
    assert_eq!(told(&after), [("src/api.ts", 7, asks, true)]);
    assert_eq!((server(&after).as_str(), carried(&after)), (LIB, 1));

    with_agent_override(agent(), inspect_in_full(&rig)).await;
    assert_eq!(told(&latest(&rig)), [("src/api.ts", 7, says, false)]);
}

/// A unit made of such a row. The rescan only asks about it, so the unit says that nobody looked:
/// when the server got the address, which is the fix, and when the call is still there in other words
/// or in another file.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_unit_does_not_claim_what_the_rescan_only_asks() {
    let mended = format!("{SERVER}app.post(\"/api/orders/remind\", remind);\n");
    let other_words = APP.replace("/api/orders/remind\")", "/api/orders/remind\", {})");
    for (path, text, is_moved) in [
        ("src/server.js", mended.as_str(), false),
        ("src/api.ts", other_words.as_str(), false),
        ("src/calls.ts", APP, true),
    ] {
        let rig = inspected().await;
        let_the_groups_be_read(&rig);
        let (state, project) = (&rig.fx.state, &rig.fx.project_id);
        let base = state.inspections.latest(project).unwrap();
        let unit = a_unit_of(&rig, &base, rows(&base.report)[0]);
        if is_moved {
            std::fs::remove_file(rig.fx.checkout.join("src/api.ts")).unwrap();
        }
        let after = rescan_of(&rig, path, text).await;
        assert_eq!(told(&after)[0].2, ASKS);
        let result = state.uow.get(&unit).unwrap().retests.remove(0);
        let counts = (
            result.resolved.len(),
            result.still_open.len(),
            result.not_rechecked.len(),
            result.moved.len(),
        );
        assert_eq!(counts, (0, 0, 1, 0), "{path}: {result:?}");
        assert!(
            !result.ai_incomplete,
            "the review says it, not a failed part"
        );
    }
}

/// The app's file has a second difference, which is not in the unit, and the rescan still asks about
/// it. The unit's own is settled: the server got the address and the rescan compared the two, or the
/// call is gone. That neighbour says nothing about it.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_unit_is_told_that_its_finding_is_gone_beside_a_question_about_another_one() {
    let names = ["customers", "invoices", "payments"];
    let more = names.map(|n| format!("api.get(\"/api/{n}\", API_URL);\n"));
    let routes = names.map(|n| format!("app.get(\"/api/{n}\", {n});\n"));
    let server = format!("{SERVER}{}", routes.concat());
    let app = format!("{APP}export const late = () => api.put(\"/api/orders/late\", API_URL);\n");
    let mended = format!("{server}app.post(\"/api/orders/remind\", remind);\n");
    let without = app.replace("api.post(\"/api/orders/remind\")", "undefined");
    let moved = format!("// Another line.\n{app}");
    for (server_now, app_now, line) in [(&mended, &moved, 9), (&server, &without, 8)] {
        let rig = rig();
        let dir = &rig.fx.checkout;
        write_file(dir, "src/api.ts", &app);
        write_file(dir, "src/more.ts", &more.concat());
        write_file(dir, "src/server.js", &server);
        commit_all(dir, "an app and its server");
        select_with_the_agent(&rig, &[RULE]);
        let_the_groups_be_read(&rig);
        with_agent_override(agent(), inspect_in_full(&rig)).await;
        let (state, project) = (&rig.fx.state, &rig.fx.project_id);
        let base = state.inspections.latest(project).unwrap();
        let lines: Vec<_> = rows(&base.report).iter().map(|f| f.line).collect();
        assert_eq!(lines, [7, 8]);
        let unit = a_unit_of(&rig, &base, rows(&base.report)[0]);

        write_file(dir, "src/server.js", server_now);
        let after = rescan_of(&rig, "src/api.ts", app_now).await;
        assert_eq!(told(&after), [("src/api.ts", line, ASKS, true)]);
        let result = state.uow.get(&unit).unwrap().retests.remove(0);
        assert_eq!(result.resolved.len(), 1, "{result:?}");
        assert!(!result.ai_incomplete);
    }
}

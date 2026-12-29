//! "Rescan changes" and two differences that look alike (#1839). Two calls of one address each read a
//! name that the server does not send, so both have one title, and after a change both can stand on one
//! line. What a rescan finds, and what a person decided, of the one says nothing of the other.

use super::rescan_app_server_tests::{agent, let_the_groups_be_read, rows};
use super::rescan_judgment_tests::{latest, rescan};
use super::rescan_one_story_tests::select_with_the_agent;
use super::rescan_stopped_tests::a_unit_of;
use super::rescan_tests::{inspect_in_full, rig, Rig};
use crate::ai_audit::agent_finder::run::with_agent_override;
use crate::app_server::stage::RULE;
use crate::onboard::Finding;
use crate::test_git::{commit_all, write_file};

const API: &str = "src/api.ts";
const LATE: &str = "src/late.ts";
const MORE: &str = "src/more.ts";
const PAGE: &str = "src/page.ts";
const SERVER: &str = "src/server.js";

const READS_DUE: &str =
    "export const late = () => api.get(\"/api/orders/late\").then(({ id, due }) => [id, due]);\n";
/// The same call when it gives the whole answer on. The lists don't show all names.
const GIVES_ON: &str = "export const late = () => api.get(\"/api/orders/late\").then(give);\n";
/// And with an address that isn't shown.
const HIDDEN: &str =
    "export const late = (id) => api.get(address(id)).then(({ id, due }) => [id, due]);\n";
const READS_TOTAL: &str =
    "export const more = () => api.get(\"/api/orders/late\").then(({ id, total }) => [id, total]);\n";
/// A call of the same address that fits.
const FITS: &str =
    "export const ids = () => api.get(\"/api/orders/late\").then(({ id }) => [id]);\n";
const SHOWS: &str = "export const page = (order) => {\n  show(order.due);\n};\n";
const EMPTY: &str = "export const page = 1;\n";
const GIVES_ID: &str = "app.get(\"/api/orders/late\", (_, r) => r.json({ id }));\n";

/// A row: its place, the name it is about, and whether it only asks.
type Told = (&'static str, usize, &'static str, bool);
/// What a unit says of its one finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Unit {
    Gone,
    StillThere,
    NotRechecked,
}
use Unit::{Gone, NotRechecked, StillThere};

fn name_of(f: &Finding) -> &'static str {
    let names = [
        ("due", "reads `due` from"),
        ("total", "reads `total` from"),
        ("due and total", "reads `due`, `total` from"),
    ];
    let mut names = names.iter().filter(|(_, said)| f.detail.contains(said));
    names.next().expect("a name that is read").0
}

struct Story {
    rig: Rig,
    /// What the full inspection found, each with a unit of its own.
    found: Vec<(Finding, String)>,
}

impl Story {
    /// A full inspection of these files, which finds `found`.
    async fn of(files: &[(&str, &str)], found: &[Told]) -> Self {
        let rig = rig();
        for (path, text) in files {
            write_file(&rig.fx.checkout, path, text);
        }
        commit_all(&rig.fx.checkout, "an app and its server");
        select_with_the_agent(&rig, &[RULE]);
        let_the_groups_be_read(&rig);
        with_agent_override(agent(), inspect_in_full(&rig)).await;
        assert_eq!(told(&rig), sorted(found));
        let project = &rig.fx.project_id;
        let base = rig.fx.state.inspections.latest(project).unwrap();
        let all = found.iter().map(|one| {
            let mut rows = rows(&base.report).into_iter();
            let row = rows.find(|f| (f.path.as_str(), f.line, name_of(f)) == (one.0, one.1, one.2));
            let row = row.unwrap();
            (row.clone(), a_unit_of(&rig, &base, row))
        });
        let found = all.collect();
        Story { rig, found }
    }

    /// One commit with these files, and a rescan. `now` is what the report says then, and `units` what
    /// the unit of each earlier finding says.
    async fn change(&self, files: &[(&str, &str)], now: &[Told], units: &[Unit]) {
        for (path, text) in files {
            write_file(&self.rig.fx.checkout, path, text);
        }
        commit_all(&self.rig.fx.checkout, "a change");
        with_agent_override(agent(), rescan(&self.rig)).await;
        assert_eq!(told(&self.rig), sorted(now), "{files:?}");
        let said = self.found.iter().map(|(_, unit)| {
            let unit = self.rig.fx.state.uow.get(unit).unwrap();
            let result = unit.retests.last().unwrap();
            assert!(!result.ai_incomplete, "{result:?}");
            match (result.resolved.len(), result.still_open.len()) {
                (1, 0) => Gone,
                (0, 1) => StillThere,
                (0, 0) => NotRechecked,
                other => panic!("{other:?}"),
            }
        });
        assert_eq!(said.collect::<Vec<_>>(), units, "the units, {files:?}");
    }

    /// The key that a decision on the row about `name` is kept by.
    fn key_of(&self, name: &str) -> String {
        let report = latest(&self.rig);
        let row = rows(&report).into_iter().find(|f| name_of(f) == name);
        row.unwrap().site_key.clone()
    }

    fn earlier_key_of(&self, name: &str) -> &str {
        let row = self.found.iter().find(|(f, _)| name_of(f) == name);
        &row.unwrap().0.site_key
    }
}

fn sorted(rows: &[Told]) -> Vec<(String, usize, &'static str, bool)> {
    let rows = rows.iter();
    let mut rows: Vec<_> = rows.map(|r| (r.0.to_string(), r.1, r.2, r.3)).collect();
    rows.sort();
    rows
}

fn told(rig: &Rig) -> Vec<(String, usize, &'static str, bool)> {
    let report = latest(rig);
    let all = rows(&report).into_iter();
    let mut all: Vec<_> = all
        .map(|f| (f.path.clone(), f.line, name_of(f), f.needs_review))
        .collect();
    all.sort();
    all
}

const FOUND: bool = false;
const ASKS: bool = true;

fn commented(text: &str) -> String {
    format!("// Another line.\n{text}")
}

/// Both calls stand in one file. The first one goes to a new file or doesn't show its address any more,
/// and nobody can compare it. The question about it lands on the line of the second call, where the
/// rescan finds the other difference.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_question_stays_beside_another_difference_on_its_line() {
    let both = format!("{READS_DUE}{READS_TOTAL}");
    let server = commented(GIVES_ID);
    let hidden = format!("{HIDDEN}{READS_TOTAL}");
    for (after, line) in [
        (vec![(API, READS_TOTAL), (LATE, GIVES_ON)], 1),
        (vec![(API, hidden.as_str())], 2),
    ] {
        let found = [(API, 1, "due", FOUND), (API, 2, "total", FOUND)];
        let story = Story::of(&[(API, &both), (SERVER, GIVES_ID)], &found).await;
        let after: Vec<_> = after
            .into_iter()
            .chain([(SERVER, server.as_str())])
            .collect();
        let now = [(API, line, "due", ASKS), (API, line, "total", FOUND)];
        Box::pin(story.change(&after, &now, &[NotRechecked, StillThere])).await;
    }
}

/// The calls stand in two files, and the second one starts to read a name of its own in the same commit.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_question_stays_beside_a_difference_that_is_new() {
    let files = [(API, READS_DUE), (MORE, FITS), (SERVER, GIVES_ID)];
    let story = Story::of(&files, &[(API, 1, "due", FOUND)]).await;
    let server = commented(GIVES_ID);
    let after = [
        (API, EMPTY),
        // It comes after the other one by name, so the question goes to the first.
        ("src/zz.ts", GIVES_ON),
        (MORE, READS_TOTAL),
        (SERVER, &server),
    ];
    let now = [(MORE, 1, "due", ASKS), (MORE, 1, "total", FOUND)];
    story.change(&after, &now, &[NotRechecked]).await;
}

/// The counter-check: the rescan finds the same difference at the place of the question, and only the
/// line of the server is another one. One row says it. Whether the first call still differs nobody knows,
/// so the unit doesn't say that it is gone.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_question_goes_when_the_rescan_finds_the_same_difference_on_its_line() {
    let files = [(API, READS_DUE), (MORE, FITS), (SERVER, GIVES_ID)];
    let story = Story::of(&files, &[(API, 1, "due", FOUND)]).await;
    let server = commented(GIVES_ID);
    let more = READS_DUE.replace("late =", "more =");
    let after = [
        (API, EMPTY),
        ("src/zz.ts", HIDDEN),
        (MORE, &more),
        (SERVER, &server),
    ];
    let now = [(MORE, 1, "due", FOUND)];
    story.change(&after, &now, &[NotRechecked]).await;
}

/// One finding says two names. One commit mends one of them and touches the server, or takes the address of
/// the server to another file and writes the call anew. The rescan finds what is left itself, in other
/// words. The unit doesn't say that it is gone.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_difference_that_is_mended_in_part_is_still_there() {
    let both = READS_DUE.replace("id, due", "id, due, total");
    let anew = both.replace("late =", "of =");
    let server = commented(GIVES_ID);
    for (after, name) in [
        (vec![(API, READS_DUE), (SERVER, server.as_str())], "due"),
        (
            vec![
                (API, anew.as_str()),
                (SERVER, EMPTY),
                ("src/late.js", GIVES_ID),
            ],
            "due and total",
        ),
    ] {
        let found = [(API, 1, "due and total", FOUND)];
        let story = Story::of(&[(API, &both), (SERVER, GIVES_ID)], &found).await;
        Box::pin(story.change(&after, &[(API, 1, name, FOUND)], &[StillThere])).await;
    }
}

/// Two calls, one with two names and one with one of them. One commit mends the second call in full and the
/// first one in part, and writes its line anew. What is left has the words of the second row, and still both
/// units don't say that it is gone.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn what_is_left_beside_a_call_that_is_mended_is_still_there() {
    let both = READS_DUE.replace("id, due", "id, due, total");
    let found = [(API, 1, "due and total", FOUND), (MORE, 1, "due", FOUND)];
    let files = [(API, both.as_str()), (MORE, READS_DUE), (SERVER, GIVES_ID)];
    let story = Story::of(&files, &found).await;
    let (anew, server) = (READS_DUE.replace("late =", "of ="), commented(GIVES_ID));
    let after = [(API, anew.as_str()), (MORE, FITS), (SERVER, &server)];
    let now = [(API, 1, "due", FOUND)];
    story.change(&after, &now, &[StillThere, StillThere]).await;
}

/// The page reads the name, and the call stands in another file, which this rescan did not read. The page
/// also has a call of the same address that fits. That one settles nothing.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_call_beside_the_name_that_is_read_settles_nothing() {
    let page = format!("{SHOWS}{FITS}");
    let files = [(API, READS_DUE), (PAGE, &page), (SERVER, GIVES_ID)];
    let story = Story::of(&files, &[(PAGE, 2, "due", FOUND)]).await;
    let page = format!("{page}// Another line.\n");
    let server = commented(GIVES_ID);
    let after = [(PAGE, page.as_str()), (SERVER, &server)];
    let now = [(PAGE, 2, "due", ASKS)];
    story.change(&after, &now, &[NotRechecked]).await;
}

/// The call goes away from its file first, and the page stays as it was. The next commit touches the file
/// that the call stood in, the page and the server. The call that is left in the page settles nothing.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_name_whose_call_went_elsewhere_is_not_settled_by_the_call_that_is_left() {
    let page = format!("{SHOWS}{FITS}");
    let files = [(API, READS_DUE), (PAGE, &page), (SERVER, GIVES_ID)];
    let story = Story::of(&files, &[(PAGE, 2, "due", FOUND)]).await;
    let now = [(PAGE, 2, "due", ASKS)];
    let after = [(API, EMPTY), (LATE, GIVES_ON)];
    story.change(&after, &now, &[NotRechecked]).await;
    let (page, api, server) = (
        format!("{page}// Another line.\n"),
        commented(EMPTY),
        commented(GIVES_ID),
    );
    let after = [(PAGE, page.as_str()), (API, &api), (SERVER, &server)];
    story.change(&after, &now, &[NotRechecked]).await;
}

/// What a person decided of a row hangs on its file, its rule and its line of code. The question about
/// the first call lands on the line of the second one, whose difference is mended. It must not take the
/// decision on that one over. A question that stays where it was keeps its own.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_question_takes_no_decision_of_another_finding_over() {
    let both = format!("{READS_DUE}{READS_TOTAL}");
    let found = [(API, 1, "due", FOUND), (API, 2, "total", FOUND)];
    let story = Story::of(&[(API, &both), (SERVER, GIVES_ID)], &found).await;
    let more = commented(GIVES_ID);
    let now = [(API, 1, "due", ASKS), (API, 2, "total", ASKS)];
    story
        .change(&[(SERVER, &more)], &now, &[NotRechecked, NotRechecked])
        .await;
    for name in ["due", "total"] {
        assert_eq!(story.key_of(name), story.earlier_key_of(name));
    }
    let mended = GIVES_ID.replace("{ id }", "{ id, total }");
    let after = [(API, READS_TOTAL), (LATE, GIVES_ON), (SERVER, &mended)];
    let now = [(API, 1, "due", ASKS)];
    // The question stands on the line of the second finding, so its unit doesn't say that it is gone.
    let units = [NotRechecked, NotRechecked];
    story.change(&after, &now, &units).await;
    let key = story.key_of("due");
    assert_ne!(key, story.earlier_key_of("total"));
    // Another rescan that touches nothing of it finds the key again.
    let after = [("src/other.ts", EMPTY)];
    story.change(&after, &now, &units).await;
    assert_eq!(story.key_of("due"), key);
}

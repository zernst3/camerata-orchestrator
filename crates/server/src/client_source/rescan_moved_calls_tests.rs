//! "Rescan changes" when the code of a difference between an app and its server goes to another file or
//! stands beside another call (#1839). In each story the inspection finds the differences, units are made
//! of them, a commit changes the code, and a rescan and a full inspection read it. The rescan asks about
//! each difference that the full inspection finds again, at the same place, and no unit says that it is
//! gone.

use super::rescan_app_server_tests::{agent, let_the_groups_be_read, rows, told};
use super::rescan_judgment_tests::*;
use super::rescan_one_story_tests::*;
use super::rescan_stopped_tests::{a_unit_of, a_unit_of_all};
use super::rescan_tests::{inspect_in_full, rig, Rig};
use crate::ai_audit::agent_finder::run::with_agent_override;
use crate::app_server::stage::RULE;
use crate::onboard::ScanReport;
use crate::test_git::{commit_all, write_file};

const SERVER: (&str, &str) = ("src/server.js", "app.get(\"/api/orders\", list);\n");
const PATHS: (&str, &str) = (
    "src/paths.ts",
    "export const paths = { remind: \"/api/orders/remind\" };\n",
);

struct Story<'a> {
    before: &'a [(&'a str, &'a str)],
    /// Where the differences stand then.
    found: &'a [(&'a str, usize)],
    /// The files that change, and the ones that go.
    after: &'a [(&'a str, Option<&'a str>)],
    /// Where each difference stands now, or `None` when it is gone.
    now: &'a [Option<(&'a str, usize)>],
}

/// The places of the rows, sorted, all of them questions or none.
fn places(report: &ScanReport, are_questions: bool) -> Vec<(String, usize)> {
    let told = told(report);
    assert!(told.iter().all(|t| t.3 == are_questions), "{told:?}");
    let mut places: Vec<_> = told.iter().map(|t| (t.0.to_string(), t.1)).collect();
    places.sort();
    places
}

async fn play(story: &Story<'_>) {
    // On the heap, here and below: a test plays up to three stories on the 2 MiB stack of its thread.
    let Played { rig, mut still, .. } = Box::pin(rescanned(story)).await;
    // Nobody can compare a call whose address the code doesn't show, so a full inspection has no row.
    still.retain(|(path, line)| {
        let text = std::fs::read_to_string(rig.fx.checkout.join(path)).unwrap();
        !text.lines().nth(line - 1).unwrap().contains("(address(")
    });
    in_full(&rig, &still).await;
}

/// Where a full inspection of the changed code finds the differences.
async fn in_full(rig: &Rig, places_now: &[(String, usize)]) {
    Box::pin(with_agent_override(agent(), inspect_in_full(rig))).await;
    assert_eq!(places(&latest(rig), false), places_now, "in full");
}

/// A story after a rescan.
struct Played {
    rig: Rig,
    /// A unit of each difference, and one of all.
    units: Vec<String>,
    of_all: String,
    /// Where the report asks now.
    still: Vec<(String, usize)>,
    report: ScanReport,
}

impl Played {
    /// One commit with these files, and a rescan. `now` is where each difference stands then.
    async fn change(&mut self, files: &[(&str, Option<&str>)], now: &[Option<(&str, usize)>]) {
        let (rig, all) = (&self.rig, self.units.len());
        let dir = &rig.fx.checkout;
        for (path, text) in files {
            match text {
                Some(text) => write_file(dir, path, text),
                None => std::fs::remove_file(dir.join(path)).unwrap(),
            }
        }
        commit_all(dir, "a change");
        let after = Box::pin(with_agent_override(agent(), rescan(rig))).await;

        let still = now.iter().flatten();
        let mut still: Vec<_> = still
            .map(|(path, line)| (path.to_string(), *line))
            .collect();
        still.sort();
        assert_eq!(places(&after, true), still, "the rescan, {files:?}");
        let result_of = |unit: &str| {
            let mut unit = rig.fx.state.uow.get(unit).unwrap();
            unit.retests.pop().unwrap()
        };
        let mut gone = 0;
        for (unit, now) in self.units.iter().zip(now) {
            let result = result_of(unit);
            assert!(!result.ai_incomplete, "{result:?}");
            let is_gone = usize::from(now.is_none());
            gone += is_gone;
            let counts = (result.resolved.len(), result.not_rechecked.len());
            assert_eq!(counts, (is_gone, 1 - is_gone), "the unit, {files:?}");
        }
        let result = result_of(&self.of_all);
        let counts = (result.resolved.len(), result.not_rechecked.len());
        assert_eq!(counts, (gone, all - gone), "the unit of all");
        (self.still, self.report) = (still, after);
    }
}

/// The story up to the rescan.
async fn rescanned(story: &Story<'_>) -> Played {
    let rig = rig();
    let dir = &rig.fx.checkout;
    for (path, text) in story.before {
        write_file(dir, path, text);
    }
    commit_all(dir, "an app and its server");
    select_with_the_agent(&rig, &[RULE]);
    let_the_groups_be_read(&rig);
    Box::pin(with_agent_override(agent(), inspect_in_full(&rig))).await;
    let (state, project) = (&rig.fx.state, &rig.fx.project_id);
    let base = state.inspections.latest(project).unwrap();
    let all = story.found.iter().map(|(path, line)| {
        let rows = rows(&base.report).into_iter();
        let mut here = rows.filter(|f| (f.path.as_str(), f.line) == (*path, *line));
        here.next()
            .unwrap_or_else(|| panic!("{:?}", told(&base.report)))
    });
    let all: Vec<_> = all.collect();
    assert_eq!(rows(&base.report).len(), all.len());
    let units = all.iter().map(|f| a_unit_of(&rig, &base, f)).collect();
    let of_all = a_unit_of_all(&rig, &base, &all);

    let mut played = Played {
        units,
        of_all,
        still: Vec::new(),
        report: base.report.clone(),
        rig,
    };
    played.change(story.after, story.now).await;
    played
}

const REMIND: &str = "export const remind = () => api.post(\"/api/orders/remind\");\n";
const LATE: &str =
    "export const late = () => api.get(\"/api/orders/late\").then(({ id, due }) => [id, due]);\n";
const GIVES_NO_DUE: (&str, &str) = (
    "src/server.js",
    "app.get(\"/api/orders/late\", (_, r) => r.json({ id }));\n",
);

/// The line of the call goes to another file, as it was or written anew. The old file stays, or it is
/// gone.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_difference_goes_along_with_its_call_to_another_file() {
    let anew = "export const orders = () => api.get(\"/api/orders\");
export const remind = () => api.post(paths.remind, {});\n";
    let moved = format!("\n{REMIND}");
    for (text, old) in [
        (moved.as_str(), Some("export const page = 1;\n")),
        (anew, Some("export * from \"./remind\";\n")),
        (anew, None),
    ] {
        play(&Story {
            before: &[("src/api.ts", REMIND), PATHS, SERVER],
            found: &[("src/api.ts", 1)],
            after: &[("src/api.ts", old), ("src/remind.ts", Some(text))],
            now: &[Some(("src/remind.ts", 2))],
        })
        .await;
    }
}

/// The line that reads the name goes to another file, as it was or written anew.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_difference_goes_along_with_the_name_that_is_read() {
    for (text, line) in [
        (
            "\nexport const due = (order) => {\n  show(order.due);\n};\n",
            3,
        ),
        (
            "export const due = (order) =>\n  show(\n    order.due,\n  );\n",
            3,
        ),
    ] {
        play(&Story {
            before: &[
                ("src/api.ts", LATE),
                (
                    "src/page.ts",
                    "export const page = (order) => {\n  show(order.due);\n};\n",
                ),
                GIVES_NO_DUE,
            ],
            found: &[("src/page.ts", 2)],
            after: &[
                (
                    "src/page.ts",
                    Some("export { due as page } from \"./due\";\n"),
                ),
                ("src/due.ts", Some(text)),
            ],
            now: &[Some(("src/due.ts", line))],
        })
        .await;
    }
}

/// The line that read the name had a link with the end of the call's address, and has none now.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_difference_stays_with_its_name_when_the_link_beside_it_goes() {
    let page = |show: &str| format!("export const page = (order) => {{\n  {show}\n}};\n");
    let before = page("link(\"/orders/late\", order.due);");
    for beside in [false, true] {
        let own = if beside { LATE } else { "" };
        let (before, after) = (
            format!("{own}{before}"),
            format!("{own}{}", page("show(order.due);")),
        );
        let line = 2 + usize::from(beside);
        let mut files = vec![("src/page.ts", before.as_str()), GIVES_NO_DUE];
        files.extend((!beside).then_some(("src/api.ts", LATE)));
        play(&Story {
            before: &files,
            found: &[("src/page.ts", line)],
            after: &[("src/page.ts", Some(&after))],
            now: &[Some(("src/page.ts", line))],
        })
        .await;
    }
}

/// Two calls with one last word stand one below the other, and both differ. The first line is written
/// anew and doesn't show the address, or both move and the first one gets an argument. Each difference
/// stays at its own call. When the first call is taken out, its difference goes.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_difference_is_not_taken_for_the_one_of_the_call_beside_it() {
    let late = "export const again = () => api.post(\"/api/orders/late/remind\");\n";
    let both = format!("{REMIND}{late}");
    let hidden = format!("export const remind = () => api.post(paths.remind);\n{late}");
    let without = format!("export const remind = undefined;\n{late}");
    let drafts = |more: &str, above: &str| {
        format!(
            "{above}export const drafts = () => api.get(\"/api/orders/drafts\"{more});\n\
             export const draft = () => api.post(\"/api/orders/drafts\");\n"
        )
    };
    let commented = drafts("", "// The drafts.\n// And a new one.\n");
    let plain = drafts(", { page: 1 }", "");
    let api = |line: usize| ("src/api.ts", line);
    for (before, found, after, now) in [
        (
            &both,
            [api(1), api(2)],
            &hidden,
            [Some(api(1)), Some(api(2))],
        ),
        (&both, [api(1), api(2)], &without, [None, Some(api(2))]),
        (
            &commented,
            [api(3), api(4)],
            &plain,
            [Some(api(1)), Some(api(2))],
        ),
    ] {
        play(&Story {
            before: &[("src/api.ts", before), PATHS, SERVER],
            found: &found,
            after: &[("src/api.ts", Some(after))],
            now: &now,
        })
        .await;
    }
}

/// Two files call one address, which is one problem with two places. The call of the first file goes
/// into the second one and gets an argument, or it is taken out, or its address isn't shown any more.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn one_of_two_places_goes_and_the_other_one_stays() {
    let other = "export const again = () => api.post(\"/api/orders/remind\", {});\n";
    let joined =
        format!("export const remind = (id) => api.post(\"/api/orders/remind\", id);\n{other}");
    let moved = format!("\n{other}");
    let page = "export const page = 1;\n";
    let hidden = "export const remind = () => api.post(address());\n";
    let there = |line: usize| Some(("src/other.ts", line));
    for (own, others, now) in [
        (page, &joined, [there(1), there(2)]),
        (page, &moved, [None, there(2)]),
        (hidden, &moved, [Some(("src/api.ts", 1)), there(2)]),
    ] {
        play(&Story {
            before: &[("src/api.ts", REMIND), ("src/other.ts", other), SERVER],
            found: &[("src/api.ts", 1), ("src/other.ts", 1)],
            after: &[("src/api.ts", Some(own)), ("src/other.ts", Some(others))],
            now: &now,
        })
        .await;
    }
}

/// Two places of one problem are written anew in one commit. Each goes to a call of its own: in the same
/// file further down, in a new file for each, or one stays and the other one goes to a new file.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn two_places_of_one_problem_go_to_two_calls() {
    let again = REMIND.replace("remind =", "again =");
    let anew = |name: &str| {
        format!("export const {name} = (id) => api.post(\"/api/orders/remind\", id);\n")
    };
    let both = format!("{REMIND}{again}");
    let down = format!("\n\n\n{}{}", anew("send"), anew("resend"));
    let (send, resend) = (anew("send"), anew("resend"));
    let (api, other) = ("src/api.ts", "src/other.ts");
    let (new, new_too) = ("src/send.ts", "src/resend.ts");
    play(&Story {
        before: &[(api, &both), SERVER],
        found: &[(api, 1), (api, 2)],
        after: &[(api, Some(&down))],
        now: &[Some((api, 4)), Some((api, 5))],
    })
    .await;
    play(&Story {
        before: &[(api, REMIND), (other, &again), SERVER],
        found: &[(api, 1), (other, 1)],
        after: &[
            (api, None),
            (other, None),
            (new, Some(&send)),
            (new_too, Some(&resend)),
        ],
        now: &[Some((new, 1)), Some((new_too, 1))],
    })
    .await;
    play(&Story {
        before: &[(api, &both), SERVER],
        found: &[(api, 1), (api, 2)],
        after: &[(api, Some(&again)), (new, Some(&send))],
        now: &[Some((new, 1)), Some((api, 1))],
    })
    .await;
}

/// A second call of the same address that reads less, and fits.
const IDS: &str =
    "export const ids = () => api.get(\"/api/orders/late\").then(({ id }) => [id]);\n";
/// The call of [`LATE`], which gives the whole answer on now. The lists don't show all names.
const GIVES_ON: &str = "export const late = () => api.get(\"/api/orders/late\").then(give);\n";
/// And with an address that isn't shown.
const HIDDEN: &str =
    "export const late = (id) => api.get(address(id)).then(({ id, due }) => [id, due]);\n";

/// The call of the difference is written anew, so the rescan can't compare it. Another call with the same
/// address was compared and fits. Nothing is mended, so the question stays, at the place `now`, and no
/// unit says "gone". A full inspection can't see the difference any more.
async fn the_other_call_settles_nothing(
    before: &[(&str, &str)],
    after: &[(&str, Option<&str>)],
    now: (&str, usize),
) {
    let mut after = after.to_vec();
    let server = format!("// The orders.\n{}", GIVES_NO_DUE.1);
    after.push((GIVES_NO_DUE.0, Some(&server)));
    // On the heap: one test plays three stories.
    let Played { rig, .. } = Box::pin(rescanned(&Story {
        before,
        found: &[("src/api.ts", 1)],
        after: &after,
        now: &[Some(now)],
    }))
    .await;
    in_full(&rig, &[]).await;
}

/// The call goes to a new file, and the other one has a file of its own.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_call_of_another_file_settles_nothing() {
    let ids = format!("{IDS}// Another line.\n");
    the_other_call_settles_nothing(
        &[("src/api.ts", LATE), ("src/ids.ts", IDS), GIVES_NO_DUE],
        &[
            ("src/api.ts", Some("export const page = 1;\n")),
            ("src/late.ts", Some(GIVES_ON)),
            ("src/ids.ts", Some(&ids)),
        ],
        ("src/ids.ts", 1),
    )
    .await;
}

/// Both calls stand in one file, and the one of the difference goes to a new file.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_call_that_is_left_in_the_file_settles_nothing() {
    let both = format!("{LATE}{IDS}");
    the_other_call_settles_nothing(
        &[("src/api.ts", &both), GIVES_NO_DUE],
        &[("src/api.ts", Some(IDS)), ("src/late.ts", Some(GIVES_ON))],
        ("src/api.ts", 1),
    )
    .await;
}

/// The address isn't shown any more. The call stays in its file, with the other one beside it or in
/// another file, or it goes to a new file.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn another_call_settles_nothing_when_the_address_is_not_shown() {
    let (api, other, late) = ("src/api.ts", "src/ids.ts", "src/late.ts");
    let both = format!("{LATE}{IDS}");
    let hidden_beside = format!("{HIDDEN}{IDS}");
    let ids = format!("{IDS}// Another line.\n");
    let page = "export const page = 1;\n";
    let apart = [(api, LATE), (other, IDS), GIVES_NO_DUE];
    let together = [(api, both.as_str()), GIVES_NO_DUE];
    let beside = [(api, Some(hidden_beside.as_str()))];
    let in_place = [(api, Some(HIDDEN)), (other, Some(&ids))];
    let moved = [(api, Some(page)), (other, Some(&ids)), (late, Some(HIDDEN))];
    the_other_call_settles_nothing(&together, &beside, (api, 2)).await;
    the_other_call_settles_nothing(&apart, &in_place, (other, 1)).await;
    the_other_call_settles_nothing(&apart, &moved, (other, 1)).await;
}

/// The server is mended. The line of the call stays, and a new file has a call with the same address that
/// can't be compared. Or the call goes to a new file as it was, and every call with the address fits.
/// Then nobody is asked.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_mended_difference_goes_beside_another_call_with_the_same_address() {
    let (api, ids, late) = ("src/api.ts", "src/ids.ts", "src/late.ts");
    let page = "export const page = 1;\n";
    let mended = GIVES_NO_DUE.1.replace("{ id }", "{ id, due }");
    let stays = format!("// Another line.\n{LATE}");
    let ids_too = format!("{IDS}// Another line.\n");
    for after in [
        [(api, Some(stays.as_str())), (late, Some(GIVES_ON))],
        [(api, Some(page)), (late, Some(LATE))],
    ] {
        let mut after = after.to_vec();
        after.push((ids, Some(&ids_too)));
        after.push((GIVES_NO_DUE.0, Some(&mended)));
        play(&Story {
            before: &[(api, LATE), (ids, IDS), GIVES_NO_DUE],
            found: &[(api, 1)],
            after: &after,
            now: &[None],
        })
        .await;
    }
}

const PAGE: &str = "export const page = 1;\n";

/// The files of one commit, each with its new text, or none when it is deleted.
type Edits<'a> = &'a [(&'a str, Option<&'a str>)];

/// A story with two commits, up to the second rescan. The difference is at line 1 of `src/api.ts` first.
/// After the second commit the server's file is `server` with one more line. The first one touches it too,
/// but not when the second one mends it: the rescan would find the difference itself then.
async fn rescanned_twice(
    before: &[(&str, &str)],
    first: (Edits<'_>, (&str, usize)),
    server: &str,
    second: (Edits<'_>, Option<(&str, usize)>),
) -> Played {
    let commented = format!("// The orders.\n{}", GIVES_NO_DUE.1);
    let mut after = first.0.to_vec();
    if server == GIVES_NO_DUE.1 {
        after.push((GIVES_NO_DUE.0, Some(&commented)));
    }
    let mut played = Box::pin(rescanned(&Story {
        before,
        found: &[("src/api.ts", 1)],
        after: &after,
        now: &[Some(first.1)],
    }))
    .await;
    let commented = format!("// All orders.\n{server}");
    let mut after = second.0.to_vec();
    after.push((GIVES_NO_DUE.0, Some(&commented)));
    Box::pin(played.change(&after, &[second.1])).await;
    played
}

/// The call goes to a new file and can't be compared there, so the question stands at another call with
/// the same address. The next commit touches that call and the server, and mends nothing. Or it takes that
/// call out. The question stays all the same, and the unit doesn't say "gone".
#[tokio::test]
#[serial_test::serial(process_env)]
async fn another_call_settles_nothing_at_the_next_rescan() {
    let (api, ids, late) = ("src/api.ts", "src/ids.ts", "src/late.ts");
    let line_more = format!("{IDS}// Another line.\n");
    let two_more = format!("{line_more}// And one more.\n");
    for second in [two_more.as_str(), PAGE] {
        let played = rescanned_twice(
            &[(api, LATE), (ids, IDS), GIVES_NO_DUE],
            (
                &[
                    (api, Some(PAGE)),
                    (late, Some(GIVES_ON)),
                    (ids, Some(&line_more)),
                ],
                (ids, 1),
            ),
            GIVES_NO_DUE.1,
            (&[(ids, Some(second))], Some((ids, 1))),
        )
        .await;
        no_client_file_shows_the_note(&played.report);
        in_full(&played.rig, &[]).await;
    }
}

/// The same when both calls stood in one file.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_call_that_is_left_in_the_file_settles_nothing_at_the_next_rescan() {
    let (api, late) = ("src/api.ts", "src/late.ts");
    let both = format!("{LATE}{IDS}");
    let line_more = format!("{IDS}// Another line.\n");
    let played = rescanned_twice(
        &[(api, &both), GIVES_NO_DUE],
        (&[(api, Some(IDS)), (late, Some(GIVES_ON))], (api, 1)),
        GIVES_NO_DUE.1,
        (&[(api, Some(&line_more))], Some((api, 1))),
    )
    .await;
    in_full(&played.rig, &[]).await;
}

/// The call goes to a new file, and its address isn't shown there. No other call has the address, so the
/// question stays at its old line. The next commit writes a call with the address there.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_new_call_at_the_old_line_settles_nothing() {
    let (api, late) = ("src/api.ts", "src/late.ts");
    let played = rescanned_twice(
        &[(api, LATE), GIVES_NO_DUE],
        (&[(api, Some(PAGE)), (late, Some(HIDDEN))], (api, 1)),
        GIVES_NO_DUE.1,
        (&[(api, Some(IDS))], Some((api, 1))),
    )
    .await;
    in_full(&played.rig, &[]).await;
}

/// The call goes to a new file word for word, so the rescan knows where it is. The next commit mends the
/// server and touches that file. Then nobody is asked, also with another call of the same address.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_difference_that_moved_word_for_word_goes_when_the_server_is_mended() {
    let (api, ids, late) = ("src/api.ts", "src/ids.ts", "src/late.ts");
    let mended = GIVES_NO_DUE.1.replace("{ id }", "{ id, due }");
    let line_more = format!("{LATE}// Another line.\n");
    let played = rescanned_twice(
        &[(api, LATE), (ids, IDS), GIVES_NO_DUE],
        (&[(api, Some(PAGE)), (late, Some(LATE))], (late, 1)),
        &mended,
        (&[(late, Some(&line_more))], None),
    )
    .await;
    in_full(&played.rig, &[]).await;
}

/// The note that the place of a question is a guess is for the next rescan. The client's files are the
/// same with it and without it, and so is every count in them.
fn no_client_file_shows_the_note(report: &ScanReport) {
    use crate::app_server::earlier::PLACE_CAPTURE;
    use crate::report_export::model_stages::export_surfaces::export_surfaces;
    let question = rows(report)[0];
    assert_eq!(question.captures[PLACE_CAPTURE], "guess");
    let mut without = report.clone();
    for f in &mut without.findings {
        f.captures.remove(PLACE_CAPTURE);
    }
    let files = export_surfaces(report);
    assert_eq!(files, export_surfaces(&without));
    let text = files.to_string();
    assert!(text.contains("An earlier inspection compared the app"));
    assert!(!text.contains(PLACE_CAPTURE));
}

//! "Rescan changes" when the code of a difference between an app and its server goes to another file or
//! stands beside another call (#1839). In each story the inspection finds the differences, units are made
//! of them, a commit changes the code, and a rescan and a full inspection read it. The rescan asks about
//! each difference that the full inspection finds again, at the same place, and no unit says that it is
//! gone.

use super::rescan_app_server_tests::{agent, let_the_groups_be_read, rows, told};
use super::rescan_judgment_tests::*;
use super::rescan_one_story_tests::*;
use super::rescan_stopped_tests::{a_unit_of, a_unit_of_all};
use super::rescan_tests::{inspect_in_full, rig};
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
    let rig = rig();
    let dir = &rig.fx.checkout;
    for (path, text) in story.before {
        write_file(dir, path, text);
    }
    commit_all(dir, "an app and its server");
    select_with_the_agent(&rig, &[RULE]);
    let_the_groups_be_read(&rig);
    with_agent_override(agent(), inspect_in_full(&rig)).await;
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
    let units: Vec<_> = all.iter().map(|f| a_unit_of(&rig, &base, f)).collect();
    let of_all = a_unit_of_all(&rig, &base, &all);

    for (path, text) in story.after {
        match text {
            Some(text) => write_file(dir, path, text),
            None => std::fs::remove_file(dir.join(path)).unwrap(),
        }
    }
    commit_all(dir, "a change");
    let after = with_agent_override(agent(), rescan(&rig)).await;

    let still = story.now.iter().flatten();
    let mut still: Vec<_> = still
        .map(|(path, line)| (path.to_string(), *line))
        .collect();
    still.sort();
    assert_eq!(places(&after, true), still, "the rescan, {:?}", story.after);
    let mut gone = 0;
    for (unit, now) in units.iter().zip(story.now) {
        let result = state.uow.get(unit).unwrap().retests.remove(0);
        assert!(!result.ai_incomplete, "{result:?}");
        let is_gone = usize::from(now.is_none());
        gone += is_gone;
        let counts = (result.resolved.len(), result.not_rechecked.len());
        assert_eq!(
            counts,
            (is_gone, 1 - is_gone),
            "the unit, {:?}",
            story.after
        );
    }
    let result = state.uow.get(&of_all).unwrap().retests.remove(0);
    let counts = (result.resolved.len(), result.not_rechecked.len());
    assert_eq!(counts, (gone, all.len() - gone), "the unit of all");

    // Nobody can compare a call whose address the code doesn't show, so a full inspection has no row.
    still.retain(|(path, line)| {
        let text = std::fs::read_to_string(dir.join(path)).unwrap();
        !text.lines().nth(line - 1).unwrap().contains("(address(")
    });
    with_agent_override(agent(), inspect_in_full(&rig)).await;
    assert_eq!(places(&latest(&rig), false), still, "the full inspection");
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

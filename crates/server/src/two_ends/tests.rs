//! What every comparison shares, with a comparison of its own: an app that reads names its other
//! end does not give.

use super::rows::{self, Added};
use super::*;
use crate::ai_audit::agent_finder::{AgentStop, ConversationHandle, Piece, ToolEvent};
use crate::onboard::Finding;

const RULE: &str = "ARCH-TEST-ENDS-1";
const APP: &str = "acme/web";
const CODE: &str = "// the day\nconst day = row.due_on;\n\nconst again = row.due_on;\nend();\n";

#[derive(Debug, Clone, PartialEq, Eq)]
struct Lack {
    place: Place,
    name: &'static str,
}

struct Names {
    code: Vec<RepoCode>,
}

impl Ends for Names {
    const STEP: Step = Step {
        rule: RULE,
        checkpoint: "test",
        with: "its store",
        brief: "",
        stage: "test",
        added: "",
        one_cause: "One place may change them all.",
    };
    type Difference = Lack;
    type Question = ();

    fn code(&self) -> &[RepoCode] {
        &self.code
    }
    fn differences(&self) -> &[Lack] {
        &[]
    }
    fn place(d: &Lack) -> (&str, &Place) {
        (APP, &d.place)
    }
    fn sheet(&self, _: &[usize], _: &[Reported]) -> Sheet<()> {
        Sheet::default()
    }
    fn asked((): &()) -> (usize, &[u32]) {
        (0, &[])
    }
    fn lacking(&self, _: &Sheet<()>, _: &Room, _: &[AgentRun]) -> Vec<String> {
        Vec::new()
    }
    fn settle(&mut self, _: &Sheet<()>, _: &Room, _: &[AgentRun]) -> Vec<(usize, Ended<Lack>)> {
        Vec::new()
    }
    fn is_at_its_place(&self, row: &Reported, d: &Lack) -> bool {
        row.path == d.place.path && row.line == d.place.line
    }
    fn is_one_problem(a: &Lack, b: &Lack) -> bool {
        a.name == b.name
    }
    fn other_end(_: &Lack) -> String {
        "acme/store".to_string()
    }
    fn kind(_: &Lack) -> &'static str {
        "columns"
    }
    fn spelled(d: &Lack) -> Spelled {
        Spelled {
            call: format!("`{}` in `{}`", d.name, d.place.path),
            line: d.place.line,
            names: format!("`{0}` and `{0}x`", d.name),
            there: String::new(),
        }
    }
    fn check(all: &[&Lack]) -> String {
        format!("Look at {} answers.", all.len())
    }
    fn title(_: &Confirmed<Lack>) -> &'static str {
        "The app reads a name that is not there"
    }
    fn other_place(_: &Lack) -> Option<ComparedWith> {
        Some(ComparedWith {
            repo: "acme/store".to_string(),
            path: "schema.sql".to_string(),
            line: 7,
        })
    }
    fn problem(n: u32, one: &Confirmed<Lack>, line: usize, code: String) -> Problem {
        let d = &one.difference;
        Problem {
            n,
            path: d.place.path.clone(),
            line,
            end_line: None,
            severity: one.severity.clone(),
            title: Self::title(one).to_string(),
            code,
            what: format!(
                "`{}`. {}",
                d.name,
                one.disagrees.clone().unwrap_or_default()
            ),
            why: "It is empty.".to_string(),
            fix: "Read the name the store has.".to_string(),
            sure: one.held.is_none(),
            effort: "low".to_string(),
            label: String::new(),
            business: String::new(),
            unsure_why: String::new(),
            only_another_way: false,
            named_by: Vec::new(),
            places: Vec::new(),
        }
    }
}

fn names() -> Names {
    let files = vec![("src/a.ts".to_string(), CODE.to_string())];
    Names {
        code: RepoCode::of_run([(APP.to_string(), files)]),
    }
}

fn at(line: usize) -> Place {
    Place {
        path: "src/a.ts".to_string(),
        line,
        end_line: line,
    }
}

fn lack(name: &'static str, line: usize, severity: &str) -> Confirmed<Lack> {
    Confirmed {
        difference: Lack {
            place: at(line),
            name,
        },
        severity: severity.to_string(),
        covered_by: None,
        read_at: None,
        held: None,
        disagrees: None,
    }
}

fn add(confirmed: Vec<Confirmed<Lack>>) -> Added<Lack> {
    let confirmed = confirmed.into_iter().map(|one| (one, Vec::new())).collect();
    rows::add(&names(), confirmed, &mut [])
}

fn rows_of(added: &Added<Lack>) -> &[Finding] {
    added.rows.get(APP).map_or(&[], Vec::as_slice)
}

/// One name read in several places is one problem: each line has one row, all of them with the
/// other end and the fix, and the highest severity said of any.
#[test]
fn each_line_of_one_problem_has_one_row_and_the_rest_is_said_to_be_reported() {
    let added = add(vec![
        lack("due_on", 2, "low"),
        lack("due_on", 4, "high"),
        lack("due_on", 4, "medium"),
        lack("due_on", 2, "low"),
    ]);
    let rows = rows_of(&added);
    let lines: Vec<usize> = rows.iter().map(|f| f.line).collect();
    assert_eq!(lines, [2, 4]);
    for row in rows {
        assert_eq!(row.severity, "high", "line {}", row.line);
        assert_eq!(
            row.compared_with,
            Names::other_place(&lack("", 1, "").difference)
        );
        assert_eq!(
            row.fix_specific.as_deref(),
            Some("Read the name the store has.")
        );
    }
    assert_eq!(rows[1].snippet, "const again = row.due_on;");
    let again: Vec<(usize, &str)> = added
        .already_reported
        .iter()
        .map(|(d, row)| (d.place.line, row.title.as_str()))
        .collect();
    let title = "The app reads a name that is not there";
    assert_eq!(again, [(4, title), (2, title)]);
}

#[test]
fn two_names_are_two_problems() {
    let added = add(vec![lack("due_on", 2, "low"), lack("paid_on", 4, "high")]);
    let severities: Vec<&str> = rows_of(&added)
        .iter()
        .map(|f| f.severity.as_str())
        .collect();
    assert_eq!(severities, ["low", "high"]);
    assert!(added.already_reported.is_empty());
}

/// What the reviewer said against each place stands in the one row, and nothing twice.
#[test]
fn a_row_says_every_objection_of_the_reviewer_once() {
    let said = |line, words: &str| Confirmed {
        disagrees: Some(words.to_string()),
        ..lack("due_on", line, "low")
    };
    let added = add(vec![
        said(2, "It reads line 9 as a rename."),
        said(4, "It names a view."),
        said(4, "It reads line 9 as a rename."),
        // Nobody objects here, so this is a problem of its own.
        lack("due_on", 5, "low"),
    ]);
    let rows = rows_of(&added);
    assert_eq!(rows.len(), 3);
    let text = "It reads line 9 as a rename. It names a view.";
    assert!(rows[0].detail.contains(text), "{}", rows[0].detail);
    let count = rows[0].detail.matches("as a rename.").count();
    assert_eq!(count, 1, "{}", rows[0].detail);
    assert!(!rows[2].detail.contains("rename"), "{}", rows[2].detail);
}

/// Names that only their spelling sets apart are one row for all, with words and a fix of its own:
/// the ones of a single difference would say more than anybody knows.
#[test]
fn the_one_row_for_all_spellings_has_its_own_words() {
    let held = |name, line| Confirmed {
        held: Some(Held::default()),
        ..lack(name, line, "medium")
    };
    let added = add(vec![
        held("due_on", 2),
        held("paid_on", 4),
        held("sent_on", 5),
    ]);
    let rows = rows_of(&added);
    assert_eq!(rows.len(), 1, "{rows:?}");
    let row = &rows[0];
    for words in [
        "The app and its store write the names of columns in two ways, in 3 places:",
        "`due_on` in `src/a.ts`, line 2",
        "`sent_on` in `src/a.ts`, line 5",
        "its store refuses the request, or the app shows nothing or a wrong value",
        "Look at 3 answers.",
    ] {
        assert!(row.detail.contains(words), "{words}\n{}", row.detail);
    }
    let fix = row.fix_specific.as_deref().unwrap();
    assert!(
        fix.contains("When the check shows that the names do differ"),
        "{fix}"
    );
    assert_eq!(row.effort.as_deref(), Some("medium"));
    let open = &row.captures[crate::ai_audit::agent_finder::reply::FINDER_UNSURE_WHY_CAPTURE];
    assert!(open.contains("the code cannot show"), "{open}");
    assert_eq!(row.all_calls.as_ref().unwrap().calls.len(), 3);
}

/// A row of another rule that also stands for this one may be about the same difference.
#[test]
fn a_row_that_stands_for_the_rule_too_is_offered_to_the_reviewer() {
    let row = |rule: &str, also: &[&str]| Finding {
        rule_id: rule.to_string(),
        also_matches: also.iter().map(|r| (*r).to_string()).collect(),
        ..Finding::default()
    };
    let all = [
        row("OTHER-1", &[]),
        row(RULE, &[]),
        row("OTHER-1", &["OTHER-2", RULE]),
        row("OTHER-1", &["OTHER-2"]),
    ];
    let numbers: Vec<u32> = rows::reported(RULE, &all).iter().map(|r| r.n).collect();
    assert_eq!(numbers, [2, 3]);
}

#[test]
fn the_files_of_a_repository_stand_in_the_order_of_their_paths() {
    let file = |path: &str| (path.to_string(), String::new());
    let run = |files| RepoCode::of_run([(APP.to_string(), files)]);
    let code = run(vec![file("b.ts"), file("a.ts")]);
    let paths: Vec<&str> = code[0].files.iter().map(|(p, _)| p.as_str()).collect();
    assert_eq!(paths, ["a.ts", "b.ts"]);
}

/// A place at the end of a file, and one longer than the sheet shows: the reviewer is told where
/// the rest is, and only the shown lines count as shown.
#[test]
fn the_sheet_shows_a_place_with_its_line_numbers_and_says_where_the_rest_is() {
    let text: String = (1..=200).map(|n| format!("line {n}\n")).collect();
    let code = RepoCode::of_run([(APP.to_string(), vec![("a.ts".to_string(), text)])]);
    let show = |line, end_line| {
        let mut sheet = Sheet::<()>::default();
        let place = Place {
            path: "a.ts".to_string(),
            line,
            end_line,
        };
        sheet.code(&code[0], &place);
        let shown = sheet.excerpts[0].clone();
        (sheet.text, shown)
    };
    let (text, shown) = show(3, 4);
    assert_eq!(shown.lines, 1..=12);
    assert!(!text.contains("The rest is"), "{text}");
    assert_eq!(text.matches("```").count(), 2, "{text}");
    // The line of the sheet that is said to show the first line does.
    let first = text.lines().nth(shown.at - 1).unwrap();
    assert_eq!(first.trim(), "1  line 1");

    let (text, shown) = show(20, 150);
    assert_eq!(shown.lines, 12..=101);
    assert!(
        text.contains("The rest is in the file, from line 102."),
        "{text}"
    );
    // The place ends with the last line that is shown.
    let (text, shown) = show(20, 101);
    assert_eq!(shown.lines, 12..=101);
    assert!(!text.contains("The rest is"), "{text}");
}

#[test]
fn the_sheet_names_reported_problems_only_when_there_are_some() {
    let mut sheet = Sheet::<()>::default();
    assert_eq!(sheet.offer(Vec::new()), [0; 0]);
    assert_eq!(sheet.text, "");
    let all = rows::reported(
        RULE,
        &[Finding {
            rule_id: RULE.to_string(),
            detail: "A name is missing: it is".to_string(),
            ..Finding::default()
        }],
    );
    assert_eq!(sheet.offer(all.iter().collect()), [1]);
    assert!(sheet.text.contains("Already reported"), "{}", sheet.text);
    assert!(sheet.text.contains("- problem 1: "), "{}", sheet.text);
}

fn run(trace: Vec<ToolEvent>, outputs: &[(&str, &str)]) -> AgentRun {
    AgentRun {
        trace,
        outputs: outputs
            .iter()
            .map(|(p, t)| ((*p).to_string(), (*t).to_string()))
            .collect(),
        usage: Vec::new(),
        stop: AgentStop::Finished,
        shown_in_full: Vec::new(),
        conversation: ConversationHandle::default(),
    }
}

/// A file whose whole text stood in a message was read; another one was not by that.
#[test]
fn a_file_shown_whole_in_a_message_was_read() {
    let mut shown = run(Vec::new(), &[]);
    shown.shown_in_full = vec!["./1-web/a.ts".to_string()];
    let runs = [shown];
    assert!(evidence::was_read("1-web/a.ts", 40, &runs, &[]));
    assert!(!evidence::was_read("1-web/b.ts", 40, &runs, &[]));
}

/// A search that stops at the most hits did not look at every file.
#[test]
fn a_search_that_was_cut_off_shows_nothing_about_the_files_after_it() {
    let room = |hits: usize| {
        let files = vec![("1-web/a.ts".to_string(), "due_on\n".repeat(hits))];
        let piece = Piece {
            key: "k".to_string(),
            unit: "u".to_string(),
            files: vec!["1-web/a.ts".to_string()],
        };
        Room::build(&piece, &files, "").room
    };
    let runs = [run(
        vec![ToolEvent::Grep {
            pattern: "due_on".to_string(),
            within: None,
        }],
        &[],
    )];
    let found = |hits| evidence::searched(&room(hits), &runs, &["due_on".to_string()], &[]);
    assert!(found(199));
    assert!(!found(200));
}

#[derive(Debug, PartialEq, Eq, serde::Deserialize)]
struct Said {
    n: u32,
}

impl answers::Numbered for Said {
    fn n(&self) -> u32 {
        self.n
    }
}

/// The reviewer is asked again for what it wrote wrongly, and only for that: a file that is no
/// answer is none, and a repaired answer is not wrong any more.
#[test]
fn only_what_the_last_turn_wrote_wrongly_is_asked_for_again() {
    use answers::Answers;
    let of = |turns: &[&[(&str, &str)]]| {
        let runs: Vec<AgentRun> = turns.iter().map(|out| run(Vec::new(), out)).collect();
        Answers::<Said>::of(&runs)
    };
    let not_a_list = of(&[&[("_camerata/out/answers-1.json", "{\"answers\": 3}")]]);
    assert_eq!(
        not_a_list.unusable,
        ["answers-1.json must hold a JSON array of answers"]
    );
    let repaired = of(&[
        &[("_camerata/out/answers-1.json", "[{\"n\": 1}, {}]")],
        &[("_camerata/out/answers-2.json", "[{\"n\": 2}]")],
    ]);
    assert_eq!(repaired.unusable, [""; 0]);
    let numbers: Vec<u32> = repaired.by_question.keys().copied().collect();
    assert_eq!(numbers, [1, 2]);
    let other = of(&[&[
        ("_camerata/out/answers.md", "[{\"n\": 1}]"),
        ("_camerata/out/notes.json", "[{\"n\": 2}]"),
    ]]);
    assert!(other.by_question.is_empty(), "{other:?}");
    assert_eq!(other.unusable, [""; 0]);
}

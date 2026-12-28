//! The rule index (#787): with the setting off, `checklist.md` is byte for byte what it was; with
//! it on, `checklist.md` is an index and each rule's text is its own file in the review room, and
//! an answer that needs the rule's text is refused until the trace shows its file was read.

use super::checklist::{build, Checklist};
use crate::scan_routing::AuditRule;

/// The made-up piece the golden text is rendered for: one Rust file.
fn made_up_piece() -> Vec<(String, String)> {
    vec![(
        "src/billing/invoice.rs".to_string(),
        "pub fn total(lines: &[u32]) -> u32 {\n    lines.iter().sum()\n}\n".to_string(),
    )]
}

fn option(id: &str, label: &str) -> camerata_rules::RuleOption {
    camerata_rules::RuleOption {
        id: id.into(),
        label: label.into(),
        directive: format!("{label} directive"),
        why: "w".into(),
        remediation: None,
        finding_headline: None,
        finding_detail: None,
        escalation: None,
        effort: None,
        violates: false,
    }
}

/// A made-up corpus: a rule with a severity range, a rule with options and only a minimum, a
/// rule with only a maximum, and a rule the corpus does not hold (its title is its id).
fn made_up_corpus() -> camerata_rules::RuleSet {
    let mut set = camerata_rules::RuleSet::default();
    let mut money = camerata_rules::bare_rule("RUST-MONEY-1", "rust");
    money.title = "Money is never a float".into();
    money.summary = "Code that adds, stores or compares amounts of money.".into();
    money.min_severity = Some("medium".into());
    money.max_severity = Some("high".into());
    set.push(money);
    let mut layer = camerata_rules::bare_rule("ARCH-LAYER-1", "universal");
    layer.title = "One way to reach the data".into();
    layer.summary = "Code that reads or writes stored data.\nIt spans  two lines.".into();
    layer.extra_domains = vec!["sql".into()];
    layer.min_severity = Some("low".into());
    layer.options = vec![
        option("repo", "Repository layer"),
        option("direct", "Direct queries"),
    ];
    set.push(layer);
    let mut errors = camerata_rules::bare_rule("RUST-ERR-2", "rust");
    errors.title = "Errors carry their cause".into();
    errors.max_severity = Some("medium".into());
    set.push(errors);
    set
}

fn made_up_rules() -> Vec<AuditRule> {
    vec![
        AuditRule::new(
            "RUST-MONEY-1",
            "Store money as integer minor units. Report at high severity when a float holds money.",
        ),
        AuditRule::new("ARCH-LAYER-1", "Reach stored data through one layer."),
        AuditRule::new(
            "RUST-ERR-2",
            "Wrap errors with their cause. Flag as low severity a bare unwrap.",
        ),
        AuditRule::new("SEC-NOT-IN-CORPUS-1", "Check the caller first."),
    ]
}

fn made_up_checklist() -> Checklist {
    build(&made_up_rules(), &made_up_corpus(), &made_up_piece(), true)
}

/// The default `checklist.md` for the made-up piece, as the code before #787 rendered it.
const GOLDEN_DEFAULT: &str = include_str!("checklist_golden_default.md");

#[test]
fn with_the_setting_off_checklist_md_is_byte_for_byte_todays() {
    let list = made_up_checklist();
    assert_eq!(list.render(), GOLDEN_DEFAULT);
}

// ── With the setting on ──────────────────────────────────────────────────────────────────────

use super::checklist::{AnswerKind, ChecklistFile, Effective, Place, RuleAnswer};
use super::reply::Problem;
use super::ToolEvent;

fn indexed() -> Checklist {
    made_up_checklist().with_rule_index(true)
}

/// The block today's whole checklist holds for `id` (its heading, directive, severity and
/// options), read from the golden text.
fn golden_block(id: &str) -> String {
    let rules = GOLDEN_DEFAULT
        .split_once("# Rules\n")
        .expect("the golden text has its rules")
        .1;
    let start = rules
        .find(&format!("\n## {id}: "))
        .unwrap_or_else(|| panic!("{id} is in the golden text"));
    let rest = &rules[start + 1..];
    // Each block starts with its own blank line, so the next block's "\n## " begins with the
    // separator: the block ends just before it.
    let end = rest.find("\n## ").unwrap_or(rest.len());
    rest[..end].to_string()
}

/// Many rules hand a fault to a neighbor ("belongs to ..."). A project can leave the neighbor out,
/// or its files can be outside this part, and the fault must not fall between the two.
#[test]
fn a_fault_of_a_rule_that_is_not_on_the_list_is_reported_under_the_rule_being_read() {
    for text in [made_up_checklist().render(), indexed().render()] {
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(
            text.contains(
                "leave it out only when that other rule is on this list. Otherwise report it \
                 under the rule you are reading, at the severity the fault deserves."
            ),
            "{text}"
        );
    }
}

#[test]
fn with_the_setting_off_there_are_no_rule_files_and_no_index() {
    let list = made_up_checklist();
    assert!(!list.rule_index);
    assert!(list.rule_files().is_empty());
    assert!(!list.render().contains("_camerata/rules/"));
}

#[test]
fn with_the_setting_on_checklist_md_has_one_index_line_per_routed_rule() {
    let text = indexed().render();
    let index = text
        .split_once("# Rule index\n\n")
        .unwrap_or_else(|| panic!("an index section: {text}"))
        .1;
    assert_eq!(
        index.lines().collect::<Vec<_>>(),
        [
            "- ARCH-LAYER-1 | One way to reach the data | Stacks: universal, sql | Text: \
             _camerata/rules/ARCH-LAYER-1.md | When it applies: Code that reads or writes stored \
             data. It spans two lines.",
            "- RUST-ERR-2 | Errors carry their cause | Stacks: rust | Text: \
             _camerata/rules/RUST-ERR-2.md | When it applies: Synthetic test-only rule \
             (RUST-ERR-2).",
            "- RUST-MONEY-1 | Money is never a float | Stacks: rust | Text: \
             _camerata/rules/RUST-MONEY-1.md | When it applies: Code that adds, stores or \
             compares amounts of money.",
            "- SEC-NOT-IN-CORPUS-1 | SEC-NOT-IN-CORPUS-1 | Text: \
             _camerata/rules/SEC-NOT-IN-CORPUS-1.md",
        ]
    );
    // No rule's text is in the index: no directive, no severity, no option.
    for moved in [
        "Store money as integer minor units",
        "Reach stored data through one layer",
        "Severity: at",
        "Repository layer",
        "Directive:",
    ] {
        assert!(!text.contains(moved), "{moved} is in the index");
    }
    // The answer contract is the same words as the whole checklist's.
    let whole = made_up_checklist().render();
    let steps = whole.split_once("1. Cite.").unwrap().1;
    let steps = steps.split_once("\n\n").unwrap().0;
    assert!(text.contains(steps), "the three steps are unchanged");
    assert!(
        text.contains("`not_applicable` from the index line alone"),
        "{text}"
    );
}

#[test]
fn a_rule_for_another_stack_is_neither_indexed_nor_given_a_file() {
    let mut rules = made_up_rules();
    rules.push(
        AuditRule::new("PY-ONLY-1", "Python only.").with_applies_to(Some(
            camerata_rules::applies_to::AppliesTo::new(vec![], vec!["python".into()], vec![])
                .expect("valid"),
        )),
    );
    let list = build(&rules, &made_up_corpus(), &made_up_piece(), true).with_rule_index(true);
    assert!(!list.render().contains("PY-ONLY-1"));
    assert!(!list
        .rule_files()
        .iter()
        .any(|(p, _)| p.contains("PY-ONLY-1")));
}

#[test]
fn each_rule_file_holds_exactly_the_fields_moved_out_of_the_checklist() {
    let files = indexed().rule_files();
    let paths: Vec<&str> = files.iter().map(|(p, _)| p.as_str()).collect();
    assert_eq!(
        paths,
        [
            "_camerata/rules/ARCH-LAYER-1.md",
            "_camerata/rules/RUST-ERR-2.md",
            "_camerata/rules/RUST-MONEY-1.md",
            "_camerata/rules/SEC-NOT-IN-CORPUS-1.md",
        ]
    );
    for (path, text) in &files {
        let id = path
            .trim_start_matches("_camerata/rules/")
            .trim_end_matches(".md");
        assert_eq!(text, &golden_block(id), "{path}");
    }
    // The directive keeps its own words on severity, as the whole checklist does.
    let money = &files[2].1;
    assert!(
        money.contains("Report at high severity when a float holds money."),
        "{money}"
    );
    assert!(
        money.contains("Severity: at least medium, at most high"),
        "{money}"
    );
    let layer = &files[0].1;
    assert!(layer.contains("Options:\n- repo: Repository layer\n- direct: Direct queries\n"));
}

#[test]
fn a_rule_id_never_names_a_file_outside_the_rules_folder_and_no_two_rules_share_one() {
    let rules = vec![
        AuditRule::new("ODD/../ID 1", "x"),
        AuditRule::new("rule-a", "x"),
        AuditRule::new("RULE-A", "x"),
    ];
    let list = build(
        &rules,
        &camerata_rules::RuleSet::default(),
        &made_up_piece(),
        true,
    )
    .with_rule_index(true);
    let paths: Vec<String> = list.rule_files().into_iter().map(|(p, _)| p).collect();
    assert_eq!(
        paths,
        [
            "_camerata/rules/ODD_.._ID_1.md",
            "_camerata/rules/RULE-A.md",
            "_camerata/rules/rule-a-2.md",
        ]
    );
    for p in &paths {
        assert!(super::room::is_engine_text_path(p), "{p}");
    }
}

#[test]
fn an_id_of_only_dots_gets_a_named_file_never_a_dot_file() {
    let rules = vec![AuditRule::new(".", "x"), AuditRule::new("..", "x")];
    let list = build(
        &rules,
        &camerata_rules::RuleSet::default(),
        &made_up_piece(),
        true,
    )
    .with_rule_index(true);
    let mut paths: Vec<String> = list.rule_files().into_iter().map(|(p, _)| p).collect();
    paths.sort();
    assert_eq!(
        paths,
        ["_camerata/rules/rule_.md", "_camerata/rules/rule__.md"]
    );
    for p in &paths {
        let name = p.trim_start_matches("_camerata/rules/");
        assert!(!name.starts_with('.'), "{p}");
        assert!(super::room::is_engine_text_path(p), "{p}");
    }
}

// ── The read check ───────────────────────────────────────────────────────────────────────────

const CODE: &str = "src/billing/invoice.rs";

fn piece_lines() -> Vec<(String, usize)> {
    vec![(CODE.to_string(), 3)]
}

fn read(path: &str, lines_returned: usize) -> ToolEvent {
    ToolEvent::Read {
        path: path.into(),
        first_line: 1,
        line_count: 2_000,
        lines_returned,
    }
}

fn rule_file(id: &str) -> String {
    format!("_camerata/rules/{id}.md")
}

/// How many lines the rule file of `id` has: a read of that many from line 1 reads it whole.
fn whole(id: &str) -> usize {
    let path = rule_file(id);
    indexed()
        .rule_files()
        .into_iter()
        .find(|(p, _)| *p == path)
        .unwrap_or_else(|| panic!("{id} has a rule file"))
        .1
        .lines()
        .count()
}

fn read_from(path: &str, first_line: usize, lines_returned: usize) -> ToolEvent {
    ToolEvent::Read {
        path: path.into(),
        first_line,
        line_count: 2_000,
        lines_returned,
    }
}

fn answer(rule: &str, kind: AnswerKind) -> RuleAnswer {
    let at = Place {
        path: CODE.into(),
        line: Some(2),
    };
    RuleAnswer {
        rule: rule.into(),
        kind,
        problems: if kind == AnswerKind::Problems {
            vec![1]
        } else {
            vec![]
        },
        places: match kind {
            AnswerKind::Clean | AnswerKind::NotAProblemHere => vec![at],
            _ => vec![],
        },
        reason: match kind {
            AnswerKind::NotAProblemHere => Some("The sum is of whole cents.".into()),
            AnswerKind::NotApplicable => Some("This part stores no data.".into()),
            _ => None,
        },
        options: vec![],
    }
}

fn problem() -> Problem {
    Problem {
        n: 1,
        path: CODE.into(),
        line: 2,
        end_line: None,
        severity: "high".into(),
        title: "t".into(),
        code: "c".into(),
        what: "w".into(),
        why: "y".into(),
        fix: "f".into(),
        sure: true,
        effort: "low".into(),
        label: "some label".into(),
        business: String::new(),
        unsure_why: String::new(),
        only_another_way: false,
        named_by: Vec::new(),
        places: Vec::new(),
    }
}

/// One answer of each kind that needs the rule's text, and a fourth rule whose file was read.
fn answers() -> ChecklistFile {
    ChecklistFile {
        citations: vec![],
        answers: vec![
            answer("RUST-MONEY-1", AnswerKind::Clean),
            answer("ARCH-LAYER-1", AnswerKind::NotAProblemHere),
            answer("SEC-NOT-IN-CORPUS-1", AnswerKind::Problems),
            answer("RUST-ERR-2", AnswerKind::Clean),
        ],
    }
}

fn state_of(outcome: &super::checklist::CheckOutcome, id: &str) -> Effective {
    outcome
        .effective
        .iter()
        .find(|a| a.rule == id)
        .unwrap_or_else(|| panic!("{id} has a state"))
        .state
        .clone()
}

#[test]
fn an_answer_for_a_rule_whose_file_was_never_read_is_not_usable() {
    let trace = [
        read(CODE, 3),
        read("_camerata/checklist.md", 60),
        read(
            &format!("./{}", rule_file("RUST-ERR-2")),
            whole("RUST-ERR-2"),
        ),
    ];
    let outcome = indexed().check(&answers(), &[problem()], &trace, &piece_lines());
    for id in ["ARCH-LAYER-1", "RUST-MONEY-1", "SEC-NOT-IN-CORPUS-1"] {
        assert!(
            matches!(state_of(&outcome, id), Effective::NotCompleted(why) if why.contains("rule's file")),
            "{id}: {:?}",
            state_of(&outcome, id)
        );
    }
    assert_eq!(
        state_of(&outcome, "RUST-ERR-2"),
        Effective::Clean(vec![Place {
            path: CODE.into(),
            line: Some(2)
        }])
    );
    assert_eq!(
        outcome.unread_rule_files,
        ["ARCH-LAYER-1", "RUST-MONEY-1", "SEC-NOT-IN-CORPUS-1"]
    );
    assert_eq!(
        outcome.not_completed,
        ["ARCH-LAYER-1", "RUST-MONEY-1", "SEC-NOT-IN-CORPUS-1"]
    );
    assert!(
        outcome.not_a_problem_notes.is_empty(),
        "an unusable answer keeps no note"
    );
    assert!(outcome.downgraded_clean.is_empty());
}

#[test]
fn reading_every_rule_file_makes_the_same_answers_usable() {
    let mut trace = vec![read(CODE, 3)];
    for id in [
        "ARCH-LAYER-1",
        "RUST-ERR-2",
        "RUST-MONEY-1",
        "SEC-NOT-IN-CORPUS-1",
    ] {
        trace.push(read(&rule_file(id), whole(id)));
    }
    let outcome = indexed().check(&answers(), &[problem()], &trace, &piece_lines());
    assert!(outcome.unread_rule_files.is_empty());
    assert!(
        outcome.not_completed.is_empty(),
        "{:?}",
        outcome.not_completed
    );
    assert_eq!(
        state_of(&outcome, "SEC-NOT-IN-CORPUS-1"),
        Effective::Problems(vec![1])
    );
    assert_eq!(
        state_of(&outcome, "ARCH-LAYER-1"),
        Effective::NotAProblemHere
    );
}

#[test]
fn a_not_applicable_answer_from_the_index_alone_is_accepted_with_its_sentence() {
    let trace = [read(CODE, 3), read("_camerata/checklist.md", 60)];
    let all_na = ChecklistFile {
        citations: vec![],
        answers: [
            "ARCH-LAYER-1",
            "RUST-ERR-2",
            "RUST-MONEY-1",
            "SEC-NOT-IN-CORPUS-1",
        ]
        .iter()
        .map(|id| answer(id, AnswerKind::NotApplicable))
        .collect(),
    };
    let outcome = indexed().check(&all_na, &[], &trace, &piece_lines());
    assert!(
        outcome.not_completed.is_empty(),
        "{:?}",
        outcome.not_completed
    );
    assert!(outcome.unread_rule_files.is_empty());
    for a in &outcome.effective {
        assert_eq!(a.state, Effective::NotApplicable, "{}", a.rule);
    }
    assert_eq!(outcome.not_applicable_notes.len(), 4);
    assert!(outcome
        .not_applicable_notes
        .iter()
        .all(|n| n.reason == "This part stores no data."));
}

#[test]
fn a_missing_or_empty_trace_fails_closed() {
    let list = indexed();
    // No trace at all.
    let outcome = list.check(&answers(), &[problem()], &[], &piece_lines());
    assert_eq!(
        outcome.unread_rule_files,
        [
            "ARCH-LAYER-1",
            "RUST-ERR-2",
            "RUST-MONEY-1",
            "SEC-NOT-IN-CORPUS-1"
        ]
    );
    assert!(outcome
        .effective
        .iter()
        .all(|a| matches!(a.state, Effective::NotCompleted(_))));
    // A read of each rule file that returned no line proves nothing either, and neither does a
    // Glob, Grep or LS that names it.
    let mut trace = vec![read(CODE, 3)];
    for id in [
        "ARCH-LAYER-1",
        "RUST-ERR-2",
        "RUST-MONEY-1",
        "SEC-NOT-IN-CORPUS-1",
    ] {
        trace.push(read(&rule_file(id), 0));
        trace.push(ToolEvent::Grep {
            pattern: rule_file(id),
            within: None,
        });
        trace.push(ToolEvent::Ls {
            path: rule_file(id),
        });
    }
    let outcome = list.check(&answers(), &[problem()], &trace, &piece_lines());
    assert_eq!(outcome.unread_rule_files.len(), 4, "{outcome:?}");
}

#[test]
fn with_the_setting_off_an_answer_needs_no_rule_file_read() {
    let trace = [read(CODE, 3)];
    let outcome = made_up_checklist().check(&answers(), &[problem()], &trace, &piece_lines());
    assert!(outcome.unread_rule_files.is_empty());
    assert!(
        outcome.not_completed.is_empty(),
        "{:?}",
        outcome.not_completed
    );
    assert_eq!(
        state_of(&outcome, "RUST-MONEY-1"),
        Effective::Clean(vec![Place {
            path: CODE.into(),
            line: Some(2)
        }])
    );
}

#[test]
fn a_worse_answer_beside_an_unread_one_still_stands() {
    // Two answers for one rule: a `problems` answer that resolves stands over the unread clean,
    // and the rule is then not listed as unread.
    let mut file = answers();
    file.answers
        .push(answer("RUST-MONEY-1", AnswerKind::Problems));
    let trace = [read(CODE, 3), read(&rule_file("RUST-MONEY-1"), 0)];
    let outcome = indexed().check(&file, &[problem()], &trace, &piece_lines());
    // Both answers for RUST-MONEY-1 need its file, and it was not read: still not completed.
    assert!(outcome
        .unread_rule_files
        .contains(&"RUST-MONEY-1".to_string()));
    // Read it, and the problems answer stands.
    let trace = [
        read(CODE, 3),
        read(&rule_file("RUST-MONEY-1"), whole("RUST-MONEY-1")),
    ];
    let outcome = indexed().check(&file, &[problem()], &trace, &piece_lines());
    assert_eq!(
        state_of(&outcome, "RUST-MONEY-1"),
        Effective::Problems(vec![1])
    );
    assert!(!outcome
        .unread_rule_files
        .contains(&"RUST-MONEY-1".to_string()));
}

// ── Round 2 ─────────────────────────────────────────────────────────────────────────────────────

/// Round 2 nit: a rule file counts as read only when the Reads cover every line of it. A read of
/// its heading alone did not show the directive; two reads that together cover it do.
#[test]
fn a_rule_file_counts_as_read_only_when_every_line_of_it_was_read() {
    let id = "RUST-MONEY-1";
    let lines = whole(id);
    assert!(
        lines >= 3,
        "the made-up rule file has a heading, a directive and a severity"
    );
    let file = ChecklistFile {
        citations: Vec::new(),
        answers: vec![answer(id, AnswerKind::Clean)],
    };
    let check = |trace: &[ToolEvent]| {
        let mut list = indexed();
        list.rules.retain(|r| r.id == id);
        list.check(&file, &[problem()], trace, &piece_lines())
    };
    // The heading only.
    let outcome = check(&[read(CODE, 3), read(&rule_file(id), 1)]);
    assert_eq!(outcome.unread_rule_files, [id]);
    // Everything but the last line.
    let outcome = check(&[read(CODE, 3), read(&rule_file(id), lines - 1)]);
    assert_eq!(outcome.unread_rule_files, [id]);
    // Two reads that meet: the whole file.
    let outcome = check(&[
        read(CODE, 3),
        read_from(&rule_file(id), 2, lines - 1),
        read(&rule_file(id), 1),
    ]);
    assert!(outcome.unread_rule_files.is_empty(), "{outcome:?}");
    assert!(matches!(state_of(&outcome, id), Effective::Clean(_)));
    // Two reads with a gap between them.
    let outcome = check(&[
        read(CODE, 3),
        read(&rule_file(id), 1),
        read_from(&rule_file(id), 3, lines - 2),
    ]);
    assert_eq!(outcome.unread_rule_files, [id]);
}

/// Round 2 nit: the rule file's name is matched ignoring letter case. On a disk that ignores case
/// (macOS) a read of `rust-money-1.md` read `RUST-MONEY-1.md`; names are unique ignoring case.
#[test]
fn a_read_of_the_rule_file_in_another_letter_case_counts() {
    let id = "RUST-MONEY-1";
    let mut list = indexed();
    list.rules.retain(|r| r.id == id);
    let file = ChecklistFile {
        citations: Vec::new(),
        answers: vec![answer(id, AnswerKind::Clean)],
    };
    let trace = [
        read(CODE, 3),
        read("_camerata/rules/rust-money-1.md", whole(id)),
    ];
    let outcome = list.check(&file, &[problem()], &trace, &piece_lines());
    assert!(outcome.unread_rule_files.is_empty(), "{outcome:?}");
    assert!(matches!(state_of(&outcome, id), Effective::Clean(_)));
}

/// The rules whose text was not given: with the index on, each rule whose file the trace shows no
/// whole read of counts, answered or not. Two rules given without their text and one with it
/// counts two. With every file read whole, nothing counts; with the index off, nothing does.
#[test]
fn rules_whose_text_was_not_given_are_counted() {
    let ids = ["ARCH-LAYER-1", "RUST-ERR-2", "RUST-MONEY-1"];
    let mut list = indexed();
    list.rules.retain(|r| ids.contains(&r.id.as_str()));
    let file = ChecklistFile {
        citations: Vec::new(),
        answers: ids.iter().map(|id| answer(id, AnswerKind::Clean)).collect(),
    };
    let one_read = [
        read(CODE, 3),
        read(&rule_file("RUST-ERR-2"), whole("RUST-ERR-2")),
    ];
    let outcome = list.check(&file, &[problem()], &one_read, &piece_lines());
    assert_eq!(
        outcome.rules_text_not_given,
        ["ARCH-LAYER-1", "RUST-MONEY-1"],
        "{outcome:?}"
    );

    let mut all_read = vec![read(CODE, 3)];
    all_read.extend(ids.iter().map(|id| read(&rule_file(id), whole(id))));
    let outcome = list.check(&file, &[problem()], &all_read, &piece_lines());
    assert!(outcome.rules_text_not_given.is_empty(), "{outcome:?}");

    let off = list.clone().with_rule_index(false);
    let outcome = off.check(&file, &[problem()], &one_read, &piece_lines());
    assert!(outcome.rules_text_not_given.is_empty(), "{outcome:?}");
}

/// Round 2, question 6: the rules answered `not_applicable` without a whole read of their file
/// are counted, in checklist order; one whose file was read is not, and with the index off
/// nothing is.
#[test]
fn not_applicable_answers_from_the_index_alone_are_counted() {
    let file = ChecklistFile {
        citations: Vec::new(),
        answers: vec![
            not_applicable("ARCH-LAYER-1"),
            not_applicable("RUST-ERR-2"),
            not_applicable("RUST-MONEY-1"),
            answer("SEC-NOT-IN-CORPUS-1", AnswerKind::Clean),
        ],
    };
    let trace = [
        read(CODE, 3),
        read(&rule_file("RUST-ERR-2"), whole("RUST-ERR-2")),
        read(&rule_file("RUST-MONEY-1"), 1),
    ];
    let outcome = indexed().check(&file, &[problem()], &trace, &piece_lines());
    assert_eq!(
        outcome.not_applicable_from_index,
        ["ARCH-LAYER-1", "RUST-MONEY-1"]
    );
    let off = indexed()
        .with_rule_index(false)
        .check(&file, &[problem()], &trace, &piece_lines());
    assert!(off.not_applicable_from_index.is_empty());
}

fn not_applicable(rule: &str) -> RuleAnswer {
    RuleAnswer {
        reason: Some("No such code here.".into()),
        ..answer(rule, AnswerKind::NotApplicable)
    }
}

/// Round 2, question 3: "When it applies" shows only a real `qualifies` line. A rule whose
/// summary is only its decision's rationale (or its title) gets no such part.
#[test]
fn when_it_applies_is_shown_only_for_a_real_qualifies_line() {
    let mut corpus = made_up_corpus();
    let mut why_only = camerata_rules::bare_rule("RUST-WHY-1", "rust");
    why_only.title = "A rule with only a rationale".into();
    why_only.decision_why = Some("Because it once went wrong.".into());
    why_only.summary = "Because it once went wrong.".into();
    corpus.push(why_only);
    let mut rules = made_up_rules();
    rules.push(AuditRule::new("RUST-WHY-1", "Keep it right."));
    let list = build(&rules, &corpus, &made_up_piece(), true).with_rule_index(true);
    let text = list.render();
    let line = |id: &str| -> String {
        text.lines()
            .find(|l| l.starts_with(&format!("- {id} |")))
            .unwrap_or_else(|| panic!("no index line for {id}:\n{text}"))
            .to_string()
    };
    assert!(
        !line("RUST-WHY-1").contains("When it applies"),
        "{}",
        line("RUST-WHY-1")
    );
    assert!(
        line("RUST-MONEY-1")
            .contains("When it applies: Code that adds, stores or compares amounts of money."),
        "{}",
        line("RUST-MONEY-1")
    );
}

/// The brief's fail-closed rule (#787): a rule's text the agent asked for and could not get is
/// reported, never passed over in silence. A read of a rule file this part does not have (a rule
/// routed to another part, a misspelt id) is listed once, as the room names it; so is one of the
/// part's own rule files that every read of returned nothing. A read of an own rule file in
/// another letter case that returned its lines is not listed, and with the index off nothing is.
#[test]
fn a_rule_file_the_agent_asked_for_and_did_not_get_is_reported() {
    let file = ChecklistFile {
        citations: Vec::new(),
        answers: vec![
            not_applicable("ARCH-LAYER-1"),
            not_applicable("RUST-ERR-2"),
            answer("RUST-MONEY-1", AnswerKind::Clean),
            not_applicable("SEC-NOT-IN-CORPUS-1"),
        ],
    };
    let trace = [
        read(CODE, 3),
        read(&rule_file("RUST-NOT-HERE-9"), 0),
        read(&format!("./{}", rule_file("RUST-NOT-HERE-9")), 0),
        read(&rule_file("RUST-ERR-2"), 0),
        read(&rule_file("RUST-ERR-2"), 0),
        read("_camerata/rules/rust-money-1.md", whole("RUST-MONEY-1")),
        read(&rule_file("ARCH-LAYER-1"), 0),
        read(&rule_file("ARCH-LAYER-1"), 1),
    ];
    let outcome = indexed().check(&file, &[problem()], &trace, &piece_lines());
    assert_eq!(
        outcome.rule_files_not_given,
        [rule_file("RUST-ERR-2"), rule_file("RUST-NOT-HERE-9")]
    );
    // The answers are judged as before: the reads that failed decide nothing else.
    assert!(matches!(
        state_of(&outcome, "RUST-MONEY-1"),
        Effective::Clean(_)
    ));
    let off = indexed()
        .with_rule_index(false)
        .check(&file, &[problem()], &trace, &piece_lines());
    assert!(off.rule_files_not_given.is_empty(), "{off:?}");
}

// ── Round 2, must-fixes 1 and 2: no line the command line Read would cut ────────────────────

use super::room::MAX_READ_LINE_CHARS;

/// Made-up words, `n` characters or a little more: no single word near the limit.
fn long_words(n: usize) -> String {
    let mut out = String::new();
    let mut i = 0usize;
    while out.chars().count() < n {
        out.push_str(&format!("word{i} é "));
        i += 1;
    }
    out.trim_end().to_string()
}

/// The longest line of `text`, in characters (the Read tool's measure).
fn longest_line(text: &str) -> usize {
    text.lines().map(|l| l.chars().count()).max().unwrap_or(0)
}

/// The text with each wrap undone: a continuation line joins the line before it with one space.
fn unwrapped(text: &str) -> String {
    text.replace("\n  ", " ")
}

/// A rule whose "When it applies" is longer than one read shows whole (14 shipped corpus rules
/// are, up to 6,839 characters): its index entry goes on over indented lines, each within the
/// limit, its file and stacks come before "When it applies" so a long text can never push them
/// to the end, and the whole text is still there.
#[test]
fn an_index_entry_longer_than_one_read_line_is_wrapped_and_keeps_all_its_text() {
    let when = long_words(2_500);
    let mut corpus = made_up_corpus();
    let mut long = camerata_rules::bare_rule("ARCH-LONG-1", "universal");
    long.title = "A rule with a long scope".into();
    long.summary = when.clone();
    corpus.push(long);
    let mut rules = made_up_rules();
    rules.push(AuditRule::new("ARCH-LONG-1", "Keep it short."));
    let list = build(&rules, &corpus, &made_up_piece(), true).with_rule_index(true);
    let text = list.render();
    assert!(
        longest_line(&text) <= MAX_READ_LINE_CHARS,
        "a line of {} characters",
        longest_line(&text)
    );
    let entry_start = text
        .lines()
        .find(|l| l.starts_with("- ARCH-LONG-1 |"))
        .unwrap_or_else(|| panic!("no index entry for ARCH-LONG-1:\n{text}"));
    assert!(
        entry_start.contains("| Text: _camerata/rules/ARCH-LONG-1.md")
            && entry_start.contains("| Stacks: universal"),
        "the file and the stacks are on the entry's first line: {entry_start}"
    );
    assert!(
        unwrapped(&text).contains(&format!("When it applies: {when}")),
        "the whole text is there"
    );
}

/// A single word longer than one read line (no space to break at) is split hard, by characters,
/// never inside a character, and every piece of it is still there in order.
#[test]
fn a_single_word_longer_than_one_read_line_is_split_by_characters() {
    let word: String = "é".repeat(MAX_READ_LINE_CHARS * 2 + 7);
    let mut corpus = made_up_corpus();
    let mut long = camerata_rules::bare_rule("ARCH-LONG-1", "universal");
    long.title = "A rule with one long word".into();
    long.summary = word.clone();
    corpus.push(long);
    let mut rules = made_up_rules();
    rules.push(AuditRule::new("ARCH-LONG-1", "Keep it short."));
    let text = build(&rules, &corpus, &made_up_piece(), true)
        .with_rule_index(true)
        .render();
    assert!(
        longest_line(&text) <= MAX_READ_LINE_CHARS,
        "a line of {} characters",
        longest_line(&text)
    );
    assert!(
        text.replace("\n  ", "").contains(&word),
        "every character of the word is there, in order"
    );
}

/// A directive longer than one read line (a project's own rule can be; no shipped rule is) is
/// wrapped the same way in the whole checklist (the setting off) and in the rule's own file (the
/// setting on), so neither mode serves a directive the command line Read would cut.
#[test]
fn a_directive_longer_than_one_read_line_is_wrapped_in_both_modes() {
    let directive = long_words(2_600);
    let rules: Vec<AuditRule> = made_up_rules()
        .into_iter()
        .map(|r| {
            if r.id == "ARCH-LAYER-1" {
                AuditRule::new("ARCH-LAYER-1", directive.clone())
            } else {
                r
            }
        })
        .collect();
    let whole = build(&rules, &made_up_corpus(), &made_up_piece(), true);
    let text = whole.render();
    assert!(
        longest_line(&text) <= MAX_READ_LINE_CHARS,
        "the whole checklist has a line of {} characters",
        longest_line(&text)
    );
    assert!(unwrapped(&text).contains(&format!("Directive: {directive}")));
    let files = whole.with_rule_index(true).rule_files();
    let (_, file) = files
        .iter()
        .find(|(p, _)| p.ends_with("/ARCH-LAYER-1.md"))
        .expect("the rule's file");
    assert!(
        longest_line(file) <= MAX_READ_LINE_CHARS,
        "the rule file has a line of {} characters",
        longest_line(file)
    );
    assert!(unwrapped(file).contains(&format!("Directive: {directive}")));
}

/// The command line transport's Read, as `parse_session` records it: a line over the limit is
/// cut, so the read is split around it and that line is covered by no event. A rule's answer that
/// needs its text stands only when every line of its file was shown whole; one cut line and the
/// rule is not completed and asked for again.
#[test]
fn a_rule_file_read_with_a_cut_line_is_not_read_whole() {
    let list = indexed();
    let path = rule_file("RUST-MONEY-1");
    let lines = whole("RUST-MONEY-1");
    let file = ChecklistFile {
        citations: Vec::new(),
        answers: vec![answer("RUST-MONEY-1", AnswerKind::Clean)],
    };
    let shown = |long: &[usize]| -> Vec<ToolEvent> {
        let mut cut = std::collections::BTreeMap::new();
        if !long.is_empty() {
            cut.insert(path.clone(), long.to_vec());
        }
        let mut trace = vec![read(CODE, 3)];
        trace.extend(super::cli_agent::split_read(
            path.clone(),
            1,
            lines,
            lines,
            &cut,
        ));
        trace
    };
    let whole_read = list.check(&file, &[problem()], &shown(&[]), &piece_lines());
    assert!(matches!(
        state_of(&whole_read, "RUST-MONEY-1"),
        Effective::Clean(_)
    ));
    let cut_read = list.check(&file, &[problem()], &shown(&[2]), &piece_lines());
    assert!(
        matches!(
            state_of(&cut_read, "RUST-MONEY-1"),
            Effective::NotCompleted(_)
        ),
        "{cut_read:?}"
    );
    assert!(cut_read
        .unread_rule_files
        .contains(&"RUST-MONEY-1".to_string()));
}

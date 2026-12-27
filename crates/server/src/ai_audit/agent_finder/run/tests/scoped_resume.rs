//! #422, second part: a run over chosen files that stopped goes on where it was, on the same
//! files, and pays only for what is left.

use super::super::scoped::*;
use super::scoped::{Ask, Project, Reviewer};
use super::*;
use crate::ai_audit::{FailureClass, UsageMeter};

const TWO: [&str; 2] = ["src/part0/f01.rs", "src/part3/f31.rs"];

/// Two chosen files, each a part of its own, with finished parts kept in `dir`.
fn ask(project: &Project, dir: &tempfile::TempDir) -> Ask {
    let mut ask = Ask::over(project, &TWO);
    ask.controls.finder_force_pieces = Some(2);
    ask.checkpoints = Some(dir.path().to_path_buf());
    ask
}

fn paid(cost: f64) -> Reviewer {
    Reviewer {
        problems: TWO.iter().map(|p| (p.to_string(), 2)).collect(),
        cost,
        ..Reviewer::default()
    }
}

fn places(result: &ScopedResult) -> Vec<(String, usize)> {
    result
        .rows
        .iter()
        .map(|r| (r.path.clone(), r.line))
        .collect()
}

#[tokio::test]
async fn a_resume_asks_only_for_the_part_that_failed() {
    let project = Project::of_forty();
    let dir = tempfile::tempdir().unwrap();
    let ask = ask(&project, &dir);
    let first = Arc::new(Reviewer {
        stops: Some((
            TWO[1].to_string(),
            AgentStop::TurnLimit("60 turns".to_string()),
        )),
        ..paid(1.0)
    });
    let stopped = ask.run(&first).await.unwrap();
    assert_eq!(first.owed(), TWO);
    assert!(!stopped.is_complete());
    assert_eq!(stopped.failed.len(), 1, "{:?}", stopped.failed);
    assert_eq!(
        stopped.failed[0].files,
        [TWO[1]],
        "the part is named by its file"
    );
    assert_eq!(stopped.files[0].read, Read::InFull);

    let second = Arc::new(paid(1.0));
    let meter = Arc::new(UsageMeter::with_controls(ask.controls.clone()));
    let whole = ask.run_on(&second, &meter).await.unwrap();
    assert_eq!(
        second.owed(),
        [TWO[1]],
        "the finished part is not asked for again"
    );
    assert!(whole.is_complete(), "{:?}", whole.failed);
    assert_eq!(whole.files.len(), 2);
    assert_eq!(
        places(&whole),
        [(TWO[0].to_string(), 2), (TWO[1].to_string(), 2)]
    );
    let resumed: Vec<_> = whole.parts.iter().filter(|p| p.resumed).collect();
    assert_eq!(resumed.len(), 1, "{:?}", whole.parts);
    assert_eq!(resumed[0].files, [TWO[0]]);
    let used = meter.snapshot();
    assert!(
        (used.resumed_cost_usd - 1.0).abs() < 1e-9,
        "{}",
        used.resumed_cost_usd
    );

    let third = Arc::new(paid(1.0));
    let again = ask.run(&third).await.unwrap();
    assert!(
        third.calls().is_empty(),
        "a finished run costs nothing again"
    );
    assert_eq!(places(&again), places(&whole));
}

#[tokio::test]
async fn a_limit_that_is_reached_leaves_the_rest_named_and_a_resume_reads_it() {
    let project = Project::of_forty();
    let dir = tempfile::tempdir().unwrap();
    let mut ask = ask(&project, &dir);
    ask.controls.max_cost_usd = Some(1.0);
    let first = Arc::new(paid(1.0));
    let stopped = ask.run(&first).await.unwrap();
    assert_eq!(first.owed().len(), 1, "one part was paid for");
    assert!(!stopped.is_complete());
    let left: Vec<&FileRead> = stopped.not_read().collect();
    assert_eq!(left.len(), 1, "{:?}", stopped.files);
    let Read::NotRead(why) = &left[0].read else {
        panic!("{left:?}")
    };
    assert!(why.starts_with("NOT RUN: "), "{why}");
    let limit = |f: &crate::ai_audit::FailedPass| f.class == FailureClass::SpendLimit;
    assert!(stopped.failed.iter().any(limit), "{:?}", stopped.failed);

    ask.controls.max_cost_usd = Some(10.0);
    let second = Arc::new(paid(1.0));
    let whole = ask.run(&second).await.unwrap();
    assert_eq!(second.owed(), [left[0].path.clone()]);
    assert!(whole.is_complete(), "{:?}", whole.failed);
    assert_eq!(whole.rows.len(), 2);
}

#[tokio::test]
async fn nothing_kept_for_another_run_is_used() {
    let project = Project::of_forty();
    let dir = tempfile::tempdir().unwrap();
    let base = ask(&project, &dir);
    base.run(&Arc::new(paid(1.0))).await.unwrap();

    let mut december = ask(&project, &dir);
    december.caller.id = CallerId("december".to_string());
    let mut after_fixes = ask(&project, &dir);
    after_fixes.caller.kind = CallerKind::AfterFixes;
    let mut other_rule = ask(&project, &dir);
    other_rule.rules[0].directive = "Keep two things in two places.".to_string();
    // What the checklist does not print of a rule.
    let mut other_scope = ask(&project, &dir);
    let scope = camerata_rules::AppliesTo::new(vec!["src/**".to_string()], vec![], vec![]);
    other_scope.rules[0].applies_to = Some(scope.unwrap());
    let mut more_files = ask(&project, &dir);
    more_files.chosen = super::scoped::chosen(&[TWO[0], TWO[1], "src/part2/f22.rs"]);
    let mut other_model = ask(&project, &dir);
    other_model.controls.finder_model = Some("another-model".to_string());
    let mut other_library = ask(&project, &dir);
    other_library.library = "made-up library 2".to_string();
    // The same library by name, with another title in it.
    let mut other_title = ask(&project, &dir);
    let mut changed = camerata_rules::RuleSet::default();
    for rule in other_title.corpus.iter() {
        let mut rule = rule.clone();
        rule.title.push_str(" in every case");
        changed.push(rule);
    }
    other_title.corpus = changed;
    let way = || [("ARCH-WAYS-1".to_string(), "new".to_string())];
    let mut other_option = ask(&project, &dir);
    other_option.chosen_options = way().into();
    let mut other_standard = ask(&project, &dir);
    other_standard.standards = way().into();
    for (what, ask) in [
        ("caller", december),
        ("kind of caller", after_fixes),
        ("rule", other_rule),
        ("scope of a rule", other_scope),
        ("files", more_files),
        ("model", other_model),
        ("library", other_library),
        ("title of a rule", other_title),
        ("option", other_option),
        ("standard", other_standard),
    ] {
        let reviewer = Arc::new(paid(1.0));
        ask.run(&reviewer).await.unwrap();
        assert_eq!(reviewer.owed().len(), ask.chosen.len(), "another {what}");
    }

    super::scoped::put(project.dir.path(), "src/part2/f22.rs", "fn other() {}\n");
    let mut next_commit = ask(&project, &dir);
    next_commit.commit = super::scoped::commit_all(project.dir.path());
    let reviewer = Arc::new(paid(1.0));
    next_commit.run(&reviewer).await.unwrap();
    assert_eq!(reviewer.owed(), TWO, "the code around the files changed");
}

/// A full inspection of the same code keeps its parts in a folder of its own; even in one folder
/// neither finds the other's.
#[tokio::test]
async fn a_full_inspection_and_a_run_over_chosen_files_never_share_a_part() {
    let project = Project::of_forty();
    let dir = tempfile::tempdir().unwrap();
    let ask = ask(&project, &dir);
    let result = ask.run(&Arc::new(paid(1.0))).await.unwrap();
    let files: Vec<_> = TWO.iter().map(|p| (p.to_string(), rust_file(5))).collect();
    let full = Arc::new(paid(1.0));
    let mut options = options();
    options.force_pieces = Some(2);
    crate::checkpoint::with_run_checkpoints(
        Some(dir.path().to_path_buf()),
        run_with(&*full, &files, &rules(), &corpus(), &options),
    )
    .await;
    assert_eq!(full.owed(), TWO);
    assert!(result
        .parts
        .iter()
        .all(|p| p.key.contains("changed:november:")));
}

/// A caller that names no folder keeps nothing, also when it is part of a run that has one.
#[tokio::test]
async fn without_a_folder_nothing_is_kept_inside_another_run_either() {
    let project = Project::of_forty();
    let outer = tempfile::tempdir().unwrap();
    let mut ask = ask(&project, &outer);
    ask.checkpoints = None;
    let folder = Some(outer.path().to_path_buf());
    crate::checkpoint::with_run_checkpoints(folder, async {
        for _ in 0..2 {
            let reviewer = Arc::new(paid(1.0));
            ask.run(&reviewer).await.unwrap();
            assert_eq!(reviewer.owed(), TWO);
        }
    })
    .await;
    assert_eq!(std::fs::read_dir(outer.path()).unwrap().count(), 0);
}

/// Git gives the same commit other line ends in a checkout that asks for them. The reviewer read
/// other text there, so its parts are not used.
#[tokio::test]
async fn the_same_commit_with_other_line_ends_is_read_again() {
    let project = Project::of_forty();
    let dir = tempfile::tempdir().unwrap();
    ask(&project, &dir).run(&Arc::new(paid(1.0))).await.unwrap();

    let place = tempfile::tempdir().unwrap();
    let (from, to) = (
        project.dir.path().to_str().unwrap(),
        place.path().join("crlf"),
    );
    let to_text = to.to_str().unwrap();
    let clone = ["clone", "-q", "-c", "core.autocrlf=true", from, to_text];
    crate::test_git::git(place.path(), &clone);
    let text = std::fs::read_to_string(to.join(TWO[0])).unwrap();
    assert!(text.contains("\r\n"), "{text:?}");
    let mut elsewhere = ask(&project, &dir);
    elsewhere.folder = to;
    let reviewer = Arc::new(paid(1.0));
    elsewhere.run(&reviewer).await.unwrap();
    assert_eq!(reviewer.owed(), TWO);
}

/// A part that stopped at its turn limit is run in halves. What it opened before stays named.
#[tokio::test]
async fn a_part_that_was_cut_still_names_the_files_it_opened() {
    const CONTEXT: &str = "src/part2/f25.rs";
    let project = Project::of_forty();
    let dir = tempfile::tempdir().unwrap();
    let mut ask = ask(&project, &dir);
    ask.controls.finder_force_pieces = None;
    let limit = AgentStop::TurnLimit("60 turns".to_string());
    let first = Arc::new(Reviewer {
        opens: vec![CONTEXT.to_string()],
        stops: Some((TWO[1].to_string(), limit)),
        ..paid(1.0)
    });
    ask.run(&first).await.unwrap();
    let whole = ask.run(&Arc::new(paid(1.0))).await.unwrap();
    assert!(whole.is_complete(), "{:?}", whole.failed);
    let cut: Vec<_> = whole.parts.iter().filter(|p| !p.finished).collect();
    assert_eq!(cut.len(), 1, "{:?}", whole.parts);
    assert_eq!(cut[0].opened, [TWO[0], CONTEXT, TWO[1]]);
    assert_eq!(whole.context_read, [CONTEXT]);
}

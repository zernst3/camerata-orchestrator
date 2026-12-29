//! Places listed under a way that is always wrong, while the agent counts 0 for every way of the rule.

use super::correct_here::{
    correct, held_lines, inspect_ways, is_note, made_up, rows_of, FILE, RULE, WRONG,
};
use super::*;
use crate::onboard::Finding;

const NOTHING: Option<[usize; 3]> = Some([0; 3]);

fn counted(ways: [&[usize]; 3]) -> Option<[usize; 3]> {
    Some(ways.map(<[usize]>::len))
}

/// The report is the one of an agent that counts what it lists.
#[tokio::test]
async fn a_count_of_nothing_loses_no_listed_place() {
    let corpus = made_up(false, WRONG);
    for ways in [
        [&[][..], &[], &[10, 20]],
        [&[1, 2], &[], &[10, 20]],
        [&[1, 2, 3, 4, 5, 6], &[7], &[10, 20]],
        [&[], &[3], &[10, 99]],
    ] {
        let r = inspect_ways(&corpus, ways, NOTHING, Value::Null, &[]).await;
        let honest = inspect_ways(&corpus, ways, counted(ways), Value::Null, &[]).await;
        assert!(!rows_of(&honest, RULE).is_empty(), "{:?}", honest.0);
        assert_eq!(r.0, honest.0, "{ways:?}");
        assert_eq!(r.5.conventions, honest.5.conventions, "{ways:?}");
    }
    let ways: [&[usize]; 3] = [&[1, 2, 3, 4], &[], &[10, 20]];
    let r = inspect_ways(&corpus, ways, NOTHING, Value::Null, &[]).await;
    assert_eq!(held_lines(&r), vec![10, 20], "{:?}", r.0);
    assert!(r
        .0
        .iter()
        .filter(|f| [10, 20].contains(&f.line))
        .all(|f| f.severity == "high"));

    // A place that is written twice is one place, and one that is called correct goes as before.
    let twice: [&[usize]; 3] = [&[1, 1, 1, 1, 2], &[], &[10, 20]];
    let r = inspect_ways(&corpus, twice, NOTHING, Value::Null, &[]).await;
    assert_eq!(r.5.conventions[0].assessed_places, Some(4));
    let said = json!([correct(FILE, 10, "Small.")]);
    let r = inspect_ways(&corpus, ways, NOTHING, said, &[]).await;
    assert_eq!(held_lines(&r), vec![20], "{:?}", r.0);
}

/// The listed places count before those that are called correct are taken out. Here the app follows no
/// way: two places against two. After it the exception would be the app's way, and its rows would go.
#[tokio::test]
async fn the_places_count_before_the_correct_ones_are_taken_out() {
    let corpus = made_up(false, WRONG);
    let ways: [&[usize]; 3] = [&[], &[4, 5], &[10, 20]];
    let said = json!([correct(FILE, 10, "Small.")]);
    let r = inspect_ways(&corpus, ways, NOTHING, said.clone(), &[]).await;
    let honest = inspect_ways(&corpus, ways, counted(ways), said, &[]).await;
    assert_eq!(r.0, honest.0);
    let mut lines: Vec<usize> = rows_of(&r, RULE).iter().map(|f| f.line).collect();
    lines.sort_unstable();
    assert_eq!(lines, vec![4, 5, 20], "{:?}", r.0);
}

/// What the agent counted stays, and a count of nothing under accepted ways alone still says nothing.
#[tokio::test]
async fn any_other_answer_stays_as_it_was_written() {
    let corpus = made_up(false, WRONG);
    let ways: [&[usize]; 3] = [&[1, 2, 3], &[4], &[10, 20]];
    for (numbers, total) in [([5, 0, 0], 5), ([0, 0, 1], 1)] {
        let r = inspect_ways(&corpus, ways, Some(numbers), Value::Null, &[]).await;
        assert_eq!(r.5.conventions[0].assessed_places, Some(total));
        // Beside a right way that is counted both places have a row, whatever the number says.
        if numbers[0] > 0 {
            assert_eq!(held_lines(&r), vec![10, 20], "{:?}", r.0);
        }
        assert!(!rows_of(&r, RULE).is_empty(), "{:?}", r.0);
    }
    let accepted: [&[usize]; 3] = [&[1, 2, 3], &[4], &[]];
    let r = inspect_ways(&corpus, accepted, NOTHING, Value::Null, &[]).await;
    assert!(r.5.conventions.is_empty(), "{:?}", r.5.conventions);
    assert_eq!(held_lines(&r), Vec::<usize>::new());
}

/// Two parts of a repository: a number in one of them is enough, and else the places of both count.
#[tokio::test]
async fn the_parts_of_a_repository_count_together() {
    let corpus = made_up(false, WRONG);
    let answer = |path: &str, kind: &str, numbers: [usize; 2], wrong: Value| {
        json!({"rule": RULE, "answer": kind, "place": {"path": path, "line": 1}, "reason": "Small.", "places": [{"path": path, "line": 1}], "options": [
            {"id": "right", "count": numbers[0], "places": []},
            {"id": "wrong", "count": numbers[1], "places": wrong},
            {"id": "no way of the rule", "count": 7, "places": []}
        ]})
    };
    // The ways of an answer that calls its place no problem never count.
    for (kind, right, total) in [
        ("clean", 0, 2),
        ("clean", 4, 4),
        ("not_a_problem_here", 4, 1),
    ] {
        let listed = |path: &str| json!([{"path": path, "line": 1}]);
        let part =
            |path: &str, answer: Value| full_script(&[(path, 1)], vec![], vec![], vec![answer]);
        let a = part(
            "src/a.rs",
            answer("src/a.rs", "clean", [0, 0], listed("src/a.rs")),
        );
        let b = part(
            "src/b.rs",
            answer("src/b.rs", kind, [right, 0], listed("src/b.rs")),
        );
        let joints = ScriptedAgent::new(vec![
            out("problems-1.json", &json!([])),
            out("leads-answers.json", &json!([])),
        ]);
        let agent = ByPiece::new(vec![
            ("src/a.rs", ScriptedAgent::new(a)),
            ("src/b.rs", ScriptedAgent::new(b)),
            ("joints", joints),
        ]);
        let options = FinderOptions {
            force_pieces: Some(2),
            ..options()
        };
        let rules = [AuditRule::new(RULE, "Do it the right way.")];
        let r = run_with(&agent, &repo_files(), &rules, &corpus, &options).await;
        assert!(r.3.is_empty(), "{:?}", r.3);
        assert_eq!(r.5.conventions[0].assessed_places, Some(total));
        assert!(!rows_of(&r, RULE).is_empty(), "{:?}", r.0);
    }
}

/// The counter-check: beside the places that are now reported, no finding of the same reply goes or falls.
/// Without the ways in the answer the rule is passed over as it was before.
#[tokio::test]
async fn nothing_goes_or_falls_when_the_listed_places_count() {
    let corpus = made_up(false, WRONG);
    let rank = |f: &Finding| camerata_rules::severity_bounds::severity_rank(&f.severity);
    let (mut told, mut fell) = (0, Vec::new());
    for seed in 0usize..240 {
        let mut n = seed.wrapping_mul(2_654_435_761) % 1_000_003;
        let mut next = |of: usize| {
            n = (n * 48_271 + 11) % 2_147_483_647;
            (n / 7) % of
        };
        let mut ways: [Vec<usize>; 3] = Default::default();
        for line in 2..=12 {
            if next(3) > 0 {
                ways[next(3)].push(line);
            }
        }
        if ways[2].is_empty() {
            continue;
        }
        let mut problems: Vec<(usize, usize, &str)> = Vec::new();
        for line in [3, 7, 20] {
            if next(3) == 0 {
                problems.push((line, line, ["low", "medium", "high"][next(3)]));
            }
        }
        let ways: [&[usize]; 3] = [&ways[0], &ways[1], &ways[2]];
        let before = inspect_ways(&corpus, ways, None, Value::Null, &problems).await;
        let after = inspect_ways(&corpus, ways, NOTHING, Value::Null, &problems).await;
        for b in before
            .0
            .iter()
            .filter(|f| !f.kind.as_ref().is_some_and(is_note))
        {
            let twin = after
                .0
                .iter()
                .find(|a| a.line == b.line && a.detail == b.detail);
            let twin = twin.unwrap_or_else(|| panic!("{seed}: {b:?} is gone: {:?}", after.0));
            if rank(twin) > rank(b) {
                fell.push((seed, b.line, b.severity.clone(), twin.severity.clone()));
            }
        }
        assert!(!rows_of(&after, RULE).is_empty(), "{seed}: {ways:?}");
        told += 1;
    }
    assert!(told > 150, "{told}");
    assert!(fell.is_empty(), "{fell:?}");
}

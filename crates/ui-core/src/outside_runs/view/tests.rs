//! #1135: the default view, search, filters, count and bulk delete of the runs table.

use super::*;
use crate::outside_runs::SessionFiles;

fn run(id: &str, started: &str, repo: &str, status: OutsideStatus, backend: &str) -> OutsideRun {
    OutsideRun {
        id: id.to_string(),
        started: started.to_string(),
        repos: vec![repo.to_string()],
        backend_label: backend.to_string(),
        origin: "cli".to_string(),
        status,
        session_files: SessionFiles::Listed {
            listed: 2,
            left: Some(2),
        },
        session_files_line: String::new(),
        can_delete_source: true,
        can_import: status == OutsideStatus::Complete,
    }
}

/// Three complete runs (two on one backend), two that did not finish, one interrupted and one
/// whose record cannot be read.
fn mixed() -> Vec<OutsideRun> {
    use OutsideStatus::*;
    let mut unreadable = run("r-7", "", "", Unreadable, "");
    unreadable.repos.clear();
    vec![
        run(
            "r-1",
            "2026-12-01T10:00:00Z",
            "acme/widget",
            Complete,
            "API",
        ),
        run(
            "r-2",
            "2026-12-03T10:00:00Z",
            "acme/portal",
            Complete,
            "Claude Code subscription",
        ),
        run(
            "r-3",
            "2026-12-02T10:00:00Z",
            "acme/acme-app",
            Incomplete,
            "API",
        ),
        run(
            "r-4",
            "2026-12-04T10:00:00Z",
            "acme/acme-app",
            Incomplete,
            "API",
        ),
        run(
            "r-5",
            "2026-12-05T10:00:00Z",
            ".tmpIo1hw2",
            Interrupted,
            "API",
        ),
        run(
            "r-6",
            "2026-12-06T10:00:00Z",
            "acme/widget",
            Complete,
            "API",
        ),
        unreadable,
    ]
}

fn ids(rows: &[&OutsideRun]) -> Vec<String> {
    rows.iter().map(|r| r.id.clone()).collect()
}

/// The default view is the complete runs, newest first, and nothing else.
#[test]
fn the_default_view_is_the_complete_runs_newest_first() {
    let runs = mixed();
    let shown = visible(&runs, &OutsideQuery::default());
    assert_eq!(ids(&shown), vec!["r-6", "r-2", "r-1"]);
}

/// Twin: every other status is one filter away, and "all statuses" shows them all, a run with no
/// start date last.
#[test]
fn another_status_or_all_statuses_shows_the_other_runs() {
    let runs = mixed();
    let q = |status| OutsideQuery {
        status,
        ..OutsideQuery::default()
    };
    assert_eq!(
        ids(&visible(&runs, &q(Some(OutsideStatus::Incomplete)))),
        vec!["r-4", "r-3"]
    );
    assert_eq!(
        ids(&visible(&runs, &q(Some(OutsideStatus::Unreadable)))),
        vec!["r-7"]
    );
    assert_eq!(
        ids(&visible(&runs, &q(None))),
        vec!["r-6", "r-5", "r-4", "r-2", "r-3", "r-1", "r-7"]
    );
}

/// Search is on repository and folder names, ignoring case, and narrows the chosen status only.
#[test]
fn search_finds_a_run_by_its_repository_name_within_the_status() {
    let runs = mixed();
    let search = |text: &str, status| OutsideQuery {
        search: text.to_string(),
        status,
        backend: None,
    };
    assert_eq!(
        ids(&visible(
            &runs,
            &search("PORTAL", Some(OutsideStatus::Complete))
        )),
        vec!["r-2"]
    );
    // acme-app runs did not finish, so the default view does not show them ...
    assert!(visible(&runs, &search("acme-app", Some(OutsideStatus::Complete))).is_empty());
    // ... and "all statuses" does.
    assert_eq!(
        ids(&visible(&runs, &search("acme-app", None))),
        vec!["r-4", "r-3"]
    );
    // A folder name matches like a repository name.
    assert_eq!(ids(&visible(&runs, &search(".tmpio1", None))), vec!["r-5"]);
    // Surrounding spaces do not hide a match.
    assert_eq!(
        ids(&visible(
            &runs,
            &search("  widget ", Some(OutsideStatus::Complete))
        )),
        vec!["r-6", "r-1"]
    );
}

#[test]
fn the_backend_filter_narrows_and_its_options_are_the_backends_in_the_list() {
    let runs = mixed();
    let q = OutsideQuery {
        backend: Some("Claude Code subscription".to_string()),
        ..OutsideQuery::default()
    };
    assert_eq!(ids(&visible(&runs, &q)), vec!["r-2"]);
    // The unreadable run has no backend: it offers none.
    assert_eq!(
        backend_options(&runs),
        vec!["API".to_string(), "Claude Code subscription".to_string()]
    );
}

/// The count says how many the view shows and how many runs there are in all.
#[test]
fn the_count_line_names_what_is_shown_and_the_whole() {
    let default = OutsideQuery::default();
    assert_eq!(
        count_line(12, &default, 140),
        "12 complete runs, 140 in all"
    );
    assert_eq!(count_line(1, &default, 1), "1 complete run, 1 in all");
    assert_eq!(count_line(0, &default, 140), "0 complete runs, 140 in all");
    let all = OutsideQuery {
        status: None,
        ..OutsideQuery::default()
    };
    assert_eq!(count_line(140, &all, 140), "140 runs, 140 in all");
    let failed = OutsideQuery {
        status: Some(OutsideStatus::Incomplete),
        ..OutsideQuery::default()
    };
    assert_eq!(
        count_line(3, &failed, 140),
        "3 runs that did not finish, 140 in all"
    );
    let searched = OutsideQuery {
        search: "acme".to_string(),
        ..OutsideQuery::default()
    };
    assert_eq!(
        count_line(1, &searched, 140),
        "1 complete run matches, 140 in all"
    );
    assert_eq!(
        count_line(4, &searched, 140),
        "4 complete runs match, 140 in all"
    );
}

#[test]
fn a_page_is_fifty_rows() {
    assert_eq!(PAGE_SIZE, 50);
}

/// A delete reaches only selected rows that are still shown and offer "Delete source".
#[test]
fn a_bulk_delete_takes_the_selected_rows_that_are_shown_and_deletable() {
    let mut runs = mixed();
    runs[1].can_delete_source = false; // r-2 lists no session
    let shown = visible(&runs, &OutsideQuery::default()); // r-6, r-2, r-1
    let selected: Vec<String> = ["r-1", "r-2", "r-4", "r-6", "r-gone"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    let plan = bulk_delete_plan(&selected, &shown);
    // r-4 is hidden by the filter and r-gone is not a row: neither is deleted. r-2 has nothing
    // to delete and is counted as skipped. Table order, not selection order.
    assert_eq!(plan.run_ids, vec!["r-6", "r-1"]);
    assert_eq!(plan.skipped, 1);
}

#[test]
fn an_empty_selection_deletes_nothing() {
    let runs = mixed();
    let shown = visible(&runs, &OutsideQuery::default());
    let plan = bulk_delete_plan(&[], &shown);
    assert!(plan.run_ids.is_empty());
    assert_eq!(plan.skipped, 0);
}

/// The confirmation is one row's words with the count, so a single row and a bulk delete ask the
/// same thing.
#[test]
fn the_confirmation_is_the_same_for_one_row_and_many_with_the_count() {
    assert_eq!(
        delete_confirm_line(1),
        "Camerata will remove the Claude Code session files this run left on this machine. \
         Their prompts hold the client's source. The run's findings, reports and exports stay."
    );
    assert_eq!(
        delete_confirm_line(3),
        "Camerata will remove the Claude Code session files these 3 runs left on this machine. \
         Their prompts hold the client's source. The runs' findings, reports and exports stay."
    );
}

#[test]
fn the_bulk_result_line_counts_the_removed_and_names_each_refusal() {
    assert_eq!(
        bulk_result_line(3, &[]),
        "The Claude Code session files of 3 runs were removed from this machine. Their findings, \
         reports and any checkout stay."
    );
    let line = bulk_result_line(
        2,
        &[(
            "r-9".to_string(),
            "Run r-9 cannot be changed now.".to_string(),
        )],
    );
    assert!(
        line.starts_with("The Claude Code session files of 2 runs were removed"),
        "{line}"
    );
    assert!(line.contains("1 run was not removed"), "{line}");
    assert!(
        line.contains("r-9: Run r-9 cannot be changed now."),
        "{line}"
    );
    assert_eq!(
        bulk_result_line(0, &[("r-9".to_string(), "no.".to_string())]),
        "No run was removed. 1 run was not removed: r-9: no."
    );
}

#[test]
fn the_words_have_no_dashes() {
    let q = OutsideQuery::default();
    for text in [
        count_line(2, &q, 9),
        delete_confirm_line(1),
        delete_confirm_line(4),
        bulk_result_line(1, &[("a".into(), "b".into())]),
    ] {
        assert!(
            !text.contains('\u{2014}') && !text.contains('\u{2013}'),
            "{text}"
        );
    }
}

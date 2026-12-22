//! #1135 and #1557: the query, count, pages and deletes of the runs table. The filtering itself is
//! the server's (`client_source::outside_runs::OutsideFilter`), tested there.

use super::*;
use crate::outside_runs::SessionFiles;

fn run(id: &str, status: OutsideStatus) -> OutsideRun {
    OutsideRun {
        id: id.to_string(),
        started: "2026-12-01T10:00:00Z".to_string(),
        repos: vec!["acme/widget".to_string()],
        backend_label: "API".to_string(),
        origin: "cli".to_string(),
        status,
        session_files: SessionFiles::Listed {
            listed: 2,
            left: Some(2),
        },
        session_files_line: String::new(),
        can_delete_source: true,
        can_import: status == OutsideStatus::Complete,
        can_delete_run: status != OutsideStatus::Live,
        other_project: false,
    }
}

/// The default view asks the server for the complete runs, first page of fifty; another status,
/// "all statuses", a backend and a search are sent as the server names them.
#[test]
fn the_query_names_the_status_backend_search_and_page() {
    let pairs = query_pairs(&OutsideQuery::default(), 0);
    assert_eq!(
        pairs,
        vec![
            ("status", "complete".to_string()),
            ("offset", "0".to_string()),
            ("limit", "50".to_string()),
        ]
    );
    let q = OutsideQuery {
        search: "  acme-app ".to_string(),
        status: Some(OutsideStatus::Incomplete),
        backend: Some("Claude Code subscription".to_string()),
    };
    assert_eq!(
        query_pairs(&q, 100),
        vec![
            ("status", "incomplete".to_string()),
            ("backend", "Claude Code subscription".to_string()),
            ("q", "acme-app".to_string()),
            ("offset", "100".to_string()),
            ("limit", "50".to_string()),
        ]
    );
    let all = OutsideQuery {
        status: None,
        ..OutsideQuery::default()
    };
    assert_eq!(all.filter_pairs(), vec![("status", "all".to_string())]);
    assert_eq!(
        q.filter_json(),
        serde_json::json!({
            "status": "incomplete",
            "backend": "Claude Code subscription",
            "q": "acme-app"
        })
    );
}

/// Every status key is the server's name for it.
#[test]
fn every_status_has_the_servers_key() {
    let keys: Vec<&str> = OutsideStatus::ALL.iter().map(|s| s.key()).collect();
    assert_eq!(
        keys,
        vec![
            "complete",
            "incomplete",
            "interrupted",
            "live",
            "unreadable"
        ]
    );
}

/// The count says how many runs the query matches and how many there are in all.
#[test]
fn the_count_line_names_what_matches_and_the_whole() {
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

/// A page is fifty rows; the line under the table says which rows of the matches it holds, and
/// the previous and next pages exist only where there are rows.
#[test]
fn pages_of_fifty_are_counted_and_stepped() {
    assert_eq!(PAGE_SIZE, 50);
    assert_eq!(page_line(0, 50, 11_323), "Rows 1 to 50 of 11,323");
    assert_eq!(
        page_line(11_300, 23, 11_323),
        "Rows 11301 to 11323 of 11,323"
    );
    assert_eq!(page_line(0, 0, 0), "");
    assert_eq!(previous_offset(0), None);
    assert_eq!(previous_offset(50), Some(0));
    assert_eq!(previous_offset(30), Some(0));
    assert_eq!(next_offset(0, 50, 11_323), Some(50));
    assert_eq!(next_offset(11_300, 23, 11_323), None);
    assert_eq!(next_offset(0, 3, 3), None);
    assert_eq!(next_offset(0, 0, 0), None);
}

#[test]
fn thousands_are_grouped() {
    assert_eq!(thousands(0), "0");
    assert_eq!(thousands(999), "999");
    assert_eq!(thousands(1_000), "1,000");
    assert_eq!(thousands(12_276), "12,276");
    assert_eq!(thousands(1_234_567), "1,234,567");
}

/// "Delete source" reaches only selected rows the page holds that offer it.
#[test]
fn a_bulk_delete_source_takes_the_selected_rows_that_are_shown_and_deletable() {
    let mut shown = vec![
        run("r-6", OutsideStatus::Complete),
        run("r-2", OutsideStatus::Complete),
        run("r-1", OutsideStatus::Complete),
    ];
    shown[1].can_delete_source = false; // r-2 lists no session
    let selected: Vec<String> = ["r-1", "r-2", "r-4", "r-6", "r-gone"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    let plan = bulk_delete_plan(&selected, &shown);
    // r-4 and r-gone are not rows of the page: neither is deleted. r-2 has nothing to delete and
    // is counted as skipped. Table order, not selection order.
    assert_eq!(plan.run_ids, vec!["r-6", "r-1"]);
    assert_eq!(plan.skipped, 1);
    let none = bulk_delete_plan(&[], &shown);
    assert!(none.run_ids.is_empty());
    assert_eq!(none.skipped, 0);
}

/// "Delete runs" takes the selected rows of the page the server lets it delete: never a running
/// one, never a row the page does not hold.
#[test]
fn delete_runs_takes_the_selected_rows_the_server_lets_it_delete() {
    let shown = vec![
        run("r-3", OutsideStatus::Incomplete),
        run("r-2", OutsideStatus::Live),
        run("r-1", OutsideStatus::Interrupted),
    ];
    let selected: Vec<String> = ["r-1", "r-2", "r-3", "r-9"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    assert_eq!(delete_runs_plan(&selected, &shown), vec!["r-3", "r-1"]);
    assert!(delete_runs_plan(&[], &shown).is_empty());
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

/// Deleting runs says what goes, how many, and that it cannot be undone; deleting all matching
/// names the count and the filter.
#[test]
fn the_delete_runs_confirmations_name_the_count_and_that_it_cannot_be_undone() {
    assert_eq!(
        delete_runs_confirm_line(1, 0),
        "Camerata will delete this run from this machine: the saved run folder, with its \
         findings and reports, and the Claude Code session files listed for it. This cannot be \
         undone."
    );
    let many = delete_runs_confirm_line(3, 0);
    assert!(
        many.starts_with("Camerata will delete these 3 runs"),
        "{many}"
    );
    assert!(many.ends_with("This cannot be undone."), "{many}");
    let q = OutsideQuery {
        status: Some(OutsideStatus::Incomplete),
        ..OutsideQuery::default()
    };
    let all = delete_all_confirm_line(11_323, 0, &q);
    assert!(
        all.contains("(11323 runs that did not finish)"),
        "the count and the filter: {all}"
    );
    assert!(all.ends_with("This cannot be undone."), "{all}");
}

/// A delete that takes runs started in a project names how many of them may belong to a project in
/// another data folder, before it is confirmed: for a mixed selection, for one run and for every
/// match. Only the selected rows are counted.
#[test]
fn a_mixed_delete_names_how_many_runs_may_be_another_data_folders() {
    let mut shown: Vec<OutsideRun> = ["a", "b", "c", "d"]
        .into_iter()
        .map(|id| run(id, OutsideStatus::Complete))
        .collect();
    for i in [0, 1, 3] {
        shown[i].other_project = true;
    }
    let picked: Vec<String> = ["a", "b", "c"].map(String::from).to_vec();
    let other = other_project_count(&picked, &shown);
    assert_eq!(other, 2);
    let line = delete_runs_confirm_line(picked.len(), other);
    assert!(
        line.ends_with(
            " 2 of them were started in a project and may belong to a project in another Camerata \
             data folder. This cannot be undone."
        ),
        "{line}"
    );
    let one = delete_runs_confirm_line(1, 1);
    assert!(
        one.contains(" It was started in a project and may belong to"),
        "{one}"
    );
    let all = delete_all_confirm_line(12_000, 1_204, &OutsideQuery::default());
    assert!(
        all.contains(" 1,204 of them were started in a project"),
        "{all}"
    );
    assert!(!delete_all_confirm_line(12, 0, &OutsideQuery::default()).contains("data folder"));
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
fn the_deleted_runs_line_counts_and_names_each_refusal() {
    assert_eq!(deleted_runs_line(0, &[]), "No run was deleted.");
    assert_eq!(
        deleted_runs_line(1, &[]),
        "1 run was deleted from this machine."
    );
    assert_eq!(
        deleted_runs_line(12_000, &[]),
        "12,000 runs were deleted from this machine."
    );
    assert_eq!(
        deleted_runs_line(2, &[("r-9".to_string(), "it is running.".to_string())]),
        "2 runs were deleted from this machine. 1 run was not removed: r-9: it is running."
    );
}

#[test]
fn the_words_have_no_dashes() {
    let q = OutsideQuery::default();
    for text in [
        count_line(2, &q, 9),
        page_line(0, 50, 900),
        delete_confirm_line(1),
        delete_confirm_line(4),
        delete_runs_confirm_line(1, 0),
        delete_runs_confirm_line(4, 2),
        delete_all_confirm_line(9, 1, &q),
        bulk_result_line(1, &[("a".into(), "b".into())]),
        deleted_runs_line(1, &[("a".into(), "b".into())]),
    ] {
        assert!(
            !text.contains('\u{2014}') && !text.contains('\u{2013}'),
            "{text}"
        );
    }
}

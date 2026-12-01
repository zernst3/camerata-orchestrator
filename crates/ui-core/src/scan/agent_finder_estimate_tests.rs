//! The agent finder's pre-flight figures: the formula of design section 7 with its named
//! constants, the range, and the pieces table.

use super::*;

fn piece(unit: &str, files: usize, lines: usize) -> AgentFinderPieceSize {
    AgentFinderPieceSize {
        unit: unit.to_string(),
        files,
        lines,
    }
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

#[test]
fn two_pieces_price_two_fixed_parts_and_one_joints_call() {
    let e = estimate_agent_finder(&[piece("acme", 10, 4_000), piece("acme", 12, 6_000)]);
    assert_eq!(e.pieces, 2);
    assert_eq!(e.joints_calls, 1);
    let want = 10.0 * AGENT_FINDER_USD_PER_1000_LINES
        + 2.0 * AGENT_FINDER_USD_PER_PIECE
        + AGENT_FINDER_USD_PER_JOINTS_CALL;
    assert!(close(e.expected_usd, want), "{} vs {want}", e.expected_usd);
    // With the fitted constants (10 * 0.94 + 2 * 2.30 + 1.50) that is $15.50.
    assert!(close(e.expected_usd, 15.50), "{}", e.expected_usd);
}

#[test]
fn a_one_piece_repository_prices_no_joints_call() {
    let e = estimate_agent_finder(&[piece("acme", 10, 2_000)]);
    assert_eq!(e.pieces, 1);
    assert_eq!(e.joints_calls, 0);
    assert!(close(
        e.expected_usd,
        2.0 * AGENT_FINDER_USD_PER_1000_LINES + AGENT_FINDER_USD_PER_PIECE
    ));
}

#[test]
fn the_range_is_point_six_to_one_point_eight_times_the_expected_figure() {
    let e = estimate_agent_finder(&[piece("acme", 10, 4_000), piece("acme", 12, 6_000)]);
    assert!(close(e.low_usd, e.expected_usd * 0.6));
    assert!(close(e.high_usd, e.expected_usd * 1.8));
}

#[test]
fn the_rows_group_pieces_by_unit_and_add_files_and_lines() {
    let e = estimate_agent_finder(&[
        piece("api", 3, 100),
        piece("web", 5, 200),
        piece("api", 4, 300),
    ]);
    assert_eq!(
        e.rows,
        vec![
            AgentFinderUnitRow {
                unit: "api".into(),
                pieces: 2,
                files: 7,
                lines: 400
            },
            AgentFinderUnitRow {
                unit: "web".into(),
                pieces: 1,
                files: 5,
                lines: 200
            },
        ]
    );
}

#[test]
fn no_pieces_cost_nothing() {
    let e = estimate_agent_finder(&[]);
    assert_eq!(e.pieces, 0);
    assert!(close(e.expected_usd, 0.0));
    assert!(e.rows.is_empty());
}

#[test]
fn repositories_add_and_each_keeps_its_own_joints_call() {
    let a = estimate_agent_finder(&[piece("a", 1, 1_000), piece("a", 1, 1_000)]);
    let b = estimate_agent_finder(&[piece("b", 1, 1_000)]);
    let both = sum_agent_finder(&[a.clone(), b.clone()]);
    assert_eq!(both.pieces, 3);
    assert_eq!(both.joints_calls, 1);
    assert!(close(both.expected_usd, a.expected_usd + b.expected_usd));
    assert!(close(both.high_usd, a.high_usd + b.high_usd));
    assert_eq!(both.rows.len(), 2);
}

#[test]
fn the_table_has_a_heading_and_a_line_for_each_unit() {
    let e = estimate_agent_finder(&[piece("api", 3, 100), piece("web", 5, 200)]);
    let lines = agent_finder_table_lines(&e);
    assert_eq!(lines.len(), 3, "{lines:?}");
    for word in ["unit", "pieces", "files", "lines"] {
        assert!(lines[0].contains(word), "{}", lines[0]);
    }
    assert!(lines[1].contains("api") && lines[1].contains('3') && lines[1].contains("100"));
    assert!(lines[2].contains("web") && lines[2].contains('5') && lines[2].contains("200"));
}

#[test]
fn the_repo_line_shows_the_estimate_figures_and_the_range() {
    let e = estimate_agent_finder(&[piece("acme", 10, 4_000), piece("acme", 12, 6_000)]);
    let line = agent_finder_repo_line("acme/api", e.pieces, e.expected_usd, e.low_usd, e.high_usd);
    assert_eq!(
        line,
        "acme/api: finder stage about $15.50 (range $9.30 to $27.90), 2 piece(s)"
    );
}

// ── GitHub #336: every shown estimate is at API prices ──────────────────────────────────────

const SONNET_AT_API: PricedModel<'static> = PricedModel {
    id: "claude-sonnet-5-5",
    price_in: 3.0,
    price_out: 15.0,
};

fn acme_repo() -> RunRepoInput {
    RunRepoInput {
        repo: "acme/api".into(),
        code_chars: 400_000,
        files: 60,
        selected: 40,
        multi_option_selected: 4,
        routing_groups: 1,
    }
}

fn run_flags(backend: ProjectBackend) -> RunFlags {
    RunFlags {
        deep: false,
        backend,
        terse_output: true,
    }
}

fn shown(mode: &str, backend: ProjectBackend) -> AuditEstimate {
    cockpit_run_estimate(
        &[acme_repo()],
        mode,
        SONNET_AT_API,
        SONNET_AT_API,
        None,
        None,
        run_flags(backend),
    )
}

#[test]
fn the_mode_priced_is_the_mode_the_engine_really_runs() {
    assert_eq!(priced_mode("auto", ProjectBackend::Api), "batch");
    assert_eq!(priced_mode("job", ProjectBackend::Api), "batch");
    assert_eq!(priced_mode("batch", ProjectBackend::Api), "batch");
    assert_eq!(priced_mode("auto", ProjectBackend::Cli), "parallel");
    // The CLI backend cannot use Message Batches: the scan runs in real time, so no discount.
    assert_eq!(priced_mode("batch", ProjectBackend::Cli), "parallel");
    assert_eq!(priced_mode("sequential", ProjectBackend::Cli), "sequential");
}

#[test]
fn a_cli_backend_project_is_shown_the_estimate_at_api_prices_never_command_line_prices() {
    let at_api = shown("parallel", ProjectBackend::Api);
    let on_cli = shown("parallel", ProjectBackend::Cli);
    assert!(
        (on_cli.dollars - at_api.dollars).abs() < 1e-9,
        "the CLI backend's project is shown ${:.4}, API prices are ${:.4}",
        on_cli.dollars,
        at_api.dollars
    );
    // The command line arithmetic is a different figure, so the test can tell.
    let command_line = estimate_run_cost_by_repo(
        &[acme_repo()],
        "parallel",
        &RunModels {
            scan: SONNET_AT_API,
            calibration: SONNET_AT_API,
            group_review: None,
            fix: None,
            clone_judge: None,
        },
        run_flags(ProjectBackend::Cli),
    );
    assert!(command_line.dollars > at_api.dollars + 1e-6);
}

#[test]
fn batch_selected_on_the_cli_backend_is_priced_as_the_real_time_run_it_becomes() {
    let on_cli = shown("batch", ProjectBackend::Cli);
    let real_time = shown("parallel", ProjectBackend::Api);
    assert!((on_cli.dollars - real_time.dollars).abs() < 1e-9);
    // On the API backend batch is the half-price scan, so it is cheaper.
    assert!(shown("batch", ProjectBackend::Api).dollars < real_time.dollars);
}

//! The agent finder's pre-flight figures: the token fit of design section 7 priced at the finder
//! model's prices, the range and the pieces table.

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

/// Made-up prices, dollars per million tokens: 4 in, 0.2 cache read, 5 cache write, 20 out.
const PRICES: FinderTokenPrices = FinderTokenPrices {
    input: 4e-6,
    cache_read: 0.2e-6,
    cache_write: 5e-6,
    output: 20e-6,
};

/// A model with no fit of its own: the pooled fit at [`PRICES`].
const POOLED: AgentFinderPricing<'static> = AgentFinderPricing {
    model: Some("acme-model"),
    prices: PRICES,
};

fn estimate(pieces: &[AgentFinderPieceSize]) -> AgentFinderEstimate {
    estimate_agent_finder(pieces, &POOLED)
}

/// The tokens of `fit` for one piece of `lines` counted lines, priced by hand at [`PRICES`].
fn by_hand(fit: &AgentFinderTokenFit, lines: f64) -> f64 {
    let k = lines / 1_000.0;
    let t = |per_line: f64, per_piece: f64| per_line * k + per_piece;
    t(fit.per_1000_lines.input, fit.per_piece.input) * 4e-6
        + t(fit.per_1000_lines.cache_read, fit.per_piece.cache_read) * 0.2e-6
        + t(fit.per_1000_lines.cache_write, fit.per_piece.cache_write) * 5e-6
        + t(fit.per_1000_lines.output, fit.per_piece.output) * 20e-6
}

#[test]
fn two_pieces_price_two_fixed_parts_and_one_joints_call() {
    let e = estimate(&[piece("acme", 10, 4_000), piece("acme", 12, 6_000)]);
    assert_eq!(e.pieces, 2);
    assert_eq!(e.joints_calls, 1);
    let want = by_hand(&AGENT_FINDER_POOLED_FIT, 4_000.0)
        + by_hand(&AGENT_FINDER_POOLED_FIT, 6_000.0)
        + AGENT_FINDER_USD_PER_JOINTS_CALL;
    assert!(close(e.expected_usd, want), "{} vs {want}", e.expected_usd);
}

#[test]
fn a_one_piece_repository_prices_no_joints_call() {
    let e = estimate(&[piece("acme", 10, 2_000)]);
    assert_eq!(e.pieces, 1);
    assert_eq!(e.joints_calls, 0);
    assert!(close(e.expected_usd, POOLED.piece_usd(2_000)));
    assert!(close(
        e.expected_usd,
        by_hand(&AGENT_FINDER_POOLED_FIT, 2_000.0)
    ));
}

/// GitHub #715: a model with a fit of its own is priced on it, at its prices, and is not marked
/// less certain.
#[test]
fn a_model_with_its_own_fit_is_priced_on_it() {
    let (model, fit) = AGENT_FINDER_MODEL_FITS[0];
    let own = AgentFinderPricing {
        model: Some(model),
        prices: PRICES,
    };
    let e = estimate_agent_finder(&[piece("acme", 10, 2_000)], &own);
    assert!(close(e.expected_usd, by_hand(&fit, 2_000.0)));
    assert!(!e.less_certain);
    assert_ne!(fit, AGENT_FINDER_POOLED_FIT);
    assert!((e.expected_usd - estimate(&[piece("acme", 10, 2_000)]).expected_usd).abs() > 1e-6);
}

/// A dated snapshot id finds its base model's fit, as it finds its base model's prices.
#[test]
fn a_dated_model_id_finds_its_models_fit() {
    let (model, fit) = AGENT_FINDER_MODEL_FITS[0];
    let dated = format!("{model}-20261001");
    assert_eq!(agent_finder_model_fit(&dated), Some(&fit));
    let own = AgentFinderPricing {
        model: Some(&dated),
        prices: PRICES,
    };
    assert!(!own.less_certain());
}

/// An unpriced model's line says whose prices were used, in one sentence that does not also claim
/// the model's own rates (#614: it said the default Finder model's prices, then "priced at its
/// rates").
#[test]
fn an_unpriced_model_line_names_the_prices_used() {
    let line = inspection_run::agent_model_line("acme-unpriced", true, true);
    assert_eq!(
        line,
        "No prices are known for acme-unpriced and few recorded inspections used it, so this \
         figure is less certain: it is fitted on the recorded inspections of every model and \
         priced at the default Finder model's API prices."
    );
    assert_eq!(line.matches(". ").count(), 0, "one sentence: {line}");
    assert!(
        !line.contains("Priced for") && !line.contains("its rates"),
        "{line}"
    );
}

/// GitHub #715: a model below the bar, and a caller that names no model, get the pooled fit at
/// the prices given, marked less certain.
#[test]
fn a_model_below_the_bar_and_no_model_use_the_pooled_fit_and_are_less_certain() {
    let none = AgentFinderPricing {
        model: None,
        prices: PRICES,
    };
    for pricing in [POOLED, none] {
        let e = estimate_agent_finder(&[piece("acme", 10, 2_000)], &pricing);
        assert!(close(
            e.expected_usd,
            by_hand(&AGENT_FINDER_POOLED_FIT, 2_000.0)
        ));
        assert!(e.less_certain, "{pricing:?}");
    }
}

/// GitHub #715: the constants are tokens, so a price change moves the figure with no refit.
#[test]
fn a_price_change_moves_the_figure_with_no_refit() {
    let double = AgentFinderPricing {
        model: POOLED.model,
        prices: FinderTokenPrices {
            input: PRICES.input * 2.0,
            cache_read: PRICES.cache_read * 2.0,
            cache_write: PRICES.cache_write * 2.0,
            output: PRICES.output * 2.0,
        },
    };
    assert!(close(
        double.piece_usd(3_000),
        2.0 * POOLED.piece_usd(3_000)
    ));
}

#[test]
fn the_range_is_point_six_to_one_point_eight_times_the_expected_figure() {
    let e = estimate(&[piece("acme", 10, 4_000), piece("acme", 12, 6_000)]);
    assert!(close(e.low_usd, e.expected_usd * 0.6));
    assert!(close(e.high_usd, e.expected_usd * 1.8));
}

#[test]
fn the_rows_group_pieces_by_unit_and_add_files_and_lines() {
    let e = estimate(&[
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
    let e = estimate(&[]);
    assert_eq!(e.pieces, 0);
    assert!(close(e.expected_usd, 0.0));
    assert!(e.rows.is_empty());
}

#[test]
fn repositories_add_and_each_keeps_its_own_joints_call() {
    let a = estimate(&[piece("a", 1, 1_000), piece("a", 1, 1_000)]);
    let b = estimate(&[piece("b", 1, 1_000)]);
    let both = sum_agent_finder(&[a.clone(), b.clone()]);
    assert_eq!(both.pieces, 3);
    assert_eq!(both.joints_calls, 1);
    assert!(close(both.expected_usd, a.expected_usd + b.expected_usd));
    assert!(close(both.high_usd, a.high_usd + b.high_usd));
    assert_eq!(both.rows.len(), 2);
    assert!(both.less_certain);
}

#[test]
fn the_table_has_a_heading_and_a_line_for_each_unit() {
    let e = estimate(&[piece("api", 3, 100), piece("web", 5, 200)]);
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
    let line = agent_finder_repo_line("acme/api", 2, 15.50, 9.30, 27.90);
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
        efforts: crate::scan::RunEfforts::default(),
    }
}

fn shown(mode: &str, backend: ProjectBackend) -> AuditEstimate {
    cockpit_run_estimate(
        &[acme_repo()],
        mode,
        &RunModels {
            scan: SONNET_AT_API,
            calibration: SONNET_AT_API,
            group_review: None,
            rule_fit: None,
            duplicate_check: None,
            fix: None,
            clone_judge: None,
        },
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
            rule_fit: None,
            duplicate_check: None,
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

/// Comparing the app with its server (#1776) is priced on top: longer answers for each line and
/// each piece, and one more call for each 10,000 lines begun, also for a small repository.
#[test]
fn the_comparison_adds_the_longer_answers_and_its_own_calls() {
    for (lines, calls) in [(2_000, 1), (10_000, 1), (10_001, 2)] {
        let off = estimate(&[piece("acme", 10, lines), piece("acme", 1, 0)]);
        let on = off.clone().with_comparison(&POOLED);
        assert_eq!((off.comparison_calls, on.comparison_calls), (0, calls));
        let longer = by_hand(&AGENT_FINDER_COMPARISON_LISTS, lines as f64)
            + by_hand(&AGENT_FINDER_COMPARISON_LISTS, 0.0);
        let looks = calls as f64 * (2_000_000.0 * 0.2e-6 + 100_000.0 * 5e-6 + 20_000.0 * 20e-6);
        assert!(close(on.comparison_calls_usd, looks));
        assert!(close(on.expected_usd, off.expected_usd + longer + looks));
        assert!(close(
            on.high_usd,
            on.expected_usd * AGENT_FINDER_HIGH_FACTOR
        ));
        assert_eq!((on.pieces, on.joints_calls), (off.pieces, off.joints_calls));
        let two = sum_agent_finder(&[on.clone(), on]);
        assert_eq!(two.comparison_calls, 2 * calls);
    }
    assert_eq!(estimate(&[]).with_comparison(&POOLED), estimate(&[]));
}

/// Tracing open questions is priced by the files, because the questions are not known before the
/// run: 2.78 problems a file and 8 questions for each 100 of them, six to a call, and a second
/// reader behind every call.
#[test]
fn tracing_adds_two_calls_for_every_six_questions_expected() {
    for (files, calls) in [(1, 1), (100, 4), (1_000, 38)] {
        let off = estimate(&[piece("acme", files, 2_000)]);
        let on = off.clone().with_open_questions(&POOLED);
        assert_eq!((off.trace_calls, on.trace_calls), (0, 2 * calls));
        let first = 1_500_000.0 * 0.2e-6 + 100_000.0 * 5e-6 + 18_000.0 * 20e-6;
        let second = 1_000_000.0 * 0.2e-6 + 75_000.0 * 5e-6 + 9_000.0 * 20e-6;
        let cost = calls as f64 * (first + second);
        assert!(close(on.trace_calls_usd, cost));
        assert!(close(on.expected_usd, off.expected_usd + cost));
        assert!(close(on.low_usd, on.expected_usd * AGENT_FINDER_LOW_FACTOR));
        let two = sum_agent_finder(&[on.clone(), on]);
        assert_eq!(two.trace_calls, 4 * calls);
        assert!(close(two.trace_calls_usd, 2.0 * cost));
    }
    assert_eq!(estimate(&[]).with_open_questions(&POOLED), estimate(&[]));
}

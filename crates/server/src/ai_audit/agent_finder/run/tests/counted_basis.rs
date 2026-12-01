//! The per-piece spend ceiling is sized on counted lines and on the estimate's own token fit,
//! priced for the finder model (GitHub #693, #715): one basis for the estimate and the ceiling.

use super::super::piece::{estimate_usd, lines_of};
use crate::preflight::agent_finder_pricing;
use camerata_ui_core::scan::{
    estimate_agent_finder, AgentFinderPieceSize, AGENT_FINDER_MODEL_FITS,
};

/// A model with a token fit of its own, and the default finder model (which has none).
fn models() -> [&'static str; 2] {
    [
        AGENT_FINDER_MODEL_FITS[0].0,
        crate::ai_audit::agent_finder::DEFAULT_FINDER_MODEL,
    ]
}

#[test]
fn a_pieces_lines_are_its_counted_lines_blank_lines_left_out() {
    let files = vec![
        (
            "src/a.rs".to_string(),
            "let a = 1;\n\n  \nlet b = 2;\n".to_string(),
        ),
        ("src/b.rs".to_string(), "\n\nfn f() {}\n".to_string()),
        ("src/c.rs".to_string(), "not in the piece\n".to_string()),
    ];
    let paths = vec!["src/a.rs".to_string(), "src/b.rs".to_string()];
    assert_eq!(lines_of(&files, &paths), 3);
}

#[test]
fn the_ceilings_estimate_reads_the_scan_token_fit_at_the_models_prices() {
    for model in models() {
        let pricing = agent_finder_pricing(Some(model));
        for lines in [0usize, 1, 250, 1_000, 12_345] {
            let want =
                pricing.usd_per_piece() + lines as f64 / 1_000.0 * pricing.usd_per_1000_lines();
            assert!(
                (estimate_usd(model, lines) - want).abs() < 1e-9,
                "{model} {lines} lines: {} vs {want}",
                estimate_usd(model, lines)
            );
        }
    }
    // Each model at its own prices: the two ceilings differ.
    let [own, default] = models();
    assert!((estimate_usd(own, 2_000) - estimate_usd(default, 2_000)).abs() > 0.01);
}

/// A one-piece repository is priced by the estimate and sized by the ceiling on one formula.
#[test]
fn a_one_piece_estimate_is_the_figure_the_ceiling_is_four_times() {
    for model in models() {
        for lines in [40usize, 800, 2_851] {
            let one = estimate_agent_finder(
                &[AgentFinderPieceSize {
                    unit: "acme".into(),
                    files: 3,
                    lines,
                }],
                &agent_finder_pricing(Some(model)),
            );
            assert!(
                (one.expected_usd - estimate_usd(model, lines)).abs() < 1e-9,
                "{model} {lines}"
            );
        }
    }
}

//! The per-piece spend ceiling is sized on counted lines and on the estimate's own constants
//! (GitHub #693): one basis for the estimate and the ceiling.

use super::super::piece::{estimate_usd, lines_of};
use camerata_ui_core::scan::{
    estimate_agent_finder, AgentFinderPieceSize, AGENT_FINDER_USD_PER_1000_LINES,
    AGENT_FINDER_USD_PER_PIECE,
};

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
fn the_ceilings_estimate_reads_the_scan_constants() {
    for lines in [0usize, 1, 250, 1_000, 12_345] {
        let want =
            AGENT_FINDER_USD_PER_PIECE + lines as f64 / 1_000.0 * AGENT_FINDER_USD_PER_1000_LINES;
        assert!(
            (estimate_usd(lines) - want).abs() < 1e-9,
            "{lines} lines: {} vs {want}",
            estimate_usd(lines)
        );
    }
}

/// A one-piece repository is priced by the estimate and sized by the ceiling on one formula.
#[test]
fn a_one_piece_estimate_is_the_figure_the_ceiling_is_four_times() {
    for lines in [40usize, 800, 2_851] {
        let one = estimate_agent_finder(&[AgentFinderPieceSize {
            unit: "acme".into(),
            files: 3,
            lines,
        }]);
        assert!(
            (one.expected_usd - estimate_usd(lines)).abs() < 1e-9,
            "{lines}"
        );
    }
}

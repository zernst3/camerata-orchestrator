//! The estimate of a proof against what kept proofs really used.

use super::*;
use camerata_ui_core::scan::{estimate_agent_finder, AgentFinderPieceSize};

const FINDER: &str = "claude-opus-5-5";

/// Kept inspections of 2026-12-25: the dearest one, then the ones that used the most of each kind
/// of token.
struct Kept {
    case: &'static str,
    lines: usize,
    /// Fresh input, cache read, cache write, output.
    tokens: [f64; 4],
    /// What it really cost, as a share of the price of all its tokens on the finder's model. The
    /// rest of the stages run on cheaper models.
    share: f64,
}

const KEPT: [Kept; 4] = [
    Kept {
        case: "card-kept, right",
        lines: 232,
        tokens: [38_031.0, 62_771.0, 24_030.0, 17_726.0],
        share: 0.742,
    },
    Kept {
        case: "card-passed-on, fault",
        lines: 235,
        tokens: [38_573.0, 62_711.0, 24_080.0, 17_768.0],
        share: 0.729,
    },
    Kept {
        case: "times-of-the-lessons, right",
        lines: 161,
        tokens: [44_720.0, 36_604.0, 20_316.0, 14_550.0],
        share: 0.718,
    },
    Kept {
        case: "borrowers-with-contact, fault",
        lines: 154,
        tokens: [19_192.0, 133_252.0, 22_045.0, 14_319.0],
        share: 0.818,
    },
];

fn real_usd(kept: &Kept) -> f64 {
    let [input, cache_read, cache_write, output] = kept.tokens;
    let tokens = FinderTokens {
        input,
        cache_read,
        cache_write,
        output,
    };
    tokens.usd(&agent_finder_pricing(Some(FINDER)).prices) * kept.share
}

/// The estimate of `camerata inspect` for a repository of these pieces, and the one of a proof.
fn both(pieces: &[usize]) -> (f64, f64) {
    let sizes: Vec<AgentFinderPieceSize> = pieces
        .iter()
        .map(|lines| AgentFinderPieceSize {
            unit: "acme-one".to_string(),
            files: 2,
            lines: *lines,
        })
        .collect();
    let finder = agent_finder_pricing(Some(FINDER));
    let usual = estimate_agent_finder(&sizes, &finder);
    let proof = of_a_repository(&usual, &finder, &finder.prices);
    (usual.expected_usd, proof)
}

#[test]
fn the_estimate_is_on_the_safe_side_of_every_kept_inspection_and_near_it() {
    let dearest = KEPT.iter().map(real_usd).fold(0.0, f64::max);
    for kept in &KEPT {
        let (usual, proof) = both(&[kept.lines]);
        let real = real_usd(kept);
        // Above the dearest of all, whichever case it is.
        assert!(proof >= 1.3 * dearest, "{}: {}", kept.case, proof / dearest);
        assert!(proof <= 2.0 * real, "{}: {}", kept.case, proof / real);
        assert!(usual > 2.5 * proof, "{}: {}", kept.case, usual / proof);
        let most = MOST_TOKENS;
        let most = [most.input, most.cache_read, most.cache_write, most.output];
        assert!(
            kept.tokens
                .iter()
                .zip(most)
                .all(|(used, most)| *used <= most),
            "{}",
            kept.case
        );
        assert!(kept.lines <= MEASURED_LINES);
    }
}

#[test]
fn more_code_than_was_measured_costs_more() {
    let (_, measured) = both(&[MEASURED_LINES]);
    let (_, more) = both(&[MEASURED_LINES + 1_000]);
    let per_1000 = agent_finder_pricing(Some(FINDER)).usd_per_1000_lines();
    assert!((more - measured - per_1000).abs() < 1e-9);
    // Two pieces are two of everything, and the call that joins them stays in.
    let (_, two) = both(&[MEASURED_LINES, MEASURED_LINES]);
    let joining = camerata_ui_core::scan::AGENT_FINDER_USD_PER_JOINTS_CALL;
    assert!((two - 2.0 * measured - joining).abs() < 1e-9);
}

#[test]
fn a_stage_dearer_than_the_finder_sets_the_price() {
    let finder = agent_finder_pricing(Some("claude-haiku-5-5")).prices;
    let judge = agent_finder_pricing(Some("claude-sonnet-5-5")).prices;
    let both = dearest(&["claude-haiku-5-5", "claude-sonnet-5-5"]);
    assert!(finder.output < judge.output);
    assert!(both.output >= judge.output && both.input >= judge.input);
}

#[tokio::test]
async fn a_real_case_is_estimated_as_a_proof_on_the_api_and_as_an_inspection_on_claude_code() {
    let library = super::super::library().await.expect("the library");
    let root = super::super::case::cases_root();
    let cases = super::super::case::load(&root, "ARCH-NO-PAN-STORAGE-1").expect("the cases");
    let side = super::super::prepare(&cases[0], super::super::RIGHT)
        .await
        .expect("a side");
    let controls = RunControls {
        finder_model: Some(FINDER.to_string()),
        ..RunControls::default()
    };
    let on = |backend| of_side(&side, &library, &controls, backend);
    let api = on(ProjectBackend::Api).await.expect("an estimate");
    let cli = on(ProjectBackend::Cli).await.expect("an estimate");
    let real = real_usd(&KEPT[0]);
    assert!((1.3..2.0).contains(&(api / real)), "{}", api / real);
    assert!(cli > 2.5 * api, "{}", cli / api);
}

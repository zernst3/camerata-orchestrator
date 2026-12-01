#![allow(clippy::unwrap_used)]
//! THE FIT RECORD for the Agent finder's estimate rate (GitHub #693). Re-run it to refit.
//!
//! The estimate prices a piece as `AGENT_FINDER_USD_PER_PIECE + counted lines / 1,000 *
//! AGENT_FINDER_USD_PER_1000_LINES` (`camerata_ui_core::scan`), and the piece's spend ceiling is
//! four times that figure (at least $3). This test holds the data both constants were fitted on,
//! reprices it, refits it and fails when a constant no longer equals the fit, so the next refit is
//! mechanical: change the table or the price table, read the printed fit
//! (`cargo test -p camerata-server --test agent_finder_rate_fit -- --nocapture`), then set the
//! two constants to the printed values.
//!
//! Method.
//! - Data: every recorded Agent finder piece of the keyed fixtures that are NOT hold-outs
//!   (faktura, hearth, supabase-portal-fixture), from the fixture runs on the command line
//!   backend. Those runs keep one usage total per piece conversation, not one per turn; a piece's
//!   tokens do not depend on the backend, and the estimate is priced per piece, so the total is
//!   the right grain. Joints calls are NOT in the table (their usage is not in the checkpoints),
//!   so the fit and `AGENT_FINDER_USD_PER_JOINTS_CALL` stay apart: the fitted estimate
//!   excludes joints calls, and the joints constant is unchanged.
//! - Lines: counted lines (`onboard::count::counted_lines`) of the files the piece's room held,
//!   which are the model-facing files the estimate counts.
//! - Price: each piece's tokens are repriced at API list prices from the model registry for the
//!   model the piece actually used (fresh input, cache reads and cache writes priced apart, the
//!   API's default 5 minute cache), through `camerata_llm::llm::usage_cost_usd`. The finder is
//!   not batched, so no batch discount applies.
//! - Fit: `cost = rate * counted lines / 1000 + per_piece`, least squares on RELATIVE error
//!   (each piece weighted by 1 / cost squared), over both numbers, rounded to the cent. The
//!   fixed per-piece figure moved with the fit: held at its starting value, the rate would have
//!   to absorb a per-piece cost the data shows is much larger.
//! - Hold-outs: never fitted, never opened. The list is the union of the fixture registry's
//!   hold-outs and the sweep script's, kept as one list in the registry
//!   (`_fixtures.json`, `role: holdout`); the same names are pinned in [`HOLD_OUTS`] below.
//! - The pieces ran on three models (see the table). The estimate takes no model, so the rate is
//!   one blend; the printed per-model rows show how far each model sits from it.

use camerata_llm::llm::{usage_cost_usd, CacheTtl, CallUsage, PriceBasis};
use camerata_server::ai_audit::agent_finder::PieceLimits;
use camerata_ui_core::scan::{
    estimate_agent_finder, AgentFinderPieceSize, AGENT_FINDER_HIGH_FACTOR, AGENT_FINDER_LOW_FACTOR,
    AGENT_FINDER_USD_PER_1000_LINES, AGENT_FINDER_USD_PER_PIECE,
};

/// The one hold-out list: the fixture registry's hold-outs (tutorly, lumen) and the sweep
/// script's (membersclub and every ho-* fixture). Never fitted on, whatever the table says.
const HOLD_OUTS: [&str; 8] = [
    "tutorly",
    "lumen",
    "membersclub",
    "ho-2026-11-10-node-express-pg",
    "ho-2026-11-15-react-admin",
    "ho-2026-11-15-relay-api",
    "ho-2026-11-15-relay-web",
    "ho-2026-11-15-relay-worker",
];

/// The fixtures the fit is allowed to use.
const FIT_FIXTURES: [&str; 3] = ["faktura", "hearth", "supabase-portal-fixture"];

/// One recorded piece: its fixture, the run it came from, its place in that run, the model that
/// ran it, its usage as `[input (cache reads and writes included), output, cache read, cache
/// write]` and its counted lines.
struct Piece {
    fixture: &'static str,
    run: &'static str,
    index: u8,
    model: &'static str,
    tokens: [u64; 4],
    counted: usize,
}

const fn row(
    fixture: &'static str,
    run: &'static str,
    index: u8,
    model: &'static str,
    tokens: [u64; 4],
    counted: usize,
) -> Piece {
    Piece {
        fixture,
        run,
        index,
        model,
        tokens,
        counted,
    }
}

const PIECES: [Piece; 47] = [
    row(
        "faktura",
        "calib-r1-a",
        1,
        "claude-fable-5-2",
        [726025, 92511, 555462, 170547],
        799,
    ),
    row(
        "faktura",
        "calib-r1-fa",
        1,
        "claude-fable-5-2",
        [376813, 46492, 270728, 106071],
        219,
    ),
    row(
        "faktura",
        "calib-r1-fa",
        2,
        "claude-fable-5-2",
        [304965, 35689, 234444, 70505],
        186,
    ),
    row(
        "faktura",
        "calib-r1-fa",
        3,
        "claude-fable-5-2",
        [372334, 45757, 260271, 112049],
        161,
    ),
    row(
        "faktura",
        "calib-r1-fa",
        4,
        "claude-fable-5-2",
        [396861, 50874, 279652, 117195],
        233,
    ),
    row(
        "faktura",
        "calib-r2b-a",
        1,
        "claude-fable-5-2",
        [391645, 72721, 238079, 153554],
        799,
    ),
    row(
        "faktura",
        "calib-r3-a",
        1,
        "claude-fable-5-2",
        [538337, 82746, 373589, 164734],
        799,
    ),
    row(
        "faktura",
        "calib-r4-a",
        1,
        "claude-fable-5-2",
        [452942, 87136, 283741, 169187],
        799,
    ),
    row(
        "faktura",
        "calib-r5-a",
        1,
        "claude-fable-5-2",
        [758653, 83731, 591612, 167023],
        799,
    ),
    row(
        "faktura",
        "calib-r5-b",
        1,
        "claude-fable-5-2",
        [563548, 83795, 396992, 166542],
        799,
    ),
    row(
        "faktura",
        "calib-r5-fa",
        1,
        "claude-fable-5-2",
        [586780, 50142, 470185, 116577],
        219,
    ),
    row(
        "faktura",
        "calib-r5-fa",
        2,
        "claude-fable-5-2",
        [284068, 42669, 176629, 107427],
        186,
    ),
    row(
        "faktura",
        "calib-r5-fa",
        3,
        "claude-fable-5-2",
        [506648, 46548, 393110, 113522],
        161,
    ),
    row(
        "faktura",
        "calib-r5-fa",
        4,
        "claude-fable-5-2",
        [411081, 54543, 289763, 121304],
        233,
    ),
    row(
        "faktura",
        "mx-opus",
        1,
        "claude-opus-5-5",
        [956039, 73894, 803110, 152899],
        799,
    ),
    row(
        "faktura",
        "mx-sonnet",
        1,
        "claude-sonnet-5-5",
        [717369, 56706, 580284, 137061],
        799,
    ),
    row(
        "faktura",
        "opus-r1-a",
        1,
        "claude-opus-5-5",
        [945310, 66633, 797224, 148056],
        799,
    ),
    row(
        "hearth",
        "calib-r1-a",
        1,
        "claude-fable-5-2",
        [1611231, 140311, 1350259, 260948],
        2851,
    ),
    row(
        "hearth",
        "calib-r1-fa",
        1,
        "claude-fable-5-2",
        [479179, 66011, 343695, 135470],
        511,
    ),
    row(
        "hearth",
        "calib-r1-fa",
        2,
        "claude-fable-5-2",
        [482855, 57400, 356527, 126314],
        673,
    ),
    row(
        "hearth",
        "calib-r1-fa",
        3,
        "claude-fable-5-2",
        [529155, 75629, 373223, 155918],
        942,
    ),
    row(
        "hearth",
        "calib-r1-fa",
        4,
        "claude-fable-5-2",
        [718955, 83258, 554956, 163983],
        748,
    ),
    row(
        "hearth",
        "calib-r2b-a",
        1,
        "claude-fable-5-2",
        [1230198, 128594, 982810, 247368],
        2851,
    ),
    row(
        "hearth",
        "calib-r3-a",
        1,
        "claude-fable-5-2",
        [1216358, 100349, 996846, 219490],
        2851,
    ),
    row(
        "hearth",
        "calib-r4-a",
        1,
        "claude-fable-5-2",
        [1335342, 138986, 1075043, 260279],
        2851,
    ),
    row(
        "hearth",
        "calib-r5-a",
        1,
        "claude-fable-5-2",
        [1250554, 120962, 1010557, 239975],
        2851,
    ),
    row(
        "hearth",
        "calib-r5-b",
        1,
        "claude-fable-5-2",
        [1261602, 105412, 1036732, 224848],
        2851,
    ),
    row(
        "hearth",
        "calib-r5-fa",
        1,
        "claude-fable-5-2",
        [519436, 67251, 382111, 137311],
        511,
    ),
    row(
        "hearth",
        "calib-r5-fa",
        2,
        "claude-fable-5-2",
        [486134, 51561, 365075, 121045],
        673,
    ),
    row(
        "hearth",
        "calib-r5-fa",
        3,
        "claude-fable-5-2",
        [578330, 81000, 414457, 163859],
        942,
    ),
    row(
        "hearth",
        "calib-r5-fa",
        4,
        "claude-fable-5-2",
        [792776, 95231, 614411, 178349],
        748,
    ),
    row(
        "hearth",
        "mx-opusall2",
        1,
        "claude-opus-5-5",
        [2719724, 130118, 2414818, 304848],
        2851,
    ),
    row(
        "supabase-portal-fixture",
        "calib-r1-a",
        1,
        "claude-fable-5-2",
        [691942, 82507, 530319, 161607],
        857,
    ),
    row(
        "supabase-portal-fixture",
        "calib-r1-fa",
        1,
        "claude-fable-5-2",
        [357148, 42910, 255231, 101903],
        244,
    ),
    row(
        "supabase-portal-fixture",
        "calib-r1-fa",
        2,
        "claude-fable-5-2",
        [272075, 41693, 165191, 106872],
        237,
    ),
    row(
        "supabase-portal-fixture",
        "calib-r1-fa",
        3,
        "claude-fable-5-2",
        [383335, 47826, 268974, 114347],
        171,
    ),
    row(
        "supabase-portal-fixture",
        "calib-r1-fa",
        4,
        "claude-fable-5-2",
        [381556, 47240, 267864, 113678],
        205,
    ),
    row(
        "supabase-portal-fixture",
        "calib-r2b-a",
        1,
        "claude-fable-5-2",
        [497271, 70125, 349301, 147956],
        857,
    ),
    row(
        "supabase-portal-fixture",
        "calib-r3-a",
        1,
        "claude-fable-5-2",
        [491737, 64540, 349284, 142439],
        857,
    ),
    row(
        "supabase-portal-fixture",
        "calib-r4-a",
        1,
        "claude-fable-5-2",
        [521043, 73826, 368484, 152545],
        857,
    ),
    row(
        "supabase-portal-fixture",
        "calib-r5-a",
        1,
        "claude-fable-5-2",
        [540194, 75869, 385872, 154308],
        857,
    ),
    row(
        "supabase-portal-fixture",
        "calib-r5-b",
        1,
        "claude-fable-5-2",
        [530629, 74204, 377961, 152654],
        857,
    ),
    row(
        "supabase-portal-fixture",
        "calib-r5-fa",
        1,
        "claude-fable-5-2",
        [264331, 42212, 163105, 101214],
        244,
    ),
    row(
        "supabase-portal-fixture",
        "calib-r5-fa",
        2,
        "claude-fable-5-2",
        [485748, 41438, 378197, 107535],
        237,
    ),
    row(
        "supabase-portal-fixture",
        "calib-r5-fa",
        3,
        "claude-fable-5-2",
        [509128, 46408, 395194, 113918],
        171,
    ),
    row(
        "supabase-portal-fixture",
        "calib-r5-fa",
        4,
        "claude-fable-5-2",
        [448621, 54034, 327647, 120960],
        205,
    ),
    row(
        "supabase-portal-fixture",
        "opus-r1-a",
        1,
        "claude-opus-5-5",
        [1050140, 58284, 913339, 136771],
        857,
    ),
];

/// What the piece would cost at API list prices for the model it used.
fn api_usd(p: &Piece) -> f64 {
    let [input, output, cache_read, cache_creation] = p.tokens;
    usage_cost_usd(
        p.model,
        &CallUsage {
            input: Some(input),
            output: Some(output),
            cache_read,
            cache_creation,
            cache_creation_1h: None,
        },
        PriceBasis {
            batch: false,
            cache_ttl: CacheTtl::FiveMinutes,
        },
    )
    .unwrap_or_else(|| panic!("{} has no list price", p.model))
}

/// Least squares on relative error: minimise the sum of ((rate * x + per_piece) / y - 1) squared.
fn fit() -> (f64, f64) {
    let (mut sw, mut sx, mut sxx, mut sy, mut sxy) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for p in &PIECES {
        let (x, y) = (p.counted as f64 / 1000.0, api_usd(p));
        let w = 1.0 / (y * y);
        sw += w;
        sx += w * x;
        sxx += w * x * x;
        sy += w * y;
        sxy += w * x * y;
    }
    let rate = (sw * sxy - sx * sy) / (sw * sxx - sx * sx);
    let per_piece = (sy - rate * sx) / sw;
    (rate, per_piece)
}

fn cents(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn estimate(counted: usize) -> f64 {
    estimate_agent_finder(&[AgentFinderPieceSize {
        unit: "acme".into(),
        files: 1,
        lines: counted,
    }])
    .expected_usd
}

#[test]
fn no_hold_out_fixture_is_in_the_fit() {
    for p in &PIECES {
        assert!(
            FIT_FIXTURES.contains(&p.fixture),
            "{} is not a fit fixture",
            p.fixture
        );
        assert!(
            !HOLD_OUTS.contains(&p.fixture),
            "{} is a hold-out",
            p.fixture
        );
    }
    for f in FIT_FIXTURES {
        assert!(!HOLD_OUTS.contains(&f), "{f}");
        assert!(
            PIECES.iter().any(|p| p.fixture == f),
            "{f} has no recorded piece"
        );
    }
}

#[test]
fn the_constants_are_the_fit() {
    let (rate, per_piece) = fit();
    println!("FIT: rate {rate:.4} per 1,000 counted lines, {per_piece:.4} per piece");
    assert_eq!(
        cents(rate),
        AGENT_FINDER_USD_PER_1000_LINES,
        "refit: set AGENT_FINDER_USD_PER_1000_LINES to {:.2}",
        cents(rate)
    );
    assert_eq!(
        cents(per_piece),
        AGENT_FINDER_USD_PER_PIECE,
        "refit: set AGENT_FINDER_USD_PER_PIECE to {:.2}",
        cents(per_piece)
    );
}

/// The record: every piece's estimate against its repriced actual, and the same by model and by
/// run. Printed with `--nocapture`; the asserts are the ones that must always hold.
#[test]
fn the_fit_record_lists_every_piece_and_its_error() {
    let mut inside = 0;
    for p in &PIECES {
        let (actual, est) = (api_usd(p), estimate(p.counted));
        let ratio = est / actual;
        let ok = (AGENT_FINDER_LOW_FACTOR..=AGENT_FINDER_HIGH_FACTOR).contains(&ratio);
        inside += usize::from(ok);
        println!(
            "{:<24} {:<14} #{} {:<18} {:>5} lines  actual {:>6.2}  estimate {:>6.2}  est/actual {:.2}{}",
            p.fixture,
            p.run,
            p.index,
            p.model,
            p.counted,
            actual,
            est,
            ratio,
            if ok { "" } else { "  OUTSIDE 0.6 to 1.8" }
        );
    }
    println!("{inside} of {} pieces inside 0.6 to 1.8", PIECES.len());
    for model in ["claude-fable-5-2", "claude-opus-5-5", "claude-sonnet-5-5"] {
        let rows: Vec<&Piece> = PIECES.iter().filter(|p| p.model == model).collect();
        if rows.is_empty() {
            continue;
        }
        let ratios: Vec<f64> = rows
            .iter()
            .map(|p| estimate(p.counted) / api_usd(p))
            .collect();
        let mean = ratios.iter().sum::<f64>() / ratios.len() as f64;
        println!(
            "{model}: {} pieces, mean est/actual {mean:.2}, min {:.2}, max {:.2}",
            rows.len(),
            ratios.iter().cloned().fold(f64::MAX, f64::min),
            ratios.iter().cloned().fold(f64::MIN, f64::max)
        );
    }
    // A repository run: the estimate of its pieces (no joints call) against what they cost.
    let mut runs: Vec<(&str, &str)> = PIECES.iter().map(|p| (p.fixture, p.run)).collect();
    runs.dedup();
    for (fixture, run) in runs {
        let pieces: Vec<&Piece> = PIECES
            .iter()
            .filter(|p| p.fixture == fixture && p.run == run)
            .collect();
        let actual: f64 = pieces.iter().map(|p| api_usd(p)).sum();
        let est: f64 = pieces.iter().map(|p| estimate(p.counted)).sum();
        println!(
            "run {fixture} {run}: {} piece(s), actual {actual:.2}, estimate {est:.2}, est/actual {:.2}",
            pieces.len(),
            est / actual
        );
    }
    assert!(
        inside * 2 > PIECES.len(),
        "most pieces sit inside the shown range"
    );
}

/// The spend ceiling must never stop a real piece: no recorded piece costs more than half its
/// ceiling (four times its estimate, at least $3).
#[test]
fn no_recorded_piece_costs_more_than_half_its_ceiling() {
    for p in &PIECES {
        let ceiling = PieceLimits::for_piece(1, estimate(p.counted)).ceiling_usd;
        let actual = api_usd(p);
        assert!(
            actual <= ceiling / 2.0,
            "{} {} #{}: cost {actual:.2} is over half of the ceiling {ceiling:.2}",
            p.fixture,
            p.run,
            p.index
        );
    }
}

#![allow(clippy::unwrap_used)]
//! THE FIT RECORD for the Agent finder's estimate (GitHub #693, #715). Re-run it to refit.
//!
//! The estimate is a TOKEN fit priced at the finder model's API prices
//! (`camerata_ui_core::scan`, [`AGENT_FINDER_POOLED_FIT`] and [`AGENT_FINDER_MODEL_FITS`]). For each
//! of the four kinds of token a piece uses (fresh input, cache reads, cache writes, output) a fit
//! holds tokens for each 1,000 counted lines and tokens for each piece. The estimate of a piece is
//! those tokens priced at the model registry's prices for the configured finder model, and the
//! piece's spend ceiling is four times that figure (at least $3). A price change needs no refit.
//! This test holds the data the fits were made on, refits it and fails when a constant no longer
//! equals the fit, so the next refit is mechanical: change the table, read the printed fit
//! (`cargo test -p camerata-server --test agent_finder_rate_fit -- --nocapture`), then set the
//! constants to the printed values.
//!
//! Method.
//! - Data: every recorded Agent finder piece of the keyed fixtures that are NOT hold-outs, from
//!   the fixture runs on the command line backend, read from each run's finder checkpoint. Those
//!   runs keep one usage total per piece conversation, not one per turn; the estimate is priced per
//!   piece, so the total is the right grain.
//! - Fixtures used: faktura, hearth and supabase-portal-fixture ([`FIT_FIXTURES`]).
//! - Hold-outs left out: never fitted, never opened. The list is the union of the fixture
//!   registry's hold-outs and the sweep script's ([`HOLD_OUTS`]: tutorly, lumen, membersclub and
//!   every ho-* fixture), kept as one list in the fixture registry.
//! - Pieces per model: claude-fable-5-2 42 (three fixtures), claude-opus-5-5 4 (three fixtures),
//!   claude-sonnet-5-5 1 (one fixture). [`the_pieces_per_model_are_as_recorded`] holds these.
//! - Joints calls are NOT in the table, so the fitted estimate excludes them; the joints figure
//!   (`AGENT_FINDER_USD_PER_JOINTS_CALL`) is a separate starting guess.
//! - Lines: counted lines (`onboard::count::counted_lines`) of the files the piece's room held,
//!   which are the model-facing files the estimate counts.
//! - Fit: for each token kind, `tokens = a * counted lines / 1000 + b`, weighted least squares,
//!   rounded to whole tokens.
//! - Weighting: each piece is weighted by its counted lines, so every counted line counts once.
//!   A fixture run forced into four small pieces then weighs what its one whole-repository run
//!   weighs, instead of four times as much: the small forced pieces cannot set the per-piece
//!   figure on their own, and the pieces closest in size to the pieces a real repository is cut
//!   into count most. Fitting the per-piece term on whole-repository runs alone was the other
//!   choice; it leaves three distinct piece sizes to fit two terms on, so the per-line term rests
//!   on three points.
//! - The bar for a fit of a model's own: [`BAR_PIECES`] pieces from at least [`BAR_FIXTURES`]
//!   fixtures. The starting bar was 8 pieces; the data raised it.
//!   [`the_bar_holds_on_the_data`] draws subsets of the best-recorded model's pieces and fits each:
//!   at 8 pieces too many subsets put a piece at the cut's target size more than 1.5 times away
//!   from the fit on all of them; at 16 at least 95 in 100 land within 1.5 times. A model below
//!   the bar is priced on the pooled fit (every model's pieces) at its own prices, and its
//!   estimate says it is less certain.
//! - Price: a piece's actual cost is its tokens at the API list prices of the model it used (cache
//!   writes at the API's five minute price), through `camerata_llm::llm::usage_cost_usd`. Its
//!   estimate is the fit of that model (its own, or the pooled one) at the same prices, through
//!   `camerata_server::preflight::agent_finder_pricing`, the function the pre-flight, the app and
//!   the ceiling price through. A model with a long-prompt tier (Haiku 5.5) is priced at that tier:
//!   a piece's prompt is above the threshold, and the fit stays tokens while prices are applied.
//!   The finder is not batched, so no batch discount applies.

use camerata_llm::llm::{usage_cost_usd, CacheTtl, CallUsage, PriceBasis};
use camerata_server::ai_audit::agent_finder::PieceLimits;
use camerata_server::preflight::agent_finder_pricing;
use camerata_ui_core::scan::{
    AgentFinderTokenFit, FinderTokens, AGENT_FINDER_HIGH_FACTOR, AGENT_FINDER_LOW_FACTOR,
    AGENT_FINDER_MODEL_FITS, AGENT_FINDER_POOLED_FIT,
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

/// A model gets a token fit of its own with at least this many recorded pieces...
const BAR_PIECES: usize = 16;
/// ...from at least this many fixtures.
const BAR_FIXTURES: usize = 2;

/// The piece size the bar is checked at: the piece cut's target (`pieces::TARGET_BYTES`,
/// 240,000 bytes) at about 40 bytes a line.
const REFERENCE_LINES: usize = 6_000;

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

/// The four token kinds of a piece: fresh input, cache read, cache write, output.
fn kinds(p: &Piece) -> [f64; 4] {
    let [input, output, cache_read, cache_write] = p.tokens;
    [
        input.saturating_sub(cache_read).saturating_sub(cache_write) as f64,
        cache_read as f64,
        cache_write as f64,
        output as f64,
    ]
}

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

/// Weighted least squares of `y = a * x + b`, `x` the counted lines in thousands, each piece
/// weighted by its counted lines. `None` when the pieces have only one size.
fn line_weighted(rows: &[&Piece], y: impl Fn(&Piece) -> f64) -> Option<(f64, f64)> {
    let (mut sw, mut sx, mut sxx, mut sy, mut sxy) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for p in rows {
        let (w, x, y) = (p.counted as f64, p.counted as f64 / 1000.0, y(p));
        sw += w;
        sx += w * x;
        sxx += w * x * x;
        sy += w * y;
        sxy += w * x * y;
    }
    let det = sw * sxx - sx * sx;
    if det.abs() < 1e-9 * sw * sxx {
        return None;
    }
    let a = (sw * sxy - sx * sy) / det;
    Some((a, (sy - a * sx) / sw))
}

/// The token fit of `rows`, unrounded.
fn fit(rows: &[&Piece]) -> Option<AgentFinderTokenFit> {
    let mut per_line = [0.0; 4];
    let mut per_piece = [0.0; 4];
    for k in 0..4 {
        let (a, b) = line_weighted(rows, |p| kinds(p)[k])?;
        per_line[k] = a;
        per_piece[k] = b;
    }
    let tokens = |t: [f64; 4]| FinderTokens {
        input: t[0],
        cache_read: t[1],
        cache_write: t[2],
        output: t[3],
    };
    Some(AgentFinderTokenFit {
        per_1000_lines: tokens(per_line),
        per_piece: tokens(per_piece),
    })
}

fn rounded(f: &AgentFinderTokenFit) -> AgentFinderTokenFit {
    let r = |t: &FinderTokens| FinderTokens {
        input: t.input.round(),
        cache_read: t.cache_read.round(),
        cache_write: t.cache_write.round(),
        output: t.output.round(),
    };
    AgentFinderTokenFit {
        per_1000_lines: r(&f.per_1000_lines),
        per_piece: r(&f.per_piece),
    }
}

fn all() -> Vec<&'static Piece> {
    PIECES.iter().collect()
}

fn of_model(model: &str) -> Vec<&'static Piece> {
    PIECES.iter().filter(|p| p.model == model).collect()
}

fn fixtures_of(rows: &[&Piece]) -> usize {
    let mut f: Vec<&str> = rows.iter().map(|p| p.fixture).collect();
    f.sort_unstable();
    f.dedup();
    f.len()
}

fn models() -> Vec<&'static str> {
    let mut m: Vec<&str> = PIECES.iter().map(|p| p.model).collect();
    m.sort_unstable();
    m.dedup();
    m
}

fn clears_the_bar(rows: &[&Piece]) -> bool {
    rows.len() >= BAR_PIECES && fixtures_of(rows) >= BAR_FIXTURES
}

/// The estimate of one recorded piece: the fit of its model at its model's prices, as the
/// pre-flight, the app and the ceiling price it.
fn estimate(p: &Piece) -> f64 {
    agent_finder_pricing(Some(p.model)).piece_usd(p.counted)
}

fn print_fit(name: &str, f: &AgentFinderTokenFit) {
    let t = |t: &FinderTokens| {
        format!(
            "input {:.0}, cache read {:.0}, cache write {:.0}, output {:.0}",
            t.input, t.cache_read, t.cache_write, t.output
        )
    };
    println!(
        "FIT {name}: per 1,000 counted lines {}",
        t(&f.per_1000_lines)
    );
    println!("FIT {name}: per piece {}", t(&f.per_piece));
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

/// The pieces per model the module documentation lists.
#[test]
fn the_pieces_per_model_are_as_recorded() {
    let counts: Vec<(&str, usize, usize)> = models()
        .into_iter()
        .map(|m| (m, of_model(m).len(), fixtures_of(&of_model(m))))
        .collect();
    assert_eq!(
        counts,
        [
            ("claude-fable-5-2", 42, 3),
            ("claude-opus-5-5", 4, 3),
            ("claude-sonnet-5-5", 1, 1),
        ]
    );
}

/// The pooled fit is the fit of every piece; a model has a fit of its own exactly when its pieces
/// clear the bar, and that fit is the fit of its pieces.
#[test]
fn the_constants_are_the_fit() {
    let pooled = rounded(&fit(&all()).unwrap());
    print_fit("pooled", &pooled);
    assert_eq!(
        pooled, AGENT_FINDER_POOLED_FIT,
        "refit: set AGENT_FINDER_POOLED_FIT to the printed pooled fit"
    );
    for m in models() {
        let rows = of_model(m);
        let listed = AGENT_FINDER_MODEL_FITS.iter().find(|(id, _)| *id == m);
        if clears_the_bar(&rows) {
            let own = rounded(&fit(&rows).unwrap());
            print_fit(m, &own);
            assert_eq!(
                listed.map(|(_, f)| *f),
                Some(own),
                "refit: set {m}'s entry in AGENT_FINDER_MODEL_FITS to the printed fit"
            );
        } else {
            println!(
                "{m}: {} pieces from {} fixtures, below the bar; priced on the pooled fit",
                rows.len(),
                fixtures_of(&rows)
            );
            assert!(
                listed.is_none(),
                "{m} is below the bar and has a fit of its own"
            );
        }
    }
    for (id, _) in AGENT_FINDER_MODEL_FITS {
        assert!(models().contains(&id), "{id} has no recorded piece");
    }
}

/// splitmix64: a fixed, seeded draw, so the bar check is the same on every run.
struct Draw(u64);

impl Draw {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

/// Of `trials` subsets of `n` of `rows` (from at least [`BAR_FIXTURES`] fixtures), the share whose
/// fit prices a [`REFERENCE_LINES`] piece within 1.5 times of the fit on all of `rows`.
fn share_within(rows: &[&Piece], n: usize, trials: usize) -> f64 {
    let pricing = agent_finder_pricing(Some(rows[0].model));
    let usd = |f: &AgentFinderTokenFit| {
        let k = REFERENCE_LINES as f64 / 1000.0;
        f.per_1000_lines.usd(&pricing.prices) * k + f.per_piece.usd(&pricing.prices)
    };
    let full = usd(&fit(rows).unwrap());
    let mut draw = Draw(693);
    let (mut inside, mut counted) = (0usize, 0usize);
    while counted < trials {
        let mut pool: Vec<&Piece> = rows.to_vec();
        for i in 0..n {
            let j = i + draw.below(pool.len() - i);
            pool.swap(i, j);
        }
        let subset = &pool[..n];
        if fixtures_of(subset) < BAR_FIXTURES {
            continue;
        }
        let Some(f) = fit(subset) else { continue };
        counted += 1;
        let ratio = usd(&f) / full;
        inside += usize::from((1.0 / 1.5..=1.5).contains(&ratio));
    }
    inside as f64 / trials as f64
}

/// The bar is set by the data: on the best-recorded model's pieces, subsets of [`BAR_PIECES`]
/// pieces almost always fit within 1.5 times of the fit on all of them; subsets of 8, the starting
/// bar, do not.
#[test]
fn the_bar_holds_on_the_data() {
    let best = models()
        .into_iter()
        .max_by_key(|m| of_model(m).len())
        .unwrap();
    let rows = of_model(best);
    let at_bar = share_within(&rows, BAR_PIECES, 2_000);
    let at_eight = share_within(&rows, 8, 2_000);
    println!(
        "{best}: {:.0}% of {BAR_PIECES}-piece subsets and {:.0}% of 8-piece subsets within 1.5 times",
        at_bar * 100.0,
        at_eight * 100.0
    );
    assert!(at_bar >= 0.95, "{at_bar}");
    assert!(
        at_eight < 0.95,
        "{at_eight}: the starting bar would have held"
    );
}

/// The record: every piece's estimate against its repriced actual, then the same by model and by
/// run. Printed with `--nocapture`; the asserts are the ones that must always hold.
#[test]
fn the_fit_record_lists_every_piece_and_its_error() {
    let range = AGENT_FINDER_LOW_FACTOR..=AGENT_FINDER_HIGH_FACTOR;
    for p in &PIECES {
        let (actual, est) = (api_usd(p), estimate(p));
        let ratio = est / actual;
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
            if range.contains(&ratio) { "" } else { "  OUTSIDE 0.6 to 1.8" }
        );
        assert!(
            range.contains(&ratio),
            "{} {} #{}: est/actual {ratio:.2}",
            p.fixture,
            p.run,
            p.index
        );
    }
    for m in models() {
        let rows = of_model(m);
        let ratios: Vec<f64> = rows.iter().map(|p| estimate(p) / api_usd(p)).collect();
        println!(
            "{m}: {} pieces from {} fixtures, {} fit, est/actual min {:.2}, max {:.2}",
            rows.len(),
            fixtures_of(&rows),
            if clears_the_bar(&rows) {
                "own"
            } else {
                "pooled"
            },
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
        let est: f64 = pieces.iter().map(|p| estimate(p)).sum();
        println!(
            "run {fixture} {run}: {} piece(s), actual {actual:.2}, estimate {est:.2}, est/actual {:.2}",
            pieces.len(),
            est / actual
        );
        assert!(range.contains(&(est / actual)), "run {fixture} {run}");
    }
}

/// The spend ceiling must never stop a real piece: no recorded piece costs more than half its
/// ceiling (four times its estimate at its model's prices, at least $3).
#[test]
fn no_recorded_piece_costs_more_than_half_its_ceiling() {
    for p in &PIECES {
        let ceiling = PieceLimits::for_piece(1, estimate(p)).ceiling_usd;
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

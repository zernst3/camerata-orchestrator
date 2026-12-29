//! #787: what the rule index does to the tokens of a piece, estimated on the repository's own
//! fixtures with the counting `camerata inspect --plan-only` and the context guard already use
//! ([`api_agent::request_sizes`]: the request body after every file of the room is read whole,
//! JSON as the loop sends it, at 3 bytes a token). The figures are estimates (request bytes / 3),
//! not a tokenizer's count; a ratio between two of them is a ratio of bytes. No model is called.
//!
//! Each piece is sized four ways, on the same cut, rules and files a run would use:
//! - no rule text at all (an empty checklist), the base;
//! - the whole checklist (the setting off);
//! - the rule index with no rule file opened (every rule answered `not_applicable` from its
//!   index line), the least the index can cost;
//! - the rule index with every rule file opened, the most it can cost.
//!
//! Two more index shapes are measured to inform an open decision (#787), not built: "When it
//! applies" cut to its first sentence, and left out.
//!
//! A piece's rule text is its size minus the base. What a real run costs lies between the two
//! index figures, by how many rules the agent opens; only graded runs say how many that is, and
//! whether recall holds.

use super::super::super::{api_agent, brief_text, checklist, pieces, room::Room, PieceLimits};
use super::super::piece::{estimate_usd, lines_of, read_pages_of};
use crate::scan_routing::AuditRule;

/// One piece's rule text in tokens, each way.
#[derive(Debug, Clone, PartialEq, Eq)]
struct RuleIndexFigures {
    repo: String,
    /// The unit the piece belongs to, to match it with the `--plan-only` figures.
    unit: String,
    rules: usize,
    /// The whole checklist (the setting off).
    whole: usize,
    /// The rule index, no rule file opened.
    index_none_opened: usize,
    /// The rule index, every rule file opened.
    index_all_opened: usize,
    /// Not built, measured to inform a decision: the index, no rule file opened, with "When it
    /// applies" cut to its first sentence.
    index_first_sentence: usize,
    /// Not built, measured to inform a decision: the index, no rule file opened, with no "When
    /// it applies" part at all.
    index_no_when: usize,
    /// The largest request with the rule index and every rule file opened, the whole request
    /// (not less the base): the most the index can cost the piece.
    all_opened_peak: usize,
    /// What `--plan-only` gives as the piece's peak with the rule index on (#787 round 2,
    /// must-fix 4): it must never be below [`Self::all_opened_peak`].
    plan_only_peak: usize,
    /// The room's own files (`_camerata/...`) that hold a line the command line Read would cut,
    /// in any of the three rooms (#787 round 2, must-fix 1): must be none.
    own_long_lines: Vec<String>,
}

impl RuleIndexFigures {
    /// The tokens one opened rule file adds, on average.
    fn per_rule_file(&self) -> f64 {
        (self.index_all_opened.saturating_sub(self.index_none_opened)) as f64
            / self.rules.max(1) as f64
    }

    /// How many rules the agent may open before the index costs what the whole checklist does.
    fn break_even_rules(&self) -> f64 {
        (self.whole.saturating_sub(self.index_none_opened)) as f64 / self.per_rule_file().max(1.0)
    }
}

/// Size every piece of one repository the four ways, with the same cut, rooms and checklists a
/// run builds ([`super::super::find_repo`]) and the request arithmetic of [`api_agent::request_sizes`].
fn rule_index_figures(
    repo: &str,
    files: &[(String, String)],
    selected: &[AuditRule],
    corpus: &camerata_rules::RuleSet,
    model: &str,
) -> Vec<RuleIndexFigures> {
    let mut model_files = crate::onboard::redact::files_for_model(files);
    model_files.sort_by(|a, b| a.0.cmp(&b.0));
    let mut selected: Vec<AuditRule> = selected.to_vec();
    selected.sort_by(|a, b| a.id.cmp(&b.id));
    let units = pieces::units_for(repo, &model_files);
    let planned = pieces::plan_pieces(&units, &model_files, pieces::TARGET_BYTES, None);
    let mut out = Vec::new();
    for piece in planned {
        let pairs: Vec<(String, String)> = model_files
            .iter()
            .filter(|(p, _)| piece.files.contains(p))
            .cloned()
            .collect();
        let whole = checklist::build(&selected, corpus, &pairs, true);
        if whole.rules.is_empty() {
            continue;
        }
        let index = whole.clone().with_rule_index(true);
        let limits = PieceLimits::for_piece_reading(
            piece.files.len(),
            read_pages_of(&model_files, &piece.files),
            estimate_usd(model, lines_of(&model_files, &piece.files)),
        );
        let peak = |room: &Room| {
            api_agent::request_sizes(model, room, brief_text::PIECE_BRIEF, limits.max_turn_tokens).1
        };
        let room_with = |text: &str| Room::build(&piece, &model_files, text).room;
        let base = peak(&room_with(""));
        let whole_room = room_with(&whole.render());
        let whole_peak = peak(&whole_room);
        let index_room = room_with(&index.render());
        let none_opened = peak(&index_room);
        let opened_room = room_with(&index.render())
            .with_rule_files(&index.rule_files())
            .expect("the rule files fit the room");
        let all_opened = peak(&opened_room);
        let mut own_long_lines: Vec<String> = [&whole_room, &index_room, &opened_room]
            .iter()
            .flat_map(|room| room.long_lines().into_keys())
            .filter(|p| p.starts_with("_camerata/"))
            .collect();
        own_long_lines.sort();
        own_long_lines.dedup();
        let variant = |when: &dyn Fn(&str) -> Option<String>| {
            let mut list = index.clone();
            for rule in &mut list.rules {
                rule.applies_when = rule.applies_when.as_deref().and_then(when);
            }
            peak(&room_with(&list.render())) - base
        };
        out.push(RuleIndexFigures {
            repo: repo.to_string(),
            unit: piece.unit.clone(),
            rules: whole.rules.len(),
            whole: whole_peak - base,
            index_none_opened: none_opened - base,
            index_all_opened: all_opened - base,
            index_first_sentence: variant(&|w| Some(first_sentence(w))),
            index_no_when: variant(&|_| None),
            all_opened_peak: all_opened,
            plan_only_peak: 0,
            own_long_lines,
        });
    }
    out
}

/// The text up to and with its first full stop that ends a sentence, else the whole text.
fn first_sentence(text: &str) -> String {
    match text.find(". ") {
        Some(at) => text[..=at].to_string(),
        None => text.to_string(),
    }
}

/// Every repository fixture of the repository, as a run would read it.
const FIXTURES: &[&str] = &[
    "server/tests/fixtures/ai_detection",
    "server/tests/fixtures/corpus_load_failure_repo",
    "server/tests/fixtures/cross_tenant_definer_read_repo",
    "server/tests/fixtures/dynamic_sql_exec_injection_repo",
    "server/tests/fixtures/dynamic_sql_two_statement_repo",
    "server/tests/fixtures/e2e_report_repo",
    "server/tests/fixtures/finder_injection_planted",
    "server/tests/fixtures/firebase-app",
    "server/tests/fixtures/group_a_arch_repo",
    "server/tests/fixtures/handler_no_db_repo",
    "server/tests/fixtures/import_boundary_repo",
    "server/tests/fixtures/pipeline_integrity_ledger_repo",
    "server/tests/fixtures/privileged_no_authz_repo",
    "server/tests/fixtures/query_grammar_injection_repo",
    "server/tests/fixtures/resource_lifecycle_ledger_repo",
    "server/tests/fixtures/search_path_repo",
    "server/tests/fixtures/self_measurement_parity_repo",
    "server/tests/fixtures/supabase_rls_repo",
    "server/tests/fixtures/weak_randomness_repo",
    "server/fixtures/review-demo",
    "camerata-check/tests/fixtures/adversarial_repo",
    "camerata-check/tests/fixtures/clean_repo",
    "checks/tests/fixtures/acme-ai-sample",
];

/// The fixtures measured the way `camerata inspect --plan-only` reads a repository: the scan's
/// stack and its curated rule selection, the rules the AI tier checks for the repository, and
/// the rules the shipped corpus holds.
async fn measured() -> Vec<RuleIndexFigures> {
    let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the crates folder")
        .to_path_buf();
    let (corpus, _) = camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
    assert!(corpus.iter().count() > 100, "the shipped corpus loads");
    let model = crate::ai_audit::agent_finder::finder_model_for(&Default::default());
    let scope = crate::onboard::scope::ScanScope::none();
    let mut out = Vec::new();
    for fixture in FIXTURES {
        let dir = crates.join(fixture);
        assert!(dir.is_dir(), "{} is a fixture folder", dir.display());
        let name = fixture.rsplit('/').next().unwrap_or(fixture).to_string();
        let sources = vec![(name, dir)];
        let scan = crate::onboard::scan_repos(&sources, Vec::new(), &scope).await;
        let selected = crate::onboard::curated_rule_selection(&scan.proposed_rules);
        let facts =
            crate::preflight::gather_scan_facts(&sources, &selected, Some(&corpus), &scope).await;
        for fact in facts {
            assert!(fact.read_error.is_none(), "{:?}", fact.read_error);
            let rules = crate::scan_routing::audit_rules(&fact.semantic, Some(&corpus));
            let plan_only = super::piece_figures(
                &fact.repo,
                &fact.files,
                &fact.left_out,
                &rules,
                &corpus,
                None,
                true,
                true,
                false,
                false,
                &model,
            );
            for mut f in rule_index_figures(&fact.repo, &fact.files, &rules, &corpus, &model) {
                f.plan_only_peak = plan_only
                    .iter()
                    .find(|p| p.unit == f.unit)
                    .map_or(0, |p| p.peak_tokens);
                out.push(f);
            }
        }
    }
    out
}

fn table(figures: &[RuleIndexFigures]) -> String {
    let mut text = String::from(
        "| Fixture | Rules | Whole checklist (est. tokens) | Index, none opened (est. tokens) | Index, all opened (est. tokens) | Per rule file (est. tokens) | Break-even rules | Index, first sentence (est. tokens) | Index, no When (est. tokens) |\n\
         |---|---:|---:|---:|---:|---:|---:|---:|---:|\n",
    );
    for f in figures {
        text.push_str(&format!(
            "| {} | {} | {} | {} | {} | {:.0} | {:.1} | {} | {} |\n",
            f.repo,
            f.rules,
            f.whole,
            f.index_none_opened,
            f.index_all_opened,
            f.per_rule_file(),
            f.break_even_rules(),
            f.index_first_sentence,
            f.index_no_when
        ));
    }
    let sum = |g: fn(&RuleIndexFigures) -> usize| figures.iter().map(g).sum::<usize>();
    let (whole, none, all, rules, first, no_when) = (
        sum(|f| f.whole),
        sum(|f| f.index_none_opened),
        sum(|f| f.index_all_opened),
        sum(|f| f.rules),
        sum(|f| f.index_first_sentence),
        sum(|f| f.index_no_when),
    );
    let n = figures.len().max(1);
    text.push_str(&format!(
        "| **All {} pieces** | {rules} | {whole} | {none} | {all} | | | {first} | {no_when} |\n\
         | **Mean per piece** | {:.1} | {} | {} | {} | | | {} | {} |\n",
        figures.len(),
        rules as f64 / n as f64,
        whole / n,
        none / n,
        all / n,
        first / n,
        no_when / n,
    ));
    text
}

/// The measurement (#787). It pins what holds on every fixture and prints the table the issue's
/// "tokens per piece" figure is read from (run with `--nocapture` to see it):
/// - with no rule file opened the index is smaller than the whole checklist on every piece;
/// - with every rule file opened it is larger (the index lines and one read per rule are extra),
///   so the index only saves tokens when the agent opens fewer rules than the break-even count.
#[tokio::test]
async fn the_rule_index_tokens_per_piece_on_the_repositorys_fixtures() {
    let figures = measured().await;
    println!("{}", table(&figures));
    assert!(
        figures.len() >= FIXTURES.len() / 2,
        "most fixtures route rules to a piece: {}",
        figures.len()
    );
    for f in &figures {
        assert!(
            f.index_none_opened < f.whole,
            "the index alone is smaller than the whole checklist: {f:?}"
        );
        assert!(
            f.index_all_opened > f.whole,
            "opening every rule costs more than the whole checklist: {f:?}"
        );
        assert!(
            f.break_even_rules() < f.rules as f64,
            "the break-even count is below the rule count: {f:?}"
        );
        assert!(
            f.own_long_lines.is_empty(),
            "a room file holds a line the command line Read would cut: {f:?}"
        );
        assert!(
            f.plan_only_peak >= f.all_opened_peak,
            "--plan-only with the rule index on is at least the most the index can cost: {f:?}"
        );
        assert!(
            f.index_no_when <= f.index_first_sentence
                && f.index_first_sentence <= f.index_none_opened,
            "a shorter When it applies never costs more: {f:?}"
        );
    }
}

/// #787 round 2, the smoke test on the shipped corpus: every rule, on a piece with a file of each
/// common kind so most rules route to it. With the rule index on, no line of the index or of any
/// rule file is longer than one command line Read shows whole, and neither is a line of the whole
/// checklist; a rule whose "When it applies" runs to thousands of characters still shows its
/// stacks and its file on the first line of its entry.
#[tokio::test]
async fn no_line_of_the_shipped_rules_index_or_files_is_longer_than_one_read_shows_whole() {
    use super::super::super::room::MAX_READ_LINE_CHARS;
    let (corpus, _) = camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
    let rules: Vec<AuditRule> = corpus
        .iter()
        .map(|r| AuditRule::new(r.id.0.clone(), r.summary.clone()))
        .collect();
    let piece: Vec<(String, String)> = [
        ("src/main.rs", "fn main() {}\n"),
        ("Cargo.toml", "[package]\nname = \"a\"\n"),
        ("web/app.ts", "export const a = 1;\n"),
        ("web/App.tsx", "export const A = () => null;\n"),
        ("web/app.js", "const a = 1;\n"),
        ("package.json", "{\"dependencies\": {\"openai\": \"1\"}}\n"),
        ("api/app.py", "import os\n"),
        ("pyproject.toml", "[project]\nname = \"a\"\n"),
        ("db/schema.sql", "create table a (id int);\n"),
        ("cmd/main.go", "package main\n"),
        ("src/App.java", "class App {}\n"),
        ("index.html", "<html></html>\n"),
        ("Dockerfile", "FROM scratch\n"),
        ("infra/main.tf", "resource \"a\" \"b\" {}\n"),
    ]
    .iter()
    .map(|(p, t)| (p.to_string(), t.to_string()))
    .collect();
    let whole = checklist::build(&rules, &corpus, &piece, true);
    let long_when: Vec<&str> = whole
        .rules
        .iter()
        .filter(|r| {
            r.applies_when
                .as_ref()
                .is_some_and(|w| w.chars().count() > MAX_READ_LINE_CHARS)
        })
        .map(|r| r.id.as_str())
        .collect();
    assert!(
        long_when.contains(&"AI-APP-NO-BROWSER-PROVIDER-CALLS-1"),
        "the longest shipped When it applies is on the list: {long_when:?}"
    );
    let index = whole.clone().with_rule_index(true);
    let mut texts = vec![
        ("the whole checklist".to_string(), whole.render()),
        ("the index".to_string(), index.render()),
    ];
    texts.extend(index.rule_files());
    for (name, text) in &texts {
        for (n, line) in text.lines().enumerate() {
            assert!(
                line.chars().count() <= MAX_READ_LINE_CHARS,
                "line {} of {name} has {} characters",
                n + 1,
                line.chars().count()
            );
        }
    }
    let rendered = index.render();
    let first = rendered
        .lines()
        .find(|l| l.starts_with("- AI-APP-NO-BROWSER-PROVIDER-CALLS-1 |"))
        .expect("its index entry");
    assert!(
        first.contains("| Stacks: ai-app")
            && first.contains("| Text: _camerata/rules/AI-APP-NO-BROWSER-PROVIDER-CALLS-1.md"),
        "{first}"
    );
    println!(
        "{} rules on the list, {} with a When it applies over {MAX_READ_LINE_CHARS} characters: {long_when:?}",
        whole.rules.len(),
        long_when.len()
    );
}

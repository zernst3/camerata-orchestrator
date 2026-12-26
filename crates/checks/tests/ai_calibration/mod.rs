//! The AI rules calibration run (#754): what it reads. Every AI rule, from every place one can
//! come from, and the keyed sample app's planted cases.
//!
//! The run itself is in [`run`]; the tests that hold it are in `tests/ai_rules_calibration.rs`.

pub mod run;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use camerata_checks::ai_app::{patterns, registry};
use camerata_checks::arch_checker::all_checkers;

/// The corpus domain of the AI rules.
pub const AI_DOMAIN: &str = "ai-app";

/// The rule id prefix of the AI rules. A checker that answers an id with it is an AI rule even
/// before its corpus file lands, so it cannot ship outside the run.
pub const AI_ID_PREFIX: &str = "AI-APP-";

pub fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

pub fn ai_sample_root() -> PathBuf {
    fixtures().join("acme-ai-sample")
}

pub fn no_ai_sample_root() -> PathBuf {
    fixtures().join("acme-no-ai-sample")
}

/// The pinned result of the run.
pub fn expected_path() -> PathBuf {
    fixtures().join("ai-calibration/expected.json")
}

/// One corpus rule, as the run needs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CorpusRule {
    pub id: String,
    pub domain: String,
    pub min_severity: Option<String>,
    pub max_severity: Option<String>,
}

/// Every rule in the bundled corpus, read straight from its TOML files (the corpus loader is
/// async; the run needs only four fields).
pub fn corpus_rules() -> Vec<CorpusRule> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir)
            .expect("the corpus folder reads")
            .flatten()
        {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, out);
            } else if path.extension().is_some_and(|x| x == "toml") {
                out.push(path);
            }
        }
    }
    let mut paths = Vec::new();
    walk(Path::new(camerata_rules::DEFAULT_CORPUS_PATH), &mut paths);
    paths.sort();
    let text_of = |table: &toml::Table, key: &str| -> Option<String> {
        table
            .get(key)
            .and_then(|v| v.as_str())
            .map(str::to_string)
            .filter(|s| !s.trim().is_empty())
    };
    paths
        .iter()
        .filter_map(|path| {
            let text = std::fs::read_to_string(path).ok()?;
            let table: toml::Table = text.parse().ok()?;
            Some(CorpusRule {
                id: text_of(&table, "id")?,
                domain: text_of(&table, "domain").unwrap_or_default(),
                min_severity: text_of(&table, "min_severity"),
                max_severity: text_of(&table, "max_severity"),
            })
        })
        .collect()
}

/// What answers an AI rule in this build.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AiRule {
    pub id: String,
    /// The corpus rule, when the corpus has it in the `ai-app` domain.
    pub corpus: Option<CorpusRule>,
    /// A checker in `all_checkers()` answers it (the pattern rules register there).
    pub checker: bool,
    /// A map check registered in `registry::CHECK_SLOTS` answers it.
    pub map_check: bool,
}

impl AiRule {
    pub fn answered_by(&self) -> Vec<&'static str> {
        let mut out = Vec::new();
        if self.checker {
            out.push("pattern checker");
        }
        if self.map_check {
            out.push("map check");
        }
        out
    }
}

/// Every AI rule, from all three places one can come from: the corpus's `ai-app` domain, a
/// registered checker (the pattern list or any checker answering an `AI-APP-` id) and a
/// registered map check. A rule found in any of them must be calibrated, so a new AI rule cannot
/// land outside the run, whichever of them it lands in first.
pub fn ai_rules() -> BTreeMap<String, AiRule> {
    let corpus = corpus_rules();
    let ai_corpus: BTreeMap<String, CorpusRule> = corpus
        .into_iter()
        .filter(|r| r.domain == AI_DOMAIN)
        .map(|r| (r.id.clone(), r))
        .collect();
    let is_ai = |id: &str| ai_corpus.contains_key(id) || id.starts_with(AI_ID_PREFIX);

    let mut checker_ids: BTreeSet<String> = patterns::checkers()
        .iter()
        .flat_map(|c| c.rule_ids().iter().map(|s| s.to_string()))
        .collect();
    checker_ids.extend(
        all_checkers()
            .iter()
            .flat_map(|c| c.rule_ids().iter().copied())
            .filter(|id| is_ai(id))
            .map(str::to_string),
    );
    let map_ids: BTreeSet<String> = registry::registered_checks()
        .iter()
        .flat_map(|c| c.rule_ids().iter().map(|s| s.to_string()))
        .collect();

    let mut ids: BTreeSet<String> = ai_corpus.keys().cloned().collect();
    ids.extend(checker_ids.iter().cloned());
    ids.extend(map_ids.iter().cloned());
    ids.into_iter()
        .map(|id| {
            let rule = AiRule {
                corpus: ai_corpus.get(&id).cloned(),
                checker: checker_ids.contains(&id),
                map_check: map_ids.contains(&id),
                id: id.clone(),
            };
            (id, rule)
        })
        .collect()
}

/// The AI rules that no check answers in version 1. The AI reviewer alone judges them by their text
/// (#369), so they can't be planted in a sample app that only checks read. Each one has a faulty and
/// a correct piece of code in the rule library's tests instead.
pub const JUDGED_BY_THE_REVIEWER: [&str; 15] = [
    "AI-APP-ANSWER-FITS-APP-DATA-1",
    "AI-APP-DELETED-CONTENT-LEAVES-INDEX-1",
    "AI-APP-ENDPOINT-CALLER-CHECK-1",
    "AI-APP-FAILURE-HANDLED-1",
    "AI-APP-MODEL-OUTPUT-CHECKED-1",
    "AI-APP-MODEL-USE-BOUNDED-1",
    "AI-APP-NO-DANGEROUS-SETTINGS-1",
    "AI-APP-ONE-EMBEDDING-MODEL-1",
    "AI-APP-OUTSIDE-TEXT-IS-DATA-1",
    "AI-APP-PRIVACY-NOTICE-NAMES-AI-1",
    "AI-APP-PROMPT-DATA-MINIMAL-1",
    "AI-APP-SEARCH-SCOPED-1",
    "AI-APP-THREE-RISKS-APART-1",
    "AI-APP-TOOLS-ACT-AS-USER-1",
    "AI-APP-TOOLS-ASK-FIRST-1",
];

/// The pair of code cases of one rule: the texts of its two files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeCase {
    pub rule: String,
    pub right: String,
    pub faulty: String,
}

/// The pairs of the AI rules, read from the rule library's own test: its list of cases names each
/// rule, the name of its files and their ending. A file that is missing reads as empty.
pub fn code_cases() -> Vec<CodeCase> {
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("../rules/tests");
    let list = std::fs::read_to_string(tests.join("ai_app_and_behavior_code_cases.rs"))
        .expect("the list of code cases reads");
    let value = |block: &str, field: &str| -> Option<String> {
        let start = block.find(&format!("{field}: \""))? + field.len() + 3;
        Some(block[start..].split('"').next()?.to_string())
    };
    list.split("Case {")
        .filter_map(|block| {
            let rule = value(block, "rule").filter(|id| id.starts_with(AI_ID_PREFIX))?;
            let (name, ext) = (value(block, "name")?, value(block, "ext")?);
            let read = |kind: &str| {
                let file = format!("fixtures/corpus_fix_ai_app/{name}_{kind}.{ext}");
                std::fs::read_to_string(tests.join(file)).unwrap_or_default()
            };
            Some(CodeCase {
                rule,
                right: read("right"),
                faulty: read("unsafe"),
            })
        })
        .collect()
}

/// What keeps `rule` from standing on [`JUDGED_BY_THE_REVIEWER`]: it isn't in the library, a check
/// answers it or it has no pair of code cases.
pub fn reviewer_rule_failures(rule: &AiRule, cases: &[CodeCase]) -> Vec<String> {
    let id = rule.id.as_str();
    let mut out = Vec::new();
    if rule.corpus.is_none() {
        out.push(format!(
            "{id}: is not a rule of the corpus's {AI_DOMAIN} domain"
        ));
    }
    if rule.checker || rule.map_check {
        out.push(format!(
            "{id}: a check answers it now ({}). Take it off the list and plant its cases in \
             acme-ai-sample",
            rule.answered_by().join(", ")
        ));
    }
    let paired = cases.iter().any(|c| {
        c.rule == id
            && !c.right.trim().is_empty()
            && !c.faulty.trim().is_empty()
            && c.right != c.faulty
    });
    if !paired {
        out.push(format!(
            "{id}: has no pair of code cases in crates/rules/tests/ai_app_and_behavior_code_cases.rs"
        ));
    }
    out
}

/// What a planted case says the run must produce.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Expect {
    Finding,
    NoFinding,
    NotDetermined,
    /// A map entry case (no rule): not the run's business.
    Entry,
    /// A map case that expects no entry at the line (#835's twins): not the run's business.
    NoEntry,
}

/// One planted case of the keyed sample app, with the line its marker is on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Case {
    pub id: String,
    pub rule_id: Option<String>,
    pub file: String,
    pub line: usize,
    pub expect: Expect,
}

/// Every planted case of the sample app at `root`, sorted by id. The key is read loosely (only
/// the fields the run needs), so a field a later story adds does not break the run; the strict
/// reading is `ai_app::sample_tests`.
pub fn planted_cases(root: &Path) -> Vec<Case> {
    let dir = root.join("planted");
    let mut cases: Vec<Case> = std::fs::read_dir(&dir)
        .expect("the key folder reads")
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "toml"))
        .map(|p| {
            let text = std::fs::read_to_string(&p).expect("a key file reads");
            let table: toml::Table = text
                .parse()
                .unwrap_or_else(|e| panic!("{}: {e}", p.display()));
            let field = |key: &str| table.get(key).and_then(|v| v.as_str()).map(str::to_string);
            let id = field("id").unwrap_or_else(|| panic!("{}: no id", p.display()));
            let file = field("file").unwrap_or_else(|| panic!("{id}: no file"));
            let marker = field("marker").unwrap_or_else(|| panic!("{id}: no marker"));
            let expect = match field("expect").as_deref() {
                Some("finding") => Expect::Finding,
                Some("no finding") => Expect::NoFinding,
                Some("not determined") => Expect::NotDetermined,
                Some("entry") => Expect::Entry,
                Some("no entry") => Expect::NoEntry,
                other => panic!("{id}: unknown expect {other:?}"),
            };
            let source = std::fs::read_to_string(root.join(&file))
                .unwrap_or_else(|e| panic!("{id}: {file}: {e}"));
            let line = source
                .lines()
                .position(|l| l.contains(&marker))
                .map(|i| i + 1)
                .unwrap_or_else(|| panic!("{id}: marker not found in {file}"));
            Case {
                id,
                rule_id: field("rule_id"),
                file,
                line,
                expect,
            }
        })
        .collect();
    cases.sort_by(|a, b| a.id.cmp(&b.id));
    cases
}

/// Every file of a sample app except its key (`planted/`), as (path from the app root, text),
/// sorted: the app as the inspection's scan reads a repository, whole.
pub fn app_files(root: &Path) -> Vec<(String, String)> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<(String, String)>) {
        for entry in std::fs::read_dir(dir).expect("the sample reads").flatten() {
            let path = entry.path();
            let rel = path
                .strip_prefix(root)
                .expect("under the root")
                .to_string_lossy()
                .replace('\\', "/");
            if path.is_dir() {
                if rel != "planted" {
                    walk(root, &path, out);
                }
            } else if let Ok(text) = std::fs::read_to_string(&path) {
                out.push((rel, text));
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out.sort();
    out
}

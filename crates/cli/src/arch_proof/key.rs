//! A key: where each fault of one app is planted, what each trap looks like, and where the twin
//! does the same thing right.
//!
//! A key is a TOML file outside every app folder. A place is a file and a marker: a piece of
//! the code itself, found on exactly one line of that file. A key never carries line numbers,
//! so an edit to an app moves its cases with it, and a marker that no longer matches exactly one
//! line stops the run with the case named (it fails closed).
//!
//! ```toml
//! app = "acme-arch-shop"
//! twin = "acme-arch-shop-right"
//!
//! [[rule]]
//! id = "ARCH-ATOMIC-UPDATE-1"
//! story = 1664
//! severity = ["medium", "high"]
//!
//! [[case]]
//! id = "stock-read-then-written"
//! rule = "ARCH-ATOMIC-UPDATE-1"
//! expect = "finding"
//! note = "Stock is read, checked in the app and written in a second call."
//! places = [{ file = "lib/stock.ts", marker = ".update({ stock: product.stock - quantity })" }]
//! twin = [{ file = "lib/stock.ts", marker = "rpc('reserve_stock'" }]
//! ```
//!
//! `expect` is `finding` (a planted fault) or `no finding` (a trap: code that looks wrong and is
//! right). `span` on a place counts the lines the fault covers from its marker on (1 when left
//! out).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path};

use serde::Deserialize;

use super::ProofError;

/// A severity, in the order of the report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Severity {
    Low,
    Medium,
    High,
    Critical,
}

impl Severity {
    /// The severity a word names, `None` for any other word (`info` included).
    pub fn parse(word: &str) -> Option<Self> {
        match word.trim().to_ascii_lowercase().as_str() {
            "low" => Some(Self::Low),
            "medium" => Some(Self::Medium),
            "high" => Some(Self::High),
            "critical" => Some(Self::Critical),
            _ => None,
        }
    }

    /// The word for the severity.
    pub fn word(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Critical => "critical",
        }
    }
}

/// The severities a rule may be reported at, both ends included.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SeverityRange {
    pub min: Severity,
    pub max: Severity,
}

impl SeverityRange {
    /// Whether a reported severity word is inside the range. A word that is not a severity is
    /// outside it.
    pub fn holds(&self, word: &str) -> bool {
        Severity::parse(word).is_some_and(|s| self.min <= s && s <= self.max)
    }

    /// The range as words, `medium to high`.
    pub fn words(&self) -> String {
        format!("{} to {}", self.min.word(), self.max.word())
    }
}

/// What a case says an inspection must do at its places.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Expect {
    /// A planted fault: the rule must report it.
    Finding,
    /// A trap: code that looks wrong and is right. Nothing may be reported there.
    NoFinding,
}

/// A rule the key proves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyRule {
    pub id: String,
    /// The story that brings or changes the rule.
    pub story: u32,
    /// The range the story gives, used while the rule is not in the corpus of the build.
    pub severity: SeverityRange,
}

/// A file and a marker, as the key writes them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub file: String,
    pub marker: String,
    pub span: usize,
}

/// One case of a key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyCase {
    pub id: String,
    pub rule: String,
    pub expect: Expect,
    pub note: String,
    /// Where it is in the app. Two or more files make a fault that needs both to be seen.
    pub places: Vec<Place>,
    /// Where the twin does the same thing right.
    pub twin: Vec<Place>,
}

/// One key, as written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Key {
    /// The app's folder name, which is also the last part of its repository's name.
    pub app: String,
    /// The twin's folder name.
    pub twin: String,
    pub rules: Vec<KeyRule>,
    pub cases: Vec<KeyCase>,
}

/// The lines of one file a place covers, both ends included.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Lines {
    pub file: String,
    pub first: usize,
    pub last: usize,
}

/// A case with its places found in the app and in the twin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedCase {
    pub id: String,
    pub rule: String,
    pub expect: Expect,
    pub places: Vec<Lines>,
    pub twin: Vec<Lines>,
}

/// A key with every place found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedKey {
    pub app: String,
    pub twin: String,
    pub rules: Vec<KeyRule>,
    pub cases: Vec<ResolvedCase>,
}

// ── The key as written ───────────────────────────────────────────────────────────────────

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawKey {
    app: String,
    twin: String,
    #[serde(default)]
    rule: Vec<RawRule>,
    #[serde(default)]
    case: Vec<RawCase>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRule {
    id: String,
    story: u32,
    severity: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCase {
    id: String,
    rule: String,
    expect: String,
    note: String,
    places: Vec<RawPlace>,
    #[serde(default)]
    twin: Vec<RawPlace>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPlace {
    file: String,
    marker: String,
    #[serde(default = "one")]
    span: usize,
}

fn one() -> usize {
    1
}

/// Read a key. `source` names it in an error. Every problem fails the read: an unknown field, a
/// rule a case names that the key does not list, two cases or rules with one id, a planted case
/// with no place or no twin place, an empty marker or a range whose ends are swapped.
pub fn parse_key(text: &str, source: &str) -> Result<Key, ProofError> {
    let fail = |problem: String| ProofError::Key {
        source: source.to_string(),
        problem,
    };
    let raw: RawKey = toml::from_str(text).map_err(|e| fail(e.to_string()))?;
    if raw.app.trim().is_empty() || raw.twin.trim().is_empty() {
        return Err(fail("app and twin must both be named".to_string()));
    }
    if raw.app == raw.twin {
        return Err(fail(format!("the twin of {} is the app itself", raw.app)));
    }
    let mut rules = Vec::new();
    for r in raw.rule {
        if rules.iter().any(|k: &KeyRule| k.id == r.id) {
            return Err(fail(format!("rule {} is listed twice", r.id)));
        }
        let [min, max] = r.severity.as_slice() else {
            return Err(fail(format!(
                "rule {} needs a severity of two words, the lowest and the highest",
                r.id
            )));
        };
        let word = |w: &String| {
            Severity::parse(w).ok_or_else(|| fail(format!("rule {}: {w} is not a severity", r.id)))
        };
        let (min, max) = (word(min)?, word(max)?);
        if min > max {
            return Err(fail(format!(
                "rule {}: its lowest severity is above its highest",
                r.id
            )));
        }
        rules.push(KeyRule {
            id: r.id,
            story: r.story,
            severity: SeverityRange { min, max },
        });
    }
    let mut cases: Vec<KeyCase> = Vec::new();
    for c in raw.case {
        let problem = |what: &str| fail(format!("case {}: {what}", c.id));
        if cases.iter().any(|k| k.id == c.id) {
            return Err(problem("the id is used twice"));
        }
        if !rules.iter().any(|r| r.id == c.rule) {
            return Err(problem(&format!(
                "names rule {}, which the key does not list",
                c.rule
            )));
        }
        let expect = match c.expect.as_str() {
            "finding" => Expect::Finding,
            "no finding" => Expect::NoFinding,
            other => {
                return Err(problem(&format!(
                    "expect {other} is neither \"finding\" nor \"no finding\""
                )))
            }
        };
        if c.places.is_empty() {
            return Err(problem("has no place"));
        }
        if expect == Expect::Finding && c.twin.is_empty() {
            return Err(problem("is planted and has no twin place"));
        }
        let place = |p: RawPlace| -> Result<Place, ProofError> {
            if p.marker.trim().is_empty() || p.file.trim().is_empty() {
                return Err(problem("a place needs a file and a marker"));
            }
            if p.span == 0 {
                return Err(problem("a span counts at least one line"));
            }
            Ok(Place {
                file: p.file,
                marker: p.marker,
                span: p.span,
            })
        };
        let places = c.places.into_iter().map(place).collect::<Result<_, _>>()?;
        let twin = c.twin.into_iter().map(place).collect::<Result<_, _>>()?;
        cases.push(KeyCase {
            id: c.id,
            rule: c.rule,
            expect,
            note: c.note,
            places,
            twin,
        });
    }
    Ok(Key {
        app: raw.app,
        twin: raw.twin,
        rules,
        cases,
    })
}

/// The lines `place` covers in the app folder `root`, or why it cannot be found.
fn find(root: &Path, place: &Place) -> Result<Lines, String> {
    let rel = Path::new(&place.file);
    if rel.is_absolute() || rel.components().any(|c| !matches!(c, Component::Normal(_))) {
        return Err(format!("{} is not a path inside the app", place.file));
    }
    let text = std::fs::read_to_string(root.join(rel))
        .map_err(|e| format!("{} in {}: {e}", place.file, root.display()))?;
    let total = text.lines().count();
    let hits: Vec<usize> = text
        .lines()
        .enumerate()
        .filter(|(_, l)| l.contains(&place.marker))
        .map(|(i, _)| i + 1)
        .collect();
    let first = match hits.as_slice() {
        [one] => *one,
        [] => {
            return Err(format!(
                "the marker {:?} is not in {}",
                place.marker, place.file
            ))
        }
        many => {
            return Err(format!(
                "the marker {:?} is on {} lines of {}, not one",
                place.marker,
                many.len(),
                place.file
            ))
        }
    };
    let last = first + place.span - 1;
    if last > total {
        return Err(format!(
            "the span of {:?} runs past the end of {}",
            place.marker, place.file
        ));
    }
    Ok(Lines {
        file: place.file.clone(),
        first,
        last,
    })
}

/// Find every place of `key` in the app folders under `apps`: the marker must be on exactly one
/// line of its file.
pub fn resolve(key: &Key, apps: &Path) -> Result<ResolvedKey, ProofError> {
    let app_root = apps.join(&key.app);
    let twin_root = apps.join(&key.twin);
    let mut cases = Vec::new();
    for case in &key.cases {
        let fail = |problem: String| ProofError::Place {
            case: case.id.clone(),
            problem,
        };
        let places = case
            .places
            .iter()
            .map(|p| find(&app_root, p).map_err(fail))
            .collect::<Result<Vec<_>, _>>()?;
        let twin = case
            .twin
            .iter()
            .map(|p| find(&twin_root, p).map_err(fail))
            .collect::<Result<Vec<_>, _>>()?;
        cases.push(ResolvedCase {
            id: case.id.clone(),
            rule: case.rule.clone(),
            expect: case.expect,
            places,
            twin,
        });
    }
    Ok(ResolvedKey {
        app: key.app.clone(),
        twin: key.twin.clone(),
        rules: key.rules.clone(),
        cases,
    })
}

/// Read and resolve every key in `keys` (each `*.toml`, in name order).
pub fn load_keys(keys: &Path, apps: &Path) -> Result<Vec<ResolvedKey>, ProofError> {
    let unreadable = |problem: String| ProofError::Key {
        source: keys.display().to_string(),
        problem,
    };
    let mut paths: Vec<_> = std::fs::read_dir(keys)
        .map_err(|e| unreadable(e.to_string()))?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "toml"))
        .collect();
    paths.sort();
    let mut out = Vec::new();
    for path in paths {
        let source = path.display().to_string();
        let text = std::fs::read_to_string(&path).map_err(|e| ProofError::Key {
            source: source.clone(),
            problem: e.to_string(),
        })?;
        out.push(resolve(&parse_key(&text, &source)?, apps)?);
    }
    Ok(out)
}

/// Every rule id the keys prove, with the first key rule that names it.
pub fn rules_of(keys: &[ResolvedKey]) -> BTreeMap<String, KeyRule> {
    let mut out = BTreeMap::new();
    for rule in keys.iter().flat_map(|k| &k.rules) {
        out.entry(rule.id.clone()).or_insert_with(|| rule.clone());
    }
    out
}

/// The ids a set of keys reuses: a case id or a rule listed twice with different stories or
/// ranges across keys. Each must be unique across every key, so a name in a report is one case.
pub fn clashes(keys: &[ResolvedKey]) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut cases = BTreeSet::new();
    for case in keys.iter().flat_map(|k| &k.cases) {
        if !cases.insert(case.id.as_str()) {
            out.insert(case.id.clone());
        }
    }
    let mut rules: BTreeMap<&str, &KeyRule> = BTreeMap::new();
    for rule in keys.iter().flat_map(|k| &k.rules) {
        match rules.get(rule.id.as_str()) {
            Some(seen) if *seen != rule => {
                out.insert(rule.id.clone());
            }
            Some(_) => {}
            None => {
                rules.insert(&rule.id, rule);
            }
        }
    }
    out
}

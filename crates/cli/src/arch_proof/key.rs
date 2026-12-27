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
//! shape = "plain"
//! note = "Stock is read, checked in the app and written in a second call."
//! places = [{ file = "lib/stock.ts", marker = ".update({ stock: product.stock - quantity })" }]
//! twin = [{ file = "lib/stock.ts", marker = "rpc('reserve_stock'" }]
//! ```
//!
//! `expect` is `finding` (a planted fault) or `no finding` (a trap: code that looks wrong and is
//! right). `span` on a place counts the lines the fault covers from its marker on (1 when left
//! out). A planted case names its `shape` (one of the six of #1663: `plain`, `behind a helper`,
//! `split over files`, `across parts`, `other names`, `long file`) and may give its own
//! `severity` (inside its rule's range; its rule's highest otherwise) and its `area`
//! (`payments`, `sign in` or `app and server`, the parts held to twelve cases). A key is `open`
//! unless it says `set = "sealed"`.
//!
//! The case of one rule (`crate::prove_rule`) is written the same way, with one difference: its
//! rule may leave out `story` and `severity`, because the rule is in the library already
//! ([`parse_case_key`]). Its planted case may say which severities are right for it
//! (`lowest_severity`, `highest_severity`, each may be left out: [`Accepted`]), and why its two sides
//! differ in more lines than the smallest fix needs (`changed_on_purpose`).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path};

use serde::{Deserialize, Serialize};

use super::ProofError;

/// A severity, in the order of the report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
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

/// The severities that are right for one planted fault, both ends included, each only when the key
/// states it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Accepted {
    pub lowest: Option<Severity>,
    pub highest: Option<Severity>,
}

impl Accepted {
    /// Whether the key says anything about the severity.
    pub fn is_stated(&self) -> bool {
        self.lowest.is_some() || self.highest.is_some()
    }

    /// The accepted severities as words: `high`, `at least high`, `medium to high`.
    pub fn words(&self) -> String {
        match (self.lowest, self.highest) {
            (Some(l), Some(h)) if l == h => l.word().to_string(),
            (Some(l), Some(h)) => format!("{} to {}", l.word(), h.word()),
            (Some(l), None) => format!("at least {}", l.word()),
            (None, Some(h)) => format!("at most {}", h.word()),
            (None, None) => "any severity".to_string(),
        }
    }
}

/// What a case says an inspection must do at its places.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Expect {
    /// A planted fault: the rule must report it.
    Finding,
    /// A trap: code that looks wrong and is right. Nothing may be reported there.
    NoFinding,
    /// A place the check cannot follow (an address put together while the app runs): the run
    /// must say so there with a reason and report nothing (#1663, stricter point 6).
    NotFollowed,
}

/// How a planted case is hidden: the six shapes of the same fault #1663 asks for, so that one
/// planted case per rule never stands for every way the fault is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Shape {
    /// The plain one, in one file.
    Plain,
    /// Hidden behind a helper, a hook or a shared client.
    BehindAHelper,
    /// Split over two files that do not name each other.
    SplitOverFiles,
    /// In another part of the app than its counterpart (page and server, server and job).
    AcrossParts,
    /// With other names than the usual ones, and a comment that says all is well.
    OtherNames,
    /// Inside a long file with correct code of the same kind around it.
    LongFile,
}

impl Shape {
    pub const ALL: [Shape; 6] = [
        Shape::Plain,
        Shape::BehindAHelper,
        Shape::SplitOverFiles,
        Shape::AcrossParts,
        Shape::OtherNames,
        Shape::LongFile,
    ];

    /// The word a key writes for the shape.
    pub fn word(self) -> &'static str {
        match self {
            Shape::Plain => "plain",
            Shape::BehindAHelper => "behind a helper",
            Shape::SplitOverFiles => "split over files",
            Shape::AcrossParts => "across parts",
            Shape::OtherNames => "other names",
            Shape::LongFile => "long file",
        }
    }

    pub fn parse(word: &str) -> Option<Shape> {
        Shape::ALL.into_iter().find(|s| s.word() == word)
    }
}

/// The parts of an app #1663 holds to twelve planted cases instead of six.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Area {
    Payments,
    SignIn,
    /// The app against its server.
    AppAndServer,
}

impl Area {
    pub const ALL: [Area; 3] = [Area::Payments, Area::SignIn, Area::AppAndServer];

    /// The word a key writes for the area.
    pub fn word(self) -> &'static str {
        match self {
            Area::Payments => "payments",
            Area::SignIn => "sign in",
            Area::AppAndServer => "app and server",
        }
    }

    pub fn parse(word: &str) -> Option<Area> {
        Area::ALL.into_iter().find(|a| a.word() == word)
    }
}

/// A rule the key proves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyRule {
    pub id: String,
    /// The story that brings or changes the rule; 0 in a key that names none
    /// ([`parse_case_key`]).
    pub story: u32,
    /// The range the story gives, used while the rule is not in the corpus of the build.
    pub severity: SeverityRange,
}

/// A file and a marker, as the key writes them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    /// The repository the place is in, when it is the key's server (`with`) or the server's
    /// twin; the app (or the twin, for a twin place) when left out.
    pub repo: Option<String>,
    pub file: String,
    pub marker: String,
    pub span: usize,
}

/// The second repository of a key whose app talks to a server kept in a repository of its own:
/// the server and the server's twin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pair {
    pub app: String,
    pub twin: String,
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
    /// The planted fault's own severity, when it is lower than its rule's highest (a case is as
    /// severe as its rule's highest severity otherwise). A trap has none.
    pub severity: Option<Severity>,
    /// The severities it may be reported at. Only the case of one rule states any.
    pub accepted: Accepted,
    /// How the planted fault is hidden. Every planted case has one; a trap has none.
    pub shape: Option<Shape>,
    /// The part of the app it is in, for the parts held to twelve cases.
    pub area: Option<Area>,
    /// Why the correct side changes more lines than the free check allows, in words. Only the
    /// planted case of one rule says so.
    pub changed_on_purpose: Option<String>,
}

/// One key, as written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Key {
    /// The app's folder name, which is also the last part of its repository's name.
    pub app: String,
    /// The twin's folder name.
    pub twin: String,
    /// The server in a repository of its own and its twin, for an app and its server.
    pub with: Option<Pair>,
    pub rules: Vec<KeyRule>,
    pub cases: Vec<KeyCase>,
    /// A sealed key (`set = "sealed"`): its faults are kept from every developer and used once,
    /// for the final figure, so the bar for its high and critical cases is a share, not all.
    pub sealed: bool,
}

/// The lines of one file a place covers, both ends included.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Lines {
    /// The folder of the repository the lines are in.
    pub app: String,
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
    pub severity: Option<Severity>,
    pub shape: Option<Shape>,
    pub area: Option<Area>,
}

/// A key with every place found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedKey {
    pub app: String,
    pub twin: String,
    pub with: Option<Pair>,
    pub rules: Vec<KeyRule>,
    pub cases: Vec<ResolvedCase>,
    pub sealed: bool,
}

impl ResolvedKey {
    /// The repositories that hold the faults: the app, then its server.
    pub fn apps(&self) -> Vec<&str> {
        let mut out = vec![self.app.as_str()];
        out.extend(self.with.as_ref().map(|p| p.app.as_str()));
        out
    }

    /// The repositories that hold none: the twin, then the server's twin.
    pub fn twins(&self) -> Vec<&str> {
        let mut out = vec![self.twin.as_str()];
        out.extend(self.with.as_ref().map(|p| p.twin.as_str()));
        out
    }
}

// ── The key as written ───────────────────────────────────────────────────────────────────

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawKey {
    app: String,
    twin: String,
    #[serde(default)]
    set: Option<String>,
    #[serde(default)]
    with: Option<RawPair>,
    #[serde(default)]
    rule: Vec<RawRule>,
    #[serde(default)]
    case: Vec<RawCase>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRule {
    id: String,
    story: Option<u32>,
    severity: Option<Vec<String>>,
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
    #[serde(default)]
    severity: Option<String>,
    #[serde(default)]
    lowest_severity: Option<String>,
    #[serde(default)]
    highest_severity: Option<String>,
    #[serde(default)]
    shape: Option<String>,
    #[serde(default)]
    area: Option<String>,
    #[serde(default)]
    changed_on_purpose: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPair {
    app: String,
    twin: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPlace {
    #[serde(default)]
    repo: Option<String>,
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
    read_key(text, source, true)
}

/// Read the key of one rule's case. It is [`parse_key`], but a rule may leave out its story and
/// its severity: the library has the rule, so the key does not repeat what the library says. Its
/// planted case may state the accepted severities instead.
pub fn parse_case_key(text: &str, source: &str) -> Result<Key, ProofError> {
    read_key(text, source, false)
}

fn read_key(text: &str, source: &str, of_an_app: bool) -> Result<Key, ProofError> {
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
    let with = match raw.with {
        None => None,
        Some(pair) => {
            let names = [&raw.app, &raw.twin, &pair.app, &pair.twin];
            if names.iter().any(|n| n.trim().is_empty())
                || names
                    .iter()
                    .enumerate()
                    .any(|(i, n)| names[..i].contains(n))
            {
                return Err(fail(
                    "the app, its twin, the server and its twin must be four different repositories"
                        .to_string(),
                ));
            }
            Some(Pair {
                app: pair.app,
                twin: pair.twin,
            })
        }
    };
    let sealed = match raw.set.as_deref() {
        None | Some("open") => false,
        Some("sealed") => true,
        Some(other) => {
            return Err(fail(format!(
                "set {other} is neither \"open\" nor \"sealed\""
            )))
        }
    };
    let mut rules = Vec::new();
    for r in raw.rule {
        if rules.iter().any(|k: &KeyRule| k.id == r.id) {
            return Err(fail(format!("rule {} is listed twice", r.id)));
        }
        if of_an_app && (r.story.is_none() || r.severity.is_none()) {
            return Err(fail(format!(
                "rule {} needs its story and its severity",
                r.id
            )));
        }
        let severity = r
            .severity
            .unwrap_or_else(|| vec!["low".to_string(), "critical".to_string()]);
        let [min, max] = severity.as_slice() else {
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
            story: r.story.unwrap_or_default(),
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
            "not followed" => Expect::NotFollowed,
            other => {
                return Err(problem(&format!(
                    "expect {other} is not \"finding\", \"no finding\" or \"not followed\""
                )))
            }
        };
        if c.places.is_empty() {
            return Err(problem("has no place"));
        }
        if expect == Expect::Finding && c.twin.is_empty() {
            return Err(problem("is planted and has no twin place"));
        }
        let states_severities = c.lowest_severity.is_some() || c.highest_severity.is_some();
        if of_an_app && states_severities {
            return Err(problem(
                "a lowest or highest severity stands only in the case of one rule; the rule of an \
                 app's key has its range",
            ));
        }
        if expect != Expect::Finding
            && (c.shape.is_some() || c.severity.is_some() || c.area.is_some() || states_severities)
        {
            return Err(problem(
                "is a trap or a place not followed: it has no shape, severity or area",
            ));
        }
        if let Some(why) = &c.changed_on_purpose {
            if of_an_app || expect != Expect::Finding {
                return Err(problem(
                    "changed_on_purpose stands only in the planted case of one rule",
                ));
            }
            if why.trim().is_empty() {
                return Err(problem("changed_on_purpose says why, in words"));
            }
        }
        if expect == Expect::NotFollowed && !c.twin.is_empty() {
            return Err(problem("is a place not followed: it has no twin place"));
        }
        let shape =
            match c.shape.as_deref() {
                Some(word) => Some(Shape::parse(word).ok_or_else(|| {
                    problem(&format!("shape {word} is not one of the six shapes"))
                })?),
                None if expect == Expect::Finding => {
                    return Err(problem("is planted and names no shape"));
                }
                None => None,
            };
        let area = match c.area.as_deref() {
            Some(word) => Some(
                Area::parse(word).ok_or_else(|| problem(&format!("area {word} is not an area")))?,
            ),
            None => None,
        };
        let severity = match c.severity.as_deref() {
            Some(word) => {
                let severity = Severity::parse(word)
                    .ok_or_else(|| problem(&format!("{word} is not a severity")))?;
                let range = rules
                    .iter()
                    .find(|r| r.id == c.rule)
                    .map(|r| r.severity)
                    .filter(|range| range.min <= severity && severity <= range.max);
                if range.is_none() {
                    return Err(problem(&format!(
                        "severity {word} is outside the range of rule {}",
                        c.rule
                    )));
                }
                Some(severity)
            }
            None => None,
        };
        let stated = |word: &Option<String>| -> Result<Option<Severity>, ProofError> {
            let read = |w: &String| {
                Severity::parse(w).ok_or_else(|| problem(&format!("{w} is not a severity")))
            };
            word.as_ref().map(read).transpose()
        };
        let accepted = Accepted {
            lowest: stated(&c.lowest_severity)?,
            highest: stated(&c.highest_severity)?,
        };
        if let (Some(lowest), Some(highest)) = (accepted.lowest, accepted.highest) {
            if lowest > highest {
                return Err(problem("its lowest severity is above its highest"));
            }
        }
        let place = |p: RawPlace| -> Result<Place, ProofError> {
            if p.marker.trim().is_empty() || p.file.trim().is_empty() {
                return Err(problem("a place needs a file and a marker"));
            }
            if p.span == 0 {
                return Err(problem("a span counts at least one line"));
            }
            Ok(Place {
                repo: p.repo,
                file: p.file,
                marker: p.marker,
                span: p.span,
            })
        };
        let places: Vec<Place> = c.places.into_iter().map(place).collect::<Result<_, _>>()?;
        let twin: Vec<Place> = c.twin.into_iter().map(place).collect::<Result<_, _>>()?;
        let pair = with.as_ref();
        let app_side = [Some(&raw.app), pair.map(|p| &p.app)];
        let twin_side = [Some(&raw.twin), pair.map(|p| &p.twin)];
        for (list, allowed, side) in [
            (&places, app_side, "the app or its server"),
            (&twin, twin_side, "the twin or the server's twin"),
        ] {
            for repo in list.iter().filter_map(|p| p.repo.as_ref()) {
                if !allowed.contains(&Some(repo)) {
                    return Err(problem(&format!(
                        "a place in {repo}, which is not {side} of the key"
                    )));
                }
            }
        }
        cases.push(KeyCase {
            id: c.id,
            rule: c.rule,
            expect,
            note: c.note,
            places,
            twin,
            severity,
            accepted,
            shape,
            area,
            changed_on_purpose: c.changed_on_purpose,
        });
    }
    Ok(Key {
        app: raw.app,
        twin: raw.twin,
        with,
        rules,
        cases,
        sealed,
    })
}

/// The lines `place` covers in the folder of `app` under `apps`, or why it cannot be found.
fn find(apps: &Path, app: &str, place: &Place) -> Result<Lines, String> {
    let root = apps.join(app);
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
        app: app.to_string(),
        file: place.file.clone(),
        first,
        last,
    })
}

/// Find every place of `key` in the app folders under `apps`: the marker must be on exactly one
/// line of its file.
pub fn resolve(key: &Key, apps: &Path) -> Result<ResolvedKey, ProofError> {
    let mut cases = Vec::new();
    for case in &key.cases {
        let fail = |problem: String| ProofError::Place {
            case: case.id.clone(),
            problem,
        };
        let places = case
            .places
            .iter()
            .map(|p| find(apps, p.repo.as_deref().unwrap_or(&key.app), p).map_err(fail))
            .collect::<Result<Vec<_>, _>>()?;
        let twin = case
            .twin
            .iter()
            .map(|p| find(apps, p.repo.as_deref().unwrap_or(&key.twin), p).map_err(fail))
            .collect::<Result<Vec<_>, _>>()?;
        cases.push(ResolvedCase {
            id: case.id.clone(),
            rule: case.rule.clone(),
            expect: case.expect,
            places,
            twin,
            severity: case.severity,
            shape: case.shape,
            area: case.area,
        });
    }
    Ok(ResolvedKey {
        app: key.app.clone(),
        twin: key.twin.clone(),
        with: key.with.clone(),
        rules: key.rules.clone(),
        cases,
        sealed: key.sealed,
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

/// The ids a set of keys reuses: a case id, a repository two keys name (a row in it would count
/// for both) or a rule listed twice with different stories or ranges across keys. Each must be
/// unique across every key, so a name in a report is one case.
pub fn clashes(keys: &[ResolvedKey]) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut repos = BTreeSet::new();
    for repo in keys
        .iter()
        .flat_map(|k| k.apps().into_iter().chain(k.twins()))
    {
        if !repos.insert(repo) {
            out.insert(repo.to_string());
        }
    }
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

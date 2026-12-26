//! The gate's framework wording check, `framework_claim_words` (#487, in the text style family):
//! no file a client receives implies the client is compliant or certified with a framework.
//!
//! The contract itself (the two word lists, the allowlist of published names, what "near a
//! framework" means) lives once in the rules crate, `camerata_rules::framework_claim_hits`; the
//! corpus test holds mapping text to it at build time and this check holds the package to it at
//! export. Like the text style check it walks every string of every member rather than a list of
//! named fields: the PDF's text, every workbook cell, sheet name, header and footer, every CSV cell,
//! every JSON string and key, and any other member (the README) as text.
//!
//! Three kinds of text are not wording, so a hit inside them is not a hit:
//! - the client's own code, quoted verbatim (the `snippet` and `Code seen` fields, the same rule
//!   the text style check follows, [`super::text_style::is_verbatim_code`]);
//! - identifiers, in a field that holds ids ([`is_identifier_field`]): a stored key such as the
//!   category id `cat:arch-conformance` is not a sentence, and renaming it would orphan the
//!   decisions filed under it; and, wherever it stands, a whole occurrence of a bundled rule id
//!   or of a category id of ours ([`KNOWN_CATEGORIES`]), which group names and ids are built from;
//! - the client's own names, read from the package's `json/inspection.json`: the client's name,
//!   its repository names and refs, the paths of its files and the dependency packages a row names
//!   ([`OWNED_KEYS`]). A repository with a `compliance/` folder or a client called "Compliance
//!   Partners Ltd" is not a claim the package makes. A hit is excused only inside a whole
//!   occurrence of such a name, compared with white space removed so a path the PDF wraps over two
//!   lines still matches.
//!
//! The registry the contract reads ships compiled in ([`FrameworkRegistry::bundled`]). If it does
//! not parse, the check cannot tell whether a sentence names a framework, so it refuses the
//! package rather than pass it unchecked.

use std::collections::BTreeMap;

use camerata_api_types::edits::KNOWN_CATEGORIES;
use camerata_api_types::package_paths::INSPECTION_JSON;
use camerata_rules::{ClaimHit, FrameworkRegistry};
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::archive::{xlsx_cells, xlsx_header_footers, xlsx_sheet_names, xlsx_strings};
use super::report::Problem;
use super::sweeps::{Member, Sweep, Sweeps};
use super::text_style::{is_verbatim_code, PdfText};

/// The most problems one member reports per contract word; the rest are counted in one line.
const PER_FILE_CAP: usize = 5;

/// Whether a field (a JSON key, a CSV column or a workbook header) holds identifiers, not wording:
/// `id`, `parent`, `group_path`, a key ending `_id` or `_ids`, a header ending " id" or " ids"
/// (the workbook's "Technical (ids for tooling)" columns). An id such as `cat:arch-conformance`
/// names a stored key that decisions are filed under; it is not a sentence the package says.
pub fn is_identifier_field(name: &str) -> bool {
    let name = name.trim().to_ascii_lowercase();
    matches!(name.as_str(), "id" | "ids" | "parent" | "group_path")
        || name.ends_with("_id")
        || name.ends_with("_ids")
        || name.ends_with(" id")
        || name.ends_with(" ids")
}

/// The `json/inspection.json` keys whose string values (or arrays of strings) are the client's own
/// names rather than our wording.
pub const OWNED_KEYS: &[&str] = &[
    "client_name",
    "repos",
    "repo",
    "path",
    "file",
    "snippet",
    "place_subject",
    "audited_refs",
    "ref",
    "branch",
];

/// A client's own name that is only a contract word ([`ClaimContext::bare`]).
#[derive(Debug, Clone)]
struct BareName {
    /// The name as the package's JSON holds it.
    name: String,
    /// The name with white space removed, as it is compared.
    squeezed: String,
    /// Whether the name is the client's name, which the operator sets in the app; the other
    /// names (repositories, branches, files, packages) are the client's own and cannot be renamed.
    client: bool,
}

/// The CSV and workbook column headers whose cells hold the client's own names (a repository, a
/// file, a branch), not wording: a name that is only a contract word is excused under them.
/// Compared with case ignored (the findings CSV's header is `repo`).
pub const NAME_HEADERS: &[&str] = &["repo", "repository", "file", "path", "branch"];

/// Whether a CSV or workbook column header names a column of the client's own names.
fn is_name_header(header: &str) -> bool {
    NAME_HEADERS.contains(&header.trim().to_ascii_lowercase().as_str())
}

/// The ticket file's Labels column ([`crate::xlsx_export::tickets::TICKET_HEADERS`]).
pub(crate) const TICKET_LABELS_HEADER: &str = "Labels";

/// What the check reads every text against: the registry, and the client's own names.
pub struct ClaimContext {
    registry: Result<FrameworkRegistry, String>,
    /// The client's own names that hold a contract word and more besides (`compliance-service`,
    /// "Compliance Partners Ltd"), with white space removed: a hit inside a whole occurrence of
    /// one is excused wherever it is.
    owned: Vec<String>,
    /// The client's own names that are only a contract word (a repository called `compliance`).
    /// Such a name excuses nothing in prose, where it reads as the claim itself: a hit it covers
    /// is excused in a name field ([`Unit::name_field`]) and, in prose, only where the name is
    /// written in code form (`` `compliance` ``). Anywhere else the refusal names it and says
    /// how to fix it (PO ruling on #487).
    bare: Vec<BareName>,
    /// The rule ids of the bundled corpus that hold a contract word (`ORCH-CONFORMANCE-1`): an
    /// id is an identifier, not wording, so a hit inside a whole occurrence of one is excused
    /// (PO ruling on #487: whole occurrences on word boundaries, matched exactly).
    rule_ids: Vec<String>,
    /// The category ids of [`KNOWN_CATEGORIES`] that hold a contract word (`arch-conformance`):
    /// identifiers as much as a rule id is, matched the same way. A group's id and name are built
    /// from them (`sub:ai/arch-conformance/2`, "Model-named: arch-conformance"). The words
    /// themselves ("Arch conformance") are still read.
    category_ids: Vec<&'static str>,
    /// The digest of everything above that an answer can depend on: the registry and every name
    /// given, excused or not ([`Self::against`]).
    digest: String,
}

/// The digest of `before` followed by `more`.
fn digest_of(before: &str, more: &impl std::fmt::Debug) -> String {
    format!("{:x}", Sha256::digest(format!("{before}{more:?}")))
}

impl ClaimContext {
    /// The context for `owned` names, against the bundled registry.
    pub fn new(owned: &[String]) -> Self {
        Self::with_registry(
            FrameworkRegistry::bundled().map_err(|e| e.to_string()),
            owned,
        )
    }

    /// The context for `owned` names against `registry`, or against a registry that could not be
    /// read (every check then refuses).
    pub fn with_registry(registry: Result<FrameworkRegistry, String>, owned: &[String]) -> Self {
        let (mut kept, mut bare) = (Vec::new(), Vec::new());
        if let Ok(reg) = &registry {
            for name in owned {
                let squeezed = squeeze(name);
                if squeezed.is_empty() || !holds_a_contract_word(name, reg) {
                    continue;
                }
                if is_only_contract_words(name, reg) {
                    bare.push(BareName {
                        name: name.clone(),
                        squeezed,
                        client: false,
                    });
                } else {
                    kept.push(squeezed);
                }
            }
        }
        // A compiled-in lock that does not parse excuses no id: every hit stays refused.
        let rule_ids = match (&registry, camerata_rules::bundled_rule_ids()) {
            (Ok(reg), Ok(ids)) => ids
                .iter()
                .filter(|id| holds_a_contract_word(id, reg))
                .cloned()
                .collect(),
            _ => Vec::new(),
        };
        let category_ids = match &registry {
            Ok(reg) => KNOWN_CATEGORIES
                .into_iter()
                .filter(|id| holds_a_contract_word(id, reg))
                .collect(),
            Err(_) => Vec::new(),
        };
        let digest = digest_of("", &(&registry, owned));
        Self {
            digest,
            registry,
            owned: kept,
            bare,
            rule_ids,
            category_ids,
        }
    }

    /// The same context, knowing which of its names are the client's name (`client_name`): the
    /// operator sets that one in the app, so its refusal says to change it there.
    pub fn naming_the_client(mut self, client_names: &[String]) -> Self {
        self.digest = digest_of(&self.digest, &client_names);
        for bare in &mut self.bare {
            bare.client = client_names.iter().any(|c| squeeze(c) == bare.squeezed);
        }
        self
    }

    /// The same context, with the texts the reviewer accepted as they are: a hit inside a whole
    /// occurrence of one is excused, wherever a file prints it.
    pub fn accepting(mut self, texts: &[String]) -> Self {
        if texts.is_empty() {
            return self;
        }
        self.digest = digest_of(&self.digest, &texts);
        self.owned
            .extend(texts.iter().map(|t| squeeze(t)).filter(|t| !t.is_empty()));
        self
    }

    /// The context for a package's members: the client's own names come from its
    /// `json/inspection.json`.
    pub fn for_archive(entries: &BTreeMap<String, Vec<u8>>) -> Self {
        let owned = entries
            .get(INSPECTION_JSON)
            .and_then(|b| serde_json::from_slice::<Value>(b).ok())
            .map(|doc| (owned_names(&doc), client_names(&doc)))
            .unwrap_or_default();
        Self::new(&owned.0).naming_the_client(&owned.1)
    }

    /// What a file is held against, for [`Sweeps::of`]: an answer found with this context stands
    /// only for a context made from the same registry and the same names. The rule ids and the
    /// category ids are compiled in.
    pub(super) fn against(&self) -> &str {
        &self.digest
    }

    /// The hits of `text` that no rule id, category id or name of the client's excuses, each with the
    /// bare name ([`Self::bare`]) that covers it in prose, if one does. `name_field` says the text
    /// is a name field, where a bare name excuses its hit.
    fn hits(&self, text: &str, name_field: bool) -> Vec<(ClaimHit, Option<&BareName>)> {
        let Ok(registry) = &self.registry else {
            return Vec::new();
        };
        let ids: Vec<&str> = self
            .rule_ids
            .iter()
            .map(String::as_str)
            .chain(self.category_ids.iter().copied())
            .collect();
        let hits = camerata_rules::framework_claim_hits_outside_rule_ids(text, registry, &ids);
        if hits.is_empty() || (self.owned.is_empty() && self.bare.is_empty()) {
            return hits.into_iter().map(|h| (h, None)).collect();
        }
        let within = |ranges: &[(usize, usize)], h: &ClaimHit| {
            ranges.iter().any(|&(a, b)| a <= h.start && h.end <= b)
        };
        let owned = owned_ranges(text, &self.owned);
        let code = camerata_rules::inline_code_ranges(text);
        let mut out = Vec::new();
        for hit in hits {
            if within(&owned, &hit) {
                continue;
            }
            let covering = self.bare.iter().find(|bare| {
                within(
                    &owned_ranges(text, std::slice::from_ref(&bare.squeezed)),
                    &hit,
                )
            });
            match covering {
                // A name field, or a text that is the name and nothing else (a workbook cell
                // naming the repository): a name, not a sentence.
                Some(bare) if name_field || squeeze(text) == bare.squeezed => {}
                // In prose, only the whole name in code form: `compliance`, not `compliance rules`.
                Some(bare)
                    if code.iter().any(|&(a, b)| {
                        squeeze(&text[a..b]) == bare.squeezed && within(&[(a, b)], &hit)
                    }) => {}
                covering => out.push((hit, covering)),
            }
        }
        out
    }

    /// The first word of `text` the check reports, as the text writes it. For the texts of a
    /// report before a package is built from them ([`crate::client_wording`]).
    pub(crate) fn first_word(&self, text: &str) -> Option<String> {
        self.hits(text, false)
            .into_iter()
            .next()
            .map(|(h, _)| h.found)
    }

    /// A ticket file's Labels cell less every label that is a rule id of [`Self::rule_ids`] in
    /// the form the ticket writer gives it (the id in lower case): such a label is that rule's
    /// tag, an identifier. Every other label (the category words) is kept and read.
    fn without_rule_id_labels(&self, cell: &str) -> String {
        cell.split(',')
            .filter(|label| {
                !self
                    .rule_ids
                    .iter()
                    .any(|id| label.trim() == id.to_ascii_lowercase())
            })
            .collect::<Vec<_>>()
            .join(",")
    }

    /// The problem that stands for the whole check when the registry cannot be read.
    fn unreadable_registry(&self) -> Option<Problem> {
        self.registry.as_ref().err().map(|e| {
            Problem::new(
                "(package)",
                "framework registry",
                format!(
                    "the framework registry could not be read, so the package could not be \
                     checked against the framework wording contract ({e})"
                ),
                None,
            )
        })
    }
}

/// Whether `name` holds any word of either contract list, read as text about a framework so the
/// second list counts too.
fn holds_a_contract_word(name: &str, registry: &FrameworkRegistry) -> bool {
    !camerata_rules::framework_claim_hits_about(name, registry, "a framework").is_empty()
}

/// Whether every letter and digit of `name` sits inside a contract word hit: the name is only a
/// contract word (`compliance`, `Certified`, `compliance/`), with nothing of its own to tell it
/// from the claim when it stands in a sentence.
fn is_only_contract_words(name: &str, registry: &FrameworkRegistry) -> bool {
    let hits = camerata_rules::framework_claim_hits_about(name, registry, "a framework");
    name.char_indices()
        .filter(|(_, c)| c.is_alphanumeric())
        .all(|(at, _)| hits.iter().any(|h| h.start <= at && at < h.end))
}

/// `text` with every white space character removed.
fn squeeze(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace()).collect()
}

/// The byte ranges of `text` that an occurrence of one of `owned` (already squeezed) covers, the
/// comparison made with white space removed from `text` too.
fn owned_ranges(text: &str, owned: &[String]) -> Vec<(usize, usize)> {
    let mut squeezed = String::new();
    let mut origin: Vec<usize> = Vec::new();
    for (at, c) in text.char_indices() {
        if !c.is_whitespace() {
            squeezed.push(c);
            origin.extend(std::iter::repeat_n(at, c.len_utf8()));
        }
    }
    let mut ranges = Vec::new();
    for name in owned {
        for (at, m) in squeezed.match_indices(name.as_str()) {
            let start = origin[at];
            let last = origin[at + m.len() - 1];
            let end = last + text[last..].chars().next().map_or(0, char::len_utf8);
            ranges.push((start, end));
        }
    }
    ranges
}

/// The [`OWNED_KEYS`] that hold a path of the client's: its folders are its names too.
const PATH_KEYS: &[&str] = &["path", "file"];

/// Every folder of `path`, outermost first: `src` and `src/compliance` for
/// `src/compliance/session_handler.rs`. The package shows a place by its folder too ("src/compliance
/// (1)" on the Fix plan sheet and in the PDF's folder patterns).
pub(crate) fn folders_of(path: &str) -> Vec<String> {
    path.match_indices('/')
        .map(|(at, _)| path[..at].to_string())
        .filter(|folder| !folder.trim().is_empty())
        .collect()
}

/// Every string in `doc` held under one of [`OWNED_KEYS`], at any depth, and every folder of the
/// paths among them ([`folders_of`]).
pub fn owned_names(doc: &Value) -> Vec<String> {
    fn strings(value: &Value, out: &mut Vec<String>) {
        match value {
            Value::String(s) => out.push(s.clone()),
            Value::Array(items) => items.iter().for_each(|v| strings(v, out)),
            Value::Object(map) => map.values().for_each(|v| strings(v, out)),
            _ => {}
        }
    }
    fn walk(value: &Value, out: &mut Vec<String>) {
        match value {
            Value::Object(map) => {
                for (key, item) in map {
                    if OWNED_KEYS.contains(&key.as_str()) {
                        let from = out.len();
                        strings(item, out);
                        if PATH_KEYS.contains(&key.as_str()) {
                            let folders: Vec<String> =
                                out[from..].iter().flat_map(|p| folders_of(p)).collect();
                            out.extend(folders);
                        }
                    } else {
                        walk(item, out);
                    }
                }
            }
            Value::Array(items) => items.iter().for_each(|v| walk(v, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    walk(doc, &mut out);
    out.sort();
    out.dedup();
    out
}

/// Every string in `doc` held under `client_name`, at any depth: the client's name the operator
/// set in the app.
pub fn client_names(doc: &Value) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![doc];
    while let Some(value) = stack.pop() {
        match value {
            Value::Object(map) => {
                for (key, item) in map {
                    match (key.as_str(), item) {
                        ("client_name", Value::String(name)) => out.push(name.clone()),
                        _ => stack.push(item),
                    }
                }
            }
            Value::Array(items) => stack.extend(items),
            _ => {}
        }
    }
    out.sort();
    out.dedup();
    out
}

/// The client's own names in each of `documents` (JSON bytes; one that does not parse gives none).
pub fn owned_names_of(documents: &[&[u8]]) -> Vec<String> {
    let mut out: Vec<String> = documents
        .iter()
        .filter_map(|bytes| serde_json::from_slice::<Value>(bytes).ok())
        .flat_map(|doc| owned_names(&doc))
        .collect();
    out.sort();
    out.dedup();
    out
}

/// One text the check reads, with where it is.
struct Unit {
    location: String,
    text: String,
    /// Whether the location gets the line number of each hit (a plain text member).
    with_line: bool,
    /// Whether the text is a name field: a JSON string under one of [`OWNED_KEYS`], or a CSV or
    /// workbook cell under one of [`NAME_HEADERS`]. A name that is only a contract word is
    /// excused there and nowhere else in plain form.
    name_field: bool,
}

/// About forty characters either side of the hit, on one line.
fn context_around(text: &str, start: usize, end: usize) -> String {
    let from = text[..start]
        .char_indices()
        .rev()
        .nth(39)
        .map_or(0, |(i, _)| i);
    let to = text[end..]
        .char_indices()
        .nth(40)
        .map_or(text.len(), |(i, _)| end + i);
    text[from..to]
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// The problems of one member's units: the first [`PER_FILE_CAP`] hits of each contract word,
/// then one line counting the rest.
fn problems_of(file: &str, units: &[Unit], ctx: &ClaimContext) -> Vec<Problem> {
    let mut problems = Vec::new();
    let mut seen: BTreeMap<&'static str, usize> = BTreeMap::new();
    for unit in units {
        for (hit, bare) in ctx.hits(&unit.text, unit.name_field) {
            let n = seen.entry(hit.listed).or_insert(0);
            *n += 1;
            if *n > PER_FILE_CAP {
                continue;
            }
            let location = if unit.with_line {
                let line = unit.text[..hit.start].matches('\n').count() + 1;
                if unit.location.is_empty() {
                    format!("line {line}")
                } else {
                    format!("{}, line {line}", unit.location)
                }
            } else {
                unit.location.clone()
            };
            let mut why = format!(
                "{} in a client file; the package never implies that a client is compliant or \
                 certified with a framework (the framework wording contract)",
                hit.describe()
            );
            if let Some(bare) = bare {
                why.push_str(&bare_name_remedy(bare));
            }
            problems.push(Problem::new(
                file,
                location,
                why,
                Some(context_around(&unit.text, hit.start, hit.end)),
            ));
        }
    }
    for (word, total) in seen {
        if total > PER_FILE_CAP {
            problems.push(Problem::new(
                file,
                "(the rest of the file)",
                format!(
                    "{} more forms of {word:?} in the same file, {total} in all",
                    total - PER_FILE_CAP
                ),
                None,
            ));
        }
    }
    problems
}

/// What a refusal adds when the word is the client's own name that is only a contract word,
/// standing in prose: which name it is, why it is not excused there, and how to fix it.
fn bare_name_remedy(bare: &BareName) -> String {
    let name = &bare.name;
    let what = if bare.client {
        "the client's name"
    } else {
        "the client's own name"
    };
    let kind = if bare.client {
        ""
    } else {
        " (a repository, branch, file or package name)"
    };
    let fix = if bare.client {
        format!(
            "give the client's fuller name in the inspection's settings (Client name), for \
             example \"{name} Ltd\", and export again"
        )
    } else {
        format!(
            "if you wrote the sentence (an operator note or an edited finding), write the name in \
             code form, `{name}`, and export again. If the package wrote it, the app cannot \
             change it: report this refusal with the file and place above, so the package writes \
             the name in code form"
        )
    };
    format!(
        ". Here the word is {what} {name:?}{kind}, which is only a contract word: a name like \
         that is excused in name fields, not in a sentence, where it reads as the claim. To fix \
         it, {fix}"
    )
}

/// A plain text member (the README, any member that is not a PDF, workbook, CSV or JSON).
pub fn text_problems(file: &str, text: &str, ctx: &ClaimContext) -> Vec<Problem> {
    let units = [Unit {
        location: String::new(),
        text: text.to_string(),
        with_line: true,
        name_field: false,
    }];
    problems_of(file, &units, ctx)
}

/// Every string and key of `value`, located from `path`. A string under one of [`OWNED_KEYS`], at
/// any depth below it, is a name field (`name_field` says the caller is already below one).
fn json_units(path: &str, value: &Value, name_field: bool, out: &mut Vec<Unit>) {
    match value {
        Value::String(s) => out.push(Unit {
            location: path.to_string(),
            text: s.clone(),
            with_line: false,
            name_field,
        }),
        Value::Array(items) => {
            for (i, item) in items.iter().enumerate() {
                json_units(&format!("{path}[{i}]"), item, name_field, out);
            }
        }
        Value::Object(map) => {
            for (key, item) in map {
                out.push(Unit {
                    location: format!("{path}.{key} (key)"),
                    text: key.clone(),
                    with_line: false,
                    name_field: false,
                });
                if !is_verbatim_code(key) && !is_identifier_field(key) {
                    let under = name_field || OWNED_KEYS.contains(&key.as_str());
                    json_units(&format!("{path}.{key}"), item, under, out);
                }
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}

/// A JSON member's bytes: every string and key, located by JSON path. A member that does not parse
/// is read as text, so an unparseable file is never a way around the check.
pub fn json_bytes_problems(file: &str, bytes: &[u8], ctx: &ClaimContext) -> Vec<Problem> {
    match serde_json::from_slice::<Value>(bytes) {
        Ok(value) => {
            let mut units = Vec::new();
            json_units("$", &value, false, &mut units);
            problems_of(file, &units, ctx)
        }
        Err(_) => text_problems(file, &String::from_utf8_lossy(bytes), ctx),
    }
}

/// A CSV member's bytes: every header and every cell, located by row and column name.
pub fn csv_problems(file: &str, bytes: &[u8], ctx: &ClaimContext) -> Vec<Problem> {
    let mut reader = csv::ReaderBuilder::new().flexible(true).from_reader(bytes);
    let Ok(headers) = reader.headers().cloned() else {
        return text_problems(file, &String::from_utf8_lossy(bytes), ctx);
    };
    let mut units: Vec<Unit> = headers
        .iter()
        .enumerate()
        .map(|(c, header)| Unit {
            location: format!("header, column {}", c + 1),
            text: header.to_string(),
            with_line: false,
            name_field: false,
        })
        .collect();
    for (i, record) in reader.records().enumerate() {
        let Ok(record) = record else {
            return text_problems(file, &String::from_utf8_lossy(bytes), ctx);
        };
        for (c, cell) in record.iter().enumerate() {
            let column = headers.get(c).unwrap_or("?");
            if is_verbatim_code(column) || is_identifier_field(column) {
                continue;
            }
            let at = format!("row {}, column {column:?}", i + 1);
            let cell = if column == TICKET_LABELS_HEADER {
                ctx.without_rule_id_labels(cell)
            } else {
                cell.to_string()
            };
            let cell = cell.as_str();
            let trimmed = cell.trim_start();
            let nested = (trimmed.starts_with('[') || trimmed.starts_with('{'))
                .then(|| serde_json::from_str::<Value>(cell).ok())
                .flatten();
            match nested {
                Some(value) => json_units(&at, &value, false, &mut units),
                None => units.push(Unit {
                    location: at,
                    text: cell.to_string(),
                    with_line: false,
                    name_field: is_name_header(column),
                }),
            }
        }
    }
    problems_of(file, &units, ctx)
}

/// A workbook: every cell (located by sheet and cell reference, the client's quoted code under a
/// `Snippet` or `Code seen` header left out), every sheet name, header and footer, and any shared
/// string no cell points at.
pub fn xlsx_problems(file: &str, bytes: &[u8], ctx: &ClaimContext) -> Vec<Problem> {
    let mut units = Vec::new();
    let mut unreadable = Vec::new();
    let mut read: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    match xlsx_cells(bytes) {
        Ok(cells) => {
            const HEADER_ROWS: usize = 3;
            let header_cells: Vec<_> = cells
                .iter()
                .filter(|c| {
                    c.row < HEADER_ROWS
                        && (is_verbatim_code(&c.text) || is_identifier_field(&c.text))
                })
                .map(|c| (c.sheet.clone(), c.col, c.row))
                .collect();
            let name_headers: Vec<_> = cells
                .iter()
                .filter(|c| c.row < HEADER_ROWS && is_name_header(&c.text))
                .map(|c| (c.sheet.clone(), c.col, c.row))
                .collect();
            for cell in cells {
                read.insert(cell.text.clone());
                if header_cells.iter().any(|(sheet, col, row)| {
                    *sheet == cell.sheet && *col == cell.col && cell.row > *row
                }) {
                    continue;
                }
                let name_field = name_headers.iter().any(|(sheet, col, row)| {
                    *sheet == cell.sheet && *col == cell.col && cell.row > *row
                });
                units.push(Unit {
                    location: format!("sheet {:?} cell {}", cell.sheet, cell.reference),
                    text: cell.text,
                    with_line: false,
                    name_field,
                });
            }
        }
        Err(e) => unreadable.push(e),
    }
    match xlsx_sheet_names(bytes) {
        Ok(names) => units.extend(names.into_iter().map(|name| Unit {
            location: format!("sheet name {name:?}"),
            text: name,
            with_line: false,
            name_field: false,
        })),
        Err(e) => unreadable.push(e),
    }
    match xlsx_header_footers(bytes) {
        Ok(parts) => {
            for hf in parts {
                for text in hf.sections() {
                    units.push(Unit {
                        location: format!("sheet {:?} {}", hf.sheet, hf.part),
                        text: text.to_string(),
                        with_line: false,
                        name_field: false,
                    });
                }
            }
        }
        Err(e) => unreadable.push(e),
    }
    if let Ok(strings) = xlsx_strings(bytes) {
        for (i, text) in strings.into_iter().enumerate() {
            if !read.contains(&text) {
                units.push(Unit {
                    location: format!("shared string #{i}"),
                    text,
                    with_line: false,
                    name_field: false,
                });
            }
        }
    }
    let mut problems = problems_of(file, &units, ctx);
    for e in unreadable {
        problems.push(Problem::new(
            file,
            "workbook",
            format!("the workbook could not be read for the framework wording check: {e}"),
            None,
        ));
    }
    problems
}

/// A compiled PDF's text, located by page. A real PDF whose text cannot be read is a problem: the
/// export fails closed.
pub fn pdf_problems_of(file: &str, read: &PdfText, ctx: &ClaimContext) -> Vec<Problem> {
    match read {
        PdfText::NotJudged => Vec::new(),
        PdfText::Unreadable(why) => vec![Problem::new(
            file,
            "PDF text",
            format!(
                "the PDF's text could not be read, so it could not be checked against the \
                 framework wording contract ({why})"
            ),
            None,
        )],
        PdfText::Pages(pages) => {
            let units: Vec<Unit> = pages
                .iter()
                .enumerate()
                .map(|(i, page)| Unit {
                    location: format!("page {}", i + 1),
                    text: page.clone(),
                    with_line: false,
                    name_field: false,
                })
                .collect();
            problems_of(file, &units, ctx)
        }
    }
}

/// Every member of the archive, each read once per package for the same names
/// ([`super::sweeps`]), against `ctx`: the client's own names the archive's `json/inspection.json`
/// lists ([`ClaimContext::for_archive`]). `pdf_text` is the PDF's text when the caller already
/// extracted it; otherwise `pdf_pages` holds each PDF member's text as the archive pass read it.
pub(super) fn archive_problems(
    members: &[Member<'_>],
    pdf_text: Option<&str>,
    pdf_pages: &BTreeMap<String, PdfText>,
    ctx: &ClaimContext,
    sweeps: &Sweeps,
) -> Vec<Problem> {
    if let Some(problem) = ctx.unreadable_registry() {
        return vec![problem];
    }
    members
        .iter()
        .flat_map(|member| {
            sweeps.of(Sweep::FrameworkClaims, member, ctx.against(), || {
                member_problems(member.name, member.bytes, pdf_text, pdf_pages, ctx)
            })
        })
        .collect()
}

/// One member, by kind, and its name.
fn member_problems(
    name: &str,
    bytes: &[u8],
    pdf_text: Option<&str>,
    pdf_pages: &BTreeMap<String, PdfText>,
    ctx: &ClaimContext,
) -> Vec<Problem> {
    let mut problems = text_problems("(archive member name)", name, ctx);
    problems.extend(if name.ends_with(".xlsx") {
        xlsx_problems(name, bytes, ctx)
    } else if name.ends_with(".json") {
        json_bytes_problems(name, bytes, ctx)
    } else if name.ends_with(".csv") {
        csv_problems(name, bytes, ctx)
    } else if name.ends_with(".pdf") {
        match (pdf_text, pdf_pages.get(name)) {
            (Some(text), _) => text_problems(name, text, ctx),
            (None, Some(read)) => pdf_problems_of(name, read, ctx),
            (None, None) => pdf_problems_of(name, &super::text_style::pdf_text(bytes), ctx),
        }
    } else {
        text_problems(name, &String::from_utf8_lossy(bytes), ctx)
    });
    problems
}

/// The PDF's data (`data.json`, every client-visible dynamic string of the PDF), against the
/// client's own names `owned`.
pub fn pdf_data_problems(data_json: &str, owned: &[String]) -> Vec<Problem> {
    data_problems(data_json, &data_context(data_json, owned, &[]))
}

/// [`pdf_data_problems`] for the PDF's data as a pass of the gate read it, read once per package
/// for the same names ([`super::sweeps`]).
pub(super) fn sweep_pdf_data(
    data: &Member<'_>,
    data_json: &str,
    owned: &[String],
    accepted: &[String],
    sweeps: &Sweeps,
) -> Vec<Problem> {
    let ctx = data_context(data_json, owned, accepted);
    sweeps.of(Sweep::FrameworkClaims, data, ctx.against(), || {
        data_problems(data_json, &ctx)
    })
}

fn data_context(data_json: &str, owned: &[String], accepted: &[String]) -> ClaimContext {
    let clients = serde_json::from_str::<Value>(data_json)
        .map(|doc| client_names(&doc))
        .unwrap_or_default();
    ClaimContext::new(owned)
        .naming_the_client(&clients)
        .accepting(accepted)
}

fn data_problems(data_json: &str, ctx: &ClaimContext) -> Vec<Problem> {
    if let Some(problem) = ctx.unreadable_registry() {
        return vec![problem];
    }
    json_bytes_problems("PDF data (data.json)", data_json.as_bytes(), ctx)
}

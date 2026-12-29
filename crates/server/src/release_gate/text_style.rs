//! The gate's text-style check: no em dash, no en dash and no multiplication sign in any file a
//! client receives ([`crate::client_text::BANNED`]), no word that means something inside Camerata
//! only ([`crate::client_text::EngineWord`]) and no markdown in a text cell.
//!
//! Like the secrets check it walks every string of every member rather than a list of named
//! fields, so a field added tomorrow is covered the day it exists: the PDF's text, every workbook
//! string (cells, shared strings, sheet names, headers and footers), every CSV cell, every JSON
//! string and key, and any other member (the README, the manifest) line by line. The producers
//! normalise their own text; this check is what stops one that does not.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Display;

use serde_json::Value;

use super::archive::{cells_of, header_footers_of, sheet_names_of, strings_of, XlsxCell};
use super::at::At;
use super::reading::{csv_of, json_of, nothing_in, Search};
use super::report::Problem;
use super::sweeps::{Member, Sweep, Sweeps};
use crate::client_text::{banned_name, is_banned, ClientPaths, EngineWord};

/// The most problems one member reports per kind of character. A member with hundreds of hits
/// reports the first few and the count, so the refusal stays readable.
const PER_FILE_CAP: usize = 5;

/// What a hit is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    /// One of the [`crate::client_text::BANNED`] characters.
    Character(char),
    /// A problem in a whole file printed as a line number: `line 0`, or `path:0`.
    LineZero,
    /// A word that means something inside Camerata only.
    Engine(EngineWord),
    /// Backticks around code, in a text that is printed as it is.
    CodeMark,
}

/// One hit before it becomes a [`Problem`].
struct Hit {
    location: String,
    kind: Kind,
    context: String,
}

/// About forty characters either side of `at`, on one line, so the reader can find the place.
fn context_around(text: &str, at: usize) -> String {
    let start = text[..at]
        .char_indices()
        .rev()
        .nth(39)
        .map_or(0, |(i, _)| i);
    let end = text[at..]
        .char_indices()
        .nth(41)
        .map_or(text.len(), |(i, _)| at + i);
    text[start..end]
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Where in `text` a whole-file problem is printed as a line number: `line 0` (and no more digits
/// after it) or a path ending in `:0` ([`crate::client_text::whole_file_places`]).
fn line_zero_offsets(text: &str) -> Vec<usize> {
    let bytes = text.as_bytes();
    let mut at = Vec::new();
    let mut from = 0;
    while let Some(found) = text[from..].find("line 0") {
        let i = from + found;
        let after = bytes.get(i + 6);
        let before = i.checked_sub(1).and_then(|k| bytes.get(k));
        if !after.is_some_and(|c| c.is_ascii_alphanumeric())
            && !before.is_some_and(|c| c.is_ascii_alphanumeric())
        {
            at.push(i);
        }
        from = i + 6;
    }
    at.extend(
        crate::client_text::whole_file_colons(text)
            .into_iter()
            .map(|colon| colon - 1),
    );
    at
}

/// The hits of `text`, located by `location`; `with_line` adds the line number.
///
/// A text with none is searched once in a pass of the gate, however many files it stands in. The
/// client's `names` differ from file to file and only ever excuse a word, so what is remembered is
/// that the text holds nothing to excuse: a text with a word is searched with the names each time.
fn hits_in(
    location: &dyn Display,
    text: &str,
    with_line: bool,
    names: &ClientPaths,
    out: &mut Vec<Hit>,
) {
    let mut found = Vec::new();
    if nothing_in(Search::Style, text, || {
        search(
            location,
            text,
            with_line,
            &ClientPaths::default(),
            &mut found,
        );
        found.is_empty()
    }) {
        return;
    }
    if names.is_empty() {
        out.append(&mut found);
    } else {
        search(location, text, with_line, names, out);
    }
}

fn search(
    location: &dyn Display,
    text: &str,
    with_line: bool,
    names: &ClientPaths,
    out: &mut Vec<Hit>,
) {
    let placed = |at: usize| {
        let line = text[..at].matches('\n').count() + 1;
        let location = location.to_string();
        if with_line {
            if location.is_empty() {
                format!("line {line}")
            } else {
                format!("{location}, line {line}")
            }
        } else {
            location
        }
    };
    for (at, character) in crate::client_text::banned_in(text) {
        out.push(Hit {
            location: placed(at),
            kind: Kind::Character(character),
            context: context_around(text, at),
        });
    }
    for at in line_zero_offsets(text) {
        out.push(Hit {
            location: placed(at),
            kind: Kind::LineZero,
            context: context_around(text, at),
        });
    }
    for (at, word) in crate::client_text::engine_words_in(text, names) {
        out.push(Hit {
            location: placed(at),
            kind: Kind::Engine(word),
            context: context_around(text, at),
        });
    }
}

/// [`hits_in`] for a cell or a JSON string, which nothing sets: backticks around code in it are
/// read as they are. The PDF, the README and the PDF's own data are not held to this one; there a
/// template sets the code, or the text quotes the client's code.
fn cell_hits(location: &dyn Display, text: &str, names: &ClientPaths, out: &mut Vec<Hit>) {
    hits_in(location, text, false, names, out);
    if !nothing_in(Search::CodeMarks, text, || {
        let without = crate::client_text::without_code_marks(text);
        matches!(without, std::borrow::Cow::Borrowed(_))
    }) {
        out.push(Hit {
            location: location.to_string(),
            kind: Kind::CodeMark,
            context: context_around(text, text.find('`').unwrap_or(0)),
        });
    }
}

/// The problems for one member's hits: the first [`PER_FILE_CAP`] of each kind, then one line
/// saying how many more there are.
fn problems_of(file: &str, hits: &[Hit]) -> Vec<Problem> {
    let mut problems = Vec::new();
    let mut seen: BTreeMap<Kind, usize> = BTreeMap::new();
    for hit in hits {
        let n = seen.entry(hit.kind).or_insert(0);
        *n += 1;
        if *n > PER_FILE_CAP {
            continue;
        }
        let message = match hit.kind {
            Kind::Character(c) => format!(
                "an {} (U+{:04X}) in a client file; write a comma, a colon or a full stop (or \
                 \"by\" for a multiplication sign)",
                banned_name(c).unwrap_or("character"),
                u32::from(c)
            ),
            Kind::LineZero => "a problem in a whole file is printed as a line number; a client \
                 file says \"whole file\", never \"line 0\" or \":0\""
                .to_string(),
            Kind::Engine(word) => {
                format!("a client file must not carry {}", word.problem())
            }
            Kind::CodeMark => "backticks around code in a text that is printed as it is; write \
                               the code without them"
                .to_string(),
        };
        problems.push(Problem::new(
            file,
            &hit.location,
            message,
            Some(hit.context.clone()),
        ));
    }
    for (kind, total) in seen {
        if total > PER_FILE_CAP {
            let what = match kind {
                Kind::Character(c) => format!(
                    "of the {} (U+{:04X})",
                    banned_name(c).unwrap_or("character"),
                    u32::from(c)
                ),
                Kind::LineZero => "places printed as line 0".to_string(),
                Kind::Engine(word) => format!("places with {}", word.problem()),
                Kind::CodeMark => "texts with backticks around code".to_string(),
            };
            problems.push(Problem::new(
                file,
                "(the rest of the file)",
                format!(
                    "{} more {what} in the same file, {total} in all",
                    total - PER_FILE_CAP
                ),
                None,
            ));
        }
    }
    problems
}

/// A plain-text member (the README, the manifest when it does not parse, any other member).
pub fn text_problems(file: &str, text: &str, names: &ClientPaths) -> Vec<Problem> {
    let mut hits = Vec::new();
    hits_in(&"", text, true, names, &mut hits);
    problems_of(file, &hits)
}

fn json_hits(
    path: &At<'_>,
    value: &Value,
    is_shipped: bool,
    names: &ClientPaths,
    hits: &mut Vec<Hit>,
) {
    match value {
        Value::String(s) if is_shipped => cell_hits(path, s, names, hits),
        Value::String(s) => hits_in(path, s, false, names, hits),
        Value::Array(items) => {
            for (i, item) in items.iter().enumerate() {
                json_hits(&At::Item(path, i), item, is_shipped, names, hits);
            }
        }
        Value::Object(map) => {
            for (key, item) in map {
                hits_in(&format_args!("{path}.{key} (key)"), key, false, names, hits);
                // The client's own code is quoted as it is; nothing can legitimately change it.
                if !is_verbatim_code(key) {
                    json_hits(&At::Key(path, key), item, is_shipped, names, hits);
                }
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}

/// Names of the fields (JSON keys, CSV columns, workbook headers) that quote the client's own
/// code verbatim. The producers cannot rewrite them (the text is also what the evidence check and
/// the site key are made of), so the gate does not hold them to a rule about our prose.
pub fn is_verbatim_code(name: &str) -> bool {
    let name = name.trim();
    name.eq_ignore_ascii_case("snippet") || name.eq_ignore_ascii_case("code seen")
}

/// A parsed JSON document: every string and every key, located by JSON path. Every `headline` in
/// it is also held to the rule against the engine talking to itself ([`headline_problems`]).
pub fn json_problems(file: &str, value: &Value, names: &ClientPaths) -> Vec<Problem> {
    let mut hits = Vec::new();
    json_hits(
        &At::Top("$"),
        value,
        file != super::PDF_DATA,
        names,
        &mut hits,
    );
    let mut problems = problems_of(file, &hits);
    headline_problems(file, &At::Top("$"), value, &mut problems);
    problems
}

/// A `headline` a client reads is a plain description of the problem. It never opens with the
/// engine's own note about the rule ([`crate::client_text::BANNED_HEADLINE_PREFIXES`]: a
/// diagnostic about the rule's evidence, a hedge label, a held-for-review marker), and it never
/// opens with the rule id of its own row.
fn headline_problems(file: &str, path: &At<'_>, value: &Value, problems: &mut Vec<Problem>) {
    match value {
        Value::Object(map) => {
            let text = |key: &str| map.get(key).and_then(Value::as_str).map(str::trim);
            let rule_id = text("rule_id").filter(|id| !id.is_empty());
            if let Some(headline) = text("headline") {
                if let Some(prefix) = crate::client_text::banned_headline_prefix(headline) {
                    problems.push(Problem::new(
                        file,
                        format!("{path}.headline"),
                        format!(
                            "a client headline must not open with the engine's own note \
                             ({prefix:?}); give the row a plain headline and put the reason in \
                             the reviewer-only field"
                        ),
                        Some(headline.chars().take(80).collect()),
                    ));
                }
                if let Some(id) = rule_id.filter(|id| headline.starts_with(id)) {
                    problems.push(Problem::new(
                        file,
                        format!("{path}.headline"),
                        format!("a client headline must not open with the rule id {id:?}"),
                        Some(headline.chars().take(80).collect()),
                    ));
                }
            }
            for (key, item) in map {
                headline_problems(file, &At::Key(path, key), item, problems);
            }
        }
        Value::Array(items) => {
            for (i, item) in items.iter().enumerate() {
                headline_problems(file, &At::Item(path, i), item, problems);
            }
        }
        _ => {}
    }
}

/// A JSON member's bytes. A member that does not parse is scanned as text instead, so an
/// unparseable file is never a way around the check.
pub fn json_bytes_problems(file: &str, bytes: &[u8], names: &ClientPaths) -> Vec<Problem> {
    match json_of(bytes) {
        Ok(value) => json_problems(file, &value, names),
        Err(_) => text_problems(file, &String::from_utf8_lossy(bytes), names),
    }
}

/// A CSV member's bytes: every header and every cell, located by row and column name.
pub fn csv_problems(file: &str, bytes: &[u8], names: &ClientPaths) -> Vec<Problem> {
    let csv = csv_of(bytes);
    let Some(headers) = csv.headers.as_ref().filter(|_| csv.whole) else {
        return text_problems(file, &String::from_utf8_lossy(bytes), names);
    };
    let mut hits = Vec::new();
    for (c, header) in headers.iter().enumerate() {
        hits_in(
            &format_args!("header, column {}", c + 1),
            header,
            false,
            names,
            &mut hits,
        );
    }
    for (i, record) in csv.rows.iter().enumerate() {
        for (c, cell) in record.iter().enumerate() {
            let column = headers.get(c).unwrap_or("?");
            if is_verbatim_code(column) {
                continue;
            }
            // A nested list or object (`also_locations`) is JSON text: walk it, so the snippets
            // inside it are exempt like any other.
            let trimmed = cell.trim_start();
            let nested = (trimmed.starts_with('[') || trimmed.starts_with('{'))
                .then(|| serde_json::from_str::<Value>(cell).ok())
                .flatten();
            match nested {
                Some(value) => {
                    let at = format!("row {}, column {column:?}", i + 1);
                    json_hits(&At::Top(&at), &value, true, names, &mut hits);
                }
                None => cell_hits(
                    &format_args!("row {}, column {column:?}", i + 1),
                    cell,
                    names,
                    &mut hits,
                ),
            }
        }
    }
    problems_of(file, &hits)
}

/// The first row of each column of each sheet a header of some kind stands in.
pub(super) struct HeaderCells<'a>(HashMap<(&'a str, usize), usize>);

impl<'a> HeaderCells<'a> {
    /// The cells `is_header` takes for one.
    pub fn of(cells: &'a [XlsxCell], is_header: impl Fn(&XlsxCell) -> bool) -> Self {
        let mut first: HashMap<(&str, usize), usize> = HashMap::new();
        for cell in cells.iter().filter(|c| is_header(c)) {
            let row = first.entry((&cell.sheet, cell.col)).or_insert(cell.row);
            *row = cell.row.min(*row);
        }
        Self(first)
    }

    /// Whether one of them stands in `cell`'s column, above it.
    pub fn are_above(&self, cell: &XlsxCell) -> bool {
        self.0
            .get(&(cell.sheet.as_str(), cell.col))
            .is_some_and(|row| cell.row > *row)
    }
}

/// A workbook: every cell (located by sheet and cell reference), every shared string, every
/// sheet name, header and footer.
pub fn xlsx_problems(file: &str, bytes: &[u8], names: &ClientPaths) -> Vec<Problem> {
    let mut hits = Vec::new();
    let mut unreadable = Vec::new();
    let mut verbatim: HashSet<String> = HashSet::new();
    match cells_of(bytes) {
        Ok(cells) => {
            // The client's own code sits in the column under a "Snippet" or "Code seen" header.
            // A header sits in a table's first rows (All source rows opens with two lines of its
            // own); the same words far down a sheet are a term the Glossary defines, not a header.
            const HEADER_ROWS: usize = 3;
            let headers =
                HeaderCells::of(&cells, |c| c.row < HEADER_ROWS && is_verbatim_code(&c.text));
            for cell in cells.iter() {
                if headers.are_above(cell) {
                    verbatim.insert(cell.text.clone());
                    continue;
                }
                cell_hits(
                    &format_args!("sheet {:?} cell {}", cell.sheet, cell.reference),
                    &cell.text,
                    names,
                    &mut hits,
                );
            }
        }
        Err(e) => unreadable.push(e),
    }
    match sheet_names_of(bytes) {
        Ok(sheets) => {
            for name in sheets.iter() {
                hits_in(
                    &format_args!("sheet name {name:?}"),
                    name,
                    false,
                    names,
                    &mut hits,
                );
            }
        }
        Err(e) => unreadable.push(e),
    }
    match header_footers_of(bytes) {
        Ok(parts) => {
            for hf in parts.iter() {
                for text in hf.sections() {
                    hits_in(
                        &format_args!("sheet {:?} {}", hf.sheet, hf.part),
                        text,
                        false,
                        names,
                        &mut hits,
                    );
                }
            }
        }
        Err(e) => unreadable.push(e),
    }
    // A string no cell currently points at is still a string the file carries.
    if let Ok(strings) = strings_of(bytes) {
        let located: HashSet<String> = hits.iter().map(|h| h.context.clone()).collect();
        for (i, text) in strings.iter().enumerate() {
            if verbatim.contains(text) {
                continue;
            }
            let mut own = Vec::new();
            hits_in(
                &format_args!("shared string #{i}"),
                text,
                false,
                names,
                &mut own,
            );
            hits.extend(own.into_iter().filter(|h| !located.contains(&h.context)));
        }
    }
    let mut problems = problems_of(file, &hits);
    for e in unreadable {
        problems.push(Problem::new(
            file,
            "workbook",
            format!("the workbook could not be read for the text-style check: {e}"),
            None,
        ));
    }
    problems
}

/// What reading a PDF member's text gave.
pub enum PdfText {
    /// The text of each page.
    Pages(Vec<String>),
    /// Not a document this check can judge: it does not start `%PDF` (the dataset-set check owns
    /// that), or it is a stand-in (the assembly zips one before the PDF is compiled, and tests
    /// zip others).
    NotJudged,
    /// A real-looking PDF whose text could not be read, and why.
    Unreadable(String),
}

/// A PDF this size or with a trailer is a real document: a Camerata report's cover alone is
/// kilobytes, and Typst always writes `%%EOF`. Anything shorter without a trailer is a stand-in.
const REAL_PDF_MIN_BYTES: usize = 1024;

fn looks_like_a_real_pdf(bytes: &[u8]) -> bool {
    bytes.len() >= REAL_PDF_MIN_BYTES || bytes.windows(5).any(|w| w == b"%%EOF")
}

/// The text of a compiled PDF, page by page. The extractor can panic on a malformed file, which
/// is caught and reported like any other failure to read: a PDF the check cannot open is not a
/// PDF the check has passed.
pub fn pdf_text(bytes: &[u8]) -> PdfText {
    if !bytes.starts_with(b"%PDF") || !looks_like_a_real_pdf(bytes) {
        return PdfText::NotJudged;
    }
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        pdf_extract::extract_text_from_mem_by_pages(bytes)
    })) {
        Ok(Ok(pages)) => PdfText::Pages(pages),
        Ok(Err(e)) => PdfText::Unreadable(e.to_string()),
        Err(_) => PdfText::Unreadable("the reader stopped on it".to_string()),
    }
}

/// A compiled PDF's text, located by page. A real PDF whose text cannot be read is itself a
/// problem: the export fails closed.
pub fn pdf_problems(file: &str, bytes: &[u8], names: &ClientPaths) -> Vec<Problem> {
    pdf_problems_of(file, &pdf_text(bytes), names)
}

/// [`pdf_problems`] over text already read, so the archive pass reads a PDF once for every check
/// that needs its text.
pub fn pdf_problems_of(file: &str, read: &PdfText, names: &ClientPaths) -> Vec<Problem> {
    let pages = match read {
        PdfText::Pages(pages) => pages,
        PdfText::NotJudged => return Vec::new(),
        PdfText::Unreadable(why) => {
            return vec![Problem::new(
                file,
                "PDF text",
                format!(
                    "the PDF's text could not be read, so it could not be checked for dashes, for \
                     a whole file printed as line 0 and for words of the engine ({why})"
                ),
                None,
            )]
        }
    };
    let mut hits = Vec::new();
    for (i, page) in pages.iter().enumerate() {
        hits_in(
            &format_args!("page {}", i + 1),
            page,
            false,
            names,
            &mut hits,
        );
    }
    problems_of(file, &hits)
}

/// The client's own names in a package, from its JSON documents (bytes; one that does not parse
/// gives none): every path of a row, a place or a dependency file, and every file a coverage note
/// names. A name that is a repository of ours outside GitHub
/// with its owner is no path of the client's, so it excuses nothing.
pub(crate) fn client_paths(documents: &[&[u8]]) -> ClientPaths {
    fn walk<'a>(value: &'a Value, paths: &mut Vec<&'a str>, repos: &mut Vec<&'a str>) {
        match value {
            Value::Object(map) => {
                for (key, item) in map {
                    match (key.as_str(), item) {
                        ("path" | "file", Value::String(path)) => paths.push(path),
                        ("repo", Value::String(repo)) => repos.push(repo),
                        // Texts such as `src/a.ts:12`.
                        ("client_suppression_places", Value::Array(places)) => {
                            paths.extend(places.iter().filter_map(Value::as_str));
                        }
                        ("dependency_gaps" | "failed_passes", Value::Array(notes)) => paths.extend(
                            notes
                                .iter()
                                .filter_map(Value::as_str)
                                .flat_map(crate::files_in_notes::files_named_in),
                        ),
                        _ => walk(item, paths, repos),
                    }
                }
            }
            Value::Array(items) => items.iter().for_each(|v| walk(v, paths, repos)),
            _ => {}
        }
    }
    let documents: Vec<_> = documents
        .iter()
        .filter_map(|bytes| json_of(bytes).ok())
        .collect();
    let (mut paths, mut repos) = (Vec::new(), Vec::new());
    documents
        .iter()
        .for_each(|doc| walk(doc, &mut paths, &mut repos));
    repos.sort_unstable();
    repos.dedup();
    let names_a_repo = |path: &str| {
        path.strip_prefix(crate::workspace::NON_GITHUB_OWNER)
            .and_then(|rest| rest.strip_prefix('/'))
            .is_some_and(|rest| {
                repos.iter().any(|repo| {
                    rest.strip_prefix(repo)
                        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
                })
            })
    };
    // Many rows name the same file, and each name is searched for our words.
    paths.sort_unstable();
    paths.dedup();
    ClientPaths::of(paths.into_iter().filter(|path| !names_a_repo(path)))
}

/// Every member of the archive, by kind, each read once per package ([`super::sweeps`]).
/// `pdf_text` is the PDF's text when the caller already extracted it (the CLI's `release-gate`);
/// otherwise `pdf_pages` holds each PDF member's text as the archive pass read it, and a member it
/// does not hold is read here.
pub(super) fn archive_problems(
    members: &[Member<'_>],
    pdf_text: Option<&str>,
    pdf_pages: &BTreeMap<String, PdfText>,
    names: &ClientPaths,
    sweeps: &Sweeps,
) -> Vec<Problem> {
    let against = names.as_text();
    members
        .iter()
        .flat_map(|member| {
            sweeps.of(Sweep::TextStyle, member, &against, || {
                member_problems(member.name, member.bytes, pdf_text, pdf_pages, names)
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
    names: &ClientPaths,
) -> Vec<Problem> {
    let mut problems = Vec::new();
    if name.chars().any(is_banned) {
        problems.extend(text_problems("(archive member name)", name, names));
    }
    problems.extend(if name.ends_with(".xlsx") {
        xlsx_problems(name, bytes, names)
    } else if name.ends_with(".json") {
        json_bytes_problems(name, bytes, names)
    } else if name.ends_with(".csv") {
        csv_problems(name, bytes, names)
    } else if name.ends_with(".pdf") {
        match (pdf_text, pdf_pages.get(name)) {
            (Some(text), _) => text_problems(name, text, names),
            (None, Some(read)) => pdf_problems_of(name, read, names),
            (None, None) => pdf_problems(name, bytes, names),
        }
    } else {
        text_problems(name, &String::from_utf8_lossy(bytes), names)
    });
    problems
}

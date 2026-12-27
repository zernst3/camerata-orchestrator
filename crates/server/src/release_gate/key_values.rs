//! The value-aware seal sweep over a package (#924): no file of the package holds a key value the
//! run's secret search found, in any encoding the search can normalize
//! ([`camerata_secrets::KeyValueSet::find_in`]). Recorded under the secrets check: it is that
//! check, made with the run's own values instead of key shapes alone.
//!
//! Every string of every member is read the way the pattern check reads it (each JSON string by
//! its path, each CSV cell by row and column, each workbook cell, header, footer, part and shared
//! string, each page of the compiled PDF, each line of a text file), and each member is ALSO read
//! whole, so a value split across two strings, cells or lines is still one value. The PDF's data
//! (`data.json`) is read before Typst is given anything.
//!
//! Fail closed: a run whose values cannot be known refuses the package with one problem naming
//! why ([`crate::key_values::KeyValueRecord::for_export`]), and a member that cannot be read is a
//! problem of its own. Every problem names the file and the place in it, the kind of value and
//! where the search found it; never the value.

use std::collections::{BTreeMap, HashSet};

use camerata_secrets::KeyValueSet;
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::archive::{cells_of, extra_texts_of, header_footers_of, strings_of};
use super::reading::{csv_of, json_of};
use super::report::Problem;
use super::sweeps::{Member, Sweep, Sweeps};
use super::text_style::{self, PdfText};
use crate::key_values::{hit_message, KeyValueRecord};

/// The problems of one file, each value reported once per place, and once only by the whole-file
/// read when a string-by-string read already named it.
struct FileProblems<'a> {
    set: &'a KeyValueSet,
    file: String,
    problems: Vec<Problem>,
    seen: HashSet<(String, String)>,
    named: HashSet<String>,
}

impl<'a> FileProblems<'a> {
    fn new(set: &'a KeyValueSet, file: &str) -> Self {
        Self {
            set,
            file: file.to_string(),
            problems: Vec::new(),
            seen: HashSet::new(),
            named: HashSet::new(),
        }
    }

    /// Every hit in `text` at `location` (with its line when `text` has more than one).
    fn read(&mut self, location: &dyn std::fmt::Display, text: &str) {
        let hits = self.set.find_in(text);
        if hits.is_empty() {
            return;
        }
        let location = location.to_string();
        let several_lines = text.contains('\n');
        for hit in hits {
            let at = match (location.is_empty(), several_lines) {
                (true, _) => format!("line {}", hit.line),
                (false, true) => format!("{location}, line {}", hit.line),
                (false, false) => location.clone(),
            };
            let origin = format!("{} at {}", hit.origin.kind, hit.origin.source);
            if self.seen.insert((at.clone(), origin.clone())) {
                self.named.insert(origin.clone());
                self.problems.push(Problem::new(
                    &self.file,
                    at,
                    hit_message(&hit),
                    Some(origin),
                ));
            }
        }
    }

    /// The file read whole: only a value no string of it was already named for.
    fn read_whole(&mut self, location: &str, text: &str) {
        for hit in self.set.find_in(text) {
            let origin = format!("{} at {}", hit.origin.kind, hit.origin.source);
            if self.named.contains(&origin) {
                continue;
            }
            let at = if location.is_empty() {
                format!("line {}", hit.line)
            } else {
                format!("{location}, line {}", hit.line)
            };
            if self.seen.insert((at.clone(), origin.clone())) {
                self.named.insert(origin.clone());
                self.problems.push(Problem::new(
                    &self.file,
                    at,
                    hit_message(&hit),
                    Some(origin),
                ));
            }
        }
    }

    /// `name` for a location: a member, sheet, column or object key named by text that itself
    /// holds a found value is not repeated in the problem.
    fn label(&self, name: &str) -> String {
        if self.set.find_in(name).is_empty() {
            name.to_string()
        } else {
            "(a name that holds a found key value)".to_string()
        }
    }

    /// A part that could not be read, so could not be checked: a problem, never a pass.
    fn unreadable(&mut self, location: &str, why: &str) {
        self.problems.push(Problem::new(
            &self.file,
            location,
            format!("could not be read, so it could not be checked for the key values the secret search found: {why}"),
            None,
        ));
    }
}

/// Every string and object key of a JSON tree, by path (`$`, `findings[0].detail`). A key that
/// holds a found value is named by [`FileProblems::label`], never repeated.
fn json_strings(fp: &FileProblems<'_>, value: &Value, path: &str, out: &mut Vec<(String, String)>) {
    match value {
        Value::String(text) => out.push((path.to_string(), text.clone())),
        Value::Array(items) => {
            for (i, item) in items.iter().enumerate() {
                json_strings(fp, item, &format!("{path}[{i}]"), out);
            }
        }
        Value::Object(map) => {
            for (key, item) in map {
                let shown = fp.label(key);
                let child = if path == "$" {
                    shown
                } else {
                    format!("{path}.{shown}")
                };
                out.push((format!("{child} (object key)"), key.clone()));
                json_strings(fp, item, &child, out);
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}

/// Whether no string and no object key of a JSON tree holds a found value.
fn holds_none(set: &KeyValueSet, value: &Value) -> bool {
    match value {
        Value::String(text) => set.find_in(text).is_empty(),
        Value::Array(items) => items.iter().all(|item| holds_none(set, item)),
        Value::Object(map) => map
            .iter()
            .all(|(key, item)| set.find_in(key).is_empty() && holds_none(set, item)),
        Value::Null | Value::Bool(_) | Value::Number(_) => true,
    }
}

/// A JSON file: each string by its path, then the file whole with its escapes decoded (numbers
/// included, and a value split across strings). One that does not parse is read as text.
fn json_file(fp: &mut FileProblems<'_>, bytes: &[u8]) {
    let raw = String::from_utf8_lossy(bytes);
    if let Some(value) = json_of(bytes).ok().filter(|v| !holds_none(fp.set, v)) {
        let mut strings = Vec::new();
        json_strings(fp, &value, "$", &mut strings);
        for (path, text) in &strings {
            fp.read(path, text);
        }
    }
    fp.read_whole("", &super::secrets::decode_json_escapes(&raw));
    fp.read_whole("", &raw);
}

/// A CSV file: each header and cell by row and column, then the file whole.
fn csv_file(fp: &mut FileProblems<'_>, bytes: &[u8]) {
    let csv = csv_of(bytes);
    if let Some(headers) = &csv.headers {
        for (c, header) in headers.iter().enumerate() {
            fp.read(&format_args!("header, column {}", c + 1), header);
        }
        let headers: Vec<String> = headers.iter().map(|h| fp.label(h)).collect();
        for (i, record) in csv.rows.iter().enumerate() {
            for (c, cell) in record.iter().enumerate() {
                let column = headers.get(c).map_or("?", String::as_str);
                fp.read(&format_args!("row {}, column {column:?}", i + 1), cell);
            }
        }
    }
    fp.read_whole("", &String::from_utf8_lossy(bytes));
}

/// A workbook: every cell, header, footer, extra part and shared string, then every string of it
/// joined, in that order. A part that cannot be read is a problem.
fn xlsx_file(fp: &mut FileProblems<'_>, bytes: &[u8]) {
    let mut all = String::new();
    let mut add = |text: &str| {
        all.push_str(text);
        all.push('\n');
    };
    match cells_of(bytes) {
        Ok(cells) => {
            for cell in cells.iter() {
                let at = format!("sheet {:?} cell {}", fp.label(&cell.sheet), cell.reference);
                fp.read(&at, &cell.text);
                add(&cell.text);
            }
        }
        Err(e) => fp.unreadable("workbook cells", &e),
    }
    match header_footers_of(bytes) {
        Ok(parts) => {
            for hf in parts.iter() {
                for text in hf.sections() {
                    let at = format!("sheet {:?} {}", fp.label(&hf.sheet), hf.part);
                    fp.read(&at, text);
                    add(text);
                }
            }
        }
        Err(e) => fp.unreadable("workbook headers and footers", &e),
    }
    match extra_texts_of(bytes) {
        Ok(parts) => {
            for (part, joined, apart) in parts.iter() {
                let at = format!("workbook part {}", fp.label(part));
                fp.read(&at, joined);
                fp.read(&at, apart);
                add(apart);
            }
        }
        Err(e) => fp.unreadable("workbook parts", &e),
    }
    match strings_of(bytes) {
        Ok(strings) => {
            for (i, text) in strings.iter().enumerate() {
                fp.read(&format_args!("shared string #{i}"), text);
            }
        }
        Err(e) => fp.unreadable("workbook shared strings", &e),
    }
    fp.read_whole(
        "workbook text in sheet order",
        all.strip_suffix('\n').unwrap_or(&all),
    );
}

/// The compiled PDF: each page's text, then every page joined. A real PDF whose text cannot be
/// read is a problem; a stand-in (the assembly's, before the compile) is not judged here, and the
/// PDF's data is read instead.
fn pdf_file(fp: &mut FileProblems<'_>, read: &PdfText) {
    match read {
        PdfText::Pages(pages) => {
            for (i, page) in pages.iter().enumerate() {
                fp.read(&format_args!("page {}", i + 1), page);
            }
            fp.read_whole("all pages", &pages.join("\n"));
        }
        PdfText::Unreadable(why) => fp.unreadable("PDF text", why),
        PdfText::NotJudged => {}
    }
}

/// Every problem of the package: its members (by kind) and their names, and the PDF's data, each
/// read once per package for one record ([`super::sweeps`]). `pdf_pages` is the pass's own reading
/// of each PDF member; one it does not hold is read here.
pub(super) fn package_problems(
    record: &KeyValueRecord,
    members: &[Member<'_>],
    pdf_pages: &BTreeMap<String, PdfText>,
    data: &Member<'_>,
    sweeps: &Sweeps,
) -> Vec<Problem> {
    let set = match record.for_export() {
        Ok(None) => return Vec::new(),
        Ok(Some(set)) => set,
        Err(why) => return vec![Problem::new("(package)", "key values", why, None)],
    };
    // The values an answer was held against are part of its question: another record has none.
    let against = match serde_json::to_vec(record) {
        Ok(saved) => format!("{:x?}", Sha256::digest(&saved)),
        Err(e) => {
            let why = format!("the key values recorded with this inspection cannot be read: {e}");
            return vec![Problem::new("(package)", "key values", why, None)];
        }
    };
    let mut problems = sweeps.of(Sweep::KeyValues, data, &against, || {
        let mut fp = FileProblems::new(set, data.name);
        json_file(&mut fp, data.bytes);
        fp.problems
    });
    for member in members {
        problems.extend(sweeps.of(Sweep::KeyValues, member, &against, || {
            member_problems(set, member.name, member.bytes, pdf_pages)
        }));
    }
    problems
}

/// One member, by kind, and its name.
fn member_problems(
    set: &KeyValueSet,
    name: &str,
    bytes: &[u8],
    pdf_pages: &BTreeMap<String, PdfText>,
) -> Vec<Problem> {
    let mut names = FileProblems::new(set, "(archive member name)");
    names.read(&"the name of a member", name);
    let mut fp = FileProblems::new(set, &names.label(name));
    if name.ends_with(".xlsx") {
        xlsx_file(&mut fp, bytes);
    } else if name.ends_with(".json") {
        json_file(&mut fp, bytes);
    } else if name.ends_with(".csv") {
        csv_file(&mut fp, bytes);
    } else if name.ends_with(".pdf") {
        match pdf_pages.get(name) {
            Some(read) => pdf_file(&mut fp, read),
            None => pdf_file(&mut fp, &text_style::pdf_text(bytes)),
        }
    } else {
        fp.read(&"", &String::from_utf8_lossy(bytes));
    }
    let mut problems = names.problems;
    problems.extend(fp.problems);
    problems
}

/// The sweep as it was before #1715, every file read on every pass: the judge
/// `sweeps_tests` holds [`package_problems`] to.
#[cfg(test)]
pub(super) fn package_problems_reading_every_file(
    record: &KeyValueRecord,
    entries: &BTreeMap<String, Vec<u8>>,
    data_json: &str,
) -> Vec<Problem> {
    let set = match record.for_export() {
        Ok(None) => return Vec::new(),
        Ok(Some(set)) => set,
        Err(why) => return vec![Problem::new("(package)", "key values", why, None)],
    };
    let mut problems = Vec::new();
    let mut data = FileProblems::new(set, "PDF data (data.json)");
    json_file(&mut data, data_json.as_bytes());
    problems.extend(data.problems);
    for (name, bytes) in entries {
        let mut names = FileProblems::new(set, "(archive member name)");
        names.read(&"the name of a member", name);
        let shown = names.label(name);
        problems.extend(names.problems);
        let mut fp = FileProblems::new(set, &shown);
        if name.ends_with(".xlsx") {
            xlsx_file(&mut fp, bytes);
        } else if name.ends_with(".json") {
            json_file(&mut fp, bytes);
        } else if name.ends_with(".csv") {
            csv_file(&mut fp, bytes);
        } else if name.ends_with(".pdf") {
            pdf_file(&mut fp, &text_style::pdf_text(bytes));
        } else {
            fp.read(&"", &String::from_utf8_lossy(bytes));
        }
        problems.extend(fp.problems);
    }
    problems
}

/// [`pdf_file`] over `read` alone, for a test that has a PDF's text but no compiled PDF.
#[cfg(test)]
pub(super) fn pdf_problems_for_test(
    record: &KeyValueRecord,
    file: &str,
    read: &PdfText,
) -> Vec<Problem> {
    let Ok(Some(set)) = record.for_export() else {
        return Vec::new();
    };
    let mut fp = FileProblems::new(set, file);
    pdf_file(&mut fp, read);
    fp.problems
}

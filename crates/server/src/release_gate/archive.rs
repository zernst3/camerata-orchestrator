//! Reading a released package back: the zip's members and the workbook's cells and strings.
//! The gate and the export tests both read through these, so there is one reader.

use std::cell::{OnceCell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::io::Read;
use std::rc::Rc;

use sha2::{Digest, Sha256};

/// Every member of a zip archive, by name.
pub fn read_zip_entries(bytes: &[u8]) -> Result<BTreeMap<String, Vec<u8>>, String> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes))
        .map_err(|e| format!("not a readable zip archive: {e}"))?;
    let mut out = BTreeMap::new();
    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| format!("unreadable archive member #{i}: {e}"))?;
        if entry.is_dir() {
            continue;
        }
        // zip 9 returns the name as a Result: a member name that is not valid UTF-8 is an error.
        let name = entry
            .name()
            .map_err(|e| format!("unreadable archive member #{i} name: {e}"))?
            .into_owned();
        let mut data = Vec::new();
        entry
            .read_to_end(&mut data)
            .map_err(|e| format!("unreadable archive member {name}: {e}"))?;
        out.insert(name, data);
    }
    Ok(out)
}

/// One workbook cell: the sheet it is on, its A1 reference, and its text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XlsxCell {
    pub sheet: String,
    /// `V2`.
    pub reference: String,
    /// Zero-based.
    pub row: usize,
    /// Zero-based.
    pub col: usize,
    pub text: String,
}

/// What the readers below made of one workbook.
#[derive(Default)]
struct Workbook {
    cells: OnceCell<Result<Rc<Vec<XlsxCell>>, String>>,
    strings: OnceCell<Result<Rc<Vec<String>>, String>>,
}

thread_local! {
    /// The workbooks read since a [`WorkbookReadOnce`] began on this thread, by the SHA-256 of
    /// their bytes. `None` outside one: every call then reads the workbook it is given.
    static WORKBOOKS: RefCell<Option<HashMap<[u8; 32], Rc<Workbook>>>> = const { RefCell::new(None) };
}

#[cfg(test)]
thread_local! {
    /// How often this thread read a workbook's cells out of its bytes.
    pub(super) static CELL_READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// While this lives, [`xlsx_cells`], [`xlsx_strings`] and [`xlsx_sheet_grid`] read each workbook
/// once (#1715): a pass of the gate asks them for the same one about twenty times. The answer is
/// kept for the exact bytes, an unreadable workbook's error included, so another workbook is
/// always read. Dropped at the end of the pass.
#[must_use]
pub(super) struct WorkbookReadOnce {
    outermost: bool,
}

impl WorkbookReadOnce {
    pub fn begin() -> Self {
        let outermost = WORKBOOKS.with_borrow_mut(|w| {
            let first = w.is_none();
            w.get_or_insert_default();
            first
        });
        Self { outermost }
    }
}

impl Drop for WorkbookReadOnce {
    fn drop(&mut self) {
        if self.outermost {
            WORKBOOKS.with_borrow_mut(|w| *w = None);
        }
    }
}

/// The kept reading of the workbook `xlsx`, or an empty one that nothing keeps.
fn workbook(xlsx: &[u8]) -> Rc<Workbook> {
    WORKBOOKS.with_borrow_mut(|w| match w {
        Some(kept) => Rc::clone(kept.entry(Sha256::digest(xlsx).into()).or_default()),
        None => Rc::default(),
    })
}

fn part_text(xlsx: &[u8], name: &str) -> Result<String, String> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(xlsx))
        .map_err(|e| format!("the workbook is not a zip: {e}"))?;
    let mut file = archive
        .by_name(name)
        .map_err(|_| format!("the workbook has no part {name}"))?;
    let mut text = String::new();
    file.read_to_string(&mut text)
        .map_err(|e| format!("the workbook part {name} is not UTF-8: {e}"))?;
    Ok(text)
}

/// Decode the XML entities: the five named ones and numeric character references (`&#65;`,
/// `&#x41;`). One pass, so `&amp;#65;` stays `&#65;` and `&amp;lt;` stays `&lt;`. A reference
/// that names no character stays as written.
fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        let tail = &rest[at..];
        let decoded = tail.find(';').filter(|end| *end <= 12).and_then(|end| {
            let name = &tail[1..end];
            let c = match name {
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                "amp" => '&',
                _ => {
                    let number = name.strip_prefix('#')?;
                    let code = match number.strip_prefix(['x', 'X']) {
                        Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                        None => number.parse::<u32>().ok()?,
                    };
                    char::from_u32(code)?
                }
            };
            Some((c, end + 1))
        });
        match decoded {
            Some((c, len)) => {
                out.push(c);
                rest = &tail[len..];
            }
            None => {
                out.push('&');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// The text of an XML part: entities decoded, tags removed. `joined` closes the gap where a tag
/// was (the runs of one string read as one); `apart` puts a newline there (neighbouring fields
/// stay apart).
fn xml_text(xml: &str) -> (String, String) {
    let (mut joined, mut apart) = (String::new(), String::new());
    let mut rest = xml;
    while let Some(open) = rest.find('<') {
        let (text, after) = rest.split_at(open);
        joined.push_str(&unescape(text));
        apart.push_str(&unescape(text));
        match after.find('>') {
            Some(close) => {
                apart.push('\n');
                rest = &after[close + 1..];
            }
            None => {
                rest = "";
            }
        }
    }
    let tail = unescape(rest);
    joined.push_str(&tail);
    apart.push_str(&tail);
    (joined, apart)
}

/// The text of every workbook part that is neither a worksheet, the shared strings nor the
/// workbook index: cell comments, threaded comments, drawings, charts, custom XML and the
/// document properties. `(part name, text with runs joined, text with runs apart)`. Attribute
/// values are part of the tags and are not read here.
pub fn xlsx_extra_texts(xlsx: &[u8]) -> Result<Vec<(String, String, String)>, String> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(xlsx))
        .map_err(|e| format!("the workbook is not a zip: {e}"))?;
    let names: Vec<String> = archive
        .file_names()
        .filter_map(|name| name.ok().map(std::borrow::Cow::into_owned))
        .collect();
    let mut out = Vec::new();
    for name in names {
        let wanted = name.starts_with("docProps/")
            || name.starts_with("xl/comments")
            || name.starts_with("xl/threadedComments/")
            || name.starts_with("xl/persons/")
            || name.starts_with("xl/drawings/")
            || name.starts_with("xl/charts/")
            || name.starts_with("customXml/");
        if !wanted || name.ends_with(".rels") {
            continue;
        }
        let mut file = archive
            .by_name(&name)
            .map_err(|e| format!("the workbook part {name} could not be opened: {e}"))?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)
            .map_err(|e| format!("the workbook part {name} could not be read: {e}"))?;
        let (joined, apart) = xml_text(&String::from_utf8_lossy(&bytes));
        out.push((name, joined, apart));
    }
    Ok(out)
}

/// Every string of `xl/sharedStrings.xml`, in pool order: the text of each `<si>`'s `<t>` runs,
/// concatenated. `rust_xlsxwriter` writes every string cell as plain runs, so this is
/// exhaustive for our workbook.
pub fn xlsx_strings(xlsx: &[u8]) -> Result<Vec<String>, String> {
    strings_of(&workbook(xlsx), xlsx).map(|s| s.to_vec())
}

fn strings_of(kept: &Workbook, xlsx: &[u8]) -> Result<Rc<Vec<String>>, String> {
    kept.strings
        .get_or_init(|| read_strings(xlsx).map(Rc::new))
        .clone()
}

fn read_strings(xlsx: &[u8]) -> Result<Vec<String>, String> {
    let xml = part_text(xlsx, "xl/sharedStrings.xml")?;
    Ok(xml
        .split("<si>")
        .skip(1)
        .map(|si| {
            let si = si.split("</si>").next().unwrap_or("");
            let mut text = String::new();
            let mut rest = si;
            while let Some(open) = rest.find("<t") {
                let after = &rest[open..];
                let Some(gt) = after.find('>') else { break };
                let body = &after[gt + 1..];
                let Some(close) = body.find("</t>") else {
                    break;
                };
                text.push_str(&unescape(&body[..close]));
                rest = &body[close + 4..];
            }
            text
        })
        .collect())
}

/// `"AB12"` to (col 27, row 11), both zero-based.
fn split_ref(reference: &str) -> Option<(usize, usize)> {
    let letters: String = reference
        .chars()
        .take_while(|c| c.is_ascii_alphabetic())
        .collect();
    let digits: String = reference.chars().skip(letters.len()).collect();
    if letters.is_empty() {
        return None;
    }
    let col = letters
        .bytes()
        .fold(0usize, |acc, b| {
            acc * 26 + usize::from(b.to_ascii_uppercase() - b'A' + 1)
        })
        .checked_sub(1)?;
    Some((col, digits.parse::<usize>().ok()?.checked_sub(1)?))
}

fn sheet_names(workbook_xml: &str) -> Vec<String> {
    workbook_xml
        .split("<sheet name=\"")
        .skip(1)
        .filter_map(|c| Some(unescape(&c[..c.find('"')?])))
        .collect()
}

/// Every non-empty cell of every worksheet, with its sheet and A1 reference. Numbers are their
/// literal XML value; shared and inline strings are resolved to text.
pub fn xlsx_cells(xlsx: &[u8]) -> Result<Vec<XlsxCell>, String> {
    cells_of(xlsx).map(|c| c.to_vec())
}

fn cells_of(xlsx: &[u8]) -> Result<Rc<Vec<XlsxCell>>, String> {
    let kept = workbook(xlsx);
    kept.cells
        .get_or_init(|| read_cells(&kept, xlsx).map(Rc::new))
        .clone()
}

fn read_cells(kept: &Workbook, xlsx: &[u8]) -> Result<Vec<XlsxCell>, String> {
    #[cfg(test)]
    CELL_READS.set(CELL_READS.get() + 1);
    let names = sheet_names(&part_text(xlsx, "xl/workbook.xml")?);
    let strings = strings_of(kept, xlsx).unwrap_or_default();
    let mut cells = Vec::new();
    for (idx, sheet) in names.iter().enumerate() {
        let xml = part_text(xlsx, &format!("xl/worksheets/sheet{}.xml", idx + 1))?;
        for chunk in xml.split("<c ").skip(1) {
            let Some(tag_end) = chunk.find('>') else {
                continue;
            };
            let tag = &chunk[..tag_end];
            let attr = |name: &str| -> Option<String> {
                let key = format!("{name}=\"");
                let at = tag.find(&key)? + key.len();
                Some(tag[at..at + tag[at..].find('"')?].to_string())
            };
            let Some(reference) = attr("r") else { continue };
            let Some((col, row)) = split_ref(&reference) else {
                continue;
            };
            if tag.ends_with('/') {
                continue;
            }
            let body = &chunk[tag_end + 1..];
            let body = &body[..body.find("</c>").unwrap_or(body.len())];
            let value = body
                .find("<v>")
                .and_then(|s| body[s + 3..].find("</v>").map(|e| &body[s + 3..s + 3 + e]));
            let text = match (attr("t").as_deref(), value) {
                (Some("s"), Some(v)) => v
                    .parse::<usize>()
                    .ok()
                    .and_then(|i| strings.get(i).cloned())
                    .unwrap_or_default(),
                (Some("inlineStr"), _) => body
                    .find("<t")
                    .and_then(|s| {
                        let b = &body[s..];
                        let gt = b.find('>')?;
                        Some(unescape(&b[gt + 1..b.find("</t>")?]))
                    })
                    .unwrap_or_default(),
                (_, Some(v)) => unescape(v),
                (_, None) => String::new(),
            };
            if !text.is_empty() {
                cells.push(XlsxCell {
                    sheet: sheet.clone(),
                    reference,
                    row,
                    col,
                    text,
                });
            }
        }
    }
    Ok(cells)
}

/// A worksheet as a dense grid of cell text (`grid[row][col]`, blank cells as `""`), from its
/// header down: the fixed notes above a table's header ([`is_note_row`]) are left out, so every
/// check reads the header as the first row whether or not the sheet carries a note. The checks
/// that read the notes themselves use [`xlsx_sheet_grid_with_notes`].
pub fn xlsx_sheet_grid(xlsx: &[u8], sheet_name: &str) -> Result<Vec<Vec<String>>, String> {
    let mut grid = xlsx_sheet_grid_with_notes(xlsx, sheet_name)?;
    let notes = grid.iter().take_while(|row| is_note_row(row)).count();
    grid.drain(..notes);
    Ok(grid)
}

/// The fixed sentences a table may carry in rows above its header (#488, #490): the framework
/// references disclaimer and the limits note of #487 and what no inspection covers (Not checked),
/// exactly as written. Any other text there is
/// read as the header, so an edited note shows up as a sheet with no header.
pub const SHEET_NOTES: [&str; 4] = [
    camerata_rules::FRAMEWORK_REFERENCES_DISCLAIMER,
    camerata_rules::FRAMEWORK_LIMITS_NOTE,
    crate::report_export::OUTSIDE_THE_INSPECTION[0],
    crate::report_export::OUTSIDE_THE_INSPECTION[1],
];

/// Whether `row` is one of [`SHEET_NOTES`] alone in its first cell.
pub fn is_note_row(row: &[String]) -> bool {
    row.first()
        .is_some_and(|first| SHEET_NOTES.contains(&first.as_str()))
        && row.iter().skip(1).all(String::is_empty)
}

/// [`xlsx_sheet_grid`] with the rows above the header kept (only the internal incomplete marking
/// is left out).
pub fn xlsx_sheet_grid_with_notes(
    xlsx: &[u8],
    sheet_name: &str,
) -> Result<Vec<Vec<String>>, String> {
    let names = sheet_names(&part_text(xlsx, "xl/workbook.xml")?);
    if !names.iter().any(|n| n == sheet_name) {
        return Err(format!("no worksheet {sheet_name:?}; have {names:?}"));
    }
    let all = cells_of(xlsx)?;
    let cells: Vec<&XlsxCell> = all.iter().filter(|c| c.sheet == sheet_name).collect();
    let rows = cells.iter().map(|c| c.row).max().map_or(0, |m| m + 1);
    let cols = cells.iter().map(|c| c.col).max().map_or(0, |m| m + 1);
    let mut grid = vec![vec![String::new(); cols]; rows];
    for cell in cells {
        grid[cell.row][cell.col].clone_from(&cell.text);
    }
    // The INTERNAL INCOMPLETE marking an internal export of an incomplete run prints above each
    // sheet (PO ruling on #582) is the operator's warning, not the sheet's content: every check
    // reads the sheet below it, exactly as it reads an unmarked one.
    if grid.first().is_some_and(|row| {
        row.first()
            .is_some_and(|c| c.starts_with(INTERNAL_INCOMPLETE_MARK))
            && row.iter().skip(1).all(String::is_empty)
    }) {
        grid.remove(0);
    }
    Ok(grid)
}

/// How the marking of an internal export of an incomplete run begins
/// ([`crate::report_export::internal_incomplete_marking`]).
pub const INTERNAL_INCOMPLETE_MARK: &str = "INTERNAL INCOMPLETE.";

/// One worksheet's header or footer, decoded into its three sections (Excel's `&L`, `&C`,
/// `&R`) as the text a reader sees: `&&` becomes `&`, and the field and formatting codes
/// (`&P` page, `&N` pages, a `&"font"` or a `&12` size) are dropped.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct XlsxHeaderFooter {
    pub sheet: String,
    /// `"header"` or `"footer"`.
    pub part: &'static str,
    pub left: String,
    pub center: String,
    pub right: String,
}

impl XlsxHeaderFooter {
    /// The three sections, for a check that reads all of them (the secrets scan).
    pub fn sections(&self) -> [&str; 3] {
        [&self.left, &self.center, &self.right]
    }
}

/// Decode an Excel header/footer string (already XML-unescaped) into its three sections.
fn decode_header_footer(code: &str) -> (String, String, String) {
    let mut sections = [String::new(), String::new(), String::new()];
    // Text before any section code is centred, as Excel does.
    let mut at = 1;
    let mut chars = code.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '&' {
            sections[at].push(c);
            continue;
        }
        match chars.next() {
            Some('&') => sections[at].push('&'),
            Some('L') => at = 0,
            Some('C') => at = 1,
            Some('R') => at = 2,
            // `&"Font,Style"`: skip to the closing quote.
            Some('"') => {
                for skipped in chars.by_ref() {
                    if skipped == '"' {
                        break;
                    }
                }
            }
            // `&12`: a font size.
            Some(d) if d.is_ascii_digit() => {
                while chars.peek().is_some_and(char::is_ascii_digit) {
                    chars.next();
                }
            }
            // Any other single-letter code (`&P`, `&N`, `&D`, `&A`, ...) renders a field, not text.
            _ => {}
        }
    }
    let [left, center, right] = sections;
    (left, center, right)
}

/// Every worksheet header and footer the workbook defines (`<oddHeader>`/`<oddFooter>`), by
/// sheet. A sheet with neither contributes nothing.
pub fn xlsx_header_footers(xlsx: &[u8]) -> Result<Vec<XlsxHeaderFooter>, String> {
    let names = sheet_names(&part_text(xlsx, "xl/workbook.xml")?);
    let mut out = Vec::new();
    for (idx, sheet) in names.iter().enumerate() {
        let xml = part_text(xlsx, &format!("xl/worksheets/sheet{}.xml", idx + 1))?;
        for (part, tag) in [("header", "oddHeader"), ("footer", "oddFooter")] {
            let open = format!("<{tag}>");
            let close = format!("</{tag}>");
            let Some(start) = xml.find(&open) else {
                continue;
            };
            let body = &xml[start + open.len()..];
            let Some(end) = body.find(&close) else {
                continue;
            };
            let (left, center, right) = decode_header_footer(&unescape(&body[..end]));
            out.push(XlsxHeaderFooter {
                sheet: sheet.clone(),
                part,
                left,
                center,
                right,
            });
        }
    }
    Ok(out)
}

/// Every worksheet's name, in workbook order.
pub fn xlsx_sheet_names(xlsx: &[u8]) -> Result<Vec<String>, String> {
    Ok(sheet_names(&part_text(xlsx, "xl/workbook.xml")?))
}

#[cfg(test)]
mod header_footer_tests {
    use super::decode_header_footer;

    #[test]
    fn sections_codes_and_doubled_ampersands_decode_to_the_text_a_reader_sees() {
        let (l, c, r) =
            decode_header_footer("&LConfidential, prepared for Smith && Jones&RPage &P of &N");
        assert_eq!(l, "Confidential, prepared for Smith & Jones");
        assert_eq!(c, "");
        assert_eq!(r, "Page  of ");
        let (l, c, _) = decode_header_footer("plain &\"Arial,Bold\"&12centre&Lleft");
        assert_eq!(c, "plain centre");
        assert_eq!(l, "left");
    }
}

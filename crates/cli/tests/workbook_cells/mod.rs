//! A workbook's sheets with every cell's text in its place.
//!
//! A workbook keeps each distinct text once, in `xl/sharedStrings.xml`, and a cell holds only the
//! number of its text. Two exports of the same run can so differ in every number though every cell
//! says the same: when the inspection and the package fall in the same minute, their two times are
//! one text, else they are two. A comparison of two exports compares what the cells say.

use std::collections::BTreeMap;

const SHARED: &str = "xl/sharedStrings.xml";

/// `parts` (each part of one workbook by name, times already replaced by their stand-in) with
/// every number of a shared text replaced by that text and the table of shared texts left out. A
/// text no cell shows is so not compared; there is none in a workbook the exporter writes.
pub fn with_texts_in_place(parts: BTreeMap<String, String>) -> BTreeMap<String, String> {
    let texts: Vec<String> = parts
        .get(SHARED)
        .map(|table| {
            let item = regex::Regex::new(r"(?s)<si>(.*?)</si>").unwrap();
            item.captures_iter(table)
                .map(|c| c[1].to_string())
                .collect()
        })
        .unwrap_or_default();
    let cell = regex::Regex::new(r#"t="s"><v>(\d+)</v>"#).unwrap();
    parts
        .into_iter()
        .filter(|(name, _)| name != SHARED)
        .map(|(name, xml)| {
            let shown = cell.replace_all(&xml, |c: &regex::Captures| {
                let number: usize = c[1].parse().unwrap();
                format!(r#"t="s">{}"#, texts[number])
            });
            (name, shown.into_owned())
        })
        .collect()
}

/// The numbers may differ, the texts may not.
#[test]
fn two_workbooks_whose_cells_say_the_same_are_equal_and_a_changed_text_is_not() {
    let book = |table: &str, sheet: &str| {
        with_texts_in_place(BTreeMap::from([
            (SHARED.to_string(), table.to_string()),
            ("xl/worksheets/sheet1.xml".to_string(), sheet.to_string()),
        ]))
    };
    let cells = |numbers: [u8; 3]| {
        numbers
            .iter()
            .map(|n| format!(r#"<c r="A1" t="s"><v>{n}</v></c>"#))
            .collect::<String>()
    };
    let one = book(
        "<si><t><time></t></si><si><t>Open door</t></si>",
        &cells([0, 0, 1]),
    );
    let two = book(
        "<si><t><time></t></si><si><t><time></t></si><si><t>Open door</t></si>",
        &cells([0, 1, 2]),
    );
    let other = book(
        "<si><t><time></t></si><si><t>Closed door</t></si>",
        &cells([0, 0, 1]),
    );
    assert_eq!(one, two);
    assert_ne!(one, other);
}

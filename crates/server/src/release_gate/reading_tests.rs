//! A pass gives every check the reading of the bytes it asks about, and of no others.

use super::super::archive::{cells_of, strings_of, xlsx_cells, xlsx_strings};
use super::super::tests::{package, rewrite_xlsx_part};
use super::*;

fn member<'a>(name: &'a str, bytes: &'a [u8]) -> Member<'a> {
    Member::new(name, bytes)
}

/// While a workbook is read once, another workbook is another reading and an unreadable one stays
/// unreadable; after the pass, nothing is kept.
#[test]
fn a_workbook_read_once_never_answers_for_another() {
    let one = package().xlsx;
    let two = rewrite_xlsx_part(&one, "xl/sharedStrings.xml", |xml| {
        xml.replacen("</t>", " (another workbook)</t>", 1)
    });
    let broken = b"not a workbook".to_vec();
    let (cells, strings) = (xlsx_cells(&one), xlsx_strings(&one));
    let (other_cells, other_strings) = (xlsx_cells(&two), xlsx_strings(&two));
    let no_cells = xlsx_cells(&broken);
    assert!(no_cells.is_err());
    assert_ne!(strings, other_strings);
    let copy = two.clone();
    let readings = Readings::default();
    let members = [member("a.xlsx", &one), member("c.xlsx", &broken)];
    {
        let _pass = Pass::over(&members.each_ref(), &readings);
        for _ in 0..2 {
            assert_eq!(xlsx_cells(&one), cells);
            assert_eq!(xlsx_strings(&one), strings);
            // Neither is a file of the pass.
            assert_eq!(xlsx_cells(&two), other_cells);
            assert_eq!(xlsx_strings(&copy), other_strings);
            assert_eq!(xlsx_cells(&broken), no_cells);
        }
        let again = cells_of(&one).expect("read");
        assert!(Arc::ptr_eq(&again, &cells_of(&one).expect("read")));
    }
    // One reading of each file of the pass, and one of the stranger each time it was asked for.
    assert_eq!(readings.work.of(Work::CellsRead), 2 + 2);
    let afresh = strings_of(&one).expect("read");
    assert!(!Arc::ptr_eq(&afresh, &strings_of(&one).expect("read")));
}

/// From one pass to the next only the very same bytes keep their reading, wherever they lie.
#[test]
fn the_next_pass_reads_a_file_that_changed_and_no_other() {
    let readings = Readings::default();
    let read = |bytes: &[u8]| {
        let members = [member("a.json", bytes)];
        let _pass = Pass::over(&members.each_ref(), &readings);
        json_of(bytes).map(|doc| doc["n"].clone())
    };
    let first = br#"{"n": 1}"#.to_vec();
    assert_eq!(read(&first), Ok(1.into()));
    assert_eq!(read(&first.clone()), Ok(1.into()));
    assert_eq!(readings.work.of(Work::JsonRead), 1);
    assert_eq!(read(br#"{"n": 2}"#), Ok(2.into()));
    assert_eq!(readings.work.of(Work::JsonRead), 2);
    let broken = read(b"{").expect_err("no JSON");
    let own = serde_json::from_slice::<Value>(b"{").expect_err("no JSON");
    assert_eq!(broken, own.to_string());
    assert_eq!(read(b"{"), Err(broken));
}

/// Two passes at once on one thread: the inner one's files are its own, and the outer one goes on
/// after it.
#[test]
fn a_pass_inside_another_ends_alone() {
    let (one, two) = (b"[1]".to_vec(), b"[2]".to_vec());
    let (outer, inner) = (Readings::default(), Readings::default());
    let a = [member("a", &one)];
    let _outer = Pass::over(&a.each_ref(), &outer);
    let first = json_of(&one).expect("read");
    {
        let b = [member("b", &two)];
        let _inner = Pass::over(&b.each_ref(), &inner);
        assert!(!Arc::ptr_eq(&first, &json_of(&one).expect("read")));
    }
    assert!(Arc::ptr_eq(&first, &json_of(&one).expect("read")));
}

/// A table reads as the reader that wants even rows reads it: the same rows, the same first fault.
#[test]
fn an_even_table_is_read_as_the_strict_reader_reads_it() {
    let files: [&[u8]; 9] = [
        b"",
        b"a,b\n",
        b"a,b\n1,2\n3,4\n",
        b"a,b\n1,2\n3\n5,6\n",
        b"a,b\n1,2,3\n",
        b"a,b\n1,\xff\n",
        b"\xff,b\n1,2\n",
        b"\n\na,\"b\n c\"\n1,\"2\"\"\"\n",
        b"\"\"\n\"\"\n",
    ];
    for bytes in files {
        let mut reader = csv::ReaderBuilder::new().from_reader(bytes);
        let headers = reader.headers().cloned().map_err(|e| e.to_string());
        let mut rows = Ok(Vec::new());
        for (i, record) in reader.records().enumerate() {
            match (record, &mut rows) {
                (Ok(record), Ok(read)) => read.push(record),
                (Err(e), Ok(_)) => rows = Err((i, e.to_string())),
                (_, Err(_)) => break,
            }
        }
        match even_csv_of(bytes) {
            Err(e) => assert_eq!(headers, Err(e), "{bytes:?}"),
            Ok(csv) => {
                assert_eq!(Ok(csv.headers()), headers.as_ref(), "{bytes:?}");
                match (csv.rows(), &rows) {
                    (Ok(got), Ok(want)) => assert_eq!(got, want.as_slice(), "{bytes:?}"),
                    (Err(got), Err(want)) => assert_eq!(got, want, "{bytes:?}"),
                    (got, want) => panic!("{bytes:?}: {got:?} and not {want:?}"),
                }
            }
        }
    }
}

/// A text is searched once in a pass when nothing is in it, each time when something is, and
/// each search answers for itself.
#[test]
fn only_a_text_with_nothing_in_it_is_remembered() {
    let looks = std::cell::Cell::new(0);
    let ask = |search, text: &str, nothing: bool| {
        nothing_in(search, text, || {
            looks.set(looks.get() + 1);
            nothing
        })
    };
    let readings = Readings::default();
    {
        let _pass = Pass::over(&[], &readings);
        assert!(ask(Search::Style, "clean", true));
        assert!(ask(Search::Style, "clean", true));
        assert_eq!(looks.get(), 1);
        // Another search of the same text, and the same search of another text.
        assert!(!ask(Search::Secrets, "clean", false));
        assert!(!ask(Search::Style, "clean ", false));
        assert!(!ask(Search::Style, "clean ", false));
        assert_eq!(looks.get(), 4);
    }
    // The next pass remembers nothing of it, and outside a pass nothing is remembered.
    let _pass = Pass::over(&[], &readings);
    assert!(!ask(Search::Style, "clean", false));
    drop(_pass);
    assert!(ask(Search::Style, "clean", true));
    assert!(!ask(Search::Style, "clean", false));
    assert_eq!(looks.get(), 7);
}

/// A row lies in the shared document; a document of another shape has no rows.
#[test]
fn rows_are_the_list_and_nothing_else() {
    let doc = Arc::new(serde_json::json!({ "findings": [1, 2], "note": "x" }));
    assert_eq!(Rows::under(Arc::clone(&doc), "findings").len(), 2);
    assert!(Rows::under(Arc::clone(&doc), "note").is_empty());
    assert!(Rows::under(Arc::clone(&doc), "absent").is_empty());
    assert!(Rows::of(doc).is_empty());
    assert_eq!(Rows::of(Arc::new(serde_json::json!([3]))).len(), 1);
    assert!(Rows::default().is_empty());
}

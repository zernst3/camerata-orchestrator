//! The rule's own text: the docs that mention ignoring a test agree with #361, and the check's
//! sources keep the house style for lists.

use crate::list::{self, Reason};
use std::path::Path;

fn read(root: &Path, rel: &str) -> String {
    std::fs::read_to_string(root.join(rel)).unwrap_or_else(|e| {
        panic!("{rel} could not be read ({e}), so its text cannot be checked against #361")
    })
}

/// The paragraphs of `text`: runs of lines between blank lines (a bare `#` is a blank line in a
/// shell comment block).
fn paragraphs(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    for line in text.lines() {
        let bare = line.trim();
        if bare.is_empty() || bare == "#" {
            if !current.is_empty() {
                out.push(std::mem::take(&mut current));
            }
            continue;
        }
        current.push_str(bare);
        current.push(' ');
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

/// Review round 2, must-fix 3: a doc that ties the known-red flag of the self-measurement
/// harness to ignoring a test says that a deliberately red measurement is never ignored; it
/// does not keep the flag "for the next ignored measurement", which #361 forbids.
#[test]
fn the_known_red_flag_docs_say_a_red_measurement_is_never_ignored() {
    let root = crate::workspace_root();
    let mut wrong = Vec::new();
    for rel in ["docs/TECHNICAL.md", "scripts/self-measurement.sh"] {
        for paragraph in paragraphs(&read(&root, rel)) {
            let ties_flag_to_ignore =
                paragraph.contains("--include-known-red") && paragraph.contains("ignore");
            if ties_flag_to_ignore && !paragraph.contains("never ignored") {
                wrong.push(format!("{rel}: {paragraph}"));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "a paragraph ties --include-known-red to an ignored measurement without saying a red \
         measurement is never ignored (#361):\n{}",
        wrong.join("\n")
    );
}

/// The words of `text` with comment markers dropped and whitespace collapsed, so a list that
/// wraps over two doc lines reads as one.
fn prose(text: &str) -> String {
    let mut out = String::new();
    for line in text.lines() {
        let bare = line.trim_start();
        let bare = ["//!", "///", "//"]
            .iter()
            .find_map(|m| bare.strip_prefix(m))
            .unwrap_or(bare);
        out.push_str(bare.trim());
        out.push(' ');
    }
    out
}

/// The serial commas in lists of code spans: three or more spans with a comma before the last
/// "and" or "or", where each of the two items before that comma ends with a code span and at
/// most a short tail such as a closing parenthesis.
/// A comma before "and" that ends a clause is not a list and is left alone: only the code span
/// form can be told apart mechanically.
fn serial_commas(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut hits = Vec::new();
    for (at, _) in chars.iter().enumerate().filter(|(_, c)| **c == ',') {
        let rest: String = chars[at + 1..].iter().take(5).collect();
        if !(rest.starts_with(" and ") || rest.starts_with(" or ")) {
            continue;
        }
        let Some(span_open) = code_span_before(&chars, at) else {
            continue;
        };
        // The item before is the span alone: only spaces back to the comma that ends the
        // item before it.
        let mut k = span_open;
        while k > 0 && chars[k - 1] == ' ' {
            k -= 1;
        }
        if k == 0 || chars[k - 1] != ',' || code_span_before(&chars, k - 1).is_none() {
            continue;
        }
        let from = k.saturating_sub(60);
        hits.push(chars[from..(at + 6).min(chars.len())].iter().collect());
    }
    hits
}

/// The index of the opening backtick of a code span that ends just before `comma`, allowing a
/// tail of at most 40 characters that holds no comma or backtick.
fn code_span_before(chars: &[char], comma: usize) -> Option<usize> {
    let mut k = comma;
    let mut tail = 0;
    while k > 0 && chars[k - 1] != '`' {
        if chars[k - 1] == ',' || tail == 40 {
            return None;
        }
        k -= 1;
        tail += 1;
    }
    let close = k.checked_sub(1)?;
    let open = chars[..close].iter().rposition(|c| *c == '`')?;
    (open + 1 < close).then_some(open)
}

#[test]
fn the_serial_comma_finder_sees_a_code_span_list_and_not_a_clause() {
    let tick = '`';
    let list = format!("needs {tick}-p{tick}, {tick}--lib{tick}, and {tick}--exact{tick}.");
    assert_eq!(serial_commas(&list).len(), 1, "{list}");
    let or_list = format!("{tick}--test x{tick}, {tick}--lib{tick}, or {tick}None{tick}");
    assert_eq!(serial_commas(&or_list).len(), 1, "{or_list}");
    let tailed = format!("({tick}--lib{tick} for {tick}src/{tick}), {tick}--ignored{tick}, and x");
    assert_eq!(serial_commas(&tailed).len(), 1, "{tailed}");
    for fine in [
        format!("{tick}-p{tick}, {tick}--lib{tick} and {tick}--exact{tick}"),
        format!("the package of {tick}file{tick}, or {tick}None{tick} when none"),
        "a harness, for one reason, and every test has a row".to_string(),
    ] {
        assert!(serial_commas(&fine).is_empty(), "{fine}");
    }
}

/// Review round 2, must-fix 4: the check's sources write a list with no comma before the last
/// "and" or "or". A code span list is checked here; a clause comma cannot be told apart from a
/// serial one by a machine, so prose lists are read by the reviewer.
#[test]
fn the_check_sources_have_no_serial_comma_in_a_code_span_list() {
    let dir = crate::workspace_root().join("crates/test-env/tests/ignore_allowlist");
    let mut hits = Vec::new();
    let mut entries: Vec<_> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{} could not be read ({e})", dir.display()))
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "rs"))
        .collect();
    entries.sort();
    assert!(!entries.is_empty(), "no source file in {}", dir.display());
    for path in entries {
        let text = std::fs::read_to_string(&path).unwrap();
        for hit in serial_commas(&prose(&text)) {
            hits.push(format!("{}: ...{hit}", path.display()));
        }
    }
    assert!(
        hits.is_empty(),
        "a serial comma in a list (drop the comma before the last \"and\" or \"or\"):\n{}",
        hits.join("\n")
    );
}

/// #832: the compiled-PDF key check (a key printed only in a compiled report PDF is refused)
/// takes seconds and needs only the PDF compiler, which every CI test job installs. It runs in
/// the normal test gate: its source has no ignore attribute, and the allowlist has neither a row
/// for it nor its old local gate step. Putting the ignore back, or the row, turns this red.
#[test]
fn the_compiled_pdf_key_check_is_not_ignored_and_has_no_allowlist_row() {
    let root = crate::workspace_root();
    let file = "crates/server/src/release_gate/evasion_tests.rs";
    let name = "a_compiled_pdf_with_a_key_in_its_text_is_refused_by_the_rendered_text_check";
    let source = read(&root, file);
    assert!(
        source.contains(&format!("fn {name}(")),
        "{file} no longer defines {name}; the compiled-PDF key check must not disappear"
    );
    let ignored: Vec<usize> = crate::scan::scan(&source)
        .ignores
        .iter()
        .filter(|i| i.name.as_deref() == Some(name))
        .map(|i| i.line)
        .collect();
    assert!(
        ignored.is_empty(),
        "{file}::{name} is ignored again (line {ignored:?}); it runs in the normal test gate \
         because CI installs the PDF compiler (#832)"
    );
    let list = read(&root, crate::LIST);
    let stale: Vec<&str> = list
        .lines()
        .filter(|l| l.contains(name) || l.contains("compiled-pdf-key-check"))
        .collect();
    assert!(
        stale.is_empty(),
        "{} still lists the compiled-PDF key check, which is no longer ignored (#832): {stale:?}",
        crate::LIST
    );
}

/// The real allowlist row for the live network skeleton compile test names its gate step, and
/// that step is defined as a `gate step` line. Deleting the suffix and the step together turns
/// this red even though the check then has no step to judge.
#[test]
fn the_generated_skeleton_compiles_row_names_its_gate_step() {
    let root = crate::workspace_root();
    let list = list::parse(&read(&root, crate::LIST), crate::LIST);
    assert!(
        list.refusals.is_empty(),
        "{} has refusals:\n{}",
        crate::LIST,
        list.refusals.join("\n")
    );
    let row = list
        .rows
        .iter()
        .find(|row| {
            row.file == "crates/scaffold/src/skeleton.rs"
                && row.name == "generated_skeleton_compiles"
        })
        .unwrap_or_else(|| {
            panic!(
                "{} has no row for crates/scaffold/src/skeleton.rs::generated_skeleton_compiles",
                crate::LIST
            )
        });
    let step = match &row.reason {
        Reason::Plain { step: Some(step) } => step,
        Reason::Plain { step: None } => panic!(
            "the generated_skeleton_compiles row names no gate step; write `live network (gate \
             step <name>)` and define the step so the check holds it"
        ),
        Reason::WallTime { .. } => {
            panic!("the generated_skeleton_compiles row is live network, not wall time")
        }
    };
    assert!(
        list.steps.iter().any(|defined| &defined.name == step),
        "the generated_skeleton_compiles row names the gate step {step}, which has no `gate step \
         {step}: <command>` line on {}",
        crate::LIST
    );
}

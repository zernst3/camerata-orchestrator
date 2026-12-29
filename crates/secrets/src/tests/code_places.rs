//! Which part of a file is certainly code. A bare word in code is a variable and hides a row; in a
//! comment or a text it is the value itself.

use crate::own_name::language::Language;

/// `C` stands in code and `x` does not. The texts hold no other word with one of the two letters.
fn check(path: &str, text: &str) -> Result<(), String> {
    let mut language = Language::of(text, Some(path));
    let wrong: Vec<usize> = text
        .bytes()
        .enumerate()
        .filter(|(at, b)| matches!(b, b'C' | b'x') && language.is_code(*at) != (*b == b'C'))
        .map(|(at, _)| at)
        .collect();
    if wrong.is_empty() {
        Ok(())
    } else {
        Err(format!("{path}: {text:?} at {wrong:?}"))
    }
}

fn all(path: &str, texts: &[&str]) {
    let wrong: Vec<String> = texts.iter().filter_map(|t| check(path, t).err()).collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn a_script_is_code_outside_its_texts_and_comments() {
    all(
        "a.ts",
        &[
            "C",
            "C'x'C\"x\"C`x`C",
            "C('x\\'x', C)",
            "C /*x*/C//x\nC",
            "#!x\nC",
            "`x${C}x`C",
            "`x$x{x`C",
            "`x\\`x`C",
            "`x${`x${C}x`}x`C",
            "`x${{ a: C }}x`C",
            "a.#b = C",
            "C < b && C",
            "C <T>(b) => C",
            // What a slash means depends on what stands in front of it.
            "C / b / 'x'",
            "C = /x'x/ .C",
            "C = /x[/']x/.C",
            "C = /x\\/x'/.C",
            "return /x'x/.C",
            "b.return / C / 'x'",
            "2 / C / 'x'",
            "'x' / C / 'x'",
            "`x` / C / 'x'",
            "`x${C}x` / C / 'x'",
            "`x${/x'x/}x`C",
            "b[1] / C / 'x'",
            "b! / C / 'x'",
            "b != /x'x/.C",
            "(b) / C\nC",
            "b /*x*/ / C / 'x'",
            "b = /*x*/ /x'x/.C",
        ],
    );
}

#[test]
fn a_script_with_markup_is_read_up_to_the_markup() {
    all(
        "a.tsx",
        &[
            "C = 1;\nb = <p>x</p>",
            "C = <>x</>",
            "return <p>x</p>",
            "C < b && C",
            "b.return < C",
        ],
    );
    // Beside a bracket a slash can be both.
    all("a.ts", &["C;\n(b) / 'x'", "C;\n{ } / b / x"]);
}

#[test]
fn python_and_go_are_code_outside_their_texts_and_comments() {
    all(
        "a.py",
        &[
            "C # x\nC",
            "'x'C",
            "'''x'x''x\nx'''C",
            "\"\"\"x\"\"\"C",
            "f'x{b}x'C",
            "'x{x'C",
            "C + \\\nC",
            "C + \\\r\nC",
            "'x\\\nx'C",
            "'x\\\r\nx'C",
            "C / 2 / C",
            "C < C",
            "C // 2 + C",
        ],
    );
    all("a.go", &["C // x\nC", "`x\\`C", "`x\nx`C", "\"x\"C /*x*/C"]);
}

/// Something that no code of its language holds: nobody knows since where the reading was wrong.
#[test]
fn a_file_that_reads_strangely_has_no_code() {
    all(
        "a.ts",
        &[
            "x\n---\nx",
            "# x",
            "x #",
            "x 'x",
            "x `x",
            "x /*x",
            "x = /x",
            "x = /x\n/",
            "(x",
            "x)",
            "(x]",
            "`x${x`",
            "x \\ x",
            "<!x",
            "x <?x",
        ],
    );
    all(
        "a.py",
        &[
            "x ? x", "$x", "`x`", "x \\ x", "f'x{x'", "Rf'x{x'", "'x\nx'", "'''x''",
        ],
    );
    all("a.go", &["`x", "x \\ x"]);
    all("a.rb", &["x"]);
    all("a", &["x"]);
}

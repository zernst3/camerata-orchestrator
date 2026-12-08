//! Where code is test-only, and which function a byte offset sits in. Everything here reads
//! MASKED code ([`crate::lex::mask`]), so braces in literals and comments never count.
//!
//! Soundness direction: a region the reader cannot place is production. Test-only is claimed
//! only for an item under `#[cfg(test)]`, `#[test]` or `#[tokio::test..]`, or a whole file the
//! crate compiles only for tests. Anything else (`cfg(any(test, ..))`, an inline module this
//! reader does not follow) stays production, so the guard checks it.

use std::ops::Range;

use crate::lex::is_ident_byte;

/// A `mod name;` declared under `#[cfg(test)]`, with its `#[path = ".."]` if it has one.
#[derive(Debug, PartialEq, Eq)]
pub struct TestModDecl {
    pub name: String,
    pub path_attr: Option<String>,
}

/// A function body: its name and the byte range of its `{ .. }`.
#[derive(Debug)]
pub struct FnBody {
    pub name: String,
    pub body: Range<usize>,
}

/// The file-level facts the guard needs.
#[derive(Debug, Default)]
pub struct Regions {
    /// The whole file is test-only (`#![cfg(test)]` before its first item).
    pub whole_file_test: bool,
    pub test_ranges: Vec<Range<usize>>,
    pub test_mod_decls: Vec<TestModDecl>,
    pub fns: Vec<FnBody>,
}

impl Regions {
    pub fn is_test(&self, at: usize) -> bool {
        self.whole_file_test || self.test_ranges.iter().any(|r| r.contains(&at))
    }

    /// The innermost function whose body holds `at`.
    pub fn enclosing_fn(&self, at: usize) -> Option<&FnBody> {
        self.fns
            .iter()
            .filter(|f| f.body.contains(&at))
            .min_by_key(|f| f.body.len())
    }
}

/// Read the regions of `masked`; `source` is the unmasked text, for `#[path = ".."]` values.
pub fn regions(source: &str, masked: &str) -> Regions {
    let mut out = Regions {
        whole_file_test: top_inner_attributes(masked)
            .iter()
            .any(|a| a == "cfg(test)"),
        ..Regions::default()
    };
    let bytes = masked.as_bytes();
    let mut i = 0;
    while let Some(at) = masked[i..].find("#[").map(|p| p + i) {
        let attrs = attribute_run(bytes, at);
        let item_start = skip_ws(bytes, attrs.end);
        let test_only = attrs
            .names
            .iter()
            .any(|a| a == "cfg(test)" || a == "test" || a.starts_with("tokio::test"));
        if test_only {
            let item_end = item_end(bytes, item_start);
            if let Some(name) = mod_decl_name(&masked[item_start..item_end]) {
                out.test_mod_decls.push(TestModDecl {
                    name,
                    path_attr: attrs.path.map(|r| source[r].to_string()),
                });
            }
            out.test_ranges.push(at..item_end);
        }
        i = attrs.end.max(at + 2);
    }
    out.fns = fn_bodies(masked);
    out
}

/// The file's own inner attributes (`#![..]`), whitespace removed: only those before its first
/// item apply to the whole file. A `#![cfg(test)]` further down belongs to the inline module it
/// sits in, which this reader does not follow, so that module stays production.
fn top_inner_attributes(masked: &str) -> Vec<String> {
    let bytes = masked.as_bytes();
    let mut out = Vec::new();
    let mut i = skip_ws(bytes, 0);
    while bytes[i..].starts_with(b"#!") {
        let open = skip_ws(bytes, i + 2);
        if bytes.get(open) != Some(&b'[') {
            break;
        }
        let Some(close) = matching(bytes, open) else {
            break;
        };
        out.push(squash(&masked[open + 1..close]));
        i = skip_ws(bytes, close + 1);
    }
    out
}

struct AttributeRun {
    /// Each attribute's content with whitespace removed (`cfg(test)`, `tokio::test(..)`).
    names: Vec<String>,
    /// The byte range of a `#[path = "..."]` literal's body, if one is in the run.
    path: Option<Range<usize>>,
    end: usize,
}

/// Every `#[..]` attribute from `at` on, up to the item they annotate.
fn attribute_run(bytes: &[u8], at: usize) -> AttributeRun {
    let mut names = Vec::new();
    let mut path = None;
    let mut i = at;
    while bytes[i..].starts_with(b"#[") {
        let close = matching(bytes, i + 1).unwrap_or(bytes.len() - 1);
        let text = String::from_utf8_lossy(&bytes[i + 2..close]).to_string();
        let name = squash(&text);
        if name.starts_with("path=\"") {
            let open = i + 2 + text.find('"').unwrap_or(0);
            let shut = open
                + 1
                + text[text.find('"').unwrap_or(0) + 1..]
                    .find('"')
                    .unwrap_or(0);
            path = Some(open + 1..shut);
        }
        names.push(name);
        i = skip_ws(bytes, close + 1);
    }
    AttributeRun {
        names,
        path,
        end: i,
    }
}

/// The name in `mod name;` (with any visibility), or `None` for another item.
fn mod_decl_name(item: &str) -> Option<String> {
    let item = item.trim();
    let item = item.strip_suffix(';')?.trim_end();
    let words: Vec<&str> = item.split_whitespace().collect();
    match words.as_slice() {
        ["mod", name] => Some((*name).to_string()),
        [vis, "mod", name] if vis.starts_with("pub") => Some((*name).to_string()),
        _ => None,
    }
}

/// The end of the item starting at `start`: just past its `;` or its closing `}`, whichever
/// comes first at nesting depth zero.
fn item_end(bytes: &[u8], start: usize) -> usize {
    item_span(bytes, start).0
}

/// [`item_end`], plus the offset of the item's opening `{` when it has a braced body.
fn item_span(bytes: &[u8], start: usize) -> (usize, Option<usize>) {
    let mut depth = 0i32;
    let mut i = start;
    while i < bytes.len() {
        match bytes[i] {
            b'(' | b'[' => depth += 1,
            b')' | b']' => depth -= 1,
            b';' if depth == 0 => return (i + 1, None),
            b'{' if depth == 0 => {
                return (matching(bytes, i).map_or(bytes.len(), |c| c + 1), Some(i));
            }
            _ => {}
        }
        i += 1;
    }
    (bytes.len(), None)
}

/// The offset of the bracket closing the one at `open` (`(`, `[` or `{`).
fn matching(bytes: &[u8], open: usize) -> Option<usize> {
    let (o, c) = match bytes[open] {
        b'(' => (b'(', b')'),
        b'[' => (b'[', b']'),
        b'{' => (b'{', b'}'),
        _ => return None,
    };
    let mut depth = 0usize;
    for (i, b) in bytes.iter().enumerate().skip(open) {
        if *b == o {
            depth += 1;
        } else if *b == c {
            depth -= 1;
            if depth == 0 {
                return Some(i);
            }
        }
    }
    None
}

/// Every `fn name .. { body }` in the file (bodiless trait declarations are skipped).
fn fn_bodies(masked: &str) -> Vec<FnBody> {
    let bytes = masked.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(at) = masked[i..].find("fn").map(|p| p + i) {
        i = at + 2;
        let starts_word = at == 0 || !is_ident_byte(bytes[at - 1]);
        let after = bytes.get(at + 2).copied().unwrap_or(b' ');
        if !starts_word || !after.is_ascii_whitespace() {
            continue;
        }
        let name_start = skip_ws(bytes, at + 2);
        let name_end = (name_start..bytes.len())
            .find(|&k| !is_ident_byte(bytes[k]))
            .unwrap_or(bytes.len());
        if name_end == name_start {
            continue;
        }
        if let (end, Some(open)) = item_span(bytes, name_end) {
            out.push(FnBody {
                name: masked[name_start..name_end].to_string(),
                body: open..end,
            });
        }
    }
    out
}

fn skip_ws(bytes: &[u8], mut i: usize) -> usize {
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    i
}

fn squash(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lex::mask;

    fn read(src: &str) -> Regions {
        regions(src, &mask(src))
    }

    #[test]
    fn a_cfg_test_module_is_test_and_code_after_it_is_not() {
        let src =
            "fn a() {}\n#[cfg(test)]\nmod tests {\n    fn b() { let s = \"}\"; }\n}\nfn c() {}\n";
        let r = read(src);
        assert!(!r.is_test(src.find("fn a").unwrap()));
        assert!(r.is_test(src.find("fn b").unwrap()));
        assert!(!r.is_test(src.find("fn c").unwrap()), "{r:?}");
    }

    #[test]
    fn test_attributes_and_declared_test_modules_are_found() {
        let src = "#[cfg(test)]\n#[path = \"x_tests.rs\"]\nmod x_tests;\n#[cfg(test)]\npub(crate) mod y;\n\
                   #[tokio::test(flavor = \"multi_thread\")]\nasync fn t() { body(); }\nmod z;\n";
        let r = read(src);
        assert_eq!(
            r.test_mod_decls,
            vec![
                TestModDecl {
                    name: "x_tests".into(),
                    path_attr: Some("x_tests.rs".into())
                },
                TestModDecl {
                    name: "y".into(),
                    path_attr: None
                },
            ]
        );
        assert!(r.is_test(src.find("body").unwrap()));
        assert!(!r.is_test(src.find("mod z").unwrap()));
    }

    #[test]
    fn only_an_inner_cfg_test_before_the_first_item_marks_the_whole_file() {
        assert!(read("// note\n#![allow(x)]\n#![ cfg( test ) ]\nfn f() {}\n").whole_file_test);
        assert!(read("#![cfg(test)]").whole_file_test);
        assert!(!read("fn f() {}\nmod m {\n    #![cfg(test)]\n}\n").whole_file_test);
        assert!(!read("use a::b;\n#![cfg(test)]\n").whole_file_test);
        assert!(!read("#![cfg(any(test, x))]\nfn f() {}\n").whole_file_test);
        assert!(!read("#[cfg(test)]\nmod m;\n").whole_file_test);
    }

    #[test]
    fn cfg_any_test_is_production() {
        let src = "#[cfg(any(test, feature = \"x\"))]\nfn helper() { work(); }\n";
        assert!(!read(src).is_test(src.find("work").unwrap()));
    }

    #[test]
    fn the_innermost_function_encloses_an_offset() {
        let src = "impl A {\n    fn outer(&self) -> u8 {\n        fn inner() { here(); }\n        there()\n    }\n}\n";
        let r = read(src);
        assert_eq!(
            r.enclosing_fn(src.find("here").unwrap()).unwrap().name,
            "inner"
        );
        assert_eq!(
            r.enclosing_fn(src.find("there").unwrap()).unwrap().name,
            "outer"
        );
        assert!(r.enclosing_fn(src.find("impl").unwrap()).is_none());
    }
}

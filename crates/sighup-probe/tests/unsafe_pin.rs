#![allow(clippy::unwrap_used)]
//! The exception cannot grow (owner ruling on PR 918, round 3).
//!
//! - No crate of the workspace but this one contains the `unsafe` keyword.
//! - This crate contains it exactly once, as one block.
//! - This crate's lints are the workspace's with `unsafe_code` at "deny" instead of "forbid".
//!
//! Each Rust file is lexed (proc-macro2), so a comment or a string that says "unsafe" does not
//! count and an `unsafe` inside a macro call does. The keyword is spelled out of two halves so
//! this file does not hold it.

use std::path::{Path, PathBuf};

use proc_macro2::{TokenStream, TokenTree};

/// The keyword this test counts.
fn keyword() -> String {
    ["un", "safe"].concat()
}

/// The repository's root (this crate sits at crates/sighup-probe).
fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap()
        .to_path_buf()
}

/// The root manifest, parsed.
fn workspace() -> toml::Value {
    toml::from_str(&std::fs::read_to_string(root().join("Cargo.toml")).unwrap()).unwrap()
}

/// The folders of the workspace's members, as the root manifest lists them.
fn members() -> Vec<PathBuf> {
    workspace()["workspace"]["members"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| root().join(m.as_str().unwrap()))
        .collect()
}

/// Every Rust file under `dir`, skipping build output.
fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            if path.file_name().is_some_and(|n| n == "target") {
                continue;
            }
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// Each place `keyword` is a token of `tokens` (descending into every group), with whether the
/// next token is a `{ ... }` group (a block).
fn keyword_uses(tokens: TokenStream, keyword: &str, uses: &mut Vec<bool>) {
    let mut iter = tokens.into_iter().peekable();
    while let Some(tree) = iter.next() {
        match tree {
            TokenTree::Ident(ident) if ident == keyword => {
                let block = matches!(
                    iter.peek(),
                    Some(TokenTree::Group(g)) if g.delimiter() == proc_macro2::Delimiter::Brace
                );
                uses.push(block);
            }
            TokenTree::Group(group) => keyword_uses(group.stream(), keyword, uses),
            _ => {}
        }
    }
}

/// The uses of the keyword in one file. A file that does not lex fails the test, so a file the
/// test cannot read is never passed over.
fn uses_in(file: &Path) -> Vec<bool> {
    let text = std::fs::read_to_string(file).unwrap();
    let tokens: TokenStream = text
        .parse()
        .unwrap_or_else(|e| panic!("{} does not lex: {e:?}", file.display()));
    let mut uses = Vec::new();
    keyword_uses(tokens, &keyword(), &mut uses);
    uses
}

#[test]
fn only_this_crate_holds_unsafe_and_only_one_block_of_it() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut elsewhere = Vec::new();
    let mut here_uses = Vec::new();
    let mut scanned = 0;
    for member in members() {
        let mut files = Vec::new();
        rust_files(&member, &mut files);
        for file in files {
            scanned += 1;
            let uses = uses_in(&file);
            if member == here {
                here_uses.extend(uses.into_iter().map(|block| (file.clone(), block)));
            } else if !uses.is_empty() {
                elsewhere.push(file);
            }
        }
    }
    assert!(
        scanned > 100,
        "the scan found the workspace's files: {scanned}"
    );
    assert!(
        elsewhere.is_empty(),
        "only crates/sighup-probe may hold {}; found in {elsewhere:#?}",
        keyword()
    );
    assert_eq!(
        here_uses.len(),
        1,
        "crates/sighup-probe holds exactly one {} block: {here_uses:#?}",
        keyword()
    );
    assert!(
        here_uses[0].1,
        "its one use is a block, not an {} fn, impl or trait: {here_uses:#?}",
        keyword()
    );
}

/// The scan finds the keyword where a real block would be, inside a macro call too, and not in
/// comments or strings.
#[test]
fn the_scan_counts_code_and_not_comments_or_strings() {
    let k = keyword();
    let count = |src: &str| {
        let mut uses = Vec::new();
        keyword_uses(src.parse().unwrap(), &k, &mut uses);
        uses
    };
    assert_eq!(count(&format!("fn f() {{ let x = {k} {{ 1 }}; }}")), [true]);
    assert_eq!(count(&format!("m!({{ {k} {{ g() }} }});")), [true]);
    assert_eq!(
        count(&format!("{k} fn f() {{}} {k} impl Send for X {{}}")),
        [false, false]
    );
    assert!(count(&format!(
        "// {k} {{}}\n/// {k}\nconst S: &str = \"{k} {{}}\";"
    ))
    .is_empty());
}

#[test]
fn this_crate_copies_every_workspace_lint_with_unsafe_code_denied() {
    let mut expected = workspace()["workspace"]["lints"].clone();
    assert_eq!(
        expected["rust"]["unsafe_code"].as_str(),
        Some("forbid"),
        "the workspace still forbids unsafe code"
    );
    expected["rust"]["unsafe_code"] = toml::Value::String("deny".into());
    let own: toml::Value = toml::from_str(
        &std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml")).unwrap(),
    )
    .unwrap();
    assert_eq!(own["lints"], expected);
}

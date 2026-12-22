//! #1066: a `tsconfig.json` with `//` and `/* */` comments or trailing commas (what `tsc --init`
//! writes) is read by the import graph the checks share, as `tsc` reads it. A file that still
//! does not parse is never guessed at: it stays an unread config, with no alias.

use super::*;

fn files(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(p, c)| (p.to_string(), c.to_string()))
        .collect()
}

/// A repo whose one alias lives in `tsconfig` and whose importer imports through it. The edges
/// the graph finds, as `(from, to)`.
fn edges_with(tsconfig: &str) -> Vec<(String, String)> {
    let f = files(&[
        ("tsconfig.json", tsconfig),
        (
            "src/controllers/orders.ts",
            "import { repo } from '@/repositories/orders';\n",
        ),
        ("src/repositories/orders.ts", "export const repo = {};\n"),
    ]);
    build_import_graph(&f)
        .into_iter()
        .map(|e| (e.from_file, e.to_file))
        .collect()
}

fn the_alias_edge() -> Vec<(String, String)> {
    vec![(
        "src/controllers/orders.ts".to_string(),
        "src/repositories/orders.ts".to_string(),
    )]
}

#[test]
fn a_line_comment_in_a_tsconfig_is_read() {
    let tsconfig =
        "{\n  // the alias every file uses\n  \"compilerOptions\": {\"baseUrl\": \".\", \
                    \"paths\": {\"@/*\": [\"src/*\"]}}\n}\n";
    assert_eq!(edges_with(tsconfig), the_alias_edge());
}

#[test]
fn a_block_comment_in_a_tsconfig_is_read() {
    let tsconfig = "{\n  /* the alias\n     every file uses */\n  \"compilerOptions\": \
                    {\"baseUrl\": \".\", \"paths\": {\"@/*\": [\"src/*\"]}}\n}\n";
    assert_eq!(edges_with(tsconfig), the_alias_edge());
}

#[test]
fn a_trailing_comma_in_a_tsconfig_object_is_read() {
    let tsconfig = "{\"compilerOptions\": {\"baseUrl\": \".\", \"paths\": {\"@/*\": \
                    [\"src/*\"]},},}";
    assert_eq!(edges_with(tsconfig), the_alias_edge());
}

#[test]
fn a_trailing_comma_in_a_tsconfig_array_is_read() {
    let tsconfig =
        "{\"compilerOptions\": {\"baseUrl\": \".\", \"paths\": {\"@/*\": [\"src/*\",]}}}";
    assert_eq!(edges_with(tsconfig), the_alias_edge());
}

#[test]
fn a_comment_marker_inside_a_string_is_not_a_comment() {
    // `http://` and a glob's `/*` sit inside strings next to a real comment: the strings stay
    // as written, so the alias still resolves.
    let tsconfig = "{\n  // schema\n  \"$schema\": \"http://json.schemastore.org/tsconfig\",\n  \
                    \"include\": [\"src/**/*\"],\n  \"compilerOptions\": {\"baseUrl\": \".\", \
                    \"paths\": {\"@/*\": [\"src/*\"]}}\n}\n";
    assert_eq!(edges_with(tsconfig), the_alias_edge());
}

#[test]
fn a_plain_tsconfig_with_comment_markers_in_strings_is_still_read() {
    // The twin: no comment at all, so strict JSON reads it as it always did.
    let tsconfig = "{\"$schema\": \"http://json.schemastore.org/tsconfig\", \"include\": \
                    [\"src/**/*\"], \"compilerOptions\": {\"baseUrl\": \".\", \"paths\": \
                    {\"@/*\": [\"src/*\"]}}}";
    assert_eq!(edges_with(tsconfig), the_alias_edge());
}

#[test]
fn a_tsconfig_that_still_does_not_parse_after_its_comments_are_removed_gives_no_alias() {
    for broken in [
        // Not JSON at all.
        "{ not valid json !!",
        // A comment that never closes: the rest of the file is not guessed at.
        "{\"compilerOptions\": {\"baseUrl\": \".\", \"paths\": {\"@/*\": [\"src/*\"]}}} /* open",
        // A comment does not make a missing brace valid.
        "{\n  // note\n  \"compilerOptions\": {\"baseUrl\": \".\", \"paths\": {\"@/*\": \
         [\"src/*\"]}\n",
    ] {
        assert!(edges_with(broken).is_empty(), "{broken}");
    }
}

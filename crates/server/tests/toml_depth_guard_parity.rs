//! Every `toml` parse of a scanned repository's file is behind the depth check (#990).
//!
//! The `toml` parser recurses once per level of nesting and overflows a 2 MiB runtime worker on
//! a hostile manifest long before its own recursion limit; an overflow aborts the process.
//! `camerata_ai_detect::toml_guard` measures the nesting first and refuses a text past
//! `MAX_TOML_NESTING`. This test holds the source of every file that parses a scanned
//! repository's TOML to the guard: outside its tests, no call of the `toml` parser itself.
//! The stack is pinned by `app_job_stack_tests::a_manifest_nested_past_the_toml_depth_limit_is_listed_not_read_on_two_mib_workers`
//! and the guard's own 2 MiB test.
//!
//! A new file that parses a scanned repository's TOML joins [`SCAN_TOML_READERS`].

/// The files that parse a scanned repository's TOML, with their text.
const SCAN_TOML_READERS: [(&str, &str); 10] = [
    (
        "ai-detect/src/lib.rs",
        include_str!("../../ai-detect/src/lib.rs"),
    ),
    (
        "checks/src/architecture_config.rs",
        include_str!("../../checks/src/architecture_config.rs"),
    ),
    (
        "checks/src/extract/resolver/cargo_crates.rs",
        include_str!("../../checks/src/extract/resolver/cargo_crates.rs"),
    ),
    (
        "checks/src/manifest.rs",
        include_str!("../../checks/src/manifest.rs"),
    ),
    (
        "checks/src/dead_code_checker/manifests.rs",
        include_str!("../../checks/src/dead_code_checker/manifests.rs"),
    ),
    (
        "checks/src/dead_code_checker/rust_pass.rs",
        include_str!("../../checks/src/dead_code_checker/rust_pass.rs"),
    ),
    (
        "checks/src/supabase/config.rs",
        include_str!("../../checks/src/supabase/config.rs"),
    ),
    (
        "server/src/dep_scope.rs",
        include_str!("../src/dep_scope.rs"),
    ),
    (
        "server/src/dep_scope/python.rs",
        include_str!("../src/dep_scope/python.rs"),
    ),
    (
        "server/src/runtime_audit/detect.rs",
        include_str!("../src/runtime_audit/detect.rs"),
    ),
];

/// Ways to call the `toml` parser directly.
const RAW_PARSES: [&str; 5] = [
    "parse::<toml::",
    "toml::from_str",
    "toml::de::from_str",
    "toml::Value = ",
    "toml::Table = ",
];

/// The text before the file's inline test module (`#[cfg(test)] mod name {`): the tests may parse
/// fixed text directly. A test module in its own file (`mod tests;`) cuts nothing.
fn production(source: &str) -> &str {
    let mut from = 0;
    while let Some(i) = source[from..].find("#[cfg(test)]\nmod ") {
        let at = from + i;
        let line_end = source[at + 13..]
            .find('\n')
            .map_or(source.len(), |n| at + 13 + n);
        if source[at..line_end].trim_end().ends_with('{') {
            return &source[..at];
        }
        from = line_end;
    }
    source
}

/// Each line of `source` (outside comments) that calls the `toml` parser directly.
fn raw_parses(source: &str) -> Vec<String> {
    production(source)
        .lines()
        .map(str::trim)
        .filter(|l| !l.starts_with("//"))
        .filter(|l| RAW_PARSES.iter().any(|raw| l.contains(raw)))
        .map(str::to_string)
        .collect()
}

#[test]
fn every_toml_parse_of_a_scanned_file_is_behind_the_depth_check() {
    let mut raw: Vec<String> = Vec::new();
    for (path, source) in SCAN_TOML_READERS {
        raw.extend(
            raw_parses(source)
                .into_iter()
                .map(|l| format!("{path}: {l}")),
        );
        assert!(
            production(source).contains("toml_guard::"),
            "{path} parses a scanned repository's TOML through `toml_guard`"
        );
    }
    assert!(
        raw.is_empty(),
        "parse through `camerata_ai_detect::toml_guard`, never the `toml` parser itself: {raw:#?}"
    );
}

/// The check sees a direct parse and passes a guarded one, so a pass above is not a check that
/// sees nothing.
#[test]
fn the_check_tells_a_guarded_parse_from_a_direct_one() {
    let direct = "    let Ok(doc) = text.parse::<toml::Table>() else {\n";
    let guarded = "    let Ok(doc) = camerata_ai_detect::toml_guard::parse_table(text) else {\n";
    let comment = "    // text.parse::<toml::Table>() in a comment\n";
    let in_tests = "fn f() {}\n#[cfg(test)]\nmod tests {\n    toml::from_str(\"x = 1\");\n}\n";
    assert_eq!(raw_parses(direct), vec![direct.trim().to_string()]);
    assert!(raw_parses(guarded).is_empty());
    assert!(raw_parses(comment).is_empty());
    assert!(raw_parses(in_tests).is_empty());
    let test_file_module = "#[cfg(test)]\nmod tests;\nfn f() { toml::from_str(\"x = 1\"); }\n";
    assert_eq!(raw_parses(test_file_module).len(), 1);
    assert_eq!(
        raw_parses("    let value: toml::Value = match config_toml.parse() {\n").len(),
        1
    );
}

//! The scanner and the folder walk: what is and is not an ignore, and which files are read.

use crate::fixture::{all, assert_passes, assert_refuses, Fixture, ONE_IGNORE};

// ---- The scanner: what is and is not an ignore. ----

#[test]
fn multi_line_and_escaped_reasons_are_read_and_the_test_is_named() {
    let fx = Fixture::new("multiline");
    fx.file(
        "crates/a/src/keys.rs",
        r#"#[cfg(test)]
mod tests {
    #[test]
    #[ignore = "touches the real OS keychain and may wait on a permission dialog; run with \
                --ignored in an attended session"]
    fn production_store_round_trips() {
        let _ = 1;
    }

    #[tokio::test]
    #[ignore = "first line of a long reason, \
                a \"quoted\" middle line, \
                and the last line"]
    async fn async_reason_spans_three_lines() {}
}
"#,
    );
    let outcome = fx.check("");
    assert_eq!(outcome.ignored, 2, "{}", all(&outcome));
    assert_refuses(
        &outcome,
        &[
            "crates/a/src/keys.rs",
            "production_store_round_trips",
            "may wait on a permission dialog; run with --ignored in an attended session",
        ],
    );
    assert_refuses(
        &outcome,
        &[
            "crates/a/src/keys.rs",
            "async_reason_spans_three_lines",
            "a \"quoted\" middle line",
        ],
    );
}

#[test]
fn comments_and_string_literals_that_mention_ignore_are_not_ignores() {
    let fx = Fixture::new("mentions");
    fx.file(
        "crates/a/src/lib.rs",
        r###"//! This module's slow test is `#[ignore]`d.
//! #[ignore = "a module doc line that looks like an attribute"]

/// #[ignore]
#[test]
fn documented_but_not_ignored() {}

// #[ignore]
#[test]
fn commented_out_ignore() {}

/* #[ignore] /* nested */ #[ignore] */
#[test]
fn block_comment_mention() {
    let src = concat!(
        "#[test]\n#[ignore]",
        "#[ignore = \"inside a string\"]",
    );
    let raw = r#"
#[ignore]
fn inside_a_raw_string() {}
"#;
    let quote = '"';
    let hash = '#';
    let _ = (src, raw, quote, hash);
}

fn lifetimes<'a>(x: &'a str) -> &'a str {
    x
}
"###,
    );
    let outcome = fx.check("");
    assert_eq!(outcome.ignored, 0, "{}", all(&outcome));
    assert_passes(&outcome);
}

#[test]
fn bare_same_line_commented_and_conditional_ignores_are_found() {
    let fx = Fixture::new("forms");
    fx.file(
        "crates/a/src/lib.rs",
        r#"#[tokio::test]
#[ignore]
async fn spawns_a_real_server() {}

#[test] #[ignore] fn same_line_ignore() {}

#[test]
#[ignore] // flaky on slow machines
fn trailing_comment_ignore() {}

#[test]
#[cfg_attr(miri, ignore)]
fn one_line_conditional() {}

#[test]
#[cfg_attr(
    target_os = "windows",
    ignore = "a long reason that rustfmt wrapped onto its own line"
)]
fn wrapped_conditional() {}

#[test]
#[cfg_attr(
    target_os = "windows",
    should_panic
)]
fn wrapped_without_ignore() {}

#[test]
fn r#raw_named() {}
"#,
    );
    let outcome = fx.check("");
    assert_eq!(outcome.ignored, 5, "{}", all(&outcome));
    for needles in [
        &["spawns_a_real_server", "(no reason given)"][..],
        &["same_line_ignore"],
        &["trailing_comment_ignore", "(no reason given)"],
        &["one_line_conditional", "conditional ignore"],
        &["wrapped_conditional", "rustfmt wrapped onto its own line"],
    ] {
        assert_refuses(&outcome, needles);
    }
    assert!(!all(&outcome).contains("wrapped_without_ignore"));
    assert!(!all(&outcome).contains("raw_named"));
}

#[test]
fn two_ignore_attributes_on_one_test_need_one_row() {
    let fx = Fixture::new("doubled");
    fx.file(
        "crates/a/src/lib.rs",
        "#[test]\n#[cfg_attr(miri, ignore)]\n#[ignore = \"perf\"]\nfn doubly_ignored() {}\n",
    );
    let outcome = fx.check("crates/a/src/lib.rs::doubly_ignored  # perf: a harness\n");
    assert_passes(&outcome);
    assert_eq!(outcome.ignored, 1);
}

#[test]
fn build_output_and_hidden_folders_are_not_read() {
    let fx = Fixture::new("skipped");
    fx.file("crates/a/src/lib.rs", "#[test]\nfn fine() {}\n");
    fx.file(
        "target/debug/build/gen.rs",
        "#[test]\n#[ignore]\nfn generated() {}\n",
    );
    fx.file(
        ".claude/worktrees/x/src/lib.rs",
        "#[test]\n#[ignore]\nfn other_tree() {}\n",
    );
    let outcome = fx.check("");
    assert_passes(&outcome);
    assert_eq!(outcome.files, 1);
}

#[test]
fn a_tree_with_no_rust_files_is_refused() {
    let fx = Fixture::new("empty");
    assert_refuses(&fx.check(""), &["no .rs file"]);
}

#[cfg(unix)]
#[test]
fn a_linked_rust_file_is_read_through_the_link() {
    let fx = Fixture::new("symlink");
    fx.file("elsewhere/real.rs", ONE_IGNORE);
    std::fs::create_dir_all(fx.root.join("crates/a/src")).unwrap();
    std::os::unix::fs::symlink(
        fx.root.join("elsewhere/real.rs"),
        fx.root.join("crates/a/src/lib.rs"),
    )
    .unwrap();
    let outcome = fx.check("elsewhere/real.rs::totals_add_up  # perf: a harness\n");
    assert_refuses(
        &outcome,
        &["crates/a/src/lib.rs", "totals_add_up", "no row"],
    );
    assert_eq!(outcome.files, 2);
}

#[test]
fn a_raw_identifier_test_is_named_without_its_prefix() {
    let fx = Fixture::new("rawident");
    fx.file(
        "crates/a/src/lib.rs",
        "#[test]\n#[ignore]\nfn r#match() {}\n",
    );
    assert_passes(&fx.check("crates/a/src/lib.rs::match  # perf: a harness\n"));
}

// ---- Round 1: forms that ignore a test and that a line match would miss. ----

#[test]
fn inner_raw_and_macro_ignores_are_found() {
    let fx = Fixture::new("rareforms");
    fx.file(
        "crates/a/src/lib.rs",
        r#"#[test]
fn inner_ignore() {
    #![ignore]
}

#[test]
fn inner_conditional() {
    #![cfg_attr(all(), ignore = "x")]
}

#[test]
#[r#ignore]
fn raw_ignore() {}

#[test]
#[cfg_attr(all(), r#ignore)]
fn raw_conditional() {}
"#,
    );
    let outcome = fx.check("");
    assert_eq!(outcome.ignored, 4, "{}", all(&outcome));
    for name in [
        "inner_ignore",
        "inner_conditional",
        "raw_ignore",
        "raw_conditional",
    ] {
        assert_refuses(&outcome, &[&format!("the test {name} ")]);
    }
}

#[test]
fn a_test_fn_whose_attribute_comes_from_a_macro_argument_is_refused() {
    let fx = Fixture::new("metaattr");
    fx.file(
        "crates/a/src/lib.rs",
        "macro_rules! mk {\n    ($m:meta, $n:ident) => {\n        #[test]\n        #[$m]\n        fn $n() {}\n    };\n}\nmk!(ignore, x);\n\nmacro_rules! fields {\n    ($( $(#[$meta:meta])* $f:ident ),*) => { struct S { $( $(#[$meta])* $f: bool, )* } };\n}\n",
    );
    assert_refuses(&fx.check(""), &["crates/a/src/lib.rs", "line 4", "macro"]);
}

#[test]
fn an_ignore_not_followed_directly_by_a_fn_is_not_pinned_on_a_later_test() {
    let fx = Fixture::new("macroarg");
    fx.file(
        "crates/a/src/lib.rs",
        "mk2!(#[ignore] slow);\n#[test]\nfn other() {}\n",
    );
    let outcome = fx.check("");
    assert_refuses(&outcome, &["line 1", "no fn follows it directly"]);
    assert!(
        !all(&outcome).contains("the test other"),
        "{}",
        all(&outcome)
    );
}

#[test]
fn node_modules_is_not_read() {
    let fx = Fixture::new("nodemods");
    fx.file("crates/a/src/lib.rs", "#[test]\nfn fine() {}\n");
    fx.file(
        "ui/node_modules/x/build.rs",
        "#[test]\n#[ignore]\nfn vendored() {}\n",
    );
    assert_passes(&fx.check(""));
}

#[cfg(unix)]
#[test]
fn a_linked_folder_is_refused_by_name() {
    let fx = Fixture::new("linkdir");
    fx.file("crates/a/src/lib.rs", "#[test]\nfn fine() {}\n");
    std::os::unix::fs::symlink(
        fx.root.join("crates/a/src"),
        fx.root.join("crates/a/linked"),
    )
    .unwrap();
    assert_refuses(&fx.check(""), &["crates/a/linked", "linked folder"]);
}

// ---- Round 2. ----

#[test]
fn a_repeated_meta_variable_attribute_on_a_macro_test_fn_is_refused() {
    let fx = Fixture::new("metarepeat");
    fx.file(
        "crates/a/src/lib.rs",
        "macro_rules! t {\n    ($($m:meta),* ; $n:ident) => {\n        $(#[$m])*\n        #[test]\n        fn $n() {}\n    };\n}\nt!(ignore; slow);\n",
    );
    assert_refuses(&fx.check(""), &["crates/a/src/lib.rs", "line 3", "macro"]);
}

#[test]
fn an_inner_ignore_on_a_module_is_not_pinned_on_a_fn() {
    let fx = Fixture::new("innermod");
    fx.file(
        "crates/a/src/lib.rs",
        "#[test]\nfn before() {}\nmod m {\n    #![cfg_attr(x, ignore)]\n}\n",
    );
    let outcome = fx.check("");
    assert_refuses(&outcome, &["line 4", "cannot be tied"]);
    assert!(!all(&outcome).contains("before"), "{}", all(&outcome));
}

// ---- Round 2 of review, nit 1: macro-made test fns the scanner must still see. ----

#[test]
fn a_macro_attribute_before_a_vis_meta_variable_fn_is_refused() {
    for body in [
        "        #[$m]\n        $vis fn $n() {}\n",
        "        $(#[$m])*\n        $vis fn $n() {}\n",
        "        #[$m]\n        #[test]\n        $vis async fn $n() {}\n",
    ] {
        let fx = Fixture::new("metavis");
        fx.file(
            "crates/a/src/lib.rs",
            &format!(
                "macro_rules! t {{\n    ($m:meta, $vis:vis, $n:ident) => {{\n{body}    }};\n}}\n"
            ),
        );
        assert_refuses(
            &fx.check(""),
            &["crates/a/src/lib.rs", "line 3", "cannot be tied", "macro"],
        );
    }
}

#[test]
fn a_conditional_attribute_whose_attribute_is_a_meta_variable_is_refused() {
    for attr in [
        "#[cfg_attr($c, $m)]",
        "#[cfg_attr(miri, $m)]",
        "#[cfg_attr($c, test, $m)]",
    ] {
        let fx = Fixture::new("metacfg");
        fx.file(
            "crates/a/src/lib.rs",
            &format!(
                "macro_rules! t {{\n    ($c:meta, $m:meta, $n:ident) => {{\n        #[test]\n        {attr}\n        fn $n() {{}}\n    }};\n}}\n"
            ),
        );
        assert_refuses(
            &fx.check(""),
            &["crates/a/src/lib.rs", "line 4", "cannot be tied", "macro"],
        );
    }
    // A meta-variable in the condition only cannot make an ignore, also after a comma nested
    // inside the condition.
    for condition in ["$c", "all(unix, $c)"] {
        let fx = Fixture::new("metacond");
        fx.file(
            "crates/a/src/lib.rs",
            &format!(
                "macro_rules! t {{\n    ($c:meta, $n:ident) => {{\n        #[test]\n        #[cfg_attr({condition}, allow(dead_code))]\n        fn $n() {{}}\n    }};\n}}\n"
            ),
        );
        assert_passes(&fx.check(""));
    }
}

// ---- Round 2 of review, nit 2: only build output named `target` is skipped. ----

#[test]
fn a_source_folder_named_target_is_read() {
    let fx = Fixture::new("targetmod");
    fx.file(
        "crates/a/src/target/mod.rs",
        "#[test]\n#[ignore]\nfn in_a_target_module() {}\n",
    );
    assert_refuses(
        &fx.check(""),
        &["crates/a/src/target/mod.rs", "in_a_target_module", "no row"],
    );
}

#[test]
fn a_nested_build_folder_is_skipped_by_its_cache_tag() {
    let fx = Fixture::new("targettag");
    fx.file("crates/a/src/lib.rs", "#[test]\nfn fine() {}\n");
    // Cargo marks its build folders with CACHEDIR.TAG wherever they are.
    fx.file(
        "crates/a/target/CACHEDIR.TAG",
        "Signature: 8a477f597d28d172789f06886806bc55\n",
    );
    fx.file(
        "crates/a/target/debug/build/gen.rs",
        "#[test]\n#[ignore]\nfn generated() {}\n",
    );
    let outcome = fx.check("");
    assert_passes(&outcome);
    assert_eq!(outcome.files, 1);
}

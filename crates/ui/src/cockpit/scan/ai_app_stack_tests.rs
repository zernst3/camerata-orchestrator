//! The AI app chip and its "Found in" line on the inspection setup (#370, #723, the PO's flow of
//! 2026-12-04). Each test writes a temp repo, runs the server's real stack detection over it (the
//! real file reader, then `detect_stack_with_ai_manifests`, the call the scan makes), sends the stack through the
//! wire the screen reads, mounts the real results screen and reads what the user sees.
//!
//! The rule table's `ai-app` group is not asserted here: the corpus has no `ai-app` rule until
//! #371 lands, so no repo can show the group yet (#370 says so).

use super::*;
use std::cell::RefCell;

thread_local! {
    static REPORT: RefCell<serde_json::Value> = const { RefCell::new(serde_json::Value::Null) };
}

/// The stack the server detects for a temp repo holding these files.
fn detected_stack(files: &[(&str, &str)]) -> serde_json::Value {
    let dir = tempfile::tempdir().expect("a temp repo");
    for (path, content) in files {
        let full = dir.path().join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, content).unwrap();
    }
    let extracted = camerata_server::onboard::read_local_repo_files(
        dir.path(),
        &camerata_server::onboard::scope::RepoScope::none(),
    )
    .expect("the reader reads the temp repo");
    // The dependency files the inspection does not read reach AI detection as in the scan.
    let ai_manifests = camerata_server::onboard::files::read_for_ai_detection(
        dir.path(),
        &extracted.ai_detection_only,
    );
    let stack = camerata_server::onboard::detect_stack_with_ai_manifests(
        "acme/app",
        &extracted.files,
        &ai_manifests,
    );
    serde_json::to_value(stack).unwrap()
}

fn screen() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    use_context_provider(|| Signal::new(None::<ScanReportView>));
    use_context_provider(|| Signal::new(CockpitView::Stories));
    use_context_provider(|| Signal::new(None::<String>));
    use_context_provider(|| Signal::new(0_usize) as crate::loading::LoadingCount);
    let report: ScanReportView =
        serde_json::from_value(REPORT.with(|r| r.borrow().clone())).expect("the scan");
    rsx! { ScanResults { report } }
}

/// The results screen's HTML for a scan of one temp repo holding these files.
fn screen_for(files: &[(&str, &str)]) -> String {
    let stack = detected_stack(files);
    REPORT.with(|r| {
        *r.borrow_mut() = serde_json::json!({
            "repos": ["acme/app"], "stacks": [stack], "files_scanned": files.len(),
            "findings": [], "proposed_rules": [], "gated": false
        })
    });
    let mut vdom = VirtualDom::new(screen);
    vdom.rebuild_in_place();
    dioxus_ssr::render(&vdom)
}

/// The text of the stack row and its line, tags removed.
fn stack_entry(html: &str) -> String {
    let start = html
        .find("scan-stack-entry")
        .unwrap_or_else(|| panic!("no stack row: {html}"));
    let rest = &html[start..];
    let end = rest.find("scan-section-h").unwrap_or(rest.len());
    let mut text = String::new();
    let mut in_tag = true;
    for c in rest[..end].chars() {
        match c {
            '<' => in_tag = true,
            '>' => {
                in_tag = false;
                text.push(' ');
            }
            c if !in_tag => text.push(c),
            _ => {}
        }
    }
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn chip_count(html: &str) -> usize {
    html.matches("scan-stack-ai").count()
}

#[test]
fn a_repo_with_an_ai_library_shows_the_chip_and_the_found_in_line() {
    let html = screen_for(&[
        (
            "package.json",
            r#"{"dependencies":{"express":"4.19.0","openai":"4.52.0"}}"#,
        ),
        ("src/server.js", "module.exports = {};\n"),
    ]);
    assert_eq!(chip_count(&html), 1, "{html}");
    let entry = stack_entry(&html);
    assert!(entry.contains("AI app"), "{entry}");
    assert!(entry.contains("Found in: package.json (openai)"), "{entry}");
    // The chip is not repeated in the plain framework text.
    assert!(entry.contains("JavaScript · Express"), "{entry}");
    // The chip's hover text says only what was detected: no ai-app rule exists until #371.
    assert!(
        html.contains(
            r#"title="Detected as an AI app: this repo uses an AI library or calls a model API.""#
        ),
        "{html}"
    );
    assert!(!html.contains("rules apply"), "{html}");
}

#[test]
fn a_dependency_file_the_inspection_does_not_read_still_shows_the_chip_and_its_line() {
    let html = screen_for(&[
        (
            "go.mod",
            "module acme/app\n\ngo 1.22\n\nrequire github.com/openai/openai-go v1.0.0\n",
        ),
        ("main.go", "package main\n\nfunc main() {}\n"),
    ]);
    assert_eq!(chip_count(&html), 1, "{html}");
    let entry = stack_entry(&html);
    assert!(
        entry.contains("Found in: go.mod (github.com/openai/openai-go)"),
        "{entry}"
    );
}

#[test]
fn a_deno_edge_function_import_and_a_fetch_only_function_each_show_their_line() {
    let html = screen_for(&[(
        "supabase/functions/chat/index.ts",
        "import OpenAI from \"npm:openai@4.52.0\";\nDeno.serve(() => new Response(\"ok\"));\n",
    )]);
    assert_eq!(chip_count(&html), 1, "{html}");
    assert!(
        stack_entry(&html).contains("Found in: npm:openai in supabase/functions/chat/index.ts"),
        "{}",
        stack_entry(&html)
    );

    let html = screen_for(&[(
        "supabase/functions/chat/index.ts",
        "Deno.serve(async (req) => fetch(\"https://api.openai.com/v1/chat/completions\", { method: \"POST\", body: await req.text() }));\n",
    )]);
    assert_eq!(chip_count(&html), 1, "{html}");
    assert!(
        stack_entry(&html)
            .contains("Found in: calls api.openai.com in supabase/functions/chat/index.ts"),
        "{}",
        stack_entry(&html)
    );
}

#[test]
fn a_dev_dependency_says_so_and_more_than_three_signals_are_counted() {
    let html = screen_for(&[("package.json", r#"{"devDependencies":{"openai":"4.52.0"}}"#)]);
    assert!(
        stack_entry(&html).contains("Found in: package.json (openai, dev dependency)"),
        "{}",
        stack_entry(&html)
    );

    let html = screen_for(&[
        ("a/package.json", r#"{"dependencies":{"openai":"4"}}"#),
        ("b/package.json", r#"{"dependencies":{"openai":"4"}}"#),
        ("c/package.json", r#"{"dependencies":{"openai":"4"}}"#),
        ("d/package.json", r#"{"dependencies":{"openai":"4"}}"#),
        ("e/requirements.txt", "anthropic==0.30\n"),
    ]);
    assert!(
        stack_entry(&html).contains(
            "Found in: a/package.json (openai); b/package.json (openai); c/package.json (openai) and 2 more"
        ),
        "{}",
        stack_entry(&html)
    );
}

#[test]
fn a_repo_with_no_ai_signal_or_a_look_alike_shows_no_chip_and_no_line() {
    for files in [
        &[
            ("package.json", r#"{"dependencies":{"express":"4.19.0"}}"#),
            ("src/server.js", "module.exports = {};\n"),
        ][..],
        &[
            (
                "package.json",
                r#"{"dependencies":{"openai-notes":"1.0.0"}}"#,
            ),
            (
                "src/server.js",
                "// one day: fetch('https://api.openai.com/v1')\nmodule.exports = {};\n",
            ),
        ][..],
    ] {
        let html = screen_for(files);
        assert_eq!(chip_count(&html), 0, "{html}");
        let entry = stack_entry(&html);
        assert!(!entry.contains("AI app"), "{entry}");
        assert!(!entry.contains("Found in"), "{entry}");
        assert!(entry.contains("JavaScript"), "{entry}");
    }
}

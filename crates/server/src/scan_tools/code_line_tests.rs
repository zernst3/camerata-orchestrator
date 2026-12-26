use super::*;

const FILE: &str = "import x from 'x';\nconst a: any = x();\n\n";

fn row(tool: &str, line: usize) -> Finding {
    Finding {
        repo: "acme/web".into(),
        path: "src/a.ts".into(),
        line,
        rule_id: "no-explicit-any".into(),
        snippet: "Unexpected any.".into(),
        preview: true,
        preview_tool: Some(tool.into()),
        ..Finding::default()
    }
}

fn files() -> Vec<(String, String)> {
    vec![("src/a.ts".into(), FILE.into())]
}

#[test]
fn a_linter_row_keeps_its_line_of_code_and_its_key() {
    let mut rows = [row("eslint", 2)];
    record_code_lines(&mut rows, &files(), None);
    assert_eq!(shown_code(&rows[0]), "const a: any = x();");
    assert_eq!(rows[0].snippet, "Unexpected any.", "the key stays");
}

#[test]
fn a_line_that_cannot_be_read_shows_no_code() {
    // Past the end, a blank line, and the whole file.
    for line in [99, 3, 0] {
        let mut rows = [row("eslint", line)];
        record_code_lines(&mut rows, &files(), None);
        assert_eq!(shown_code(&rows[0]), "", "line {line}");
    }
}

#[test]
fn our_own_checks_keep_their_code() {
    let mut rows = [row("camerata-arch", 2)];
    record_code_lines(&mut rows, &files(), None);
    assert!(rows[0].captures.is_empty());
    assert_eq!(shown_code(&rows[0]), "Unexpected any.");
}

#[test]
fn a_file_that_was_not_scanned_is_read_from_the_checkout_and_never_outside_it() {
    let dir = tempfile::tempdir().expect("dir");
    let root = dir.path().join("repo");
    std::fs::create_dir_all(root.join("src")).expect("mkdir");
    std::fs::write(root.join("src/a.ts"), FILE).expect("write");
    std::fs::write(dir.path().join("out.ts"), FILE).expect("write");
    let mut rows = [row("eslint", 2), row("eslint", 2)];
    rows[1].path = "../out.ts".into();
    record_code_lines(&mut rows, &[], Some(&root));
    assert_eq!(shown_code(&rows[0]), "const a: any = x();");
    assert_eq!(shown_code(&rows[1]), "");
}

#[test]
fn a_secret_on_the_line_is_masked() {
    let secret = format!("ghp_{}", "aB3dE5fG7hJ9kL1mN3pQ5rS7tU9vW1xY3zA5");
    let files = vec![("src/a.ts".to_string(), format!("const t = \"{secret}\";\n"))];
    let mut rows = [row("eslint", 1)];
    record_code_lines(&mut rows, &files, None);
    let shown = shown_code(&rows[0]);
    assert!(shown.starts_with("const t = "), "{shown}");
    assert!(!shown.contains(&secret), "{shown}");
}

/// The word that makes a wallet key a secret can stand on the line above it, so the whole file is
/// masked before the one line is taken.
#[test]
fn a_key_named_on_the_line_above_is_masked() {
    let key = camerata_secrets::fixtures::wallet_hex_key(611);
    let files = vec![(
        "src/a.ts".to_string(),
        format!("// payout wallet\nconst k = \"{key}\";\n"),
    )];
    let mut rows = [row("eslint", 2)];
    record_code_lines(&mut rows, &files, None);
    let shown = shown_code(&rows[0]);
    assert!(shown.starts_with("const k = "), "the line is kept");
    assert!(!shown.contains(&key[2..]), "the key is in the row");
}

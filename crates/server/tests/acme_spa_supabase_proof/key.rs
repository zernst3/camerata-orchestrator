//! The site's check list, the fixture's key and the staged copy of the app every other module
//! inspects. The key's own tests (each case points at its line, each site check has a planted
//! case and a twin) live here too.

use std::path::{Path, PathBuf};

use serde::Deserialize;

/// The checks the site's page names (#853's table), in the table's order. A check added to the
/// page is added here, with its planted case and its twin in the key.
pub const SITE_CHECKS: [&str; 15] = [
    "SUPABASE-RLS-ENABLED-1",
    "SUPABASE-RLS-POLICY-DISABLED-1",
    "SUPABASE-RLS-DISABLED-NOT-RESTORED-1",
    "SUPABASE-RLS-PERMISSIVE-TRUE-1",
    "SUPABASE-RLS-USER-METADATA-1",
    "SUPABASE-RLS-VIEW-INVOKER-1",
    "SUPABASE-FUNC-PRIVILEGED-NO-AUTHZ-1",
    "JAVASCRIPT-PUBLIC-ENV-PREFIX-SECRET-1",
    "SUPABASE-KEY-SERVICE-ROLE-CLIENT-1",
    "SEC-NO-HARDCODED-SECRETS-1",
    "ARCH-WEBHOOK-SIGNATURE-VERIFICATION-1",
    "ARCH-WEBHOOK-EVENT-DEDUP-1",
    "ARCH-SERVER-COMPUTED-AMOUNT-1",
    "ARCH-SERVER-AUTHZ-1",
    "AI-APP-NO-BROWSER-PROVIDER-CALLS-1",
];

/// The repository name every module inspects the app under.
pub const SPEC: &str = "acme/acme-spa-supabase";

/// The template token the hardcoded key case carries in place of a key.
const KEY_TOKEN: &str = "{{SERVICE_ROLE_JWT}}";

/// One planted case: one file under `planted/`, named after its `id`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlantedCase {
    pub id: String,
    pub issue: u32,
    /// The site check the case is for.
    pub rule_id: String,
    /// The source file, relative to the app root.
    pub file: String,
    /// A comment on the planted line, so the case survives edits that move lines.
    pub marker: String,
    pub expect: Expect,
    /// Which part of the inspection must find the planted defect.
    pub found_by: FoundBy,
}

/// What the inspection must produce for a planted case.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum Expect {
    /// The rule is reported at the marker's line.
    #[serde(rename = "finding")]
    Finding,
    /// The twin: no row of the rule anywhere in the file.
    #[serde(rename = "no finding")]
    NoFinding,
}

/// The part of the inspection that must find a planted defect.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum FoundBy {
    /// The security floor and the architectural checkers: no model call.
    #[serde(rename = "deterministic")]
    Deterministic,
    /// The model finder.
    #[serde(rename = "finder")]
    Finder,
}

/// The committed fixture: the app, its key and its recorded replies.
pub fn fixture_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/acme-spa-supabase")
}

/// Every planted case, sorted by id.
pub fn planted_cases() -> Vec<PlantedCase> {
    let dir = fixture_root().join("planted");
    let mut cases: Vec<PlantedCase> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "toml"))
        .map(|p| {
            let text = std::fs::read_to_string(&p).unwrap();
            let case: PlantedCase =
                toml::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
            assert_eq!(
                p.file_stem().and_then(|s| s.to_str()),
                Some(case.id.as_str()),
                "a key file is named after its case id"
            );
            case
        })
        .collect();
    cases.sort_by(|a, b| a.id.cmp(&b.id));
    cases
}

/// The planted cases that expect a finding from `by`.
pub fn planted_findings(by: FoundBy) -> Vec<PlantedCase> {
    planted_cases()
        .into_iter()
        .filter(|c| c.expect == Expect::Finding && c.found_by == by)
        .collect()
}

/// The twins of the rules `by` must find.
pub fn twins(by: FoundBy) -> Vec<PlantedCase> {
    planted_cases()
        .into_iter()
        .filter(|c| c.expect == Expect::NoFinding && c.found_by == by)
        .collect()
}

/// The 1-based line of the case's marker in the committed app.
pub fn marker_line(case: &PlantedCase) -> usize {
    let source = std::fs::read_to_string(fixture_root().join(&case.file)).unwrap();
    source
        .lines()
        .position(|line| line.contains(&case.marker))
        .map(|i| i + 1)
        .unwrap_or_else(|| panic!("{}: marker not found in {}", case.id, case.file))
}

/// Whether a path of the fixture is part of the app (not its key, its recordings or its README).
fn is_app_path(rel: &str) -> bool {
    let top = rel.split('/').next().unwrap_or(rel);
    !(rel == "README.md" || top == "planted" || top == "recorded")
}

/// The made-up service-role JWT the hardcoded key case carries once staged. Built at runtime,
/// so this repository holds no key-shaped literal; it was never a credential.
pub fn planted_key_value() -> String {
    camerata_secrets::fixtures::jwt(Some("service_role"))
}

/// The comment openers a marker follows, longest first.
const COMMENT_OPENERS: [&str; 4] = [
    "{/* planted: ",
    "// planted: ",
    "-- planted: ",
    "# planted: ",
];

/// `line` without its marker comment (and the spaces before it). The comment is always the last
/// thing on its line, so the code and the line numbers stay as committed.
fn without_marker(line: &str) -> &str {
    COMMENT_OPENERS
        .iter()
        .find_map(|opener| line.find(opener))
        .map_or(line, |at| line[..at].trim_end())
}

/// The app's text as the inspection sees it: every marker comment removed, so the model is never
/// told which line is planted or which file is a twin, and the key value in place of its token.
pub fn staged_text(committed: &str) -> String {
    let mut out: String = committed
        .lines()
        .map(without_marker)
        .collect::<Vec<_>>()
        .join("\n");
    if committed.ends_with('\n') {
        out.push('\n');
    }
    out.replace(KEY_TOKEN, &planted_key_value())
}

fn copy_app(from: &Path, root: &Path, to: &Path) {
    for entry in std::fs::read_dir(from).unwrap().flatten() {
        let path = entry.path();
        let rel = path
            .strip_prefix(root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        if !is_app_path(&rel) {
            continue;
        }
        let dest = to.join(&rel);
        if path.is_dir() {
            std::fs::create_dir_all(&dest).unwrap();
            copy_app(&path, root, to);
        } else {
            let text = std::fs::read_to_string(&path).unwrap();
            std::fs::write(dest, staged_text(&text)).unwrap();
        }
    }
}

/// The app copied to a temporary folder as [`staged_text`] reads it.
pub fn staged_app() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let root = fixture_root();
    copy_app(&root, &root, dir.path());
    dir
}

/// The (spec, folder) pair the inspection entry points take.
pub fn sources(dir: &Path) -> Vec<(String, PathBuf)> {
    vec![(SPEC.to_string(), dir.to_path_buf())]
}

#[test]
fn the_fixture_states_it_is_made_up() {
    let readme = std::fs::read_to_string(fixture_root().join("README.md")).unwrap();
    assert!(readme.contains("made up"), "{readme}");
    assert!(fixture_root().join("planted/README.md").is_file());
}

#[test]
fn every_planted_case_points_at_its_marker_line() {
    let cases = planted_cases();
    assert!(!cases.is_empty(), "the key holds no case");
    for case in &cases {
        let source = std::fs::read_to_string(fixture_root().join(&case.file))
            .unwrap_or_else(|e| panic!("{}: {}: {e}", case.id, case.file));
        assert_eq!(
            source.matches(&case.marker).count(),
            1,
            "{}: the marker must appear exactly once in {}",
            case.id,
            case.file
        );
        assert_eq!(case.marker, format!("planted: {}", case.id), "{}", case.id);
        assert_eq!(case.issue, 853, "{}", case.id);
        assert!(is_app_path(&case.file), "{}: {}", case.id, case.file);
    }
}

/// Every check the page names has a planted defect and a twin in a file of its own, and the
/// key plants nothing for a check the page does not name.
#[test]
fn every_site_check_has_a_planted_case_and_a_twin() {
    let cases = planted_cases();
    for rule in SITE_CHECKS {
        let of_rule: Vec<&PlantedCase> = cases.iter().filter(|c| c.rule_id == rule).collect();
        let planted: Vec<&&PlantedCase> = of_rule
            .iter()
            .filter(|c| c.expect == Expect::Finding)
            .collect();
        let twins: Vec<&&PlantedCase> = of_rule
            .iter()
            .filter(|c| c.expect == Expect::NoFinding)
            .collect();
        assert!(!planted.is_empty(), "{rule} has no planted case");
        assert!(!twins.is_empty(), "{rule} has no twin");
        for twin in &twins {
            assert!(
                planted.iter().all(|p| p.file != twin.file),
                "{rule}: the twin {} shares its file with a planted case",
                twin.id
            );
            assert!(
                planted.iter().all(|p| p.found_by == twin.found_by),
                "{rule}: the twin {} names another part of the inspection",
                twin.id
            );
        }
    }
    for case in &cases {
        assert!(
            SITE_CHECKS.contains(&case.rule_id.as_str()),
            "{}: {} is not a check the site names",
            case.id,
            case.rule_id
        );
    }
}

/// The staged copy is the app and only the app: the key, the recordings and every marker stay
/// behind, every line keeps its number and the key value replaces its token in the one file that
/// carries it.
#[test]
fn the_staged_app_holds_the_key_value_and_not_the_key() {
    let dir = staged_app();
    assert!(!dir.path().join("planted").exists());
    assert!(!dir.path().join("recorded").exists());
    assert!(!dir.path().join("README.md").exists());
    let report = std::fs::read_to_string(
        dir.path()
            .join("supabase/functions/monthly-report/index.ts"),
    )
    .unwrap();
    assert!(!report.contains(KEY_TOKEN), "{report}");
    assert!(report.contains(&planted_key_value()));
    let committed =
        std::fs::read_to_string(fixture_root().join("supabase/functions/monthly-report/index.ts"))
            .unwrap();
    assert!(
        committed.contains(KEY_TOKEN),
        "the committed app holds no key"
    );
    for case in planted_cases() {
        let staged = std::fs::read_to_string(dir.path().join(&case.file)).unwrap();
        assert!(!staged.contains("planted"), "{}: {}", case.id, case.file);
        let committed = std::fs::read_to_string(fixture_root().join(&case.file)).unwrap();
        assert_eq!(
            staged.lines().count(),
            committed.lines().count(),
            "{}",
            case.id
        );
        let line = marker_line(&case);
        let committed_line = committed.lines().nth(line - 1).unwrap();
        let staged_line = staged.lines().nth(line - 1).unwrap();
        let committed_line = committed_line.replace(KEY_TOKEN, &planted_key_value());
        // The line is not printed: one of them carries the made-up key.
        assert!(
            !staged_line.trim().is_empty() && committed_line.starts_with(staged_line),
            "{}: the planted line lost its code",
            case.id
        );
    }
}

#[test]
fn a_marker_comment_is_cut_and_the_code_kept() {
    assert_eq!(without_marker("const a = 1; // planted: x"), "const a = 1;");
    assert_eq!(
        without_marker("alter table t; -- planted: x"),
        "alter table t;"
    );
    assert_eq!(without_marker("VITE_A= # planted: x"), "VITE_A=");
    assert_eq!(
        without_marker("{ok && <b />} {/* planted: x */}"),
        "{ok && <b />}"
    );
    assert_eq!(without_marker("no marker here"), "no marker here");
}

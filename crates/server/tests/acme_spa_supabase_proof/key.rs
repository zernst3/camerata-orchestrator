//! The site's check list, the fixture's key and the staged copy of the app every other module
//! inspects. The key's own tests (each case points at its line, each site check has a planted
//! case and a twin) live here too.

use std::path::{Path, PathBuf};

use serde::Deserialize;

/// The page's check list: `site-checks.toml` in the fixture, one entry per page sentence.
pub const SITE_CHECKS_FILE: &str = "site-checks.toml";

/// The check list the site's page makes, as `site-checks.toml` holds it.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SiteChecks {
    /// The page the sentences come from.
    pub page: String,
    /// When (the site commit and date) the page was read.
    pub read_at: String,
    pub claim: Vec<SiteClaim>,
}

/// One sentence of the page and the rule ids it maps to.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SiteClaim {
    pub id: String,
    /// The sentence as the page words it.
    pub words: String,
    /// Where `words` was taken: "page", "issue" or "review" (see the file's header).
    pub words_from: String,
    /// False for a check the fixture proves before the page names it.
    pub on_page: bool,
    pub rules: Vec<String>,
}

/// The page's check list, read from the fixture.
pub fn site_checks() -> SiteChecks {
    let path = fixture_root().join(SITE_CHECKS_FILE);
    let text = std::fs::read_to_string(&path).unwrap();
    toml::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// Every rule id the page's check list maps to, each once, in the file's order.
pub fn site_check_rules() -> Vec<String> {
    let mut rules: Vec<String> = Vec::new();
    for claim in site_checks().claim {
        for rule in claim.rules {
            if !rules.contains(&rule) {
                rules.push(rule);
            }
        }
    }
    rules
}

/// The repository name every module inspects the app under.
pub const SPEC: &str = "acme/acme-spa-supabase";

/// The template token the hardcoded key case carries in place of a key.
pub const KEY_TOKEN: &str = "{{SERVICE_ROLE_JWT}}";

/// One planted case: one file under `planted/`, named after its `id`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlantedCase {
    pub id: String,
    pub issue: u32,
    /// The entry of `site-checks.toml` the case proves.
    pub claim: String,
    /// The rule the case is for: one of its claim's rules.
    pub rule_id: String,
    /// The source file, relative to the app root.
    pub file: String,
    /// A comment on the planted line, so the case survives edits that move lines.
    pub marker: String,
    pub expect: Expect,
    /// Which part of the inspection must find the planted defect.
    pub found_by: FoundBy,
    /// Why the line is a defect, or why the twin is clean. Kept here, never in the app, so the
    /// app's own text never tells a model the answer.
    pub why: String,
    /// The file is one the inspection does not read (a lockfile, generated code): only the
    /// secret search reaches it, and no model is ever sent it.
    #[serde(default)]
    pub pruned: bool,
    /// For a finder case whose defect is something MISSING (no signature check, no event record,
    /// a role check only in the interface): the 1-based, inclusive lines of the smallest function
    /// or statement it is planted in. A row of the rule anywhere inside counts. A defect that is
    /// something PRESENT has no range and is matched at its marker line. Declared before any
    /// recording and never widened after seeing one.
    #[serde(default)]
    pub range: Option<[usize; 2]>,
}

impl PlantedCase {
    /// The lines a row of the case's rule must fall in: the declared range, or the marker line.
    pub fn accepted_lines(&self) -> std::ops::RangeInclusive<usize> {
        match self.range {
            Some([start, end]) => start..=end,
            None => {
                let line = marker_line(self);
                line..=line
            }
        }
    }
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

/// Whether a path of the fixture is part of the app (not its key, its check list, its recordings
/// or its README).
fn is_app_path(rel: &str) -> bool {
    let top = rel.split('/').next().unwrap_or(rel);
    !(rel == "README.md" || rel == SITE_CHECKS_FILE || top == "planted" || top == "recorded")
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

/// Every file of a staged app, relative to its root, in path order.
pub fn staged_files(root: &Path) -> Vec<String> {
    fn walk(dir: &Path, root: &Path, out: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, root, out);
            } else {
                let rel = path.strip_prefix(root).unwrap().to_string_lossy();
                out.push(rel.replace('\\', "/"));
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out.sort();
    out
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

/// The check list is well formed: it names its page and when it was read, every entry has an id
/// of its own, words and rules, the words come from a known source, and the one check the page
/// does not name yet (the AI provider check, #853's "after it reaches main") is marked so.
#[test]
fn the_site_check_list_names_its_page_and_marks_what_the_page_does_not_say() {
    let checks = site_checks();
    assert!(!checks.page.trim().is_empty());
    assert!(!checks.read_at.trim().is_empty());
    let mut ids = std::collections::BTreeSet::new();
    for claim in &checks.claim {
        assert!(ids.insert(claim.id.clone()), "{} is listed twice", claim.id);
        assert!(!claim.words.trim().is_empty(), "{}", claim.id);
        assert!(!claim.rules.is_empty(), "{} maps to no rule", claim.id);
    }
    // An entry the page names holds the page's own words; only a check the page does not name
    // yet may keep the issue's.
    let not_page_words: Vec<String> = checks
        .claim
        .iter()
        .filter(|c| {
            let allowed: &[&str] = if c.on_page {
                &["page"]
            } else {
                &["page", "issue"]
            };
            !allowed.contains(&c.words_from.as_str())
        })
        .map(|c| format!("{} (words_from {:?})", c.id, c.words_from))
        .collect();
    assert!(
        not_page_words.is_empty(),
        "entries without the page's own words: {not_page_words:?}"
    );
    let off_page: Vec<&str> = checks
        .claim
        .iter()
        .filter(|c| !c.on_page)
        .map(|c| c.id.as_str())
        .collect();
    assert_eq!(off_page, ["no-ai-provider-call-from-the-browser"]);
}

/// Every entry of the page's check list has, for each of its rules, a planted defect and a twin
/// in a file of its own, and the key plants nothing the list does not name.
#[test]
fn every_site_check_has_a_planted_case_and_a_twin() {
    let cases = planted_cases();
    let checks = site_checks();
    let mut missing = Vec::new();
    for claim in &checks.claim {
        for rule in &claim.rules {
            let of_rule: Vec<&PlantedCase> = cases
                .iter()
                .filter(|c| c.claim == claim.id && &c.rule_id == rule)
                .collect();
            let planted: Vec<&&PlantedCase> = of_rule
                .iter()
                .filter(|c| c.expect == Expect::Finding)
                .collect();
            let twins: Vec<&&PlantedCase> = of_rule
                .iter()
                .filter(|c| c.expect == Expect::NoFinding)
                .collect();
            if planted.is_empty() {
                missing.push(format!("{} ({rule}) has no planted case", claim.id));
            }
            if twins.is_empty() {
                missing.push(format!("{} ({rule}) has no twin", claim.id));
            }
            for twin in &twins {
                assert!(
                    planted.iter().all(|p| p.file != twin.file),
                    "{rule}: the twin {} shares its file with a planted case",
                    twin.id
                );
            }
            // A claim may be proven by more than one part of the inspection (the service role
            // key: a variable name the deterministic checker reads, and browser code the finder
            // judges). Each planted case pairs with a twin judged the same way.
            for case in &planted {
                if !twins
                    .iter()
                    .any(|t| t.found_by == case.found_by && t.pruned == case.pruned)
                {
                    missing.push(format!(
                        "{} ({rule}): {} has no twin found the same way",
                        claim.id, case.id
                    ));
                }
            }
        }
    }
    assert!(missing.is_empty(), "{}", missing.join("\n"));
    for case in &cases {
        let claim = checks
            .claim
            .iter()
            .find(|c| c.id == case.claim)
            .unwrap_or_else(|| panic!("{}: {} is not in the check list", case.id, case.claim));
        assert!(
            claim.rules.contains(&case.rule_id),
            "{}: {} is not a rule of {}",
            case.id,
            case.rule_id,
            claim.id
        );
        assert!(!case.why.trim().is_empty(), "{}: no why", case.id);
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
    assert!(!dir.path().join(SITE_CHECKS_FILE).exists());
    // No staged file names the key's words: a model reading the app must not be told which file
    // is planted and which is the clean twin.
    let mut tells = Vec::new();
    for rel in staged_files(dir.path()) {
        let text = std::fs::read_to_string(dir.path().join(&rel)).unwrap();
        for (i, line) in text.lines().enumerate() {
            let lower = line.to_lowercase();
            if lower.contains("twin") || lower.contains("planted") {
                tells.push(format!("{rel}:{}", i + 1));
            }
        }
    }
    assert!(
        tells.is_empty(),
        "the staged app tells the answer at: {tells:?}"
    );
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

/// A declared range belongs to a finder case that expects a finding, holds the marker line and
/// lies inside its file.
#[test]
fn every_declared_range_holds_its_marker_line() {
    for case in planted_cases() {
        let Some([start, end]) = case.range else {
            continue;
        };
        assert!(
            case.found_by == FoundBy::Finder && case.expect == Expect::Finding,
            "{}: only a finder case that expects a finding declares a range",
            case.id
        );
        let lines = std::fs::read_to_string(fixture_root().join(&case.file))
            .unwrap()
            .lines()
            .count();
        let marker = marker_line(&case);
        assert!(
            1 <= start && start <= marker && marker <= end && end <= lines,
            "{}: the range {start}-{end} must hold the marker line {marker} inside {} lines",
            case.id,
            lines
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

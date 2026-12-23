#![allow(clippy::unwrap_used)]
//! END-TO-END (#1787): the rules written for .NET, Go, Java, Ruby and Rust are left out of an
//! inspection until their language is switched on. One test per point of the issue's "Done when",
//! each over a small made-up app:
//!
//! * no rule of the language is proposed, and a selected one does not run (AI review, linters,
//!   checks);
//! * a planted key is still found;
//! * the PDF, the workbook and the data file name the language whose rules were not applied;
//! * a mixed app loses the parked language's rules only;
//! * an inspection made before the switch opens and exports what it held;
//! * a language is back with its setting, over the same rule files.
//!
//! This is its own test process, so the setting is the shipped default unless a test sets it.
//! No model is called.

use std::collections::{BTreeSet, HashMap};
use std::path::Path;

use camerata_api_types::parked_languages::{LanguageParking, SwitchableLanguage};
use camerata_rules::RuleSet;
use camerata_secrets::fixtures::planted;
use camerata_secrets::SecretShape;
use camerata_server::ai_audit::ScanMode;
use camerata_server::onboard::scope::ScanScope;
use camerata_server::onboard::{self, ScanReport, SelectedRule};
use camerata_server::release_gate::{build_product_package, xlsx_sheet_grid};
use camerata_server::report_export::{coverage_gaps::coverage_gaps, ReportOptions, ReviewedReport};
use camerata_test_env::EnvGuard;

const SPEC: &str = "acme/app";
const SWITCH: &str = "CAMERATA_FEATURE_PARKED_LANGUAGES";

/// A made-up app of one language: its library folder, how many rules the library has for it, its
/// files, and the file the key is planted in with the line around it.
struct Sample {
    group: &'static str,
    rules: usize,
    files: &'static [(&'static str, &'static str)],
    key_file: &'static str,
    key_line: fn(&str) -> String,
}

const SAMPLES: [Sample; 5] = [
    Sample {
        group: "csharp",
        rules: 31,
        files: &[(
            "App.csproj",
            "<Project Sdk=\"Microsoft.NET.Sdk.Web\"></Project>\n",
        )],
        key_file: "Program.cs",
        key_line: |key| format!("class Program {{ const string Key = \"{key}\"; }}\n"),
    },
    Sample {
        group: "go",
        rules: 33,
        files: &[("go.mod", "module example.test/app\n\ngo 1.22\n")],
        key_file: "main.go",
        key_line: |key| format!("package main\n\nconst key = \"{key}\"\n\nfunc main() {{}}\n"),
    },
    Sample {
        group: "java",
        rules: 25,
        files: &[("pom.xml", "<project></project>\n")],
        key_file: "src/main/java/App.java",
        key_line: |key| format!("class App {{ static final String KEY = \"{key}\"; }}\n"),
    },
    Sample {
        group: "ruby",
        rules: 20,
        files: &[(
            "Gemfile",
            "source \"https://rubygems.org\"\ngem \"rails\"\n",
        )],
        key_file: "app/models/account.rb",
        key_line: |key| format!("class Account\n  KEY = \"{key}\"\nend\n"),
    },
    Sample {
        group: "rust",
        rules: 60,
        files: &[(
            "Cargo.toml",
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[dependencies]\naxum = \"0.8\"\n",
        )],
        key_file: "src/main.rs",
        key_line: |key| format!("const KEY: &str = \"{key}\";\n\nfn main() {{}}\n"),
    },
];

fn language(group: &str) -> &'static SwitchableLanguage {
    LanguageParking::of_groups(&[group]).languages()[0]
}

/// The line a report prints for a language whose rules were not applied.
fn off_line(group: &str) -> String {
    let name = language(group).name;
    format!(
        "{name}: read under the general rules only; the rules for {name} were not applied in this \
         inspection."
    )
}

fn repo(files: &[(&str, String)]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for (rel, body) in files {
        let path = dir.path().join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, body).unwrap();
    }
    for args in [
        &["init", "-q", "-b", "main"][..],
        &["config", "user.email", "parked-e2e@example.test"],
        &["config", "user.name", "Parked E2E"],
        &["add", "-f", "."],
        &["commit", "-q", "-m", "fixture"],
    ] {
        let out = std::process::Command::new("git")
            .args(camerata_server::test_git::DETERMINISTIC_GIT)
            .current_dir(dir.path())
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}");
    }
    dir
}

/// `sample`'s files, with the key planted.
fn files_of(sample: &Sample) -> Vec<(&'static str, String)> {
    let key = planted(SecretShape::AwsAccessKeyId).value;
    let mut files: Vec<(&str, String)> = sample
        .files
        .iter()
        .map(|(path, body)| (*path, (*body).to_string()))
        .collect();
    files.push((sample.key_file, (sample.key_line)(&key)));
    files
}

fn sources(dir: &Path) -> Vec<(String, std::path::PathBuf)> {
    vec![(SPEC.to_string(), dir.to_path_buf())]
}

async fn library() -> RuleSet {
    let (corpus, errors) =
        camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
    assert!(errors.is_empty(), "{errors:?}");
    corpus
}

/// Every rule of the library's folders `groups`, ticked, as a project saved before the switch
/// holds them.
fn ticked(corpus: &RuleSet, groups: &[&str]) -> Vec<SelectedRule> {
    corpus
        .iter()
        .filter(|r| groups.contains(&r.domain.split(':').next().unwrap()))
        .map(|r| SelectedRule {
            id: r.id_str().to_string(),
            directive: "as saved".to_string(),
            repos: Vec::new(),
        })
        .collect()
}

fn ids(rules: &[SelectedRule]) -> BTreeSet<String> {
    rules.iter().map(|r| r.id.clone()).collect()
}

/// The rules an app is offered, by id, with the setting in force.
async fn offered(dir: &Path) -> BTreeSet<String> {
    onboard::scan_repos(&sources(dir), Vec::new(), &ScanScope::none())
        .await
        .proposed_rules
        .into_iter()
        .map(|r| r.id)
        .collect()
}

/// An inspection of `dir` with `selected`, as the app and the command line run it: the library
/// comes from the shared start step, with the setting in force. Returns the linters' rules too.
async fn inspect(dir: &Path, selected: &[SelectedRule]) -> (ScanReport, BTreeSet<String>) {
    let (_, _, linted, corpus, failures) =
        camerata_server::split_scannable_rules(selected.to_vec()).await;
    assert!(failures.is_empty());
    let (report, _) = onboard::audit_repos_controlled(
        &camerata_server::credentials::MemoryCredentialStore::new(),
        &sources(dir),
        selected,
        Vec::new(),
        None,
        None,
        ScanMode::Sequential,
        false,
        None,
        None,
        None,
        false,
        false,
        false, // run_ai_review: no model
        true,  // run_deterministic
        None,
        camerata_server::llm::BackendResolution::Api,
        corpus.as_ref(),
        &HashMap::new(),
        camerata_server::cost_cap::RunControls::default(),
    )
    .await;
    // What the AI review would be asked is built from this same set.
    let asked = onboard::inspectable_rules_for_scan(selected, corpus.as_ref());
    let asked = onboard::semantic_rule_ids_for_repo_public(&asked, SPEC);
    let mut run = ids(&linted);
    run.extend(asked.into_iter().map(|(id, _)| id));
    run.extend(
        report
            .ledger
            .rules()
            .filter(|e| e.ran)
            .map(|e| e.rule_id.clone()),
    );
    (report, run)
}

/// The line about one selected Go rule that was not run.
fn not_run_line(id: &str) -> String {
    format!(
        "Go: 1 selected rule was not run, because the rules for Go were not applied in this \
         inspection: {id}."
    )
}

/// What Coverage says about languages that are off: how code was read, then what was not run.
fn coverage(report: &ScanReport) -> Vec<String> {
    let gaps = coverage_gaps(report);
    gaps.general_rules_only
        .into_iter()
        .chain(gaps.selected_rules_not_applied)
        .map(|n| n.text)
        .collect()
}

fn finds_the_key(report: &ScanReport, file: &str) -> bool {
    report
        .findings
        .iter()
        .any(|f| f.path == file && f.rule_id.starts_with("SEC-NO-"))
}

/// Done when 1, 2 and 3 (the coverage lines), for each of the five languages.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_app_of_each_language_is_offered_no_rule_of_it_and_runs_none_and_its_key_is_found() {
    let _dep_audit = EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1");
    let corpus = library().await;
    for sample in &SAMPLES {
        let group = sample.group;
        let own = ticked(&corpus, &[group]);
        assert_eq!(own.len(), sample.rules, "{group}: the library's rules");
        let dir = repo(&files_of(sample));

        let offered = offered(dir.path()).await;
        assert!(
            !offered.is_empty(),
            "{group}: the general rules are offered"
        );
        let own_ids = ids(&own);
        assert!(
            offered.is_disjoint(&own_ids),
            "{group}: offered {:?}",
            offered.intersection(&own_ids).collect::<Vec<_>>()
        );
        assert!(offered.contains("SEC-NO-HARDCODED-SECRETS-1"), "{group}");

        // A saved project with every one of them ticked, and one general rule.
        let mut selected = own.clone();
        selected.extend(general_rule());
        let (report, run) = inspect(dir.path(), &selected).await;
        assert!(
            run.is_disjoint(&own_ids),
            "{group}: ran {:?}",
            run.intersection(&own_ids).collect::<Vec<_>>()
        );
        assert!(run.contains(GENERAL), "{group}: the general rule runs");
        assert!(
            finds_the_key(&report, sample.key_file),
            "{group}: the planted key is found: {:?}",
            report.findings
        );

        let lines = coverage(&report);
        assert_eq!(lines[0], off_line(group), "{lines:?}");
        let not_run = format!(
            "{name}: {} selected rules were not run, because the rules for {name} were not applied \
             in this inspection: ",
            sample.rules,
            name = language(group).name
        );
        let saved = lines.iter().find(|l| l.starts_with(&not_run));
        let saved = saved.unwrap_or_else(|| panic!("{group}: {lines:?}"));
        for id in &own_ids {
            assert!(saved.contains(id), "{group}: {id} is not named: {saved}");
        }
    }
}

const GENERAL: &str = "ARCH-DEAD-CODE-1";

fn general_rule() -> Vec<SelectedRule> {
    vec![SelectedRule {
        id: GENERAL.to_string(),
        directive: "parked e2e".to_string(),
        repos: Vec::new(),
    }]
}

/// Done when 3: the three files a client gets say it in the same words, for all five at once.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_pdf_the_workbook_and_the_data_file_name_the_languages() {
    if !camerata_test_env::typst_on_path() {
        eprintln!("skipping the_pdf_the_workbook_and_the_data_file_name_the_languages: no typst");
        return;
    }
    let _dep_audit = EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1");
    let corpus = library().await;
    let files: Vec<_> = SAMPLES.iter().flat_map(files_of).collect();
    let dir = repo(&files);
    let mut selected = general_rule();
    let saved = "GO-HANDLER-SERVICE-REPOSITORY-1";
    selected.extend(
        ticked(&corpus, &["go"])
            .into_iter()
            .filter(|r| r.id == saved),
    );
    let (report, _) = inspect(dir.path(), &selected).await;

    let sealed = report.seal();
    let decided = sealed
        .findings
        .iter()
        .map(|f| {
            (
                camerata_server::report_export::finding_key(f),
                camerata_server::report_export::DispositionWire {
                    state: "Confirmed".to_string(),
                    reason: "read in person".to_string(),
                    ..Default::default()
                },
            )
        })
        .collect();
    let package = build_product_package(
        &ReviewedReport::unreviewed(&sealed, &decided),
        Some(&corpus),
        &ReportOptions {
            client_name: "Example Client Ltd".to_string(),
            ..Default::default()
        },
    )
    .await
    .unwrap();

    // Each kind of line: its field in the data file, its kind in the workbook, its text.
    let languages: Vec<String> = SAMPLES.iter().map(|s| off_line(s.group)).collect();
    let kinds = [
        (
            "general_rules_only",
            "Read under the general rules only",
            languages,
        ),
        (
            "selected_rules_not_applied",
            "Selected rules not applied",
            vec![not_run_line(saved)],
        ),
    ];
    // A PDF breaks lines and may split a long id; compare without white space or hyphens.
    let squash = |s: &str| {
        s.chars()
            .filter(|c| c.is_alphanumeric())
            .collect::<String>()
    };
    let pdf = squash(&pdf_extract::extract_text_from_mem(&package.pdf).unwrap());
    let not_checked = xlsx_sheet_grid(&package.xlsx, "Not checked").unwrap();
    let data = serde_json::to_value(&package.report_json).unwrap();
    for (field, kind, lines) in kinds {
        let in_data: Vec<&str> = data["coverage_gaps"][field]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| n["text"].as_str().unwrap())
            .collect();
        assert_eq!(in_data, lines, "{field}");
        for line in &lines {
            assert!(pdf.contains(&squash(line)), "the PDF lacks {line:?}");
            let row = not_checked.iter().find(|row| row.contains(line));
            let row = row.unwrap_or_else(|| panic!("the workbook lacks {line:?}"));
            assert!(row.iter().any(|cell| cell == kind), "{kind}: {row:?}");
        }
    }
    // And nothing says that a rule of theirs was applied.
    for note in data["coverage_gaps"]["rules_applied"].as_array().unwrap() {
        let text = note["text"].as_str().unwrap();
        for word in ["Go", "Rust", "Java,", "Ruby", "C#"] {
            assert!(!text.contains(word), "{word}: {text}");
        }
    }
}

/// A rule a project keeps for a repository without any code in its language: the report says the
/// rule was not run, and nothing about how code in that language was read.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_go_rule_saved_for_an_app_without_go_is_named_and_go_is_not_called_read() {
    let _dep_audit = EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1");
    let corpus = library().await;
    let dir = repo(&[("src/app.ts", "export const a = 1;\n".to_string())]);
    let selected: Vec<_> = ticked(&corpus, &["go"]).into_iter().take(1).collect();
    let (report, _) = inspect(dir.path(), &selected).await;
    let gaps = coverage_gaps(&report);
    assert!(
        gaps.general_rules_only.is_empty(),
        "{:?}",
        gaps.general_rules_only
    );
    let said: Vec<_> = gaps.selected_rules_not_applied.iter().collect();
    assert_eq!(said.len(), 1);
    assert_eq!(said[0].repo, SPEC);
    assert_eq!(said[0].text, not_run_line(&selected[0].id));
    assert!(!gaps.is_empty(), "a gap the PDF prints");
}

/// Done when 4, a mixed app: TypeScript keeps every rule it had and is not named; Go is.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_mixed_app_loses_only_the_rules_of_the_parked_language() {
    let _dep_audit = EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1");
    let corpus = library().await;
    let go = &SAMPLES[1];
    let mut files = vec![
        (
            "web/package.json",
            r#"{"private":true,"dependencies":{"react":"^18","express":"^4"}}"#.to_string(),
        ),
        ("web/src/app.ts", "export const a = 1;\n".to_string()),
        ("tools/report.py", "print('hi')\n".to_string()),
    ];
    files.extend(files_of(go));
    let dir = repo(&files);

    let now = offered(dir.path()).await;
    let all = {
        let _on = EnvGuard::set(SWITCH, "true");
        offered(dir.path()).await
    };
    let gone: BTreeSet<String> = all.difference(&now).cloned().collect();
    // The list is the whole library: what is gone from it is the five languages, all of it and
    // nothing else.
    let parked: Vec<&str> = SAMPLES.iter().map(|s| s.group).collect();
    assert_eq!(gone, ids(&ticked(&corpus, &parked)));
    assert!(now.is_subset(&all));
    for id in ["JAVASCRIPT-", "PYTHON-"] {
        assert!(now.iter().any(|r| r.starts_with(id)), "{id} is offered");
    }

    let selected: Vec<SelectedRule> = ticked(&corpus, &["javascript", "python", "go"]);
    let (report, run) = inspect(dir.path(), &selected).await;
    let own = ids(&ticked(&corpus, &["go"]));
    assert!(run.is_disjoint(&own));
    let kept: BTreeSet<String> = ids(&ticked(&corpus, &["javascript", "python"]));
    let asked: BTreeSet<_> = run.intersection(&kept).cloned().collect();
    let asked_with_all_on = {
        let _on = EnvGuard::set(SWITCH, "true");
        inspect(dir.path(), &selected).await.1
    };
    assert_eq!(
        asked,
        asked_with_all_on.intersection(&kept).cloned().collect(),
        "no rule of the languages that stay is lost"
    );
    let lines = coverage(&report);
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert_eq!(lines[0], off_line("go"));
    assert!(lines[1].starts_with("Go: 33 selected rules"), "{lines:?}");
    assert!(finds_the_key(&report, go.key_file));
}

/// Done when 5: the setting alone brings a language back, over the same rule files. The others
/// stay off.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_language_that_is_switched_on_is_offered_and_run_again() {
    let _dep_audit = EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1");
    let corpus = library().await;
    let files: Vec<_> = SAMPLES.iter().flat_map(files_of).collect();
    let dir = repo(&files);
    let go = ids(&ticked(&corpus, &["go"]));
    assert!(offered(dir.path()).await.is_disjoint(&go));

    let _go = EnvGuard::set(language("go").env_var(), "true");
    let now = offered(dir.path()).await;
    assert!(now.contains("GO-HANDLER-SERVICE-REPOSITORY-1"), "{now:?}");
    let others = ids(&ticked(&corpus, &["csharp", "java", "ruby", "rust"]));
    assert!(now.is_disjoint(&others));
    let (report, run) = inspect(dir.path(), &ticked(&corpus, &["go", "ruby"])).await;
    assert!(run.contains("GO-HANDLER-SERVICE-REPOSITORY-1"), "{run:?}");
    let lines = coverage(&report);
    assert!(!lines.iter().any(|l| l.starts_with("Go:")), "{lines:?}");
    assert!(lines.contains(&off_line("ruby")), "{lines:?}");
}

/// Done when 4, an earlier inspection: a report saved before the switch carries no record of it.
/// It opens with its findings and says what it said, while the switch is off.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_earlier_inspection_opens_and_exports_as_it_was() {
    let _dep_audit = EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1");
    let corpus = library().await;
    let dir = repo(&files_of(&SAMPLES[1]));
    let rule = "GO-HANDLER-SERVICE-REPOSITORY-1";
    let (mut report, run) = {
        let _on = EnvGuard::set(SWITCH, "true");
        inspect(dir.path(), &ticked(&corpus, &["go"])).await
    };
    assert!(run.contains(rule));
    report.findings.push(onboard::Finding {
        repo: SPEC.to_string(),
        path: "main.go".to_string(),
        line: 3,
        rule_id: rule.to_string(),
        severity: "medium".to_string(),
        snippet: "func main() {}".to_string(),
        detail: "The handler does everything.".to_string(),
        ..Default::default()
    });
    let saved = serde_json::to_value(&report).unwrap();
    assert!(
        !saved.to_string().contains("parked_rules"),
        "an inspection with every rule on saves nothing new, so it reads like an older one"
    );

    let opened: ScanReport = serde_json::from_value(saved).unwrap();
    assert!(opened.findings.iter().any(|f| f.rule_id == rule));
    assert_eq!(coverage(&opened), Vec::<String>::new());
    let sealed = opened.seal();
    let json = camerata_server::report_export::build_report_json(
        &ReviewedReport::unreviewed(&sealed, &HashMap::new()),
        Some(&library().await),
        &ReportOptions::default(),
    );
    let text = serde_json::to_string(&json).unwrap();
    assert!(text.contains(rule), "the finding is exported");
    assert!(!text.contains("were not applied in this inspection"));
}

/// Done when 6: the check of Camerata's own code still has every Rust rule and still runs, with
/// the switch as shipped. The library it loads has no language off, and its Rust check reports.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_check_of_our_own_code_still_runs_the_rust_rules() {
    use camerata_core::CheckRunner;
    assert_eq!(LanguageParking::from_environment().languages().len(), 5);
    let corpus = library().await;
    assert_eq!(corpus.parking(), &LanguageParking::none());
    assert_eq!(ticked(&corpus, &["rust"]).len(), 60);

    let _disk = EnvGuard::set("CAMERATA_MIN_DISK_HEADROOM_GB", "0");
    let dir = repo(&[
        (
            "Cargo.toml",
            "[package]\nname = \"own\"\nversion = \"0.1.0\"\nedition = \"2021\"\n".to_string(),
        ),
        ("src/main.rs", "fn main() {let a=1;drop(a)}\n".to_string()),
    ]);
    let role = camerata_core::Role {
        name: "own".to_string(),
        rule_subset: vec![camerata_checks::fmt_rule()],
        allowed_paths: Vec::new(),
    };
    let outcome = camerata_checks::FmtCheckRunner::new()
        .check(&role, dir.path())
        .await
        .unwrap();
    assert_eq!(outcome.violated, [camerata_checks::fmt_rule()]);
}

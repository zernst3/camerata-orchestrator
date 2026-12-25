//! The proof apps played through the whole inspection with saved finder answers (#1663): the
//! apps are built into git repositories, inspected as one client with no model (the finder
//! answers from `fixtures/arch-proof/answers`, every other model call is a stand-in), up to the
//! client package and its release gate, and `camerata arch-proof compare` reads the run against
//! the key. Every planted case is found and nothing is wrongly reported, and no text of a key
//! reaches any model call.
//!
//! A planted case rated high has no reviewer decision on the command line, so the gate holds the
//! run for decisions, as it holds a real run: the test checks that this is the gate's only
//! refusal (every other check of the client package passed). It then exports the package the way
//! the reviewer's export goes once every held row is decided: the saved report through the one
//! assembly and the one release gate every export takes. Each run is laid out as the printed
//! lines lay a real run out (`run/state`, the state folder, and `run/inspection.zip`), and the
//! compare reads exactly what the export wrote: which run a package is, whether it finished, when
//! it started and with which rules and commits (review of PR 1702).
#![allow(clippy::unwrap_used)]

mod arch_proof_kit;
mod rehearsal;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use camerata::arch_proof::build::built_commits;
use camerata::arch_proof::cli::compare_built;
use camerata::arch_proof::key::load_keys;
use camerata::arch_proof::{apps_root, fixtures_root, keys_root, DEFAULT_SLACK};

/// Every piece of the keys' own text that a model call must never see: case ids and notes.
fn key_only_texts() -> Vec<String> {
    let mut texts = Vec::new();
    for path in std::fs::read_dir(keys_root()).unwrap().flatten() {
        let raw: toml::Value =
            toml::from_str(&std::fs::read_to_string(path.path()).unwrap()).unwrap();
        for case in raw["case"].as_array().unwrap() {
            texts.push(case["id"].as_str().unwrap().to_string());
            texts.push(case["note"].as_str().unwrap().to_string());
        }
    }
    texts
}

async fn corpus() -> camerata_rules::RuleSet {
    camerata_rules::load_corpus(Path::new(camerata_rules::DEFAULT_CORPUS_PATH))
        .await
        .unwrap()
}

/// One run of `app` and `twin` laid out under `root` as the printed lines lay a run out: its state
/// folder `root/state` (the saved inspection) and, once the held rows are decided, its package
/// `root/inspection.zip`. Returns the state folder and the package, `None` for the package where
/// typst is not installed.
async fn one_run(
    app: &str,
    twin: &str,
    root: &Path,
    corpus: &camerata_rules::RuleSet,
) -> (PathBuf, Option<PathBuf>) {
    let state = root.join("state");
    std::fs::create_dir_all(&state).unwrap();
    let _guards = rehearsal::zero_token_env(&state);
    let _span = camerata_server::run_health::OutageSpanGuard::set(Duration::ZERO);

    let answers = arch_proof_kit::load_answers(&fixtures_root().join("answers"));
    let answers: Vec<_> = answers.into_iter().filter(|a| a.app == app).collect();
    assert!(!answers.is_empty(), "{app} has saved answers");
    let played = arch_proof_kit::play(&apps_root(), app, twin, answers).await;
    if let Some(outcome) = &played.outcome {
        assert!(
            outcome.incomplete_reasons.is_empty(),
            "the inspection finished: {:?}",
            outcome.incomplete_reasons
        );
    }
    if let Some(held) = &played.held {
        assert!(held.contains("reviewer decision"), "{held}");
    }

    no_key_text_was_sent(&[&played]);

    if !played.pdf {
        return (state, None);
    }
    let package = root.join("inspection.zip");
    match &played.export {
        Some(written) => {
            std::fs::copy(written, &package).unwrap();
        }
        None => export_decided(&played.run, twin, corpus, &package, false).await,
    }
    (state, Some(package))
}

/// The package of a saved run once the reviewer has decided every held row (each confirmed): the
/// saved report sealed as the recheck seals it, through the one assembly
/// (`release_gate::build_product_package`) and the one gate every export takes, with the options
/// the command line's export sets. `unfinished` adds a failed part and exports it as the
/// operator's own package of a run that did not finish (`release_internal`).
async fn export_decided(
    run: &Path,
    twin: &str,
    corpus: &camerata_rules::RuleSet,
    to: &Path,
    unfinished: bool,
) {
    use camerata_server::report_export::{
        finding_key, DispositionWire, ReportOptions, ReviewedReport,
    };
    let mut saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(run.join("report.json")).unwrap()).unwrap();
    if unfinished {
        saved["failed_passes"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({
                "repo": format!("{}/{twin}", camerata::arch_proof::cli::OWNER),
                "pass": "finder",
                "reason": "the model provider could not be reached",
                "files_not_reviewed": 4,
            }));
    }
    let report: camerata_server::onboard::ScanReport = serde_json::from_value(saved).unwrap();
    let sealed = report.seal();
    let decided: HashMap<String, DispositionWire> = sealed
        .findings
        .iter()
        .map(|f| {
            (
                finding_key(f),
                DispositionWire {
                    state: "Confirmed".to_string(),
                    ..DispositionWire::default()
                },
            )
        })
        .collect();
    let mut options = ReportOptions::default();
    options.apply_env_defaults();
    options.client_name = "Acme Proof".to_string();
    options.internal = unfinished;
    let package = camerata_server::release_gate::build_product_package(
        &ReviewedReport::unreviewed(&sealed, &decided),
        Some(corpus),
        &options,
    )
    .await
    .expect("the package assembles");
    let released = if unfinished {
        camerata_server::release_gate::release_internal(package)
    } else {
        camerata_server::release_gate::release(package)
    };
    std::fs::write(
        to,
        released
            .expect("the release gate lets the decided package out")
            .bytes,
    )
    .unwrap();
}

/// The saved run folder in a state folder: its one run.
fn run_folder_in(state: &Path) -> PathBuf {
    let runs =
        camerata_api_types::state_dir::dir_from(Some(state.as_os_str()), None, None).join("runs");
    let mut found: Vec<PathBuf> = std::fs::read_dir(&runs)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .collect();
    assert_eq!(found.len(), 1, "one saved run in {}", runs.display());
    found.remove(0)
}

fn refusal(
    result: Result<camerata::arch_proof::cli::Compared, camerata::arch_proof::ProofError>,
) -> String {
    match result {
        Ok(done) => panic!("the compare ran: {}", done.text),
        Err(e) => e.to_string(),
    }
}

/// `camerata run compare` through the real command, over the two saved inspections: by id from one
/// state folder, and by state folder and package (without typst by the two state folders). The finder gave both the same answers, so every
/// problem is the same in both. Then one problem is taken out of the second saved report.
fn run_compare_reads_them(state_1: &Path, state_2: &Path, package_2: Option<&Path>) {
    let (run_1, run_2) = (run_folder_in(state_1), run_folder_in(state_2));
    let id = |run: &Path| run.file_name().unwrap().to_string_lossy().to_string();
    let both = tempfile::tempdir().unwrap();
    let runs = camerata_api_types::state_dir::dir_from(Some(both.path().as_os_str()), None, None)
        .join("runs");
    for run in [&run_1, &run_2] {
        let to = runs.join(id(run));
        std::fs::create_dir_all(&to).unwrap();
        for file in ["run.json", "report.json"] {
            std::fs::copy(run.join(file), to.join(file)).unwrap();
        }
    }
    let compare = |a: &str, b: &str| {
        let out = camerata_test_env::offline_command(env!("CARGO_BIN_EXE_camerata"))
            .env("CAMERATA_STATE_DIR", both.path())
            .args(["run", "compare", a, b, "--json"])
            .output()
            .expect("the binary runs");
        let said = String::from_utf8_lossy(&out.stderr).to_string();
        let json: serde_json::Value =
            serde_json::from_slice(&out.stdout).unwrap_or(serde_json::Value::Null);
        (out.status.code(), json, said)
    };
    let (path_1, path_2) = (
        state_1.display().to_string(),
        package_2.unwrap_or(state_2).display().to_string(),
    );
    for (a, b) in [(id(&run_1), id(&run_2)), (path_1.clone(), path_2)] {
        let (code, json, said) = compare(&a, &b);
        assert_eq!(code, Some(0), "{said}");
        let counts = &json["pairs"][0]["counts"];
        assert!(counts["same"].as_u64().unwrap() > 10, "{counts}");
        for none in [
            "moved",
            "only_first",
            "only_second",
            "severity_differs",
            "held_differs",
        ] {
            assert_eq!(counts[none], 0, "{none}: {counts}");
        }
        assert_eq!(json["deterministic_equal"], true);
        assert_eq!(json["runs"][0]["failed_parts"], serde_json::json!([]));
    }
    let (code, _, said) = compare(&path_1, &id(&run_1));
    assert_eq!(code, Some(2));
    assert!(said.contains("again (the same run id"), "{said}");
    baseline_of_what_a_run_records(&runs, [&id(&run_1), &id(&run_2)], both.path());

    let file = runs.join(id(&run_2)).join("report.json");
    let mut report: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    let rows = report["findings"].as_array_mut().unwrap();
    // A problem of the finder alone. The rows of the native checkers can carry a confidence too,
    // and an automatic check's row can be folded into a finder's: taking either away is a
    // difference of the deterministic tier.
    let judged = rows
        .iter()
        .position(|r| {
            r["confidence"].is_string()
                && r["kind"] == "defect"
                && r["preview_tool"].is_null()
                && r["flagged_by"].as_array().is_none_or(Vec::is_empty)
        })
        .expect("a problem only the finder reported");
    let removed = rows.remove(judged);
    std::fs::write(&file, report.to_string()).unwrap();
    let (code, json, said) = compare(&id(&run_1), &id(&run_2));
    let differ = &json["deterministic_differences"];
    assert_eq!(code, Some(0), "{said} {differ} {removed}");
    assert_eq!(json["pairs"][0]["counts"]["only_first"], 1);
}

/// A real inspection records every setting a baseline is held to, so two of them are one. The build
/// of this test may have uncommitted changes, which no baseline allows: the copies name a clean one.
/// The third run is the second under another id, so it lacks nothing of it.
fn baseline_of_what_a_run_records(runs: &Path, ids: [&str; 2], state: &Path) {
    let copies = ["acme-first", "acme-second", "acme-third"];
    for (id, from) in copies.into_iter().zip([ids[0], ids[1], ids[1]]) {
        let read = |file: &str| -> serde_json::Value {
            serde_json::from_slice(&std::fs::read(runs.join(from).join(file)).unwrap()).unwrap()
        };
        let (mut record, mut report) = (read("run.json"), read("report.json"));
        for build in [
            &mut record["pin"]["build"],
            &mut report["provenance"]["scanned_with"],
        ] {
            build["dirty"] = serde_json::json!(false);
            build["commit"] = serde_json::json!("3".repeat(40));
        }
        record["run_id"] = serde_json::json!(id);
        report["run_id"] = serde_json::json!(id);
        std::fs::create_dir_all(runs.join(id)).unwrap();
        std::fs::write(runs.join(id).join("run.json"), record.to_string()).unwrap();
        std::fs::write(runs.join(id).join("report.json"), report.to_string()).unwrap();
    }
    let out = camerata_test_env::offline_command(env!("CARGO_BIN_EXE_camerata"))
        .env("CAMERATA_STATE_DIR", state)
        .args(["run", "compare", copies[2], "--baseline"])
        .args(&copies[..2])
        .output()
        .expect("the binary runs");
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(
        said.contains("This is a count, not a verdict"),
        "{said}{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(out.status.code(), Some(0));
}

fn play_and_compare(app: &'static str, twin: &'static str) {
    rehearsal::on_a_big_stack(async move {
        let corpus = corpus().await;
        let keys = load_keys(&keys_root(), &apps_root()).unwrap();
        let key = keys.iter().find(|k| k.app == app).unwrap();
        // The commits this checkout's apps build to: the runs read exactly these, so the compare
        // the command line makes holds.
        let built = built_commits(&apps_root()).await.unwrap();
        let compare_at = |runs: &[PathBuf], bar: usize| {
            compare_built(
                runs,
                &keys_root(),
                &apps_root(),
                &corpus,
                bar,
                DEFAULT_SLACK,
                &built,
            )
        };

        // Two runs, each laid out as the printed lines lay a real run out.
        let first = tempfile::tempdir().unwrap();
        let second = tempfile::tempdir().unwrap();
        let (state_1, package_1) = one_run(app, twin, first.path(), &corpus).await;
        let (state_2, package_2) = one_run(app, twin, second.path(), &corpus).await;

        // Each form a run leaves, judged on its own at a bar of one: its state folder (what the
        // printed compare line names) and its package. Every planted case found, nothing wrongly
        // reported, and the package proves which run it is from the saved inspection beside it.
        for form in std::iter::once(&state_1).chain(&package_1) {
            let compared = compare_at(std::slice::from_ref(form), 1).unwrap();
            let verdicts = &compared.json["rules"];
            for rule in &key.rules {
                assert_eq!(
                    verdicts[&rule.id]["verdict"], "passes",
                    "{}: {}\n{}",
                    rule.id, verdicts[&rule.id], compared.text
                );
            }
            assert!(compared.all_pass, "{}", compared.text);
            assert_eq!(
                compared.json["passing"].as_u64(),
                Some(key.rules.len() as u64),
                "{}",
                compared.text
            );
            eprintln!("{}", compared.text);
            for never in [
                "wrongly reported",
                "did not inspect",
                "not proven",
                "not assessed",
            ] {
                assert!(!compared.text.contains(never), "{never}: {}", compared.text);
            }
        }

        // Two different runs that found the same rows pass a bar of two; one given twice never does.
        let two = compare_at(&[state_1.clone(), state_2.clone()], 2).unwrap();
        assert!(two.all_pass, "{}", two.text);
        let out = refusal(compare_at(&[state_1.clone(), state_1.clone()], 2));
        assert!(out.contains("is run-1 (") && out.contains("again"), "{out}");

        run_compare_reads_them(&state_1, &state_2, package_2.as_deref());

        let (Some(package_1), Some(package_2)) = (package_1, package_2) else {
            eprintln!(
                "LEFT OUT, because typst is not installed: the packages of {app} read back, a \
                 package beside its own state folder, a package moved away from it, and the \
                 operator's package of a run that did not finish"
            );
            return;
        };

        // A run's state folder and its own package are one run, known by the run id the saved
        // inspection beside the package gives it.
        let id_1 = run_folder_in(&state_1)
            .file_name()
            .unwrap()
            .to_string_lossy()
            .to_string();
        let out = refusal(compare_at(&[state_1.clone(), package_1.clone()], 1));
        assert!(
            out.contains("is run-1 (") && out.contains(&format!("again (the same run id {id_1})")),
            "{out}"
        );

        // The packages of two different runs that found the same rows are two runs, and two runs
        // pass a bar of two; one run given twice never does.
        let two = compare_at(&[package_1.clone(), package_2.clone()], 2).unwrap();
        assert!(two.all_pass, "{}", two.text);
        let out = refusal(compare_at(&[package_1.clone(), package_1.clone()], 2));
        assert!(out.contains("is run-1 (") && out.contains("again"), "{out}");

        // The package moved away from its saved inspection: it is told apart by its start to the
        // minute and its commits, so beside its own run's state folder it is still that run, and
        // on its own it is named as not proven.
        let away = tempfile::tempdir().unwrap();
        let moved = away.path().join("inspection.zip");
        std::fs::copy(&package_1, &moved).unwrap();
        let out = refusal(compare_at(&[state_1.clone(), moved.clone()], 1));
        assert!(
            out.contains("the same start") && out.contains("on the same commits"),
            "{out}"
        );
        let alone = compare_at(std::slice::from_ref(&moved), 1).unwrap();
        assert!(
            alone
                .text
                .contains("is a package without its saved inspection beside it"),
            "{}",
            alone.text
        );

        // The operator's own package of a run that did not finish is refused, as the export marks
        // it.
        let stopped = tempfile::tempdir().unwrap();
        let unfinished = stopped.path().join("inspection.zip");
        export_decided(&run_folder_in(&state_1), twin, &corpus, &unfinished, true).await;
        let out = refusal(compare_at(std::slice::from_ref(&unfinished), 1));
        assert!(out.contains("did not finish"), "{out}");
    });
}

/// No text of a key went to any model call: not the finder, not a stand-in, not a batch.
fn no_key_text_was_sent(played: &[&arch_proof_kit::Played]) {
    let mut sent: Vec<String> = Vec::new();
    for p in played {
        sent.extend(p.seen.bodies.lock().unwrap().iter().cloned());
        sent.extend(p.batch_prompts.iter().cloned());
    }
    assert!(!sent.is_empty(), "the model calls were recorded");
    for text in key_only_texts() {
        for body in &sent {
            assert!(
                !body.contains(&text),
                "a model call was sent key text `{text}`"
            );
        }
    }
}

#[test]
#[serial_test::serial(process_env)]
fn the_shop_played_back_finds_every_planted_case_and_no_wrong_report() {
    play_and_compare("acme-arch-shop", "acme-arch-shop-right");
}

#[test]
#[serial_test::serial(process_env)]
fn the_club_played_back_finds_every_planted_case_and_no_wrong_report() {
    play_and_compare("acme-arch-club", "acme-arch-club-right");
}

#[test]
#[serial_test::serial(process_env)]
fn the_repair_workshop_played_back_finds_every_planted_case_and_no_wrong_report() {
    play_and_compare("acme-arch-jobs", "acme-arch-jobs-right");
}

/// The web app and its server (#1663, part 2), played as a client has them: the app with its
/// server as one project and the twins as another, each in a new state folder, compared as one
/// run (`app+twin`). Every planted case is found across the two repositories and nothing is
/// wrongly reported in either project.
///
/// The place the check cannot follow (an address the server hands the app at run time) is
/// named by the compare as a place where the run said nothing: the inspection does not yet
/// write a "could not follow" line (that is the contract check of #1640), and the compare must
/// not let that silence pass. So the contract rule is below the bar for that one reason only.
#[test]
#[serial_test::serial(process_env)]
fn the_web_app_and_its_server_played_back_find_every_planted_case_and_name_the_silent_place() {
    rehearsal::on_a_big_stack(async move {
        let _span = camerata_server::run_health::OutageSpanGuard::set(Duration::ZERO);
        let keys = load_keys(&keys_root(), &apps_root()).unwrap();
        let key = keys.iter().find(|k| k.app == "acme-arch-web").unwrap();
        let pair = key.with.as_ref().expect("the key names the server");
        let answers: Vec<_> = arch_proof_kit::load_answers(&fixtures_root().join("answers"))
            .into_iter()
            .filter(|a| key.apps().contains(&a.app.as_str()))
            .collect();
        assert!(!answers.is_empty(), "the pair has saved answers");

        let app_state = tempfile::tempdir().unwrap();
        let app_run = {
            let _guards = rehearsal::zero_token_env(app_state.path());
            arch_proof_kit::play_project(&apps_root(), &[&key.app, &pair.app], answers).await
        };
        let twin_state = tempfile::tempdir().unwrap();
        let twin_run = {
            let _guards = rehearsal::zero_token_env(twin_state.path());
            arch_proof_kit::play_project(&apps_root(), &[&key.twin, &pair.twin], Vec::new()).await
        };
        for played in [&app_run, &twin_run] {
            if let Some(held) = &played.held {
                assert!(held.contains("reviewer decision"), "{held}");
            }
        }

        // The two inspections are one run, given as the printed compare line gives it (the two
        // state folders joined with `+`) and proven as the command line proves it: both
        // finished, with this library, on the commits this checkout builds.
        let joined = format!(
            "{}+{}",
            app_state.path().display(),
            twin_state.path().display()
        );
        let built = built_commits(&apps_root()).await.unwrap();
        let compared = compare_built(
            &[joined.into()],
            &keys_root(),
            &apps_root(),
            &corpus().await,
            1,
            DEFAULT_SLACK,
            &built,
        )
        .unwrap();
        for never in ["not proven", "not assessed"] {
            assert!(!compared.text.contains(never), "{never}: {}", compared.text);
        }
        eprintln!("{}", compared.text);
        let verdicts = &compared.json["rules"];
        for rule in &key.rules {
            let verdict = &verdicts[&rule.id];
            assert_eq!(verdict["runs_judged"], 1, "{}: {verdict}", rule.id);
            assert!(
                verdict["wrong"].as_array().unwrap().is_empty(),
                "{}: {verdict}\n{}",
                rule.id,
                compared.text
            );
            assert!(
                verdict["missed"].as_array().unwrap().is_empty(),
                "{}: {verdict}\n{}",
                rule.id,
                compared.text
            );
            if rule.id == "ARCH-APP-SERVER-AGREE-1" {
                assert_eq!(verdict["verdict"], "below the bar", "{verdict}");
                let silent: Vec<&str> = verdict["said_nothing"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|m| m["case"].as_str().unwrap())
                    .collect();
                assert_eq!(silent, ["report-address-comes-from-the-server"]);
            } else {
                assert_eq!(verdict["verdict"], "passes", "{}: {verdict}", rule.id);
            }
        }
        assert!(
            compared
                .text
                .contains("said nothing: report-address-comes-from-the-server in run-1"),
            "{}",
            compared.text
        );
        no_key_text_was_sent(&[&app_run, &twin_run]);
    });
}

/// The comparison of an app with its server (#1776), end to end on the same pair with stored
/// lists and a stored second look: the finder writes nothing under the rule, so whatever is found
/// under it comes from the comparison. All six cases are found with one row each, the twin gives
/// nothing, the place that cannot be followed is said, and what the operator needs is saved.
#[test]
#[serial_test::serial(process_env)]
fn the_comparison_alone_finds_the_six_cases_of_the_pair_and_the_twin_stays_silent() {
    use arch_proof_kit::{play_compared, Compared, Played};
    use camerata_api_types::app_server::{AppServer, Checked, Comparison};
    const RULE: &str = "ARCH-APP-SERVER-AGREE-1";
    fn read<T: serde::de::DeserializeOwned>(file: &str) -> T {
        let path = fixtures_root().join(file);
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }
    fn report(played: &Played) -> serde_json::Value {
        let path = played.run.join("report.json");
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }
    fn comparison(report: &serde_json::Value) -> Comparison {
        let lists: AppServer = serde_json::from_value(report["app_server"].clone()).unwrap();
        lists.comparison.unwrap().read().unwrap().clone()
    }
    rehearsal::on_a_big_stack(async move {
        let _span = camerata_server::run_health::OutageSpanGuard::set(Duration::ZERO);
        let _flag =
            camerata_test_env::EnvGuard::set("CAMERATA_FEATURE_COMPARE_APP_AND_SERVER", "true");
        let keys = load_keys(&keys_root(), &apps_root()).unwrap();
        let key = keys.iter().find(|k| k.app == "acme-arch-web").unwrap();
        let pair = key.with.as_ref().expect("the key names the server");
        let answers: Vec<_> = arch_proof_kit::load_answers(&fixtures_root().join("answers"))
            .into_iter()
            .filter(|a| key.apps().contains(&a.app.as_str()) && a.label != RULE)
            .collect();

        let app_state = tempfile::tempdir().unwrap();
        let app_run = {
            let _guards = rehearsal::zero_token_env(app_state.path());
            let compared = Compared {
                lists: read("lists/acme-arch-web.json"),
                second_look: read("second-look/acme-arch-web.json"),
                ..Compared::default()
            };
            play_compared(&apps_root(), &[&key.app, &pair.app], answers, compared).await
        };
        let twin_state = tempfile::tempdir().unwrap();
        let twin_run = {
            let _guards = rehearsal::zero_token_env(twin_state.path());
            let compared = Compared {
                lists: read("lists/acme-arch-web-right.json"),
                ..Compared::default()
            };
            let repos = [key.twin.as_str(), pair.twin.as_str()];
            play_compared(&apps_root(), &repos, Vec::new(), compared).await
        };

        let joined = format!(
            "{}+{}",
            app_state.path().display(),
            twin_state.path().display()
        );
        let built = built_commits(&apps_root()).await.unwrap();
        let compared = compare_built(
            &[joined.into()],
            &keys_root(),
            &apps_root(),
            &corpus().await,
            1,
            DEFAULT_SLACK,
            &built,
        )
        .unwrap();
        eprintln!("{}", compared.text);
        assert!(compared.all_pass, "{}", compared.text);

        let saved = report(&app_run);
        let rows: Vec<&serde_json::Value> = saved["findings"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|f| f["rule_id"] == RULE)
            .collect();
        assert_eq!(rows.len(), 6, "one row a case: {rows:#?}");
        for row in &rows {
            let Some(to) = row["compared_with"]["repo"].as_str() else {
                // No address of the server comes close to this one.
                assert_eq!(row["path"], "src/pages/Dashboard.tsx", "{row:#}");
                continue;
            };
            assert!(to.ends_with("/acme-arch-api"), "{to}");
            assert!(row["repo"].as_str().unwrap().ends_with("/acme-arch-web"));
        }
        let done = comparison(&saved);
        assert_eq!((done.calls, done.compared), (25, 24));
        let look = done.second_look.unwrap();
        assert_eq!((look.asked, look.agree.len(), look.left_open), (6, 0, 0));
        assert_eq!(look.corrected, []);

        let twin = report(&twin_run);
        assert!(!twin["findings"].to_string().contains(RULE));
        let done_twin = comparison(&twin);
        assert_eq!((done_twin.differences.len(), done_twin.calls), (0, 24));
        assert_eq!(done_twin.second_look, None, "nobody was asked");

        // The lists of the pair were written by hand from the code, and the map agrees with them.
        for check in [done.map_check.unwrap(), done_twin.map_check.unwrap()] {
            eprintln!("{check:#?}");
            for side in [&check.calls, &check.routes] {
                assert!(side.same > 0);
                let same = Checked {
                    same: side.same,
                    not_read: side.not_read,
                    ..Checked::default()
                };
                assert_eq!(*side, same);
            }
        }
        no_key_text_was_sent(&[&app_run, &twin_run]);
    });
}

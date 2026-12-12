//! How far the key-value check's walk reaches against the saved inspection's (#1005 review rounds
//! 3 and 4): a saved inspection whose secret search did not run (an AI-only inspection, or one
//! saved before the search kept counts) has no class counts to compare, so a build output,
//! vendored or lock file the walk leaves out now refuses the check; the comparison passes for a
//! saved inspection with a real run's counts; and a file in which the inspection found a key
//! that the check no longer reaches refuses, even when the counts agree (a swapped pattern). Every value is made up at runtime by
//! `camerata_secrets::fixtures`; a failing assertion never prints text that may hold one.

use axum::http::StatusCode;
use camerata_secrets::fixtures::wallet_hex_key;

use super::guard_tests::{
    a_source_map_with_a_key, assert_whole_refusal_and_nothing_written, exclude, resave,
};
use super::tests::{
    a_model_free_run, a_model_free_run_excluding, git, origins, state_of, write, Saved,
};

/// The refusal for `n` files of these classes left out now, when the inspection kept no count of
/// them. Its wording goes to the product owner (round 3 review).
fn cannot_tell(n: usize) -> String {
    let (files, them) = if n == 1 {
        ("1 file".to_string(), "it")
    } else {
        (format!("{n} files"), "them")
    };
    format!(
        "The project's exclusion list or CAMERATA_SCAN_EXCLUDE_DIRS now leaves out {files} of \
         build output, vendored code or lockfiles, and the inspection saved no count of such \
         files, so the check cannot tell whether the inspection read {them}. If the exclusion \
         list or CAMERATA_SCAN_EXCLUDE_DIRS changed since the inspection, put it back as it was \
         and try again. If it did not change, this inspection cannot be checked; a new \
         inspection can be, and it costs model calls."
    )
}

// ── Must-fix 1: a saved inspection whose secret search did not run ───────────────────────────

/// Saved with `ran` false (the fixture's default, as an AI-only inspection saves it): the
/// inspection's model could open the source map, and nothing saved says how many such files it
/// could reach. The list now leaves the map out, so the check cannot tell and refuses.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_source_map_left_out_now_when_the_search_did_not_run_refuses() {
    let saved = Saved::new(&a_source_map_with_a_key(71));
    exclude(&saved, &["chain-donations/dist/**"]);
    assert_whole_refusal_and_nothing_written(&saved, &cannot_tell(1)).await;
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_folder_named_by_the_scan_exclude_env_when_the_search_did_not_run_refuses() {
    let saved = Saved::new(&a_source_map_with_a_key(72));
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_SCAN_EXCLUDE_DIRS", "dist");
    assert_whole_refusal_and_nothing_written(&saved, &cannot_tell(1)).await;
}

/// The guard twin: the search did not run then, and nothing is left out now. The walk reaches
/// the map, so the check records its value and goes ahead.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_source_map_reached_now_when_the_search_did_not_run_is_recorded() {
    let _clear = camerata_test_env::EnvGuard::remove("CAMERATA_SCAN_EXCLUDE_DIRS");
    let saved = Saved::new(&a_source_map_with_a_key(73));
    let (status, body) = saved.check().await;
    assert_eq!(status, StatusCode::OK, "the check answered: {body}");
    assert!(
        origins(&saved.record())
            .iter()
            .any(|o| o.ends_with("dist/app.js.map, line 1")),
        "the map's value was not recorded: {:?}",
        origins(&saved.record())
    );
}

// ── Must-fix 2: the comparison against a real run's saved counts ─────────────────────────────

/// A repository with a key in a file the run reads and in one file of each class the secret
/// search opens without reading it: a source map, a lockfile and an installed dependency.
fn files_of_every_class() -> Vec<(&'static str, String)> {
    let signer = wallet_hex_key(74);
    let map = wallet_hex_key(75);
    let lock = wallet_hex_key(76);
    let dep = wallet_hex_key(77);
    vec![
        ("package.json", "{\"name\":\"acme-chain-donations\"}\n".to_string()),
        (
            "src/payout/signer.ts",
            format!("const signer = \"{signer}\";\nexport default signer;\n"),
        ),
        (
            "dist/app.js.map",
            format!(
                "{{\"version\":3,\"sources\":[\"signer.ts\"],\"sourcesContent\":[\"const k = \\\"{map}\\\";\"]}}\n"
            ),
        ),
        (
            "yarn.lock",
            format!("# yarn lockfile v1\n\nsigner-key \"{lock}\"\n"),
        ),
        (
            "node_modules/acme-left-pad/index.js",
            format!("const signer = \"{dep}\";\nmodule.exports = signer;\n"),
        ),
    ]
}

/// The saved inspection is given what a model-free run of the same commit records about what it
/// read and searched: its own `ScanInputFacts`, with the search run and each class met.
async fn saved_with_a_real_runs_counts() -> Saved {
    let _clear = camerata_test_env::EnvGuard::remove("CAMERATA_SCAN_EXCLUDE_DIRS");
    let saved = Saved::new(&files_of_every_class());
    let run = a_model_free_run(&saved).await;
    let input = run.ledger.input().clone();
    let totals = input.skipped_totals.secret_only;
    assert!(totals.ran, "the run's secret search did not run");
    assert!(input.files_scanned >= 2, "the run read the code");
    assert_eq!(
        (
            totals.generated.files,
            totals.vendored.files,
            totals.lockfile.files
        ),
        (1, 1, 1),
        "the run met one file of each class"
    );
    resave(&saved, |report| report.ledger.record_input(input));
    saved
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_saved_run_with_real_counts_passes_the_comparison() {
    let saved = saved_with_a_real_runs_counts().await;
    let _clear = camerata_test_env::EnvGuard::remove("CAMERATA_SCAN_EXCLUDE_DIRS");
    let (status, body) = saved.check().await;
    assert_eq!(status, StatusCode::OK, "the check answered: {body}");
    assert_eq!(state_of(&saved.record()), "recorded", "no record was made");
    for file in [
        "src/payout/signer.ts",
        "dist/app.js.map",
        "yarn.lock",
        "node_modules/acme-left-pad/index.js",
    ] {
        assert!(
            origins(&saved.record())
                .iter()
                .any(|o| o.contains(&format!(": {file}, line"))),
            "no value recorded in {file}: {:?}",
            origins(&saved.record())
        );
    }
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_saved_run_with_real_counts_refuses_once_dist_is_left_out() {
    let saved = saved_with_a_real_runs_counts().await;
    let _clear = camerata_test_env::EnvGuard::remove("CAMERATA_SCAN_EXCLUDE_DIRS");
    exclude(&saved, &["chain-donations/dist/**"]);
    assert_whole_refusal_and_nothing_written(
        &saved,
        "The key-value check could not run: it now reaches fewer generated files (by name or \
         folder) than the inspection searched (1 then, 0 now);",
    )
    .await;
}

// ── Round 4: a file in which the inspection found a key, left out now ─────────────────────────

/// Two source maps in one commit, each holding its own key.
fn two_source_maps() -> Vec<(&'static str, String)> {
    let map = |key: String| {
        format!(
            "{{\"version\":3,\"sources\":[\"signer.ts\"],\"sourcesContent\":[\"const signer = \\\"{key}\\\";\"]}}\n"
        )
    };
    vec![
        (
            "package.json",
            "{\"name\":\"acme-chain-donations\"}\n".to_string(),
        ),
        ("dist/a.js.map", map(wallet_hex_key(81))),
        ("dist/b.js.map", map(wallet_hex_key(82))),
    ]
}

const A_MAP: &str = "chain-donations/dist/a.js.map";
const B_MAP: &str = "chain-donations/dist/b.js.map";

/// The inspection ran with `dist/a.js.map` on the exclusion list: its search met one generated
/// file, `dist/b.js.map`, and found its key. The saved inspection keeps that run's input facts
/// and rows, and the list is as it was.
async fn saved_with_a_left_out_then() -> Saved {
    let _clear = camerata_test_env::EnvGuard::remove("CAMERATA_SCAN_EXCLUDE_DIRS");
    let saved = Saved::new(&two_source_maps());
    let run = a_model_free_run_excluding(&saved, &[A_MAP]).await;
    let input = run.ledger.input().clone();
    assert_eq!(
        input.skipped_totals.secret_only.generated.files, 1,
        "the run met one generated file"
    );
    let found: Vec<&str> = run
        .findings
        .iter()
        .filter(|f| f.captures.contains_key("secret-kind"))
        .map(|f| f.path.as_str())
        .collect();
    assert_eq!(found, vec!["dist/b.js.map"], "the run found b's key only");
    let findings = run.findings.clone();
    resave(&saved, |report| {
        report.ledger.record_input(input);
        report.findings = findings;
    });
    exclude(&saved, &[A_MAP]);
    saved
}

/// The pattern is swapped to the other map: one generated file then and one now, so the counts
/// agree, but the check no longer reaches the file in which the inspection found a key.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_swapped_exclusion_that_leaves_out_a_file_with_a_found_key_refuses() {
    let saved = saved_with_a_left_out_then().await;
    let _clear = camerata_test_env::EnvGuard::remove("CAMERATA_SCAN_EXCLUDE_DIRS");
    exclude(&saved, &[B_MAP]);
    let message = assert_whole_refusal_and_nothing_written(&saved, "1 file").await;
    // The product owner's sentence (PR 1017, round 5), word for word.
    assert_eq!(
        message,
        "The key-value check could not run: it cannot reach 1 file in which the inspection \
         found a key. If the project's exclusion list or CAMERATA_SCAN_EXCLUDE_DIRS changed since \
         the inspection, put it back as it was and try again. If neither changed, this inspection \
         cannot be checked; a new inspection can be, and it costs model calls. Nothing was \
         written, and every export of this inspection stays refused."
    );
}

/// The guard twin: the list is as it was for the inspection, so the check reaches b and records
/// its value.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_unchanged_list_with_a_found_key_passes_and_records_it() {
    let saved = saved_with_a_left_out_then().await;
    let _clear = camerata_test_env::EnvGuard::remove("CAMERATA_SCAN_EXCLUDE_DIRS");
    let (status, body) = saved.check().await;
    assert_eq!(status, StatusCode::OK, "the check answered: {body}");
    assert!(
        origins(&saved.record())
            .iter()
            .any(|o| o.ends_with("dist/b.js.map, line 1")),
        "b's value was not recorded: {:?}",
        origins(&saved.record())
    );
}

// ── Round 5: a file flagged by its name alone is not a file in which a key was found ─────────

/// A binary key store committed beside a source map with a key. The inspection flags the store
/// by its name alone (`SEC-NO-SECRET-FILE-1`, which carries `secret-kind` like every secret
/// row) and never opens it: no value can come from it, so the check must not count it as a
/// file in which the inspection found a key, or it refuses an unchanged project every time.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_key_store_flagged_by_its_name_alone_does_not_refuse_an_unchanged_project() {
    let _clear = camerata_test_env::EnvGuard::remove("CAMERATA_SCAN_EXCLUDE_DIRS");
    let saved = Saved::new(&a_source_map_with_a_key(91));
    // Not text: bytes that are not UTF-8, as a PKCS#12 store is.
    write(
        &saved.checkout,
        "deploy/store.p12",
        [0x30u8, 0x82, 0x0a, 0xff, 0xfe, 0x80, 0x00, 0x01, 0xc3, 0x28],
    );
    git(&saved.checkout, &["add", "-A"]);
    git(&saved.checkout, &["commit", "-q", "-m", "A key store"]);
    let sha = git(&saved.checkout, &["rev-parse", "HEAD"]);

    let run = a_model_free_run(&saved).await;
    let store_rows: Vec<&crate::onboard::Finding> = run
        .findings
        .iter()
        .filter(|f| f.path == "deploy/store.p12")
        .collect();
    assert!(
        store_rows
            .iter()
            .any(|f| f.rule_id == "SEC-NO-SECRET-FILE-1" && f.captures.contains_key("secret-kind")),
        "the run flags the store by its name, with a secret kind: {:?}",
        store_rows
            .iter()
            .map(|f| (&f.rule_id, f.captures.keys().collect::<Vec<_>>()))
            .collect::<Vec<_>>()
    );
    let input = run.ledger.input().clone();
    let findings = run.findings.clone();
    resave(&saved, |report| {
        report.ledger.record_input(input);
        report.findings = findings;
        report.provenance.audited_refs[0].sha = Some(sha);
    });

    let (status, body) = saved.check().await;
    assert_eq!(status, StatusCode::OK, "the check answered: {body}");
    assert!(
        origins(&saved.record())
            .iter()
            .any(|o| o.ends_with("dist/app.js.map, line 1")),
        "the map's value was not recorded: {:?}",
        origins(&saved.record())
    );
}

// ── Round 5: a TOML file too deep to parse (#990) ─────────────────────────────────────────────

/// A `config.toml` nested past the depth the parsers read on a runtime worker's stack, with a key
/// in it. The run does not read it for the inspection (`skipped_too_deep`) but records its text
/// (`too_deep_contents`) and its secret checks find the key, so the check must do both too: the
/// same file reached, the same value recorded.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_toml_file_too_deep_to_parse_with_a_key_is_recorded_as_a_run_records_it() {
    let _clear = camerata_test_env::EnvGuard::remove("CAMERATA_SCAN_EXCLUDE_DIRS");
    let depth = camerata_ai_detect::toml_guard::MAX_TOML_NESTING + 4;
    let config = format!(
        "signer = \"{}\"\nnested = {}1{}\n",
        wallet_hex_key(95),
        "[".repeat(depth),
        "]".repeat(depth)
    );
    assert!(!camerata_ai_detect::toml_guard::within_limit(&config));
    let saved = Saved::new(&[
        (
            "package.json",
            "{\"name\":\"acme-chain-donations\"}\n".to_string(),
        ),
        ("config.toml", config),
    ]);

    let run = a_model_free_run(&saved).await;
    assert!(
        run.findings
            .iter()
            .any(|f| f.path == "config.toml" && f.rule_id == "SEC-NO-HARDCODED-SECRETS-1"),
        "the run found the key in config.toml: {:?}",
        run.findings
            .iter()
            .map(|f| (&f.rule_id, &f.path))
            .collect::<Vec<_>>()
    );
    let run_origins = origins(run.ledger.key_values());
    assert!(
        run_origins
            .iter()
            .any(|o| o.ends_with("config.toml, line 1")),
        "the run recorded the value: {run_origins:?}"
    );
    let input = run.ledger.input().clone();
    let findings = run.findings.clone();
    resave(&saved, |report| {
        report.ledger.record_input(input);
        report.findings = findings;
    });

    let (status, body) = saved.check().await;
    assert_eq!(status, StatusCode::OK, "the check answered: {body}");
    assert_eq!(origins(&saved.record()), run_origins);
}

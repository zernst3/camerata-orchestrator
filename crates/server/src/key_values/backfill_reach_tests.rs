//! How far the key-value check's walk reaches against the saved inspection's (#1005 review round
//! 3): the comparison passes for a saved inspection with a real run's counts. Every value is
//! made up at runtime by `camerata_secrets::fixtures`; a failing assertion never prints text that
//! may hold one.

use axum::http::StatusCode;
use camerata_secrets::fixtures::wallet_hex_key;

use super::guard_tests::{assert_whole_refusal_and_nothing_written, exclude, resave};
use super::tests::{a_model_free_run, origins, state_of, Saved};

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

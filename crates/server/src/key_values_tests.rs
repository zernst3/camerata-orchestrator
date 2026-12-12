//! The value-aware seal sweep on the run's side (#924): the record a run keeps, how it saves and
//! loads, the recording during a real inspection (every file the search reads, the files it does
//! not read included), and the refusal of the files outside the release gate (the triage log and
//! the deep report). Every value is made up at runtime by `camerata_secrets::fixtures`.

use std::collections::HashMap;

use camerata_secrets::fixtures::{
    json_number_array, recovery_phrase, solana_keypair_numbers, wallet_hex_key,
};

use super::*;

const REPO: &str = "acme/chain-donations";

fn recorded(files: &[(String, String)]) -> KeyValueRecord {
    let mut run = RunKeyValues::start();
    run.record_files(REPO, files);
    run.into_record()
}

fn origins(record: &KeyValueRecord) -> Vec<String> {
    match record {
        KeyValueRecord::Recorded { set, .. } => set
            .origins()
            .into_iter()
            .map(|o| format!("{} at {}", o.kind, o.source))
            .collect(),
        other => panic!("not recorded: {other:?}"),
    }
}

#[test]
fn a_new_ledger_has_nothing_to_check_and_an_old_one_refuses() {
    let new = crate::scan_ledger::ScanLedger::new();
    assert_eq!(new.key_values(), &KeyValueRecord::NotSearched);
    assert_eq!(new.key_values().for_export(), Ok(None));
    let mut saved = serde_json::to_value(&new).unwrap();
    // A not-searched record is saved as such, so it is not taken for an old one.
    let round: crate::scan_ledger::ScanLedger = serde_json::from_value(saved.clone()).unwrap();
    assert_eq!(round.key_values(), &KeyValueRecord::NotSearched);
    saved.as_object_mut().unwrap().remove("key_values");
    let old: crate::scan_ledger::ScanLedger = serde_json::from_value(saved).unwrap();
    assert_eq!(old.key_values(), &KeyValueRecord::SavedBeforeRecording);
    assert!(old.key_values().for_export().is_err());
}

#[test]
fn a_damaged_record_loads_as_unreadable_and_the_report_still_opens() {
    let mut ledger = crate::scan_ledger::ScanLedger::new();
    ledger.record_key_values(recorded(&[(
        "a.ts".to_string(),
        format!("const wallet = new Wallet(\"{}\");\n", wallet_hex_key(1)),
    )]));
    let mut saved = serde_json::to_value(&ledger).unwrap();
    saved["key_values"]["set"]["windows"][0]["digest"] = serde_json::json!("zz");
    let loaded: crate::scan_ledger::ScanLedger = serde_json::from_value(saved).unwrap();
    let KeyValueRecord::Unreadable { reason } = loaded.key_values() else {
        panic!("{:?}", loaded.key_values())
    };
    assert!(reason.contains("does not load"), "{reason}");
    let refusal = loaded.key_values().for_export().unwrap_err();
    assert!(refusal.contains("cannot be read"), "{refusal}");
}

#[test]
fn a_saved_record_holds_no_value_and_loads_back() {
    let key = wallet_hex_key(2);
    let phrase = recovery_phrase(24, 3);
    let pair = solana_keypair_numbers(4);
    let record = recorded(&[
        (
            "src/signer.ts".to_string(),
            format!("const signer = new Wallet(\"{key}\");\n"),
        ),
        (
            "config/wallet.yaml".to_string(),
            format!("mnemonic: {phrase}\n"),
        ),
        ("keys/id.json".to_string(), json_number_array(&pair)),
    ]);
    let text = serde_json::to_string(&record).unwrap();
    assert!(!text.contains(key.trim_start_matches("0x")));
    assert!(!text.contains(&phrase));
    assert!(!text.contains(&json_number_array(&pair[..32])[1..40]));
    let back: KeyValueRecord = serde_json::from_str(&text).unwrap();
    assert_eq!(back, record);
    let found = origins(&back);
    for expected in [
        "wallet private key at acme/chain-donations: src/signer.ts, line 1",
        "wallet recovery phrase at acme/chain-donations: config/wallet.yaml, line 1",
        "Solana keypair at acme/chain-donations: keys/id.json, line 1",
    ] {
        assert!(found.iter().any(|o| o == expected), "{found:?}");
    }
}

#[test]
fn refuse_text_names_the_file_and_line_and_never_the_value() {
    let phrase = recovery_phrase(12, 5);
    let record = recorded(&[(
        "config/wallet.yaml".to_string(),
        format!("mnemonic: {phrase}\n"),
    )]);
    assert_eq!(refuse_text(&record, "out.md", "nothing here\n"), Ok(()));
    let refusal = refuse_text(
        &record,
        "out.md",
        &format!(
            "# Notes\n\nThe seed {} leaked.\n",
            phrase.replace(' ', ", ")
        ),
    )
    .unwrap_err();
    assert_eq!(refusal.file, "out.md");
    assert_eq!(refusal.problems.len(), 1);
    assert_eq!(refusal.problems[0].0, "line 3");
    let shown = format!("{refusal} {refusal:?}");
    assert!(!shown.contains(&phrase));
    assert!(shown.contains("wallet recovery phrase"));
    assert!(shown.contains("acme/chain-donations: config/wallet.yaml, line 1"));
    // Fail closed.
    let old = refuse_text(&KeyValueRecord::SavedBeforeRecording, "out.md", "x").unwrap_err();
    assert!(old.to_string().contains("did not record the key values"));
}

/// PO ruling on PR 969: the refusal names the free way out, the key-value check of the saved
/// inspection with no model call, and never sends the operator to a paid rerun.
#[test]
fn a_refusal_names_the_free_key_value_check_and_never_a_rerun() {
    for record in [
        KeyValueRecord::SavedBeforeRecording,
        KeyValueRecord::Unreadable {
            reason: "the saved record does not load".to_string(),
        },
    ] {
        let why = record.for_export().unwrap_err();
        // #1005: the sentence names the real action, not a check still to come.
        assert!(why.contains(backfill::ACTION_LABEL), "{why}");
        // The command line shows the same sentence and has no such action yet (PR 1017 review):
        // the sentence says where the check is run.
        assert!(
            why.contains(&format!("{} in the app", backfill::ACTION_LABEL)),
            "the sentence does not say the check is run from the app: {why}"
        );
        assert!(!why.contains("coming in an update"), "{why}");
        assert!(why.contains("key-value check"), "{why}");
        assert!(why.contains("no model call"), "{why}");
        assert!(why.contains("costs nothing"), "{why}");
        let lower = why.to_lowercase();
        for rerun in [
            "inspection again",
            "run it again",
            "rerun",
            "re-run",
            "resume",
        ] {
            assert!(!lower.contains(rerun), "`{rerun}` in: {why}");
        }
    }
}

#[test]
fn a_part_under_another_key_or_a_failed_part_makes_the_record_unreadable() {
    let mut run = RunKeyValues::start();
    let other = RunKeyValues::start();
    run.merge(other.part());
    assert!(matches!(
        run.into_record(),
        KeyValueRecord::Unreadable { .. }
    ));
    let mut run = RunKeyValues::start();
    run.fail("a search task stopped before it finished".to_string());
    let record = run.into_record();
    assert_eq!(
        record,
        KeyValueRecord::Unreadable {
            reason: "a search task stopped before it finished".to_string()
        }
    );
    assert!(record.for_export().is_err());
}

fn write(root: &std::path::Path, rel: &str, content: impl AsRef<[u8]>) {
    let p = root.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, content).unwrap();
}

#[test]
fn an_ai_only_run_records_the_values_of_the_files_it_does_not_read() {
    let dir = tempfile::tempdir().unwrap();
    let key = wallet_hex_key(6);
    let phrase = recovery_phrase(24, 7);
    write(
        dir.path(),
        "dist/assets/index.js",
        format!("var a=1;const privateKey=\"{key}\";\n"),
    );
    write(
        dir.path(),
        "node_modules/acme-wallet/seed.js",
        format!("module.exports = \"{phrase}\";\n"),
    );
    let secret_only = vec![crate::onboard::secret_only::SecretOnlyFile {
        path: "node_modules/acme-wallet/seed.js".to_string(),
        bytes: 200,
        class: crate::onboard::secret_only::SecretOnlyClass::Vendored,
        reference: false,
    }];
    let sizes = HashMap::from([("dist/assets/index.js".to_string(), 100u64)]);
    let mut part = camerata_secrets::KeyValueSet::from_key([3u8; 32]);
    let mut used = (0, 0);
    record_unread_files(
        &mut part,
        dir.path(),
        REPO,
        &["dist/assets/index.js".to_string()],
        &sizes,
        &secret_only,
        &mut used,
    );
    let found = origins(&KeyValueRecord::Recorded {
        set: part,
        backfill: None,
    });
    assert!(
        found.iter().any(
            |o| o == "wallet private key at acme/chain-donations: dist/assets/index.js, line 1"
        ),
        "{found:?}"
    );
    assert!(
        found.iter().any(|o| o
            == "wallet recovery phrase at acme/chain-donations: node_modules/acme-wallet/seed.js, line 1"),
        "{found:?}"
    );
    assert_eq!(used, (100, 200), "each budget is spent");
}

/// A real deterministic inspection records every planted value, in the files it reads and in the
/// build output and vendored code it only searches, and none in a clean twin.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_inspection_records_every_value_its_secret_search_finds() {
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1");
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::create_dir_all(root.join(".git")).unwrap();
    write(
        root,
        "package.json",
        "{\"name\":\"acme-chain-donations\"}\n",
    );
    write(
        root,
        "src/payout/signer.ts",
        format!(
            "import {{ Wallet }} from \"ethers\";\nconst signer = new Wallet(\n  \"{}\",\n);\n",
            wallet_hex_key(8)
        ),
    );
    write(
        root,
        "config/wallet.yaml",
        format!("wallet:\n  mnemonic: {}\n", recovery_phrase(12, 9)),
    );
    write(
        root,
        "dist/assets/index-4f2a.js",
        format!(
            "var a=1;const privateKey=\"{}\";export{{a}};\n",
            wallet_hex_key(10)
        ),
    );
    write(
        root,
        "node_modules/acme-wallet/seed.js",
        format!("module.exports = \"{}\";\n", recovery_phrase(24, 11)),
    );
    write(
        root,
        "Cargo.lock",
        format!(
            "[[package]]\nname = \"ethers-signers\"\nchecksum = \"{}\"\n",
            camerata_secrets::fixtures::hex64(12)
        ),
    );
    let sources = vec![(REPO.to_string(), root.to_path_buf())];
    let (report, _manifest) = crate::onboard::audit_repos_controlled(
        &crate::credentials::MemoryCredentialStore::new(),
        &sources,
        &[],
        Vec::new(),
        None,
        None,
        crate::ai_audit::ScanMode::Parallel,
        false,
        None,
        None,
        None,
        false,
        true,
        false,
        true,
        None,
        crate::llm::BackendResolution::Api,
        None,
        &HashMap::new(),
        crate::cost_cap::RunControls::default(),
    )
    .await;
    let found = origins(report.ledger.key_values());
    for expected in [
        "wallet private key at acme/chain-donations: src/payout/signer.ts, line 3",
        "wallet recovery phrase at acme/chain-donations: config/wallet.yaml, line 2",
        "wallet private key at acme/chain-donations: dist/assets/index-4f2a.js, line 1",
        "wallet recovery phrase at acme/chain-donations: node_modules/acme-wallet/seed.js, line 1",
    ] {
        assert!(found.iter().any(|o| o == expected), "{expected}: {found:?}");
    }
    assert!(
        !found.iter().any(|o| o.contains("Cargo.lock")),
        "a clean twin is recorded: {found:?}"
    );
    // The saved report holds no value.
    let saved = serde_json::to_string(&report).unwrap();
    assert!(!saved.contains(wallet_hex_key(8).trim_start_matches("0x")));
    assert!(!saved.contains(&recovery_phrase(12, 9)));
}

/// A report whose run found a phrase, with one model row whose invented rule name quotes it.
fn report_with_a_quoted_phrase(
    phrase: &str,
) -> (
    crate::onboard::ScanReport,
    HashMap<String, crate::report_export::DispositionWire>,
) {
    let mut report = crate::release_gate::tests::scan_report();
    let mut row = report.findings[0].clone();
    // A rule the model named itself, after the words it quoted: the log lists it by that name.
    row.rule_id = format!("AI-{}", phrase.to_uppercase().replace(' ', "-"));
    row.confidence = Some("high".to_string());
    report.findings = vec![row.clone()];
    report.ledger.record_key_values(recorded(&[(
        "config/wallet.yaml".to_string(),
        format!("mnemonic: {phrase}\n"),
    )]));
    let decisions = HashMap::from([(
        crate::report_export::finding_key(&row),
        crate::report_export::DispositionWire {
            state: "Held".to_string(),
            reason: format!("held: the words {} are the seed", phrase.replace(' ', ", ")),
            ..Default::default()
        },
    )]);
    (report, decisions)
}

#[test]
fn the_triage_log_is_refused_when_it_holds_a_found_value() {
    let phrase = recovery_phrase(12, 13);
    let (report, decisions) = report_with_a_quoted_phrase(&phrase);
    let sealed = report.seal();
    let reviewed = crate::report_export::ReviewedReport::unreviewed(&sealed, &decisions);
    // Never `expect_err`: on a pass it would print the log, and the log holds the phrase.
    let Err(err) = crate::xlsx_export::triage_log::operator_csv(&reviewed, None, &HashMap::new())
    else {
        panic!("the triage log was written with the phrase in it");
    };
    let refusal = err
        .downcast_ref::<KeyValueRefusal>()
        .expect("refused by the sweep");
    assert_eq!(
        refusal.file,
        crate::xlsx_export::triage_log::INTERNAL_FILE_NAME
    );
    assert!(!format!("{err:#}").contains(&phrase));
    // The same log from a run that found nothing is written.
    let mut clean = crate::release_gate::tests::scan_report();
    clean.findings = sealed.findings.clone();
    clean.ledger.record_key_values(KeyValueRecord::NotSearched);
    let clean = clean.seal();
    let reviewed = crate::report_export::ReviewedReport::unreviewed(&clean, &decisions);
    assert!(crate::xlsx_export::triage_log::operator_csv(&reviewed, None, &HashMap::new()).is_ok());
}

#[tokio::test]
async fn the_deep_report_is_refused_when_it_holds_a_found_value() {
    use http_body_util::BodyExt;
    let key = wallet_hex_key(14);
    let state = crate::AppState::new(std::sync::Arc::new(crate::InMemoryStoryStore::new()));
    let project = state
        .projects
        .create("Acme", vec![REPO.to_string()])
        .expect("project created");
    let mut report = crate::onboard::ScanReport::gated(&[REPO.to_string()]);
    report.ledger.record_key_values(recorded(&[(
        "src/signer.ts".to_string(),
        format!("const signer = new Wallet(\"{key}\");\n"),
    )]));
    let (a, b) = key.trim_start_matches("0x").split_at(32);
    report.deep = Some(crate::ai_audit::DeepReport {
        lenses: vec![crate::ai_audit::DeepLensResult {
            lens: "threat-model".to_string(),
            title: "Threat model".to_string(),
            advisory: true,
            disclaimer: "d".to_string(),
            soc2_gaps: Vec::new(),
            security_findings: Vec::new(),
            threats: Vec::new(),
            summary: format!("The signer constant begins {a}\nand ends {b}."),
            error: None,
        }],
        advisory: true,
        disclaimer: "d".to_string(),
    });
    let job = state.jobs.create("audit", Some(project.id.clone()));
    state.jobs.finish(&job, report);
    let resp = crate::export_deep_report(
        axum::extract::State(state),
        axum::extract::Path(project.id),
        axum::extract::Query(Default::default()),
    )
    .await;
    assert_eq!(resp.status(), axum::http::StatusCode::UNPROCESSABLE_ENTITY);
    let bytes = resp.into_body().collect().await.expect("body").to_bytes();
    let body = String::from_utf8(bytes.to_vec()).unwrap();
    assert!(
        body.contains("\"gate\":\"key_values\""),
        "the refusal does not name the key value gate"
    );
    assert!(
        body.contains("wallet private key"),
        "the refusal does not name the kind of key"
    );
    assert!(!body.contains(a) && !body.contains(b));
}

#![allow(clippy::unwrap_used)]
//! END-TO-END (#856 story 3): wallet key material planted in a made-up repo is found by the
//! deterministic secret search, reported once per site as `SEC-NO-HARDCODED-SECRETS-1` with the
//! kind named, and never appears in the report, the PDF data, the json and csv exports, the
//! workbook or the logs. Each kind has a clean twin in the same repo that must not be reported.
//! Build output and `node_modules` are not read by the inspection, so the keys planted there are
//! found by the secret search over unread files (#619).
//!
//! Every key, phrase, keypair and keystore is made up at runtime by `camerata_secrets::fixtures`;
//! none was ever a real key. ZERO model calls: the AI review is off.

use std::collections::HashMap;
use std::io::Write;
use std::sync::{Arc, Mutex, OnceLock};

use camerata_secrets::fixtures::{
    hex64, json_number_array, keystore_json, recovery_phrase, solana_keypair_numbers,
    wallet_hex_key,
};
use camerata_server::onboard::{Finding, ScanReport, SealedReport};
use camerata_server::report_export::{self, ReportOptions, ReviewedReport};
use camerata_server::xlsx_export;

const RULE: &str = "SEC-NO-HARDCODED-SECRETS-1";

/// A log writer the test reads back. Installed once, globally, so the events of every task and
/// blocking thread the inspection starts are captured.
#[derive(Clone, Default)]
struct LogBuffer(Arc<Mutex<Vec<u8>>>);

impl Write for LogBuffer {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for LogBuffer {
    type Writer = LogBuffer;
    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

fn logs() -> &'static LogBuffer {
    static LOGS: OnceLock<LogBuffer> = OnceLock::new();
    LOGS.get_or_init(|| {
        let log = LogBuffer::default();
        let subscriber = tracing_subscriber::fmt()
            .with_writer(log.clone())
            .with_ansi(false)
            .with_max_level(tracing::Level::TRACE)
            .finish();
        tracing::subscriber::set_global_default(subscriber).unwrap();
        log
    })
}

fn write(root: &std::path::Path, rel: &str, content: impl AsRef<[u8]>) {
    let p = root.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, content).unwrap();
}

/// One planted site: where it is, the kind the row must name, and the value that must never
/// appear in any output.
struct Site {
    path: &'static str,
    kind: &'static str,
    value: String,
}

/// The made-up `acme-chain-donations` repo: a planted site of each kind (two of them in files the
/// inspection does not read) and a clean twin of each.
fn repo() -> (tempfile::TempDir, Vec<Site>, Vec<&'static str>) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::create_dir_all(root.join(".git")).unwrap();
    write(
        root,
        "package.json",
        "{\"name\":\"acme-chain-donations\",\"dependencies\":{\"ethers\":\"6.13.0\"}}\n",
    );

    let payout_key = wallet_hex_key(101);
    // The wallet word is on the line above the key: the snippet must still be redacted.
    write(
        root,
        "src/payout/signer.ts",
        format!(
            "import {{ Wallet }} from \"ethers\";\nconst signer = new Wallet(\n  \"{payout_key}\",\n  provider,\n);\nexport default signer;\n"
        ),
    );
    let phrase = recovery_phrase(12, 102);
    write(
        root,
        "config/wallet.yaml",
        format!("network: sepolia\nwallet:\n  mnemonic: {phrase}\n"),
    );
    let numbers = solana_keypair_numbers(103);
    let array = json_number_array(&numbers);
    write(root, "keys/payer.json", &array);
    // Pretty-printed, one number per line: recognisable only as a whole (review round 2).
    let deployer_numbers = solana_keypair_numbers(111);
    let deployer_inner = deployer_numbers
        .iter()
        .map(|n| format!("\n  {n}"))
        .collect::<Vec<_>>()
        .join(",");
    write(
        root,
        "keys/deployer.json",
        format!("[{deployer_inner}\n]\n"),
    );
    let (keystore, ciphertext) = keystore_json("crypto", "scrypt", 104);
    write(root, "keystore/treasury.json", &keystore);
    // #619: build output and installed dependencies are not read, only searched for secrets.
    let bundled_key = wallet_hex_key(105);
    write(
        root,
        "dist/assets/index-4f2a.js",
        format!("var a=1;const privateKey=\"{bundled_key}\";export{{a}};\n"),
    );
    let vendored_phrase = recovery_phrase(24, 106);
    write(
        root,
        "node_modules/acme-wallet/seed.js",
        format!("module.exports = \"{vendored_phrase}\";\n"),
    );

    // Clean twins.
    write(
        root,
        "Cargo.lock",
        format!(
            "[[package]]\nname = \"ethers-signers\"\nversion = \"2.0.14\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\nchecksum = \"{}\"\n",
            hex64(107)
        ),
    );
    write(
        root,
        "test/fixtures/receipt.json",
        format!(
            "{{\"status\":1,\"transactionHash\":\"0x{}\",\"blockNumber\":12}}\n",
            hex64(108)
        ),
    );
    write(
        root,
        "README.md",
        "# Acme chain donations\n\nPlease confirm the donation amount before you send it to the treasury\n",
    );
    let mut not_bytes = solana_keypair_numbers(109);
    not_bytes[5] = 300;
    write(
        root,
        "src/table.ts",
        format!("export const TABLE = {};\n", json_number_array(&not_bytes)),
    );
    // A byte table that is not a keypair (the JPEG zigzag order), an all-zero placeholder key
    // and a curve constant a wallet library ships beside its key code (review round 2).
    let zigzag: Vec<u32> = (0..15u32)
        .flat_map(|sum| {
            let cells: Vec<u32> = (0..8u32)
                .filter_map(|row| {
                    sum.checked_sub(row)
                        .filter(|col| *col < 8)
                        .map(|col| row * 8 + col)
                })
                .collect();
            if sum % 2 == 0 {
                cells.into_iter().rev().collect::<Vec<_>>()
            } else {
                cells
            }
        })
        .collect();
    write(
        root,
        "src/jpeg.ts",
        format!(
            "// decode with the signer's keypair helpers\nexport const ZIGZAG = {};\n",
            json_number_array(&zigzag)
        ),
    );
    write(
        root,
        ".env.example",
        format!("DEPLOYER_PRIVATE_KEY=0x{}\n", "0".repeat(64)),
    );
    write(
        root,
        "node_modules/acme-curves/secp256k1.js",
        format!(
            "// privateKey must be below the field prime\nconst P = BigInt('0x{}efffffc2f');\n",
            "f".repeat(55)
        ),
    );
    write(
        root,
        "config/crypto.json",
        format!(
            "{{\"crypto\": {{\"provider\": \"webcrypto\", \"ciphertext\": \"{}\"}}}}\n",
            hex64(110)
        ),
    );

    let sites = vec![
        Site {
            path: "src/payout/signer.ts",
            kind: "wallet private key",
            value: payout_key.trim_start_matches("0x").to_string(),
        },
        Site {
            path: "config/wallet.yaml",
            kind: "wallet recovery phrase",
            value: phrase,
        },
        Site {
            path: "keys/payer.json",
            kind: "Solana keypair",
            value: array[1..array.len() - 1].to_string(),
        },
        Site {
            path: "keys/deployer.json",
            kind: "Solana keypair",
            value: deployer_inner,
        },
        Site {
            path: "keystore/treasury.json",
            kind: "encrypted wallet keystore",
            value: ciphertext,
        },
        Site {
            path: "dist/assets/index-4f2a.js",
            kind: "wallet private key",
            value: bundled_key.trim_start_matches("0x").to_string(),
        },
        Site {
            path: "node_modules/acme-wallet/seed.js",
            kind: "wallet recovery phrase",
            value: vendored_phrase,
        },
    ];
    let twins = vec![
        "Cargo.lock",
        "test/fixtures/receipt.json",
        "README.md",
        "src/table.ts",
        "config/crypto.json",
        "src/jpeg.ts",
        "node_modules/acme-curves/secp256k1.js",
    ];
    (dir, sites, twins)
}

async fn inspect(dir: &std::path::Path) -> ScanReport {
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1");
    let sources = vec![("acme/chain-donations".to_string(), dir.to_path_buf())];
    let (report, _manifest) = camerata_server::onboard::audit_repos_controlled(
        &camerata_server::credentials::MemoryCredentialStore::new(),
        &sources,
        &[],
        Vec::new(),
        None,
        None,
        camerata_server::ai_audit::ScanMode::Parallel,
        false,
        None,
        None,
        None,
        false,
        true,
        false,
        true,
        None,
        camerata_server::llm::BackendResolution::Api,
        None,
        &HashMap::new(),
        camerata_server::cost_cap::RunControls::default(),
    )
    .await;
    report
}

/// Every client-visible surface the sealed report reaches, as text.
async fn surfaces(scan: &SealedReport) -> Vec<(String, String)> {
    let corpus_path = camerata_rules::corpus_path();
    let (corpus, errors) = camerata_rules::load_corpus_lenient(&corpus_path).await;
    assert!(errors.is_empty(), "{errors:?}");
    let opts = ReportOptions {
        client_name: "Acme Corp".to_string(),
        project_title: "Key material E2E".to_string(),
        prepared_by: "Camerata (automated e2e test)".to_string(),
        internal: true,
        ..Default::default()
    };
    let none = HashMap::new();
    let reviewed = ReviewedReport::unreviewed(scan, &none);
    let json = report_export::build_report_json(&reviewed, Some(&corpus), &opts);
    let mut out = vec![
        (
            "PDF data".to_string(),
            report_export::render_data_json(&json).expect("data.json renders"),
        ),
        (
            "report json".to_string(),
            serde_json::to_string(&json).unwrap(),
        ),
        (
            "scan report".to_string(),
            serde_json::to_string(scan.as_scan_report()).unwrap(),
        ),
    ];
    let export =
        xlsx_export::build_findings_export(&reviewed, Some(&corpus), &json, &HashMap::new());
    out.push((
        "json/inspection.json".to_string(),
        serde_json::to_string_pretty(&export).unwrap(),
    ));
    for (name, bytes) in xlsx_export::build_csv_exports(&reviewed, Some(&corpus), &opts)
        .unwrap()
        .into_iter()
        .chain(xlsx_export::build_json_exports(&reviewed, Some(&corpus), &opts).unwrap())
    {
        out.push((name, String::from_utf8_lossy(&bytes).into_owned()));
    }
    let workbook = xlsx_export::build_workbook(&reviewed, Some(&corpus), &opts).unwrap();
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(workbook)).unwrap();
    for i in 0..archive.len() {
        let mut part = archive.by_index(i).unwrap();
        let mut text = String::new();
        std::io::Read::read_to_string(&mut part, &mut text).ok();
        out.push((format!("workbook {}", part.name().unwrap()), text));
    }
    out
}

fn rows<'a>(scan: &'a ScanReport, path: &str) -> Vec<&'a Finding> {
    scan.findings
        .iter()
        .filter(|f| f.rule_id == RULE && f.path == path)
        .collect()
}

#[tokio::test]
async fn key_material_is_found_once_per_site_named_and_never_leaves_redaction() {
    let log = logs();
    let (dir, sites, twins) = repo();
    let scan = inspect(dir.path()).await.seal();

    for site in &sites {
        let found = rows(&scan, site.path);
        assert_eq!(
            found.len(),
            1,
            "{}: one {RULE} row, got {:?}",
            site.path,
            scan.findings
                .iter()
                .filter(|f| f.path == site.path)
                .map(|f| (&f.rule_id, f.line))
                .collect::<Vec<_>>()
        );
        let row = found[0];
        assert_eq!(
            row.captures.get("secret-kind").map(String::as_str),
            Some(site.kind),
            "{}: the row names the kind",
            site.path
        );
        assert!(
            row.detail.contains(site.kind),
            "{}: the detail names the kind",
            site.path
        );
    }
    let signer = rows(&scan, "src/payout/signer.ts")[0];
    assert_eq!(signer.line, 3, "the key's own line");
    assert!(
        signer
            .snippet
            .contains("(64 hex chars, private signing material)"),
        "the snippet shows the redacted form"
    );
    for twin in &twins {
        let flagged: Vec<_> = scan
            .findings
            .iter()
            .filter(|f| f.path == *twin && f.rule_id.starts_with("SEC-"))
            .map(|f| (&f.rule_id, f.line))
            .collect();
        assert!(flagged.is_empty(), "{twin} is a clean twin: {flagged:?}");
    }

    // An all-zero placeholder key is never wallet key material. The named-literal shape still
    // reads a long literal on a `PRIVATE_KEY` name as a hardcoded credential, as it did before
    // #856; that shape's precision is not this story's.
    for row in rows(&scan, ".env.example") {
        assert_eq!(
            row.captures.get("secret-kind").map(String::as_str),
            Some("hardcoded credential"),
            "an all-zero key is not wallet key material"
        );
    }

    let surfaces = surfaces(&scan).await;
    let report_json = &surfaces.iter().find(|(n, _)| n == "report json").unwrap().1;
    for kind in [
        "wallet private key",
        "wallet recovery phrase",
        "Solana keypair",
        "encrypted wallet keystore",
    ] {
        assert!(report_json.contains(kind), "the client report names {kind}");
    }
    // A control event proves the capture is live: the deterministic inspection itself logs
    // nothing when every producer redacts its rows, so an empty capture alone would prove nothing.
    tracing::warn!("key material e2e: log capture control");
    let logged = String::from_utf8_lossy(&log.0.lock().unwrap()).into_owned();
    assert!(
        logged.contains("key material e2e: log capture control"),
        "the log capture must see events"
    );
    // The seal's belt-and-braces sweep finds nothing to mask: every row was redacted when it was
    // built, the snippets included.
    assert!(
        !logged.contains("reached seal unredacted"),
        "a producer left key material for the seal sweep"
    );
    for site in &sites {
        for (name, text) in surfaces
            .iter()
            .chain([&("logs".to_string(), logged.clone())])
        {
            assert!(
                !text.contains(&site.value),
                "the {} value from {} reached {name}",
                site.kind,
                site.path
            );
        }
    }
}

//! The read tools send a model no wallet key the redactor can only recognise with its context
//! (#856 story 3, review round 2, must-fix 1): a 64-hex key whose wallet word is on the line above
//! and a Solana keypair pretty-printed one number per line. A grep hit is one line and a Read cut
//! at the byte budget is part of a file, so each tool redacts the whole file before it cuts.
//! Every key here is made up at runtime by `camerata_secrets::fixtures`.

use std::sync::Arc;

use serde_json::{json, Value};

use super::*;

/// A made-up keypair written one number per line, as `solana-keygen` and a pretty printer do.
fn pretty_keypair(seed: u64) -> (String, Vec<u32>) {
    let numbers = camerata_secrets::fixtures::solana_keypair_numbers(seed);
    let inner: Vec<String> = numbers.iter().map(|n| format!("\n  {n}")).collect();
    (format!("[{}\n]\n", inner.join(",")), numbers)
}

/// Whether `text` holds a line that is one byte of an array (`  123,`): a keypair line.
fn holds_a_byte_line(text: &str) -> bool {
    text.lines().any(|line| {
        let body = line
            .rsplit(':')
            .next()
            .unwrap_or(line)
            .trim()
            .trim_end_matches(',');
        !body.is_empty() && body.len() <= 3 && body.bytes().all(|b| b.is_ascii_digit())
    })
}

struct Repo {
    _tmp: tempfile::TempDir,
    wt: std::path::PathBuf,
    key: String,
}

fn repo() -> Repo {
    let tmp = tempfile::tempdir().unwrap();
    let wt = std::fs::canonicalize(tmp.path()).unwrap();
    std::fs::create_dir_all(wt.join("src")).unwrap();
    std::fs::create_dir_all(wt.join("keys")).unwrap();
    let key = camerata_secrets::fixtures::wallet_hex_key(410);
    std::fs::write(
        wt.join("src/payout.ts"),
        format!("const payoutSigner = new Wallet(\n  \"{key}\",\n  provider,\n);\n"),
    )
    .unwrap();
    std::fs::write(wt.join("keys/payer.json"), pretty_keypair(411).0).unwrap();
    Repo { _tmp: tmp, wt, key }
}

async fn call(wt: &std::path::Path, tool: &str, input: Value) -> String {
    let driver = ApiAgentDriver::new(
        Arc::new(AnthropicNoopCompleter),
        "claude-sonnet-5",
        wt.to_path_buf(),
    );
    let role = camerata_core::Role {
        name: "t".to_string(),
        rule_subset: vec![],
        allowed_paths: vec![],
    };
    let inv = ToolInvocation {
        id: "c".to_string(),
        name: tool.to_string(),
        input,
    };
    execute_tool(&driver, &role, &inv).await.0
}

/// The tool result as the model receives it: through the wire redaction too.
fn as_sent(out: &str) -> String {
    camerata_llm::model_input::redact_for_model(out).into_owned()
}

#[tokio::test]
async fn a_grep_hit_on_a_key_whose_wallet_word_is_on_the_line_above_sends_no_key() {
    let r = repo();
    let out = call(&r.wt, "Grep", json!({"pattern": "0x"})).await;
    assert!(out.contains("payout.ts:2:"), "the hit is reported");
    let sent = as_sent(&out);
    assert!(!sent.contains(&r.key[2..]), "the key was sent");
    assert!(
        sent.contains("(64 hex chars, private signing material)"),
        "the masked form stands in"
    );
}

#[tokio::test]
async fn a_grep_for_digits_over_a_pretty_printed_keypair_sends_no_byte_of_it() {
    let r = repo();
    let out = call(&r.wt, "Grep", json!({"pattern": "[0-9]", "path": "keys"})).await;
    let sent = as_sent(&out);
    assert!(!holds_a_byte_line(&sent), "a byte line was sent");
}

#[tokio::test]
async fn a_read_cut_at_the_byte_budget_inside_a_keypair_sends_no_byte_of_it() {
    let r = repo();
    // Padding puts the byte budget in the middle of the keypair, so the part sent has no `]`.
    let pad = "// filler line for the read budget\n".repeat(MAX_READ_OUTPUT_BYTES / 35 - 2);
    let (pair, _) = pretty_keypair(412);
    std::fs::write(r.wt.join("keys/big.json"), format!("{pad}{pair}")).unwrap();
    let out = call(&r.wt, "Read", json!({"file_path": "keys/big.json"})).await;
    let sent = as_sent(&out);
    assert!(!holds_a_byte_line(&sent), "a byte line was sent");
}

#[tokio::test]
async fn a_read_of_the_key_file_keeps_its_line_count() {
    let r = repo();
    let out = call(&r.wt, "Read", json!({"file_path": "keys/payer.json"})).await;
    assert_eq!(out.lines().count(), 66, "the 64 lines and the two brackets");
    assert!(!holds_a_byte_line(&out), "a byte line was sent");
}

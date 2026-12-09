//! The L3 reviewer's diff is client code going to a model, so it is redacted (docs/design/2026-10-23_
//! secret-redaction-and-release-gate.md, path P5).

use camerata_secrets::fixtures::planted;
use camerata_secrets::SecretShape;

use super::*;

#[test]
fn l3_prompt_diff_is_redacted() {
    let p = planted(SecretShape::GitHubToken);
    let diff = format!("+++ b/.env\n@@\n+{}\n", p.text);
    let input = L3ReviewInput {
        story: "Add the integration",
        rules_prose: "No secrets in the repo.",
        diff: &diff,
        model: "m",
        earlier_findings: &[],
    };
    let prompt = build_l3_prompt(&input);
    assert!(
        prompt.contains("+++ b/.env"),
        "the rest of the diff is untouched"
    );
    assert!(
        !prompt.contains(&p.value),
        "the L3 prompt carried a credential value"
    );
    assert!(prompt.contains("ghp_\u{2026}"));
}

/// A diff hunk holds a few lines of context, so a wallet key whose wallet word sits outside the
/// hunk is not recognisable in it (#856 story 3, review round 2). The diff is redacted as a
/// fragment, which masks a 64-hex run whose own name does not say it is public.
#[test]
fn l3_prompt_diff_masks_a_key_whose_wallet_word_is_outside_the_hunk() {
    let key = camerata_secrets::fixtures::wallet_hex_key(490);
    let diff = format!(
        "+++ b/src/payout.ts\n@@ -10,3 +10,3 @@\n   amount: 10,\n-  k: \"{key}\",\n+  k: process.env.PAYOUT_K,\n"
    );
    let input = L3ReviewInput {
        story: "Read the payout key from the environment",
        rules_prose: "No secrets in the repo.",
        diff: &diff,
        model: "m",
        earlier_findings: &[],
    };
    let prompt = build_l3_prompt(&input);
    assert!(!prompt.contains(&key[2..]), "the L3 prompt carried the key");
    assert!(prompt.contains("process.env.PAYOUT_K"));
}

//! The governed-dev repo digest goes to a model, so it is redacted (docs/design/2026-10-23_secret-
//! redaction-and-release-gate.md, path P5).

use camerata_secrets::fixtures::planted;
use camerata_secrets::SecretShape;

use super::*;

#[test]
fn render_repo_digest_is_redacted() {
    let p = planted(SecretShape::StripeLiveSecretKey);
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(
        dir.path().join("README.md"),
        format!("# Demo\n\nSet it up with {}.\n", p.text),
    )
    .expect("write readme");
    std::fs::write(dir.path().join("main.rs"), "fn main() {}\n").expect("write source");

    let digest = render_repo_digest(
        "acme/demo",
        dir.path(),
        &crate::onboard::scope::ScanScope::none(),
    )
    .expect("a digest");
    assert!(digest.contains("Demo"), "the digest still carries the doc");
    assert!(
        !digest.contains(&p.value),
        "the digest carried a credential value"
    );
    assert!(
        digest.contains("sk_live_\u{2026}"),
        "the redacted form stands in"
    );
}

/// A doc cut at its length cap in the middle of a pretty-printed keypair (#856 story 3, review
/// round 2): the cut half of the array no longer reads as a keypair, so the doc is redacted whole
/// before it is cut and no byte of the pair reaches the digest.
#[test]
fn a_doc_cut_inside_a_pretty_printed_keypair_carries_no_byte_of_it() {
    let numbers = camerata_secrets::fixtures::solana_keypair_numbers(440);
    let pair: Vec<String> = numbers.iter().map(|n| format!("\n  {n}")).collect();
    let pad = "Setup notes for the demo, kept long on purpose.\n".repeat(80);
    let readme = format!("# Demo\n\n{pad}Payer:\n[{}\n]\n", pair.join(","));
    assert!(
        readme.chars().count() > MAX_DOC_CHARS,
        "the cap cuts the doc"
    );
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(dir.path().join("README.md"), readme).expect("write readme");
    std::fs::write(dir.path().join("main.rs"), "fn main() {}\n").expect("write source");
    let digest = render_repo_digest(
        "acme/demo",
        dir.path(),
        &crate::onboard::scope::ScanScope::none(),
    )
    .expect("a digest");
    let byte_lines = digest
        .lines()
        .filter(|l| {
            let b = l.trim().trim_end_matches(',');
            !b.is_empty() && b.len() <= 3 && b.bytes().all(|c| c.is_ascii_digit())
        })
        .count();
    assert_eq!(byte_lines, 0, "bytes of the keypair reached the digest");
}

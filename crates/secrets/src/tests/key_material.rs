//! Wallet key material (#856 story 3): each kind is found, redacted to a form that keeps no part
//! of the value, and reported under `SEC-NO-HARDCODED-SECRETS-1`; each has a clean twin that is
//! not reported. Every key, phrase and keystore here is made up at runtime by
//! [`crate::fixtures`]; none was ever a real key.

use sha2::{Digest, Sha256};

use crate::fixtures::{
    hex64, json_number_array, keystore_json, planted, recovery_phrase, solana_keypair_numbers,
    wallet_hex_key,
};
use crate::key_material::bip39_english;
use crate::{
    detect_all, detect_for_rule, detect_secrets, match_lines_for_rule, redact, SecretShape,
};

const RULE: &str = "SEC-NO-HARDCODED-SECRETS-1";

/// The key material shapes `detect_secrets` finds in `text`, in order.
fn kinds(text: &str) -> Vec<SecretShape> {
    detect_secrets(text)
        .into_iter()
        .map(|m| m.shape)
        .filter(|s| s.is_key_material())
        .collect()
}

/// The only match in `text` is `shape`, and its value is exactly `value`.
fn found_once(text: &str, shape: SecretShape, value: &str) {
    let all = detect_secrets(text);
    assert_eq!(
        all.iter().map(|m| m.shape).collect::<Vec<_>>(),
        vec![shape],
        "expected one {shape:?}"
    );
    assert_eq!(
        &text[all[0].value.clone()],
        value,
        "value span of {shape:?}"
    );
    assert_eq!(
        detect_for_rule(text, RULE)
            .iter()
            .filter(|m| m.is_secret())
            .count(),
        1,
        "{shape:?} reports once under {RULE}"
    );
}

// ── the word list ─────────────────────────────────────────────────────────────────────────────

#[test]
fn the_word_list_is_the_published_bip39_english_list() {
    let words = bip39_english();
    assert_eq!(words.len(), 2048);
    let mut sorted = words.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(sorted.len(), 2048, "unique");
    assert!(words
        .iter()
        .all(|w| (3..=8).contains(&w.len()) && w.bytes().all(|b| b.is_ascii_lowercase())));
    // The digest of bip-0039/english.txt in the bitcoin/bips repository.
    let file = include_str!("../bip39_english.txt");
    let digest = Sha256::digest(file.as_bytes());
    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(
        hex,
        "2f5eed53a4727b4bf8880d8f3f199efc90e58503646d9ff8eff3a2ed3b24dbda"
    );
}

// ── S31: 64-hex private key next to wallet vocabulary ─────────────────────────────────────────

#[test]
fn a_hex_key_on_a_wallet_named_line_is_found_with_or_without_0x() {
    let key = wallet_hex_key(1);
    for text in [
        format!("PRIVATE_KEY={key}"),
        format!("const privateKey = \"{key}\";"),
        format!("const signer = new ethers.Wallet('{key}', provider);"),
        format!("  \"privateKey\": \"{key}\","),
        format!("deployer_pk: {key}"),
    ] {
        found_once(&text, SecretShape::WalletPrivateKeyHex, &key);
    }
    let bare = hex64(2);
    found_once(
        &format!("WALLET_PRIVATE_KEY={bare}"),
        SecretShape::WalletPrivateKeyHex,
        &bare,
    );
}

#[test]
fn a_hex_key_whose_vocabulary_is_on_the_line_above_or_after_it_is_found() {
    let key = wallet_hex_key(3);
    let multi = format!("const wallet = new Wallet(\n  \"{key}\",\n  provider,\n);");
    found_once(&multi, SecretShape::WalletPrivateKeyHex, &key);
    let after = format!("const k = \"{key}\"; // deployer signer key");
    found_once(&after, SecretShape::WalletPrivateKeyHex, &key);
    let list = format!("networks: {{ sepolia: {{ accounts: [\n    \"{key}\",\n  ] }} }}");
    found_once(&list, SecretShape::WalletPrivateKeyHex, &key);
}

#[test]
fn a_bare_hex_with_no_wallet_vocabulary_is_not_reported() {
    // A SHA-256 in a lockfile and a transaction hash in a test fixture.
    let lock = format!(
        "[[package]]\nname = \"serde\"\nversion = \"1.0.0\"\nchecksum = \"{}\"\n",
        hex64(4)
    );
    assert!(kinds(&lock).is_empty(), "lockfile checksum");
    let fixture = format!(
        "const receipt = {{ status: 1, transactionHash: \"0x{}\", blockNumber: 12 }};",
        hex64(5)
    );
    assert!(kinds(&fixture).is_empty(), "tx hash fixture");
    assert!(detect_secrets(&fixture).is_empty(), "nothing else either");
}

#[test]
fn a_hash_named_value_is_not_a_key_even_beside_wallet_vocabulary() {
    // A Cargo.lock entry for a crate whose name carries wallet vocabulary.
    let lock = format!(
        "[[package]]\nname = \"ethers-signers\"\nversion = \"2.0.14\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\nchecksum = \"{}\"\n",
        hex64(6)
    );
    assert!(kinds(&lock).is_empty(), "checksum of a signer crate");
    let fixture = format!(
        "const wallet = makeWallet();\nexpect(tx.hash).toBe(\"0x{}\");\nconst txHash = \"0x{}\";",
        hex64(7),
        hex64(8)
    );
    assert!(kinds(&fixture).is_empty(), "tx hashes in a wallet test");
    let pip = format!("web3==6.0.0 --hash=sha256:{} # wallet tooling", hex64(9));
    assert!(kinds(&pip).is_empty(), "a pip hash");
    let public = format!("const signerPublicKey = \"0x{}\";", hex64(10));
    assert!(kinds(&public).is_empty(), "a public key is not secret");
}

#[test]
fn vocabulary_outside_the_window_does_not_count() {
    let filler = "x".repeat(200);
    let text = format!(
        "// wallet setup\n// {filler}\nconst value = \"{}\";",
        hex64(11)
    );
    assert!(kinds(&text).is_empty());
}

#[test]
fn a_longer_or_shorter_hex_run_is_not_a_64_hex_key() {
    for len in [63, 65, 128] {
        let run = crate::fixtures::body(len, "0123456789abcdef", 12);
        let text = format!("PRIVATE_KEY_LIST={run}");
        assert!(
            !kinds(&text).contains(&SecretShape::WalletPrivateKeyHex),
            "{len} hex chars"
        );
    }
}

// ── S32: BIP-39 recovery phrase ───────────────────────────────────────────────────────────────

#[test]
fn a_recovery_phrase_bounded_by_quotes_a_config_value_or_its_own_line_is_found() {
    let twelve = recovery_phrase(12, 20);
    let twenty_four = recovery_phrase(24, 21);
    for (text, value) in [
        (format!("const mnemonic = \"{twelve}\";"), &twelve),
        (format!("seed: '{twenty_four}'"), &twenty_four),
        (format!("MNEMONIC={twelve}"), &twelve),
        (format!("export WALLET_SEED={twenty_four}"), &twenty_four),
        (format!("wallet:\n  mnemonic: {twelve}\n"), &twelve),
        (format!("{twelve}\n"), &twelve),
        (format!("# backup\n{twenty_four}\n"), &twenty_four),
        (format!("const phrase = `{twelve}`;"), &twelve),
    ] {
        found_once(&text, SecretShape::Bip39RecoveryPhrase, value);
    }
    for count in [15, 18, 21] {
        let phrase = recovery_phrase(count, 22);
        found_once(
            &format!("\"{phrase}\""),
            SecretShape::Bip39RecoveryPhrase,
            &phrase,
        );
    }
}

#[test]
fn ordinary_prose_and_near_misses_are_not_a_recovery_phrase() {
    // A twelve-word English sentence.
    let sentence = "\"Please confirm the donation amount before you send it to the treasury\"";
    assert!(kinds(sentence).is_empty(), "prose");
    // Thirteen list words: not a BIP-39 length.
    let thirteen = recovery_phrase(13, 23);
    assert!(kinds(&format!("\"{thirteen}\"")).is_empty(), "13 words");
    // Eleven list words and one that is not on the list.
    let eleven = recovery_phrase(11, 24);
    assert!(
        kinds(&format!("\"{eleven} bitcoin\"")).is_empty(),
        "a word off the list"
    );
    // A phrase inside a longer line of prose is not bounded.
    let twelve = recovery_phrase(12, 25);
    assert!(
        kinds(&format!("We said {twelve} and then left.")).is_empty(),
        "unbounded"
    );
}

// ── S33: Solana keypair byte array ────────────────────────────────────────────────────────────

#[test]
fn a_solana_keypair_array_is_found_compact_or_pretty_printed() {
    let numbers = solana_keypair_numbers(30);
    let compact = json_number_array(&numbers);
    found_once(
        &compact,
        SecretShape::SolanaKeypairBytes,
        &compact[1..compact.len() - 1],
    );
    let pretty_inner = numbers
        .iter()
        .map(|n| format!("\n  {n}"))
        .collect::<Vec<_>>()
        .join(",");
    let pretty = format!("[{pretty_inner}\n]");
    found_once(
        &pretty,
        SecretShape::SolanaKeypairBytes,
        &pretty[1..pretty.len() - 1],
    );
    let code = format!(
        "const payer = Keypair.fromSecretKey(Uint8Array.from({compact}));",
        compact = json_number_array(&solana_keypair_numbers(31))
    );
    assert_eq!(kinds(&code), vec![SecretShape::SolanaKeypairBytes]);
}

#[test]
fn a_64_number_array_that_is_not_bytes_or_not_64_long_is_not_reported() {
    let mut numbers = solana_keypair_numbers(32);
    numbers[10] = 300;
    assert!(
        kinds(&json_number_array(&numbers)).is_empty(),
        "300 is not a byte"
    );
    let numbers = solana_keypair_numbers(33);
    assert!(kinds(&json_number_array(&numbers[..63])).is_empty(), "63");
    let mut longer = numbers.clone();
    longer.push(7);
    assert!(kinds(&json_number_array(&longer)).is_empty(), "65");
}

// ── S34: encrypted keystore ───────────────────────────────────────────────────────────────────

#[test]
fn a_web3_secret_storage_keystore_is_found_for_crypto_and_crypto_capitalised_and_both_kdfs() {
    for (key, kdf) in [("crypto", "scrypt"), ("Crypto", "pbkdf2")] {
        let (text, ciphertext) = keystore_json(key, kdf, 40);
        found_once(&text, SecretShape::EncryptedKeystore, &ciphertext);
    }
    let js = format!(
        "const keystore = {{\n  version: 3,\n  crypto: {{\n    ciphertext: '{ct}',\n    kdf: 'scrypt',\n    kdfparams: {{ n: 8192 }},\n  }},\n}};",
        ct = hex64(41)
    );
    assert_eq!(kinds(&js), vec![SecretShape::EncryptedKeystore]);
}

#[test]
fn json_with_crypto_that_is_not_a_keystore_is_not_reported() {
    let config = "{\"crypto\": {\"provider\": \"webcrypto\", \"algorithm\": \"aes-256-gcm\"}}";
    assert!(kinds(config).is_empty(), "no ciphertext or kdf");
    let no_kdf = format!(
        "{{\"crypto\": {{\"ciphertext\": \"{}\", \"algorithm\": \"aes-256-gcm\"}}}}",
        hex64(42)
    );
    assert!(kinds(&no_kdf).is_empty(), "no kdf");
    let other_kdf = format!(
        "{{\"crypto\": {{\"ciphertext\": \"{}\", \"kdf\": \"argon2\"}}}}",
        hex64(43)
    );
    assert!(kinds(&other_kdf).is_empty(), "a kdf the spec does not name");
}

// ── reporting, redaction ──────────────────────────────────────────────────────────────────────

#[test]
fn every_kind_is_governed_by_the_hardcoded_secrets_rule_and_reported_on_its_line() {
    for shape in [
        SecretShape::WalletPrivateKeyHex,
        SecretShape::Bip39RecoveryPhrase,
        SecretShape::SolanaKeypairBytes,
        SecretShape::EncryptedKeystore,
    ] {
        assert!(shape.is_key_material());
        assert!(crate::shapes_for_rule(RULE).contains(&shape), "{shape:?}");
        let p = planted(shape);
        let text = format!("line one\nline two\n{}\n", p.text);
        assert_eq!(
            match_lines_for_rule(&text, RULE, true),
            vec![3],
            "{shape:?}"
        );
    }
}

#[test]
fn the_redacted_text_keeps_no_part_of_the_value() {
    for shape in [
        SecretShape::WalletPrivateKeyHex,
        SecretShape::Bip39RecoveryPhrase,
        SecretShape::SolanaKeypairBytes,
        SecretShape::EncryptedKeystore,
    ] {
        let p = planted(shape);
        let out = redact(&p.text).text;
        assert!(!out.contains(&p.value), "{shape:?}");
        // Not even a tail: no run of six value characters survives (hex, digits) and no two
        // consecutive words of a phrase do.
        let chars: Vec<char> = p.value.chars().collect();
        for window in chars.windows(6) {
            let piece: String = window.iter().collect();
            if piece.chars().all(|c| c.is_ascii_hexdigit()) {
                assert!(!out.contains(&piece), "{shape:?} kept {piece:?}");
            }
        }
        let words: Vec<&str> = p.value.split(' ').collect();
        for pair in words.windows(2) {
            assert!(!out.contains(&pair.join(" ")), "{shape:?} kept two words");
        }
    }
}

#[test]
fn a_multi_line_keypair_redacts_to_one_marker_and_keeps_the_line_count() {
    let numbers = solana_keypair_numbers(50);
    let inner = numbers
        .iter()
        .map(|n| format!("\n    {n}"))
        .collect::<Vec<_>>()
        .join(",");
    let text = format!("{{\n  \"secretKey\": [{inner}\n  ]\n}}\n");
    let out = redact(&text).text;
    assert_eq!(out.matches('\n').count(), text.matches('\n').count());
    assert!(out.contains("… (64-byte Solana signing material)"), "{out}");
    assert!(detect_all(&out).iter().all(|m| !m.is_secret()));
}

#[test]
fn a_redacted_form_names_no_credential_or_wallet_word_so_nothing_after_it_rematches() {
    // A form that said `keystore` or `wallet` would make the next quoted value or the next 64-hex
    // value look like a secret on the second pass (and to the export release gate).
    let key = wallet_hex_key(60);
    let text = format!(
        "const deployer = \"{key}\"; const other = \"0x{}\"; const label = \"{}\";",
        hex64(61),
        crate::fixtures::body(32, "0123456789abcdef", 62)
    );
    let once = redact(&text).text;
    assert_eq!(redact(&once).text, once, "idempotent");
    for shape in [
        SecretShape::WalletPrivateKeyHex,
        SecretShape::Bip39RecoveryPhrase,
        SecretShape::SolanaKeypairBytes,
        SecretShape::EncryptedKeystore,
    ] {
        let form = redact(&planted(shape).text).redactions[0]
            .form
            .to_ascii_lowercase();
        for word in [
            "key",
            "secret",
            "token",
            "pass",
            "auth",
            "credential",
            "wallet",
            "signer",
            "mnemonic",
            "seed",
            "deployer",
            "accounts",
        ] {
            assert!(
                !form.contains(word),
                "{shape:?} form {form:?} holds {word:?}"
            );
        }
    }
}

// ── mutation kills (docs/MUTATION_TESTING.md, camerata-secrets key material) ──────────────────

#[test]
fn floor_boundary_steps_back_to_the_start_of_a_multibyte_char() {
    let text = "ab\u{e9}cd"; // `é` is bytes 2 and 3
    assert_eq!(crate::key_material::floor_boundary(text, 3), 2);
    assert_eq!(crate::key_material::floor_boundary(text, 4), 4);
    assert_eq!(crate::key_material::floor_boundary(text, 99), text.len());
}

#[test]
fn a_public_name_split_by_underscore_or_case_vetoes_even_beside_wallet_vocabulary() {
    for name in [
        "tx_hash",
        "TXHash",
        "blockHash",
        "SIGNER_PUBLIC",
        "v2Hash",
        "tx$hash",
    ] {
        let text = format!(
            "const signer = makeSigner();\nconst {name} = \"0x{}\";",
            hex64(70)
        );
        assert!(kinds(&text).is_empty(), "{name} names a public value");
    }
}

#[test]
fn a_key_on_the_second_line_of_a_text_that_opens_with_a_newline_is_found() {
    let key = wallet_hex_key(71);
    found_once(
        &format!("\nconst wallet = \"{key}\";"),
        SecretShape::WalletPrivateKeyHex,
        &key,
    );
}

#[test]
fn the_after_window_stops_at_the_line_end_and_at_80_bytes() {
    let next_line = format!("const x = \"0x{}\";\n// wallet\n", hex64(72));
    assert!(kinds(&next_line).is_empty(), "vocabulary on the next line");
    let far = format!(
        "const x = \"0x{}\"; // {} wallet",
        hex64(73),
        "y".repeat(90)
    );
    assert!(kinds(&far).is_empty(), "vocabulary past 80 bytes");
    let near = format!("const x = \"0x{}\"; // wallet", hex64(74));
    assert_eq!(kinds(&near), vec![SecretShape::WalletPrivateKeyHex]);
}

#[test]
fn a_keystore_is_bounded_by_its_crypto_object() {
    let ct = hex64(75);
    // `kdf` outside the closed `crypto` object: not this keystore's.
    let outside = format!("{{\"crypto\":{{\"ciphertext\":\"{ct}\"}},\"kdf\":\"scrypt\"}}");
    assert!(kinds(&outside).is_empty(), "kdf after the object closed");
    // Compact, `kdf` the last member right before the closing brace.
    let compact = format!("{{\"crypto\":{{\"ciphertext\":\"{ct}\",\"kdf\":\"scrypt\"}}}}");
    found_once(&compact, SecretShape::EncryptedKeystore, &ct);
    let m = detect_secrets(&compact).remove(0);
    assert_eq!(m.start, compact.find("\"crypto\"").unwrap());
    assert_eq!(
        m.end,
        compact.find("\"scrypt\"").unwrap() + "\"scrypt\"".len(),
        "the span ends after the kdf"
    );
    // An object that never closes is read for 4096 bytes and no further.
    let filler = " ".repeat(5000);
    let unclosed = format!("{{\"crypto\":{{\"ciphertext\":\"{ct}\",{filler}\"kdf\":\"scrypt\"");
    assert!(kinds(&unclosed).is_empty(), "kdf past the window");
    let within = format!(
        "{{\"crypto\":{{\"ciphertext\":\"{ct}\",{}\"kdf\":\"scrypt\"",
        " ".repeat(3000)
    );
    assert_eq!(kinds(&within), vec![SecretShape::EncryptedKeystore]);
}

//! Wallet key material, review round 2 (#856 story 3): a private word beats a public segment in
//! the same name, framework public-env prefixes are dropped, more public names veto, a value that
//! cannot be a key is never one, a 64-byte array is a keypair only when its halves are a real
//! Ed25519 pair, and a long line is scanned in linear time. Every key here is made up at runtime
//! by [`crate::fixtures`].

use crate::fixtures::{
    body, hex64, json_number_array, recovery_phrase, solana_keypair_numbers, wallet_hex_key,
};
use crate::key_material::{
    bytes_read_around_hex_runs, solana_keypairs, wallet_hex_keys, MOST_READ_PER_RUN,
};
use crate::{detect_for_rule, detect_secrets, redact, SecretShape};

const RULE: &str = "SEC-NO-HARDCODED-SECRETS-1";

/// The key material shapes `detect_secrets` finds in `text`, in order.
fn kinds(text: &str) -> Vec<SecretShape> {
    detect_secrets(text)
        .into_iter()
        .map(|m| m.shape)
        .filter(|s| s.is_key_material())
        .collect()
}

/// `name` holding a made-up key under a wallet comment, as a `.env` line and as a quoted
/// constant: each is one [`SecretShape::WalletPrivateKeyHex`].
fn assert_key_named(name: &str, seed: u64) {
    let key = wallet_hex_key(seed);
    for text in [
        format!("# deployer wallet\n{name}={key}\n"),
        format!("// deployer wallet\nconst {name} = \"{key}\";\n"),
    ] {
        assert_eq!(
            kinds(&text),
            vec![SecretShape::WalletPrivateKeyHex],
            "{name} holds a private key"
        );
    }
}

// ── must-fix 2: a private word beats the veto; public-env prefixes are dropped ────────────────

#[test]
fn a_private_word_in_the_name_beats_a_public_or_root_or_id_segment() {
    for (i, name) in [
        "NEXT_PUBLIC_DEPLOYER_PRIVATE_KEY",
        "VITE_PUBLIC_WALLET_PK",
        "EXPO_PUBLIC_MNEMONIC_KEY",
        "ROOT_PRIVATE_KEY",
        "walletIdPrivateKey",
        "macWalletPk",
        "REACT_APP_SIGNER_SECRET",
        "pubSeedKey",
    ]
    .into_iter()
    .enumerate()
    {
        assert_key_named(name, 200 + i as u64);
    }
}

#[test]
fn a_framework_public_env_prefix_is_dropped_before_the_veto() {
    for (i, name) in [
        "NEXT_PUBLIC_SIGNER",
        "NEXT_PUBLIC_WALLET",
        "EXPO_PUBLIC_SIGNER",
        "NUXT_PUBLIC_DEPLOYER",
    ]
    .into_iter()
    .enumerate()
    {
        assert_key_named(name, 220 + i as u64);
    }
}

#[test]
fn a_root_id_sig_or_mac_segment_vetoes_only_a_name_with_no_key_word() {
    for (i, name) in ["rootSigner", "masterRootKey", "SIGNER_KEY_ID", "sigKey"]
        .into_iter()
        .enumerate()
    {
        assert_key_named(name, 240 + i as u64);
    }
    for name in ["merkleRoot", "stateRoot", "requestId", "sig", "macTag"] {
        let text = format!(
            "const signer = makeSigner();\nconst {name} = \"0x{}\";\n",
            hex64(250)
        );
        assert!(kinds(&text).is_empty(), "{name} is not a key");
    }
}

#[test]
fn a_public_key_name_stays_clean_with_or_without_a_framework_prefix() {
    for name in [
        "signerPublicKey",
        "SIGNER_PUBLIC_KEY",
        "NEXT_PUBLIC_SIGNER_PUBLIC_KEY",
        "walletAddress",
        "PUBLIC_KEY",
    ] {
        let text = format!(
            "const wallet = makeWallet();\nconst {name} = \"0x{}\";\n",
            hex64(260)
        );
        assert!(kinds(&text).is_empty(), "{name} names a public value");
    }
}

// ── must-fix 4: more public names, and values that cannot be keys ─────────────────────────────

#[test]
fn a_transaction_receipt_block_proof_or_event_name_is_not_a_key_beside_a_signer() {
    for name in [
        "tx",
        "transaction",
        "receipt",
        "block",
        "proof",
        "leaf",
        "role",
        "MINTER_ROLE",
        "event",
        "selector",
        "slot",
        "IMPLEMENTATION_SLOT",
        "namehash",
        "parentBlock",
    ] {
        let text = format!(
            "const signer = new Wallet(process.env.KEY);\nconst {name} = \"0x{}\";\n",
            hex64(270)
        );
        assert!(kinds(&text).is_empty(), "{name} is not a key");
    }
    let receipt = format!(
        "const wallet = Wallet.fromPhrase(process.env.PHRASE);\nawait provider.getTransactionReceipt(\"0x{}\");\n",
        hex64(271)
    );
    assert!(kinds(&receipt).is_empty(), "a receipt lookup");
}

#[test]
fn a_value_of_one_repeated_digit_is_not_a_key() {
    for digit in ['0', '1', 'f', 'F'] {
        let run: String = std::iter::repeat_n(digit, 64).collect();
        for text in [
            format!("PRIVATE_KEY=0x{run}\n"),
            format!("const deployerPrivateKey = \"{run}\";\n"),
        ] {
            assert!(kinds(&text).is_empty(), "64 times {digit}");
        }
    }
}

/// The 64-hex constants of the curves wallet libraries ship, built here from their published
/// definitions rather than copied from the table under test.
fn curve_constants_built_independently() -> Vec<(&'static str, String)> {
    let f = |n: usize| "f".repeat(n);
    let z = |n: usize| "0".repeat(n);
    vec![
        // secp256k1 field prime: 2^256 - 2^32 - 977.
        ("secp256k1 p", format!("{}efffffc2f", f(55))),
        // Ed25519 field prime: 2^255 - 19.
        ("ed25519 p", format!("7{}ed", f(61))),
        // NIST P-256 field prime: 2^256 - 2^224 + 2^192 + 2^96 - 1.
        ("p256 p", format!("ffffffff00000001{}{}", z(24), f(24))),
    ]
}

#[test]
fn a_published_curve_constant_beside_private_key_code_is_not_a_key() {
    for (name, constant) in curve_constants_built_independently() {
        assert_eq!(constant.len(), 64, "{name}");
        for text in [
            format!("// privateKey must be below the order\nconst P = 0x{constant}n;\n"),
            format!(
                "const signer = curve;\nconst FIELD = \"{}\";\n",
                constant.to_uppercase()
            ),
        ] {
            assert!(kinds(&text).is_empty(), "{name}");
        }
    }
    for constant in crate::key_material::CURVE_CONSTANTS {
        let text = format!("const privateKeyBound = \"0x{constant}\";\n");
        assert!(kinds(&text).is_empty(), "listed constant");
    }
}

#[test]
fn a_key_one_digit_off_a_curve_constant_is_still_a_key() {
    let (_, constant) = &curve_constants_built_independently()[0];
    let mut near = constant.clone();
    near.replace_range(63..64, "e");
    let text = format!("PRIVATE_KEY=0x{near}\n");
    assert_eq!(kinds(&text), vec![SecretShape::WalletPrivateKeyHex]);
}

// ── must-fix 3: a 64-byte array is a keypair only when it verifies ────────────────────────────

/// The JPEG zigzag order: the 64 indexes of an 8x8 block walked along its anti-diagonals.
fn jpeg_zigzag() -> Vec<u32> {
    let mut order = Vec::with_capacity(64);
    for sum in 0..15u32 {
        let cells: Vec<u32> = (0..8u32)
            .filter_map(|row| {
                sum.checked_sub(row)
                    .filter(|col| *col < 8)
                    .map(|col| row * 8 + col)
            })
            .collect();
        if sum % 2 == 0 {
            order.extend(cells.iter().rev());
        } else {
            order.extend(cells);
        }
    }
    order
}

#[test]
fn a_byte_table_that_is_not_a_keypair_is_not_reported() {
    let zigzag = jpeg_zigzag();
    assert_eq!(zigzag.len(), 64);
    // The luminance quantisation table of JPEG Annex K, row by row.
    let quant: Vec<u32> = vec![
        16, 11, 10, 16, 24, 40, 51, 61, 12, 12, 14, 19, 26, 58, 60, 55, 14, 13, 16, 24, 40, 57, 69,
        56, 14, 17, 22, 29, 51, 87, 80, 62, 18, 22, 37, 56, 68, 109, 103, 77, 24, 35, 55, 64, 81,
        104, 113, 92, 49, 64, 78, 87, 103, 121, 120, 101, 72, 92, 95, 98, 112, 100, 103, 99,
    ];
    let counting: Vec<u32> = (0..64).collect();
    let repeats: Vec<u32> = vec![7; 64];
    for (name, table) in [
        ("zigzag", zigzag),
        ("quantisation", quant),
        ("0 to 63", counting),
        ("repeats", repeats),
    ] {
        let text = format!(
            "const keypair = Keypair.fromSecretKey(Uint8Array.from({}));\n",
            json_number_array(&table)
        );
        assert!(kinds(&text).is_empty(), "{name}");
    }
}

#[test]
fn a_64_byte_array_whose_second_half_is_not_the_public_key_of_the_first_is_not_reported() {
    let mut numbers = solana_keypair_numbers(280);
    assert_eq!(
        solana_keypairs(&json_number_array(&numbers)).len(),
        1,
        "the real pair is found"
    );
    numbers[40] = (numbers[40] + 1) % 256;
    assert!(
        solana_keypairs(&json_number_array(&numbers)).is_empty(),
        "one public byte changed"
    );
    numbers[40] = (numbers[40] + 255) % 256;
    numbers[3] = (numbers[3] + 1) % 256;
    assert!(
        solana_keypairs(&json_number_array(&numbers)).is_empty(),
        "one secret byte changed"
    );
}

// ── must-fix 5: a long line is linear ─────────────────────────────────────────────────────────

#[test]
fn a_multi_megabyte_single_line_with_many_hex_runs_is_scanned_in_linear_time() {
    // About 8 MB on one line (a minified bundle), with 2000 bare 64-hex runs and no newline.
    let filler = body(4_000, "abcdefghijklmnopqrstuvwxyz;(){}=.,", 290);
    let mut line = String::with_capacity(8_400_000);
    for i in 0..2_000u64 {
        line.push_str(&filler);
        line.push_str(&format!("var h{i}=\"{}\";", hex64(300 + i % 50)));
    }
    // Linear by a work count, not a wall time (#994): the scan reads a bounded window around
    // each run, a few hundred bytes, whatever the line's length; the uncapped prefix re-read up
    // to 8 MB per run. The regex pass over the line is linear by the regex crate's guarantee.
    // Counted before the scan runs, so a quadratic scan fails here rather than running long.
    let (runs, read) = bytes_read_around_hex_runs(&line);
    assert_eq!(runs, 2_000, "every 64-hex run is tested");
    assert!(
        read <= runs * MOST_READ_PER_RUN,
        "{read} bytes read around {runs} runs, over {MOST_READ_PER_RUN} a run"
    );
    let found = wallet_hex_keys(&line);
    assert!(found.is_empty(), "no wallet vocabulary, so no key");
}

#[test]
fn a_wallet_word_inside_the_capped_prefix_still_finds_a_key_on_a_long_line() {
    let key = wallet_hex_key(310);
    let text = format!(
        "{};const signerKey=\"{key}\";",
        body(1_000_000, "abcdefghijklmnopqrstuvwxyz;(){}=.,", 311)
    );
    let found = wallet_hex_keys(&text);
    assert_eq!(found.len(), 1);
    assert_eq!(&text[found[0].1.clone()], key);
}

// ── PO ruling 3: a well-known development phrase is reported and redacted ────────────────────

#[test]
fn a_well_known_development_phrase_is_reported_and_redacted_like_any_other() {
    // The phrase local chains seed their default accounts from, built here from its words.
    let mut words = vec!["test"; 11];
    words.push("junk");
    let phrase = words.join(" ");
    let text = format!("const MNEMONIC = \"{phrase}\";\n");
    assert_eq!(kinds(&text), vec![SecretShape::Bip39RecoveryPhrase]);
    assert_eq!(
        detect_for_rule(&text, RULE)
            .iter()
            .filter(|m| m.is_secret())
            .count(),
        1,
        "reported under {RULE}"
    );
    let redacted = redact(&text).text;
    assert!(!redacted.contains("test test"), "the phrase is in the text");
    assert!(redacted.contains("(12-word recovery phrase)"));
    // And a random phrase still is, so the check above is not a special case.
    assert_eq!(
        kinds(&format!("MNEMONIC=\"{}\"\n", recovery_phrase(12, 320))),
        vec![SecretShape::Bip39RecoveryPhrase]
    );
}

// ── must-fix 1: a fragment that lost its wallet word ──────────────────────────────────────────

#[test]
fn a_fragment_masks_a_hex_run_whose_wallet_word_it_lost_but_keeps_a_named_digest() {
    let key = wallet_hex_key(330);
    // A grep hit of the key's line: the wallet word was on the line above.
    let hit = format!("src/payout.ts:12:  k: \"{key}\",");
    assert!(
        kinds(&hit).is_empty(),
        "the finding pass rightly sees no key"
    );
    let shown = crate::redact_fragment(&hit);
    assert!(!shown.contains(&key[2..]), "the key is in the fragment");
    assert!(shown.contains("(64 hex chars, private signing material)"));
    let shown = crate::redact_fragment_for_client(&hit);
    assert!(!shown.contains(&key[2..]), "the key is in the fragment");
    // A named digest and a value that cannot be a key stay readable.
    let digest = format!("checksum = \"{}\"", hex64(331));
    assert_eq!(crate::redact_fragment(&digest), digest);
    let zero = format!("const ZERO = \"0x{}\";", "0".repeat(64));
    assert_eq!(crate::redact_fragment(&zero), zero);
    // The masked form is stable: a second pass changes nothing.
    let once = crate::redact_fragment(&hit).into_owned();
    assert_eq!(crate::redact_fragment(&once), once);
}

// ── round 3 must-fix 1: a domain word beside a signer word does not hide the key ──────────────

#[test]
fn a_transaction_block_role_or_event_word_beside_a_signer_word_is_still_a_key() {
    for (i, name) in [
        "TX_SIGNER",
        "txSigner",
        "metaTxSigner",
        "RELAYER_TX_SIGNER",
        "blockSigner",
        "transactionSigner",
        "eventSignerWallet",
        "ADMIN_ROLE_WALLET",
        "proofSigner",
        "TX_SIGNER_KEY",
        "TRANSACTION_SIGNING_KEY",
        "BLOCK_SIGNER_KEY",
        "slotDeployer",
        "receiptKeypair",
    ]
    .into_iter()
    .enumerate()
    {
        assert_key_named(name, 400 + i as u64);
    }
}

#[test]
fn a_value_word_beside_a_signer_word_still_names_a_public_value() {
    for name in [
        "txSignerAddress",
        "signerTxHash",
        "walletAddress",
        "signerPublicKey",
        "TX_SIGNER_PUBKEY",
        "blockSignerDigest",
        "walletSignature",
        "signerTopic",
    ] {
        let text = format!(
            "const wallet = makeWallet();\nconst {name} = \"0x{}\";\n",
            hex64(420)
        );
        assert!(kinds(&text).is_empty(), "{name} names a public value");
    }
}

#[test]
fn a_fragment_masks_a_signer_key_whose_name_holds_a_transaction_word() {
    let key = wallet_hex_key(430);
    let hit = format!("src/relay.ts:9:  const txSigner = \"{key}\";");
    let shown = crate::redact_fragment(&hit);
    assert!(!shown.contains(&key[2..]), "the key is in the fragment");
    let digest = format!("const txHash = \"{}\";", hex64(431));
    assert_eq!(crate::redact_fragment(&digest), digest);
}

// ── round 3: a key whose line starts after a long first line is read from its own line ────────

/// A made-up text whose first line is longer than the line prefix cap, then a line ending in a
/// public name, then a bare quoted `key`: the key's own line holds no name.
fn long_first_line_then_a_public_name_then(key: &str, wallet_word: &str) -> String {
    format!(
        "{}\n// {wallet_word} checksum:\n  \"{key}\"",
        "z".repeat(220)
    )
}

#[test]
fn a_key_on_a_line_after_a_long_line_is_not_hidden_by_a_public_name_on_the_line_above() {
    let key = wallet_hex_key(440);
    let text = long_first_line_then_a_public_name_then(&key, "deployer wallet");
    assert_eq!(kinds(&text), vec![SecretShape::WalletPrivateKeyHex]);
}

#[test]
fn a_fragment_after_a_long_line_masks_a_key_the_public_name_above_does_not_describe() {
    let key = wallet_hex_key(441);
    let text = long_first_line_then_a_public_name_then(&key, "notes");
    let shown = crate::redact_fragment(&text);
    assert!(!shown.contains(&key[2..]), "the key is in the fragment");
}

#[test]
fn the_client_fragment_keeps_the_text_around_the_masked_key() {
    let key = wallet_hex_key(442);
    let hit = format!("src/payout.ts:12:  k: \"{key}\", // note");
    let shown = crate::redact_fragment_for_client(&hit);
    assert!(
        shown.starts_with("src/payout.ts:12:  k: \"") && shown.ends_with("\", // note"),
        "the text around the key is kept"
    );
    assert!(shown.contains("(64 hex chars, private signing material)"));
    assert!(!shown.contains(&key[2..]), "the key is in the fragment");
    assert_eq!(
        crate::redact_fragment_for_client("no key here"),
        "no key here"
    );
}

// ── round 5 must-fix 2: a recovery phrase in a fragment, whatever surrounds it ─────────────────

fn phrase_words(n: usize, seed: u64) -> String {
    recovery_phrase(12, seed)
        .split_ascii_whitespace()
        .cycle()
        .take(n)
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn a_fragment_masks_twelve_or_more_recovery_phrase_words_wherever_they_sit() {
    let phrase = recovery_phrase(12, 600);
    let first = phrase.split_ascii_whitespace().next().expect("a word");
    for text in [
        format!("MNEMONIC={phrase}"),
        format!("src/.env:3 MNEMONIC={phrase}"),
        format!("`MNEMONIC={phrase}` is committed in .env."),
        format!("config/wallet.yaml:2 mnemonic: {phrase}"),
        format!("+MNEMONIC={phrase}"),
        format!("the string \"{phrase}\" is committed"),
    ] {
        for shown in [
            crate::redact_fragment(&text),
            crate::redact_fragment_for_client(&text),
        ] {
            assert!(
                shown.contains("(12-word recovery phrase)"),
                "not masked: {shown}"
            );
            assert!(
                !shown.contains(&phrase) && !shown.contains(&format!("{first} ")),
                "a word of the phrase is in the text"
            );
        }
    }
}

#[test]
fn a_fragment_phrase_needs_twelve_words_all_on_the_list_in_a_row() {
    let eleven = phrase_words(11, 601);
    assert_eq!(crate::redact_fragment(&eleven), eleven, "eleven words");
    let twelve = phrase_words(12, 601);
    assert!(crate::redact_fragment(&twelve).contains("(12-word recovery phrase)"));
    // One word that is not on the list in the middle ends the run on both sides.
    let words: Vec<&str> = twelve.split_ascii_whitespace().collect();
    let broken = format!("{} zzzz {}", words[..6].join(" "), words[6..].join(" "));
    assert_eq!(crate::redact_fragment(&broken), broken, "a non-list word");
    // Punctuation between words ends a run too.
    let comma = format!("{}, {}", words[..6].join(" "), words[6..].join(" "));
    assert_eq!(crate::redact_fragment(&comma), comma, "a comma");
    // More than twelve words are masked as one run.
    let fifteen = phrase_words(15, 602);
    assert!(crate::redact_fragment(&fifteen).contains("(15-word recovery phrase)"));
}

#[test]
fn a_fragment_of_ordinary_prose_is_unchanged() {
    let prose = "The handler reads the configuration flag from the settings file and, when it is \
                 false, calls the refund routine with no signature check at all, so an anonymous \
                 caller can trigger a refund without any proof of who they are.";
    assert_eq!(crate::redact_fragment(prose), prose);
    assert_eq!(crate::redact_fragment_for_client(prose), prose);
}

#[test]
fn a_fragment_phrase_word_glued_to_a_name_character_is_not_a_list_word() {
    let twelve = phrase_words(12, 603);
    let words: Vec<&str> = twelve.split_ascii_whitespace().collect();
    // A `_` or a digit touching a word makes it part of a name, which ends the run.
    for glued in [
        format!("_{}", twelve),
        format!("{}_", twelve),
        format!("{}7", twelve),
        format!("7{}", twelve),
        format!(
            "{} {}_x {}",
            words[..4].join(" "),
            words[4],
            words[5..].join(" ")
        ),
    ] {
        assert_eq!(crate::redact_fragment(&glued), glued, "{glued}");
    }
}

#[test]
fn a_fragment_phrase_at_the_end_of_the_text_with_trailing_whitespace_is_masked() {
    let twelve = phrase_words(12, 604);
    for text in [
        format!("{twelve} "),
        format!("{twelve}\n"),
        format!("x: {twelve}\t\n"),
    ] {
        let shown = crate::redact_fragment(&text);
        assert!(shown.contains("(12-word recovery phrase)"), "{shown:?}");
        assert!(shown.ends_with(char::is_whitespace) || text.starts_with("x:"));
    }
}

/// The rule itself, past `redact_str`'s own whole-line pattern: a list word followed by whitespace
/// that runs to the end of the text ends the run at the last word.
#[test]
fn the_phrase_run_ends_at_the_last_word_when_whitespace_runs_to_the_end_of_the_text() {
    let twelve = phrase_words(12, 605);
    for tail in [" \n", "\t", " ", "\n\n"] {
        let text = format!("x {twelve}{tail}");
        let runs = crate::key_material::fragment_phrase_runs(&text);
        assert_eq!(runs, vec![2..2 + twelve.len()], "{text:?}");
    }
    assert!(crate::key_material::fragment_phrase_runs("zoo \n").is_empty());
    // Through the fragment function, with a prefix the whole-line pattern cannot take.
    let line = format!("src/.env:3 MNEMONIC={twelve} \n");
    let shown = crate::redact_fragment(&line);
    assert!(shown.contains("(12-word recovery phrase)"), "{shown:?}");
    assert!(shown.ends_with(" \n"), "{shown:?}");
}

//! The value-aware seal sweep (#924): a value the secret search found is recorded as keyed
//! digests and found again in text, in every encoding the search can normalize, and nothing else
//! is. Every key, phrase and keypair is made up at runtime by [`crate::fixtures`]; none was ever a
//! real key, and no assertion message prints one.

use crate::fixtures::{
    hex64, json_number_array, keystore_json, recovery_phrase, solana_keypair_numbers,
    wallet_hex_key,
};
use crate::key_values::{KeyValueSet, ValueForm, BYTE_WINDOW, HEX_WINDOW, WORD_WINDOW};
use crate::SecretShape;

const KEY: [u8; 32] = [7u8; 32];

fn set_with(shape: SecretShape, value: &str) -> KeyValueSet {
    let mut set = KeyValueSet::from_key(KEY);
    assert!(set.record(shape, value, "acme/api: src/a.ts, line 3") > 0);
    set
}

/// The lines `text` holds the recorded value on, never the text itself in a failure.
fn lines(set: &KeyValueSet, text: &str) -> Vec<usize> {
    set.find_in(text).into_iter().map(|h| h.line).collect()
}

fn found(set: &KeyValueSet, text: &str, case: &str) {
    assert!(
        !set.find_in(text).is_empty(),
        "{case}: the value was not found"
    );
}

fn not_found(set: &KeyValueSet, text: &str, case: &str) {
    assert!(
        set.find_in(text).is_empty(),
        "{case}: a value was found where none is"
    );
}

/// `value` with a zero-width space after its `at`th character.
fn with_zero_width(value: &str, at: usize) -> String {
    let mut out: String = value.chars().take(at).collect();
    out.push('\u{200B}');
    out.extend(value.chars().skip(at));
    out
}

// ── Hex keys ──────────────────────────────────────────────────────────────────────────────────

#[test]
fn a_hex_key_is_found_as_found_trimmed_quoted_and_in_either_case() {
    let key = wallet_hex_key(11);
    let bare = key.trim_start_matches("0x").to_string();
    let set = set_with(SecretShape::WalletPrivateKeyHex, &key);
    found(&set, &key, "as found");
    found(&set, &bare, "without 0x");
    found(&set, &format!("  {bare}\t"), "trimmed");
    found(
        &set,
        &format!("The value \"{key}\" is a key."),
        "quoted in prose",
    );
    found(&set, &bare.to_uppercase(), "upper case");
    found(
        &set,
        &format!("0X{}", bare.to_uppercase()),
        "upper-case prefix",
    );
    found(
        &set,
        &format!("model row: the constant is {bare} and nothing names it"),
        "no naming context",
    );
}

#[test]
fn a_hex_key_split_across_lines_or_pieces_is_found() {
    let key = wallet_hex_key(12);
    let bare = key.trim_start_matches("0x");
    let set = set_with(SecretShape::WalletPrivateKeyHex, &key);
    let (a, b) = bare.split_at(29);
    found(&set, &format!("{a}\n{b}"), "a line break");
    found(&set, &format!("\"{a}\" +\n  \"{b}\""), "joined pieces");
    found(
        &set,
        &format!("// {a}\n// {b}"),
        "a comment leader on each line",
    );
    let bytes: Vec<String> = bare
        .as_bytes()
        .chunks(2)
        .map(|p| format!("0x{}", std::str::from_utf8(p).unwrap()))
        .collect();
    found(&set, &format!("[{}]", bytes.join(", ")), "a 0x byte list");
    let escaped: String = bare
        .as_bytes()
        .chunks(2)
        .map(|p| format!("\\x{}", std::str::from_utf8(p).unwrap()))
        .collect();
    found(&set, &escaped, "\\x escapes");
    found(
        &set,
        &with_zero_width(bare, 20),
        "a zero-width space inside",
    );
    found(
        &set,
        &with_zero_width(bare, 40).replace('\u{200B}', "\u{00AD}"),
        "a soft hyphen",
    );
}

#[test]
fn half_a_hex_key_is_found_and_less_is_not() {
    let key = wallet_hex_key(13);
    let bare = key.trim_start_matches("0x");
    let set = set_with(SecretShape::WalletPrivateKeyHex, &key);
    found(
        &set,
        &bare[10..10 + HEX_WINDOW],
        "one window from the middle",
    );
    found(&set, &format!("{}…", &bare[..40]), "a cut quote");
    not_found(&set, &bare[..HEX_WINDOW - 1], "one digit short of a window");
}

#[test]
fn hex_that_is_not_the_key_is_not_found() {
    let key = wallet_hex_key(14);
    let bare = key.trim_start_matches("0x").to_string();
    let set = set_with(SecretShape::WalletPrivateKeyHex, &key);
    not_found(&set, &hex64(15), "another 64-hex run");
    not_found(
        &set,
        "commit 4f2a9c1e, a deadbeef cafe and 0x10 bytes",
        "prose",
    );
    // A letter that is not hex inside the run ends it: the pieces on either side are too short.
    let (a, b) = bare[..40].split_at(20);
    not_found(&set, &format!("{a}g{b}"), "a non-hex letter between halves");
    // A gap longer than MAX_GAP ends the run.
    not_found(
        &set,
        &format!("{a}{}{b}", " ".repeat(crate::key_values::MAX_GAP + 1)),
        "a long gap",
    );
}

#[test]
fn a_keystore_ciphertext_is_found() {
    let (_keystore, ciphertext) = keystore_json("crypto", "scrypt", 16);
    let set = set_with(SecretShape::EncryptedKeystore, &ciphertext);
    found(
        &set,
        &format!("the keystore's ciphertext {ciphertext} with the kdf"),
        "a quoted ciphertext",
    );
}

// ── Recovery phrases ──────────────────────────────────────────────────────────────────────────

#[test]
fn a_recovery_phrase_is_found_with_any_separator() {
    let phrase = recovery_phrase(12, 21);
    let words: Vec<&str> = phrase.split(' ').collect();
    let set = set_with(SecretShape::Bip39RecoveryPhrase, &phrase);
    found(&set, &phrase, "as found");
    found(&set, &phrase.to_uppercase(), "upper case");
    found(
        &set,
        &format!("The model wrote: the seed is {phrase}, do not share it."),
        "on a line with other text",
    );
    found(&set, &words.join(", "), "commas");
    found(
        &set,
        &format!(
            "[{}]",
            words
                .iter()
                .map(|w| format!("\"{w}\""))
                .collect::<Vec<_>>()
                .join(",")
        ),
        "a word array",
    );
    found(
        &set,
        &format!(
            "\"{} \" +\n  \"{}\"",
            words[..6].join(" "),
            words[6..].join(" ")
        ),
        "+-joined pieces",
    );
    found(
        &set,
        &format!("// {}\n// {}", words[..6].join(" "), words[6..].join(" ")),
        "a prefix on each wrapped line",
    );
    found(
        &set,
        &format!(
            "mnem += \"{}\";\nmnem += \"{}\";",
            words[..6].join(" "),
            words[6..].join(" ")
        ),
        "a prefix with letters on each wrapped line",
    );
    found(
        &set,
        &words
            .iter()
            .map(|w| with_zero_width(w, 1))
            .collect::<Vec<_>>()
            .join(" "),
        "a zero-width character inside every word",
    );
    // Filler words that are themselves on the BIP-39 list ("word", "first", "then", "seed") sit
    // between the phrase's words.
    found(
        &set,
        &words
            .iter()
            .enumerate()
            .map(|(i, w)| format!("word {}: {w}", i + 1))
            .collect::<Vec<_>>()
            .join(", "),
        "word N: before every word",
    );
    found(
        &set,
        &format!("first {}", words.join(", then ")),
        "first/then between the words",
    );
    found(
        &set,
        &format!(
            "seed: {}\nseed: {}",
            words[..6].join(" "),
            words[6..].join(" ")
        ),
        "a list word prefix on each wrapped line",
    );
    found(
        &set,
        &words
            .iter()
            .enumerate()
            .map(|(i, w)| format!("{}. {w}", i + 1))
            .collect::<Vec<_>>()
            .join("\n"),
        "a numbered list",
    );
    found(&set, &words.join("-"), "hyphens");
    found(&set, &words.join("\u{00A0}"), "non-breaking spaces");
    found(
        &set,
        &with_zero_width(&phrase, 3),
        "a zero-width space inside a word",
    );
    found(
        &set,
        &format!("\"{}\"", words.join("\u{200B} ")),
        "zero-width characters inside a quoted phrase",
    );
    let camel: String = words
        .iter()
        .enumerate()
        .map(|(i, w)| {
            if i == 0 {
                (*w).to_string()
            } else {
                let mut c = w.chars();
                c.next()
                    .map(|f| f.to_ascii_uppercase().to_string() + c.as_str())
                    .unwrap_or_default()
            }
        })
        .collect();
    found(&set, &camel, "camel case");
}

#[test]
fn eight_words_of_a_phrase_are_found_and_seven_are_not() {
    let phrase = recovery_phrase(24, 22);
    let words: Vec<&str> = phrase.split(' ').collect();
    let set = set_with(SecretShape::Bip39RecoveryPhrase, &phrase);
    found(
        &set,
        &words[5..5 + WORD_WINDOW].join(" "),
        "a window from the middle",
    );
    not_found(&set, &words[..WORD_WINDOW - 1].join(" "), "one word short");
    not_found(&set, &recovery_phrase(24, 23), "another phrase");
    not_found(
        &set,
        "Please confirm the donation amount before you send it to the treasury",
        "ordinary prose of list words",
    );
}

// ── Keypairs ──────────────────────────────────────────────────────────────────────────────────

#[test]
fn a_keypair_is_found_whole_partial_or_as_hex_and_its_public_half_is_not() {
    let numbers = solana_keypair_numbers(31);
    let array = json_number_array(&numbers);
    let set = set_with(SecretShape::SolanaKeypairBytes, &array[1..array.len() - 1]);
    found(&set, &array, "the whole array");
    found(&set, &json_number_array(&numbers[..32]), "the secret half");
    found(
        &set,
        &format!(
            "[{}, …]",
            json_number_array(&numbers[4..4 + BYTE_WINDOW]).trim_matches(['[', ']'])
        ),
        "a partial array",
    );
    let pretty: Vec<String> = numbers.iter().map(|n| format!("\n  {n}")).collect();
    found(
        &set,
        &format!("[{}\n]", pretty.join(",")),
        "one number per line",
    );
    let secret_hex: String = numbers[..32].iter().map(|n| format!("{n:02x}")).collect();
    found(&set, &secret_hex, "the secret half as hex");
    not_found(&set, &json_number_array(&numbers[32..]), "the public half");
    not_found(
        &set,
        &json_number_array(&numbers[..BYTE_WINDOW - 1]),
        "one byte short of a window",
    );
}

// ── Recording, the set itself ─────────────────────────────────────────────────────────────────

#[test]
fn record_file_records_what_the_search_reports_and_not_a_twin() {
    let key = wallet_hex_key(41);
    let phrase = recovery_phrase(12, 42);
    let content = format!(
        "import {{ Wallet }} from \"ethers\";\nconst signer = new Wallet(\n  \"{key}\",\n);\nconst mnemonic = \"{phrase}\";\n"
    );
    let mut set = KeyValueSet::from_key(KEY);
    assert!(set.record_file("src/signer.ts", &content, "acme/api: src/signer.ts") > 0);
    let origins = set.origins();
    let kinds: Vec<&str> = origins.iter().map(|o| o.kind.as_str()).collect();
    assert!(kinds.contains(&"wallet private key"), "{kinds:?}");
    assert!(kinds.contains(&"wallet recovery phrase"), "{kinds:?}");
    assert!(
        origins
            .iter()
            .any(|o| o.source == "acme/api: src/signer.ts, line 3"),
        "the source names the file and line: {:?}",
        origins.iter().map(|o| &o.source).collect::<Vec<_>>()
    );
    let hits = set.find_in(&format!(
        "a\nb\nthe model quoted {} here",
        key.trim_start_matches("0x")
    ));
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].line, 3);
    assert_eq!(hits[0].form, ValueForm::Hex);

    let mut twin = KeyValueSet::from_key(KEY);
    let lock = format!(
        "[[package]]\nname = \"ethers-signers\"\nchecksum = \"{}\"\n",
        hex64(43)
    );
    assert_eq!(
        twin.record_file("Cargo.lock", &lock, "acme/api: Cargo.lock"),
        0
    );
    assert!(twin.is_empty());
}

#[test]
fn shapes_that_are_not_key_material_are_not_recorded() {
    let mut set = KeyValueSet::from_key(KEY);
    assert_eq!(
        set.record(SecretShape::NamedSecretLiteral, &hex64(44), "x"),
        0
    );
    assert!(set.is_empty());
    assert!(set.find_in(&hex64(44)).is_empty());
}

#[test]
fn the_set_saves_and_loads_and_holds_no_value() {
    let key = wallet_hex_key(51);
    let phrase = recovery_phrase(12, 52);
    let mut set = KeyValueSet::new().unwrap();
    set.record(
        SecretShape::WalletPrivateKeyHex,
        &key,
        "acme/api: a, line 1",
    );
    set.record(
        SecretShape::Bip39RecoveryPhrase,
        &phrase,
        "acme/api: b, line 2",
    );
    let saved = serde_json::to_string(&set).unwrap();
    let bare = key.trim_start_matches("0x");
    assert!(!saved.contains(bare), "the saved set holds the key");
    assert!(!saved.contains(&phrase), "the saved set holds the phrase");
    for word in phrase.split(' ') {
        assert!(
            !saved.contains(&format!("\"{word}\"")),
            "the saved set holds a word of the phrase"
        );
    }
    let debug = format!("{set:?}");
    assert!(!debug.contains(bare) && !debug.contains(&phrase));
    let loaded: KeyValueSet = serde_json::from_str(&saved).unwrap();
    assert_eq!(loaded, set);
    assert!(!loaded.find_in(&phrase).is_empty());
    for hit in loaded.find_in(&format!("{key}\n{phrase}")) {
        let shown = format!("{hit:?}");
        assert!(!shown.contains(bare) && !shown.contains(&phrase));
    }
}

#[test]
fn a_damaged_set_does_not_load() {
    let set = set_with(SecretShape::WalletPrivateKeyHex, &wallet_hex_key(61));
    let mut saved: serde_json::Value = serde_json::to_value(&set).unwrap();
    saved["key"] = serde_json::Value::String("not hex".to_string());
    assert!(serde_json::from_value::<KeyValueSet>(saved.clone()).is_err());
    let mut saved: serde_json::Value = serde_json::to_value(&set).unwrap();
    saved["windows"][0]["digest"] = serde_json::Value::String("00".to_string());
    assert!(serde_json::from_value::<KeyValueSet>(saved).is_err());
}

#[test]
fn two_sets_join_only_under_one_key_and_each_run_has_its_own() {
    let key = wallet_hex_key(71);
    let mut run = KeyValueSet::new().unwrap();
    let mut part = run.empty_like();
    part.record(SecretShape::WalletPrivateKeyHex, &key, "x");
    run.merge(part).unwrap();
    assert!(!run.find_in(&key).is_empty());
    let other = KeyValueSet::new().unwrap();
    assert!(run.clone().merge(other.empty_like()).is_err());
    // The same value digests differently under another run's key.
    let mut elsewhere = other;
    elsewhere.record(SecretShape::WalletPrivateKeyHex, &key, "x");
    let saved = |s: &KeyValueSet| serde_json::to_value(s).unwrap()["windows"].clone();
    assert_ne!(saved(&run), saved(&elsewhere));
}

#[test]
fn an_empty_set_finds_nothing() {
    let set = KeyValueSet::from_key(KEY);
    assert!(lines(&set, &wallet_hex_key(81)).is_empty());
}

#[test]
fn hits_name_each_line_once() {
    let key = wallet_hex_key(91);
    let set = set_with(SecretShape::WalletPrivateKeyHex, &key);
    assert_eq!(
        lines(&set, &format!("x\n{key}\ny\n{key} {key}\n")),
        vec![2, 4]
    );
}

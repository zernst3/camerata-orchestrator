//! Wallet key material (#856 story 3): four shapes the secret search reports as
//! `SEC-NO-HARDCODED-SECRETS-1`, each checked against its published format.
//!
//! - **S31, a 64-hex private key next to wallet vocabulary** ([`wallet_hex_keys`]). An Ethereum
//!   (secp256k1) or Ed25519 private key is 32 bytes, written as 64 hex characters, often with
//!   `0x`. So is a SHA-256 digest and a transaction hash, so the run alone is never enough: a
//!   wallet word must sit within [`VOCABULARY_BEFORE`] bytes before the value or later on the
//!   value's own line (up to [`VOCABULARY_AFTER`] bytes), and a value whose own name says it is a
//!   hash, a public key or an address is never a key (see [`is_named_public`]).
//! - **S32, a BIP-39 recovery phrase** ([`recovery_phrases`]). BIP-39
//!   (<https://github.com/bitcoin/bips/blob/master/bip-0039.mediawiki>) allows 12, 15, 18, 21
//!   and 24 words, each from a 2048-word list. We check every word against the official English
//!   list (`bip39_english.txt`, verbatim from
//!   <https://github.com/bitcoin/bips/blob/master/bip-0039/english.txt>, SHA-256
//!   `2f5eed53a4727b4bf8880d8f3f199efc90e58503646d9ff8eff3a2ed3b24dbda`). A phrase is bounded:
//!   it is the whole content of a quoted string, the whole value of a config line (`KEY=...`,
//!   `key: ...`), or a line of its own, never words inside a longer sentence. The checksum in the
//!   last word is not required, so a phrase from a wallet that uses the same list with its own
//!   scheme (Electrum) is still found.
//! - **S33, a Solana CLI keypair** ([`solana_keypairs`]). `solana-keygen` writes the keypair
//!   (`~/.config/solana/id.json` by default) as a JSON array of exactly 64 numbers, each a byte:
//!   the 32-byte secret followed by the 32-byte public key (`write_keypair` and `read_keypair` in
//!   <https://github.com/anza-xyz/solana-sdk/blob/master/keypair/src/lib.rs>). A 64-number array
//!   with a number over 255 is not bytes and is not reported.
//! - **S34, an encrypted keystore** ([`keystore_ciphertexts`]). The Web3 Secret Storage
//!   Definition, version 3
//!   (<https://ethereum.org/en/developers/docs/data-structures-and-encoding/web3-secret-storage/>),
//!   keeps the encrypted key as a hex `ciphertext` in a `crypto` object (older files write
//!   `Crypto`) with a `kdf` of `scrypt` or `pbkdf2`. All three must be there. The value redacted
//!   is the ciphertext: with it, the kdf parameters and the mac, the password can be attacked
//!   offline.
//!
//! The redacted form ([`redacted_form`]) keeps no character of the value, not even a tail.

use std::collections::HashSet;
use std::ops::Range;
use std::sync::OnceLock;

use regex::Regex;

use crate::shapes::SecretShape;
use crate::twins::ELLIPSIS;

/// The official BIP-39 English word list, verbatim (2048 lines, one word each).
const BIP39_ENGLISH: &str = include_str!("bip39_english.txt");

/// The word counts BIP-39 allows (its ENT/CS/MS table).
const PHRASE_LENGTHS: [usize; 5] = [12, 15, 18, 21, 24];

/// How far before a 64-hex value a wallet word may sit, in bytes (across lines: the key is often
/// on the line below `new Wallet(`).
pub(crate) const VOCABULARY_BEFORE: usize = 160;
/// How far after a 64-hex value, on its own line only, a wallet word may sit (a trailing
/// comment), in bytes.
pub(crate) const VOCABULARY_AFTER: usize = 80;
/// How far after `crypto: {` the keystore's `ciphertext` and `kdf` are looked for when the object
/// does not close sooner.
const KEYSTORE_WINDOW: usize = 4096;

/// The BIP-39 English words, in list order.
pub(crate) fn bip39_english() -> &'static [&'static str] {
    static WORDS: OnceLock<Vec<&'static str>> = OnceLock::new();
    WORDS.get_or_init(|| BIP39_ENGLISH.lines().collect())
}

/// The BIP-39 English words as a set, for the membership check.
fn bip39_set() -> &'static HashSet<&'static str> {
    static SET: OnceLock<HashSet<&'static str>> = OnceLock::new();
    SET.get_or_init(|| bip39_english().iter().copied().collect())
}

/// One candidate: the whole matched span and the value the redactor replaces.
pub(crate) type Candidate = (Range<usize>, Range<usize>);

macro_rules! cached {
    ($name:ident, $pattern:expr) => {
        fn $name() -> &'static Regex {
            static RE: OnceLock<Regex> = OnceLock::new();
            RE.get_or_init(|| {
                Regex::new($pattern).expect(concat!(stringify!($name), " must compile"))
            })
        }
    };
}

// A 64-hex run with its own word boundaries, so a 65-hex run or a 128-hex signature is not one.
cached!(re_hex64, r"(?-u:\b)(?:0[xX])?[0-9a-fA-F]{64}(?-u:\b)");
// Wallet vocabulary. `pk` only as a whole segment (`DEPLOYER_PK`), never inside a word.
cached!(
    re_wallet_vocabulary,
    r"(?i)private[ _.-]?key|priv[_-]?key|wallet|signer|mnemonic|seed[ _-]?phrase|key[_-]?pair|deployer|accounts|(?:^|[^a-z0-9])pk(?:[^a-z0-9]|$)"
);
cached!(re_identifier, r"[A-Za-z_$][A-Za-z0-9_$]*");
// A phrase that is the whole content of a quoted string (JSON-escaped quotes allowed).
cached!(
    re_phrase_quoted,
    r#"\\?"[ \t]*((?:[A-Za-z]{3,8}[ \t]+){11,23}[A-Za-z]{3,8})[ \t]*\\?"|'[ \t]*((?:[A-Za-z]{3,8}[ \t]+){11,23}[A-Za-z]{3,8})[ \t]*'|`[ \t]*((?:[A-Za-z]{3,8}[ \t]+){11,23}[A-Za-z]{3,8})[ \t]*`"#
);
// A phrase that is the whole value of a config line, or a whole line (behind an optional comment
// leader, `export` or a YAML list dash).
cached!(
    re_phrase_line,
    r"(?m)^[ \t]*(?:(?://+|#+|--|;+|\*+)[ \t]*)?(?:export[ \t]+)?(?:-[ \t]+)?(?:[A-Za-z0-9_.-]+[ \t]*[:=][ \t]*)?((?:[A-Za-z]{3,8}[ \t]+){11,23}[A-Za-z]{3,8})[ \t]*\r?$"
);
cached!(
    re_byte_array64,
    r"\[[ \t\r\n]*(?:[0-9]{1,3}[ \t\r\n]*,[ \t\r\n]*){63}[0-9]{1,3}[ \t\r\n]*\]"
);
cached!(
    re_crypto_open,
    r#"(?:\\?["'])?\b(?:crypto|Crypto)(?:\\?["'])?[ \t]*:[ \t\r\n]*\{"#
);
cached!(
    re_ciphertext,
    r#"\bciphertext(?:\\?["'])?[ \t]*:[ \t\r\n]*\\?["']([0-9a-fA-F]{32,})\\?["']"#
);
cached!(
    re_kdf,
    r#"\bkdf(?:\\?["'])?[ \t]*:[ \t\r\n]*\\?["'](?:scrypt|pbkdf2)\\?["']"#
);

/// The largest index `<= index` that is a char boundary of `text`.
pub(crate) fn floor_boundary(text: &str, index: usize) -> usize {
    let mut index = index.min(text.len());
    while !text.is_char_boundary(index) {
        index -= 1;
    }
    index
}

// ── S31 ───────────────────────────────────────────────────────────────────────────────────────

/// Name segments that say a 64-hex value is public or a digest, never a private key: a hash or
/// checksum, a transaction or block id, a public key or address, an event topic, or a keystore's
/// own parameters (salt, iv, mac, ciphertext).
const PUBLIC_SEGMENTS: &[&str] = &[
    "hash",
    "hashes",
    "digest",
    "sha",
    "keccak",
    "blake",
    "checksum",
    "checksums",
    "integrity",
    "txid",
    "merkle",
    "root",
    "nonce",
    "salt",
    "iv",
    "mac",
    "cipher",
    "ciphertext",
    "signature",
    "sig",
    "public",
    "pub",
    "pubkey",
    "address",
    "addr",
    "topic",
    "topics",
    "commit",
    "etag",
    "fingerprint",
    "uuid",
    "guid",
    "id",
];

/// The lowercase segments of an identifier: split at `_`, `$` and case changes
/// (`transactionHash` is `transaction`, `hash`; `TXHash` is `tx`, `hash`), trailing digits dropped
/// (`sha256` is `sha`).
fn segments(identifier: &str) -> Vec<String> {
    let chars: Vec<char> = identifier.chars().collect();
    let mut out = Vec::new();
    let mut current = String::new();
    for (i, &c) in chars.iter().enumerate() {
        if c == '_' || c == '$' {
            if !current.is_empty() {
                out.push(std::mem::take(&mut current));
            }
            continue;
        }
        let prev = i.checked_sub(1).map(|p| chars[p]);
        let next = chars.get(i + 1).copied();
        let boundary = c.is_ascii_uppercase()
            && prev.is_some_and(|p| {
                p.is_ascii_lowercase()
                    || p.is_ascii_digit()
                    || (p.is_ascii_uppercase() && next.is_some_and(|n| n.is_ascii_lowercase()))
            });
        if boundary && !current.is_empty() {
            out.push(std::mem::take(&mut current));
        }
        current.push(c.to_ascii_lowercase());
    }
    if !current.is_empty() {
        out.push(current);
    }
    out.into_iter()
        .map(|s| s.trim_end_matches(|c: char| c.is_ascii_digit()).to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

/// Whether `identifier` names a public value or a digest ([`PUBLIC_SEGMENTS`]).
fn is_named_public(identifier: &str) -> bool {
    segments(identifier)
        .iter()
        .any(|s| PUBLIC_SEGMENTS.contains(&s.as_str()))
}

fn has_wallet_vocabulary(text: &str) -> bool {
    re_wallet_vocabulary().is_match(text)
}

/// Whether the 64-hex run at `value` is a wallet private key. In order:
/// 1. the nearest identifier before it on its line names a public value or a digest: not a key;
/// 2. its line, before it, carries wallet vocabulary: a key;
/// 3. any identifier on its line before it names a public value or a digest: not a key
///    (`expect(tx.hash).toBe("0x...")`);
/// 4. wallet vocabulary within [`VOCABULARY_BEFORE`] bytes before it (any lines) or
///    [`VOCABULARY_AFTER`] bytes after it on its own line: a key.
fn is_wallet_key(text: &str, value: &Range<usize>) -> bool {
    let line_start = text[..value.start].rfind('\n').map_or(0, |i| i + 1);
    let line_end = text[value.end..]
        .find('\n')
        .map_or(text.len(), |i| value.end + i);
    let prefix = &text[line_start..value.start];
    let identifiers: Vec<&str> = re_identifier()
        .find_iter(prefix)
        .map(|m| m.as_str())
        .collect();
    if identifiers.last().is_some_and(|name| is_named_public(name)) {
        return false;
    }
    if has_wallet_vocabulary(prefix) {
        return true;
    }
    if identifiers.iter().any(|name| is_named_public(name)) {
        return false;
    }
    let before =
        &text[floor_boundary(text, value.start.saturating_sub(VOCABULARY_BEFORE))..value.start];
    let after = &text[value.end..floor_boundary(text, line_end.min(value.end + VOCABULARY_AFTER))];
    has_wallet_vocabulary(before) || has_wallet_vocabulary(after)
}

/// S31: every 64-hex run (with or without `0x`) that [`is_wallet_key`]. The value includes the
/// `0x`, so a quoted literal the named-literal shape also matches is reported once, as this.
pub(crate) fn wallet_hex_keys(text: &str) -> Vec<Candidate> {
    re_hex64()
        .find_iter(text)
        .map(|m| m.range())
        .filter(|range| is_wallet_key(text, range))
        .map(|range| (range.clone(), range))
        .collect()
}

// ── S32 ───────────────────────────────────────────────────────────────────────────────────────

/// Whether `phrase` is a BIP-39 length and every word is on the English list (case ignored).
fn is_recovery_phrase(phrase: &str) -> bool {
    let words: Vec<&str> = phrase.split_ascii_whitespace().collect();
    PHRASE_LENGTHS.contains(&words.len())
        && words
            .iter()
            .all(|w| bip39_set().contains(w.to_ascii_lowercase().as_str()))
}

/// S32: every bounded run of words ([`re_phrase_quoted`], [`re_phrase_line`]) that
/// [`is_recovery_phrase`].
pub(crate) fn recovery_phrases(text: &str) -> Vec<Candidate> {
    let mut out = Vec::new();
    for re in [re_phrase_quoted(), re_phrase_line()] {
        for caps in re.captures_iter(text) {
            let (Some(whole), Some(group)) = (caps.get(0), caps.iter().skip(1).flatten().next())
            else {
                continue;
            };
            if is_recovery_phrase(group.as_str()) {
                out.push((whole.range(), group.range()));
            }
        }
    }
    out
}

// ── S33 ───────────────────────────────────────────────────────────────────────────────────────

/// S33: every JSON array of exactly 64 numbers that are all bytes (0 to 255). The value is the
/// inside of the brackets.
pub(crate) fn solana_keypairs(text: &str) -> Vec<Candidate> {
    re_byte_array64()
        .find_iter(text)
        .filter(|m| {
            let inner = &m.as_str()[1..m.as_str().len() - 1];
            inner
                .split(',')
                .all(|n| n.trim().parse::<u16>().is_ok_and(|n| n <= 255))
        })
        .map(|m| (m.range(), m.start() + 1..m.end() - 1))
        .collect()
}

// ── S34 ───────────────────────────────────────────────────────────────────────────────────────

/// The end of the object whose `{` is at `open`: the byte after its matching `}`, or
/// [`KEYSTORE_WINDOW`] bytes on when it does not close sooner.
fn object_end(text: &str, open: usize) -> usize {
    let cap = floor_boundary(text, open + KEYSTORE_WINDOW);
    let mut depth = 0usize;
    for (offset, byte) in text.as_bytes()[open..cap].iter().enumerate() {
        match byte {
            b'{' => depth += 1,
            b'}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return open + offset + 1;
                }
            }
            _ => {}
        }
    }
    cap
}

/// S34: every `crypto` (or `Crypto`) object that holds a hex `ciphertext` and a `kdf` of `scrypt`
/// or `pbkdf2`. The value is the ciphertext.
pub(crate) fn keystore_ciphertexts(text: &str) -> Vec<Candidate> {
    let mut out = Vec::new();
    for open in re_crypto_open().find_iter(text) {
        let brace = open.end() - 1;
        let end = object_end(text, brace);
        let body = &text[brace..end];
        let (Some(cipher), Some(kdf)) = (
            re_ciphertext().captures(body).and_then(|caps| caps.get(1)),
            re_kdf().find(body),
        ) else {
            continue;
        };
        let value = brace + cipher.start()..brace + cipher.end();
        let span_end = value.end.max(brace + kdf.end());
        out.push((open.start()..span_end, value));
    }
    out
}

// ── redaction ─────────────────────────────────────────────────────────────────────────────────

/// The redacted form of a key material `value`: what it is and how long, never a character of
/// it. A multi-line value (a pretty-printed keypair) keeps its newline count, so every line number
/// after it stays valid.
///
/// The words are chosen so the form re-matches nothing: no credential word (`key`, `secret`,
/// `token`, `pass`, `auth`; the named-literal shape would read the next quoted value as a
/// credential) and no wallet word (`wallet`, `signer`, `keypair`; S31 would read the next 64-hex
/// value as a key). Otherwise a second pass, or the export release gate, would find a value the
/// first pass rightly left alone.
pub(crate) fn redacted_form(shape: SecretShape, value: &str) -> String {
    let form = match shape {
        SecretShape::WalletPrivateKeyHex => {
            let prefix = if value.starts_with("0x") || value.starts_with("0X") {
                &value[..2]
            } else {
                ""
            };
            let hex = value.len() - prefix.len();
            format!("{prefix}{ELLIPSIS} ({hex} hex chars, private signing material)")
        }
        SecretShape::Bip39RecoveryPhrase => format!(
            "{ELLIPSIS} ({}-word recovery phrase)",
            value.split_ascii_whitespace().count()
        ),
        SecretShape::SolanaKeypairBytes => format!("{ELLIPSIS} (64-byte Solana signing material)"),
        SecretShape::EncryptedKeystore => format!(
            "{ELLIPSIS} ({} hex chars, encrypted signing material)",
            value.len()
        ),
        // Not key material: the caller never sends one here, and this form still keeps nothing.
        _ => format!("{ELLIPSIS} ({} chars)", value.chars().count()),
    };
    let newlines = value.matches('\n').count();
    format!("{form}{}", "\n".repeat(newlines))
}

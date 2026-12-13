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
//!   <https://github.com/anza-xyz/solana-sdk/blob/master/keypair/src/lib.rs>). An array is
//!   reported only when its second half is the Ed25519 public key of its first (RFC 8032), so a
//!   64-byte table that is not a keypair is never reported.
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

use crate::firebase::LINE_PREFIX_CAP;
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
pub(crate) fn bip39_set() -> &'static HashSet<&'static str> {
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

/// How many bytes of the value's line before it are read for its name and its wallet
/// vocabulary: the same cap the named-literal shape uses ([`LINE_PREFIX_CAP`]). Without it, each
/// 64-hex run of a minified bundle re-read the whole line before it, which is quadratic in the
/// line's length (review round 2, must-fix 5).
const KEY_LINE_PREFIX_CAP: usize = LINE_PREFIX_CAP;

/// 64-hex constants that are public and never a key, lowercase and without `0x`: the curve
/// parameters wallet libraries (ethers, viem, noble, the Solana SDK) ship right beside their
/// private key code. Each was recomputed from its definition and checked (the generators lie on
/// their curve and the order times the generator is the identity):
/// secp256k1 (SEC 2): the field prime `2^256 - 2^32 - 977`, the order `n` and the generator
/// coordinates; NIST P-256 (FIPS 186): the field prime, the order, `b` and the generator
/// coordinates; Ed25519 (RFC 8032): the field prime `2^255 - 19`, the group order `L`, `d` and
/// the square root of -1.
pub(crate) const CURVE_CONSTANTS: &[&str] = &[
    "fffffffffffffffffffffffffffffffffffffffffffffffffffffffefffffc2f",
    "fffffffffffffffffffffffffffffffebaaedce6af48a03bbfd25e8cd0364141",
    "79be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798",
    "483ada7726a3c4655da4fbfc0e1108a8fd17b448a68554199c47d08ffb10d4b8",
    "ffffffff00000001000000000000000000000000ffffffffffffffffffffffff",
    "ffffffff00000000ffffffffffffffffbce6faada7179e84f3b9cac2fc632551",
    "5ac635d8aa3a93e7b3ebbd55769886bc651d06b0cc53b0f63bce3c3e27d2604b",
    "6b17d1f2e12c4247f8bce6e563a440f277037d812deb33a0f4a13945d898c296",
    "4fe342e2fe1a7f9b8ee7eb4a7c0f9e162bce33576b315ececbb6406837bf51f5",
    "7fffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffed",
    "1000000000000000000000000000000014def9dea2f79cd65812631a5cf5d3ed",
    "52036cee2b6ffe738cc740797779e89800700a4d4141d8ab75eb4dca135978a3",
    "2b8324804fc1df0b2b4d00993dfbd7a72f431806ad2fe478c4ee1b274a0ea0b0",
];

/// Whether a 64-hex `value` (with or without `0x`) cannot be a key whatever its name: one repeated
/// digit (`0x000...0`, a zero hash or a fallback account; `0xfff...f`, `MaxUint256`) or a
/// published curve constant ([`CURVE_CONSTANTS`]).
pub(crate) fn cannot_be_a_key(value: &str) -> bool {
    let hex = value
        .strip_prefix("0x")
        .or_else(|| value.strip_prefix("0X"))
        .unwrap_or(value)
        .to_ascii_lowercase();
    let mut digits = hex.bytes();
    let first = digits.next();
    if first.is_some_and(|first| digits.all(|d| d == first)) {
        return true;
    }
    CURVE_CONSTANTS.contains(&hex.as_str())
}

/// Name segments that say a 64-hex value is public or a digest, never a private key, wherever
/// they sit in the name: a hash or checksum, a public key or address, an event topic or
/// selector or a keystore's own parameters (salt, iv, ciphertext). A private word in the same
/// name still wins ([`PRIVATE_SEGMENTS`]). Domain words (a transaction, block, role or event)
/// are in [`PUBLIC_DOMAIN_SEGMENTS`].
const PUBLIC_SEGMENTS: &[&str] = &[
    "hash",
    "hashes",
    "namehash",
    "digest",
    "sha",
    "keccak",
    "blake",
    "checksum",
    "checksums",
    "integrity",
    "txid",
    "salt",
    "iv",
    "cipher",
    "ciphertext",
    "signature",
    "public",
    "pub",
    "pubkey",
    "address",
    "addr",
    "topic",
    "topics",
    "selector",
    "etag",
    "fingerprint",
];

/// Name segments that name a domain (a transaction, block, role or event) and not the value, so
/// they veto only a name with no strong key word ([`STRONG_KEY_SEGMENTS`]): `txHash` and `roleId`
/// are not keys, but `txSigner`, `TX_SIGNER_KEY` and `ADMIN_ROLE_WALLET` are.
const PUBLIC_DOMAIN_SEGMENTS: &[&str] = &[
    "tx",
    "txs",
    "transaction",
    "transactions",
    "receipt",
    "receipts",
    "block",
    "blocks",
    "proof",
    "proofs",
    "leaf",
    "leaves",
    "merkle",
    "nonce",
    "event",
    "events",
    "role",
    "roles",
    "slot",
    "commit",
];

/// Name segments that name a signing key holder. A [`PUBLIC_DOMAIN_SEGMENTS`] word beside one
/// does not veto.
const STRONG_KEY_SEGMENTS: &[&str] = &[
    "signer", "signers", "signing", "wallet", "wallets", "keypair", "deployer",
];

/// Name segments that say a value is public only when the name holds no key word
/// ([`KEY_SEGMENTS`]): `merkleRoot`, `stateRoot`, `requestId` and `sig` are not keys, but
/// `rootSigner`, `masterRootKey`, `SIGNER_KEY_ID` and `sigKey` are.
const NAME_ONLY_SEGMENTS: &[&str] = &["root", "id", "uuid", "guid", "sig", "mac"];

/// Name segments that make a name about a key, so a [`NAME_ONLY_SEGMENTS`] word in it does not
/// veto.
const KEY_SEGMENTS: &[&str] = &[
    "key", "keys", "signer", "signers", "signing", "wallet", "wallets", "keypair", "deployer",
    "account", "accounts",
];

/// Name segments that say the value is private. One beats every public segment in the same name
/// (`NEXT_PUBLIC_DEPLOYER_PRIVATE_KEY`, `ROOT_PRIVATE_KEY`, `walletIdPrivateKey`).
const PRIVATE_SEGMENTS: &[&str] = &[
    "private", "privkey", "priv", "pk", "secret", "mnemonic", "seed",
];

/// Prefixes a frontend build tool puts on every variable it ships to the browser. They say
/// nothing about the value (a private key behind one is the worst leak there is), so they are
/// dropped before the name is read.
const PUBLIC_ENV_PREFIXES: &[&str] = &[
    "NEXT_PUBLIC_",
    "NUXT_PUBLIC_",
    "EXPO_PUBLIC_",
    "REACT_APP_",
    "VITE_",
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

/// `identifier` without a frontend public-env prefix ([`PUBLIC_ENV_PREFIXES`]).
fn without_public_env_prefix(identifier: &str) -> &str {
    PUBLIC_ENV_PREFIXES
        .iter()
        .find_map(|prefix| identifier.strip_prefix(prefix))
        .unwrap_or(identifier)
}

/// Whether `identifier` names a public value or a digest. In order: a private word wins
/// ([`PRIVATE_SEGMENTS`]); a public word vetoes ([`PUBLIC_SEGMENTS`]); a domain word vetoes
/// when the name holds no strong key word ([`PUBLIC_DOMAIN_SEGMENTS`]); a name-only word vetoes
/// when the name holds no key word ([`NAME_ONLY_SEGMENTS`], [`KEY_SEGMENTS`]). A frontend
/// public-env prefix is dropped first.
fn is_named_public(identifier: &str) -> bool {
    let segments = segments(without_public_env_prefix(identifier));
    let has = |list: &[&str]| segments.iter().any(|s| list.contains(&s.as_str()));
    if has(PRIVATE_SEGMENTS) {
        return false;
    }
    if has(PUBLIC_SEGMENTS) {
        return true;
    }
    if has(PUBLIC_DOMAIN_SEGMENTS) && !has(STRONG_KEY_SEGMENTS) {
        return true;
    }
    has(NAME_ONLY_SEGMENTS) && !has(KEY_SEGMENTS)
}

fn has_wallet_vocabulary(text: &str) -> bool {
    re_wallet_vocabulary().is_match(text)
}

/// Whether the 64-hex run at `value` is a wallet private key. A value that
/// [`cannot_be_a_key`] never is. Then, in order:
/// 1. the nearest identifier before it on its line names a public value or a digest: not a key;
/// 2. its line, before it, carries wallet vocabulary: a key;
/// 3. any identifier on its line before it names a public value or a digest: not a key
///    (`expect(tx.hash).toBe("0x...")`);
/// 4. wallet vocabulary within [`VOCABULARY_BEFORE`] bytes before it (any lines) or
///    [`VOCABULARY_AFTER`] bytes after it on its own line: a key.
///
/// "Its line" is read at most [`KEY_LINE_PREFIX_CAP`] bytes back and [`VOCABULARY_AFTER`] bytes
/// on, so the work per run is bounded however long the line is.
fn is_wallet_key(text: &str, value: &Range<usize>) -> bool {
    if cannot_be_a_key(&text[value.clone()]) {
        return false;
    }
    let around = surroundings(text, value);
    let identifiers: Vec<&str> = re_identifier()
        .find_iter(around.prefix)
        .map(|m| m.as_str())
        .collect();
    if identifiers.last().is_some_and(|name| is_named_public(name)) {
        return false;
    }
    if has_wallet_vocabulary(around.prefix) {
        return true;
    }
    if identifiers.iter().any(|name| is_named_public(name)) {
        return false;
    }
    has_wallet_vocabulary(around.before) || has_wallet_vocabulary(around.after)
}

/// Everything [`is_wallet_key`] reads around a 64-hex run, each part bounded whatever the length
/// of the line, so the work per run is bounded too.
struct Surroundings<'t> {
    /// The run's line before it, read at most [`KEY_LINE_PREFIX_CAP`] bytes back.
    prefix: &'t str,
    /// Up to [`VOCABULARY_BEFORE`] bytes before the run, across lines.
    before: &'t str,
    /// The run's own line after it, at most [`VOCABULARY_AFTER`] bytes on.
    after: &'t str,
}

fn surroundings<'t>(text: &'t str, value: &Range<usize>) -> Surroundings<'t> {
    let reach = floor_boundary(text, value.start.saturating_sub(KEY_LINE_PREFIX_CAP));
    let line_start = text[reach..value.start]
        .rfind('\n')
        .map_or(reach, |i| reach + i + 1);
    let ahead = &text[value.end..floor_boundary(text, value.end + VOCABULARY_AFTER)];
    Surroundings {
        prefix: &text[line_start..value.start],
        before: &text
            [floor_boundary(text, value.start.saturating_sub(VOCABULARY_BEFORE))..value.start],
        after: ahead.split('\n').next().unwrap_or(""),
    }
}

/// The bytes [`wallet_hex_keys`] reads around the 64-hex runs of `text` (#994): the work count
/// of the long-line test, which holds it to a fixed amount per run instead of timing the scan.
#[cfg(test)]
pub(crate) fn bytes_read_around_hex_runs(text: &str) -> (usize, usize) {
    re_hex64()
        .find_iter(text)
        .map(|m| {
            let around = surroundings(text, &m.range());
            around.prefix.len() + around.before.len() + around.after.len()
        })
        .fold((0, 0), |(runs, bytes), read| (runs + 1, bytes + read))
}

/// The most [`surroundings`] reads around one run: its three caps, and a few bytes more for
/// cuts moved back to a character boundary.
#[cfg(test)]
pub(crate) const MOST_READ_PER_RUN: usize =
    KEY_LINE_PREFIX_CAP + VOCABULARY_BEFORE + VOCABULARY_AFTER + 3 * 3;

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

/// Every 64-hex run in a text FRAGMENT (a grep hit, a diff hunk, a cut token) that could be a
/// key: not one that [`cannot_be_a_key`] and not one whose nearest name on its line says it is
/// public ([`is_named_public`]). No wallet vocabulary is needed, because a fragment may have lost
/// the line that held it. For the redaction of fragments only ([`crate::redact_fragment`]), never
/// for findings: it masks digests too, which costs a reader a hash and never leaks a key.
pub(crate) fn fragment_hex_runs(text: &str) -> Vec<Range<usize>> {
    re_hex64()
        .find_iter(text)
        .map(|m| m.range())
        .filter(|value| {
            if cannot_be_a_key(&text[value.clone()]) {
                return false;
            }
            let reach = floor_boundary(text, value.start.saturating_sub(KEY_LINE_PREFIX_CAP));
            let line_start = text[reach..value.start]
                .rfind('\n')
                .map_or(reach, |i| reach + i + 1);
            !re_identifier()
                .find_iter(&text[line_start..value.start])
                .last()
                .is_some_and(|name| is_named_public(name.as_str()))
        })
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

/// The fewest consecutive recovery phrase words a fragment must hold to be masked.
const FRAGMENT_PHRASE_MIN_WORDS: usize = 12;

/// Every run of [`FRAGMENT_PHRASE_MIN_WORDS`] or more consecutive words, in `text`, that are all on
/// the BIP-39 English list (case ignored), wherever the run sits on its line: after `MNEMONIC=`,
/// inside backticks or after a `path:line` prefix. A word is a run of ASCII letters; consecutive
/// words are separated by whitespace only, so punctuation ends a run. The range is the whole
/// run. For the redaction of fragments only ([`crate::redact_fragment`]): ordinary prose does not
/// hold twelve list words in a row (`the`, `is`, `of` and `and` are not on the list), and a false
/// mask only hides a word list.
pub(crate) fn fragment_phrase_runs(text: &str) -> Vec<Range<usize>> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut run: Option<(usize, usize, usize)> = None; // (start, end, words)
    let mut i = 0;
    let flush = |run: &mut Option<(usize, usize, usize)>, out: &mut Vec<Range<usize>>| {
        if let Some((start, end, words)) = run.take() {
            if words >= FRAGMENT_PHRASE_MIN_WORDS {
                out.push(start..end);
            }
        }
    };
    while i < bytes.len() {
        if bytes[i].is_ascii_alphabetic() {
            let start = i;
            while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
                i += 1;
            }
            // A word glued to a digit, `_` or another name character is not a list word.
            let glued = start
                .checked_sub(1)
                .is_some_and(|p| bytes[p].is_ascii_alphanumeric() || bytes[p] == b'_')
                || bytes
                    .get(i)
                    .is_some_and(|b| b.is_ascii_digit() || *b == b'_');
            let word = text[start..i].to_ascii_lowercase();
            if !glued && bip39_set().contains(word.as_str()) {
                run = match run {
                    Some((s0, _, n)) => Some((s0, i, n + 1)),
                    None => Some((start, i, 1)),
                };
                // Whitespace between this word and the next keeps the run going.
                let mut j = i;
                while j < bytes.len() && matches!(bytes[j], b' ' | b'\t' | b'\n' | b'\r') {
                    j += 1;
                }
                if j == i || j >= bytes.len() || !bytes[j].is_ascii_alphabetic() {
                    flush(&mut run, &mut out);
                }
                i = j.max(i);
                continue;
            }
            flush(&mut run, &mut out);
        } else {
            flush(&mut run, &mut out);
            i += 1;
        }
    }
    flush(&mut run, &mut out);
    out
}

// ── S33 ───────────────────────────────────────────────────────────────────────────────────────

/// Whether `bytes` are a Solana keypair: a 32-byte Ed25519 seed followed by the public key that
/// seed derives. Only a real pair passes, so a byte table (a JPEG zigzag or quantisation table, a
/// permutation, a base64 decode table) never does (review round 2, must-fix 3).
fn is_ed25519_pair(bytes: &[u8]) -> bool {
    bytes.len() == 64
        && ring::signature::Ed25519KeyPair::from_seed_and_public_key(&bytes[..32], &bytes[32..])
            .is_ok()
}

/// S33: every JSON array of exactly 64 numbers that are all bytes (0 to 255) and that
/// [`is_ed25519_pair`]. The value is the inside of the brackets.
pub(crate) fn solana_keypairs(text: &str) -> Vec<Candidate> {
    re_byte_array64()
        .find_iter(text)
        .filter(|m| {
            let inner = &m.as_str()[1..m.as_str().len() - 1];
            let bytes: Option<Vec<u8>> = inner
                .split(',')
                .map(|n| n.trim().parse::<u8>().ok())
                .collect();
            bytes.is_some_and(|bytes| is_ed25519_pair(&bytes))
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
            // The count is of the hex digits alone: a `0x` prefix is kept as is and not counted.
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

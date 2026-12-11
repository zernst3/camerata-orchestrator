//! The value-aware seal sweep (#924): the exact key values the secret search found, kept as keyed
//! digests, and the search for them in text a client is about to receive.
//!
//! Masking shipped text pattern by pattern needs every producer of model-written text to route
//! through the right redactor and every key shape to have a fragment rule of its own; each gap
//! fails open. This module closes them in one place. The whole-file secret search already finds
//! the wallet key material in the client's code (S31 to S34, `key_material`); [`KeyValueSet`]
//! remembers an HMAC-SHA256 digest of each value under a key made for the set, never the value,
//! and [`KeyValueSet::find_in`] reports where a text still holds one of those values, in any
//! encoding the search can normalize:
//!
//! - **as found, trimmed or quoted**: the text is read as three streams (hex digits, decimal
//!   bytes and BIP-39 words) that ignore the punctuation, quotes and spaces around a value;
//! - **joined across lines**: a run of hex digits or bytes goes on across a gap of up to
//!   [`MAX_GAP`] characters that holds no letter or digit (a line break, a comment leader on the
//!   wrapped line, `" +\n  "`), and the word stream skips every token that is not a list word
//!   (commas, a word array, `+`-joined pieces, a numbered list, hyphens, a non-breaking space);
//! - **hex with or without `0x`** (and `\x`), in either case;
//! - **with invisible characters inside** (zero-width space, joiner and non-joiner, word joiner,
//!   byte order mark, soft hyphen), which are removed before the streams are read.
//!
//! A value is recorded as windows: every run of [`HEX_WINDOW`] hex digits (128 bits) of a hex
//! key or ciphertext, every run of [`WORD_WINDOW`] words (88 bits) of a recovery phrase, and
//! every run of [`BYTE_WINDOW`] bytes (128 bits) of a keypair's secret half (also as hex). So a
//! quote of part of a value is found as soon as it holds one window: half a hex key, eight words
//! of a phrase, half of a keypair's secret. A shorter piece is not found here, and is below the
//! strength that would let a reader use it.
//!
//! The digest key is made at random for each set and saved beside the digests: a digest cannot be
//! matched against the same value in another run or another client's report, and a window is
//! never short enough to be guessed. Nothing here ever holds a value longer than the call that
//! records or searches it, and no hit, message or `Debug` output carries one.

use std::collections::{BTreeMap, HashSet};
use std::fmt;

use ring::hmac;
use serde::{Deserialize, Serialize};

use crate::detect::detect_for_rule_in_file;
use crate::shapes::SecretShape;

/// The hex digits in one recorded window: 128 bits, half of a 32-byte key.
pub const HEX_WINDOW: usize = 32;
/// The words in one recorded window of a recovery phrase: 88 bits.
pub const WORD_WINDOW: usize = 8;
/// The bytes in one recorded window of a keypair's secret half: 128 bits.
pub const BYTE_WINDOW: usize = 16;
/// The most characters with no letter or digit that a run of hex digits or bytes goes on across.
pub const MAX_GAP: usize = 16;

/// The rule whose shapes the secret search reports key material under.
const KEY_RULE: &str = "SEC-NO-HARDCODED-SECRETS-1";

/// Characters a reader does not see, removed before the streams are read.
const INVISIBLE: &[char] = &[
    '\u{00AD}', // soft hyphen
    '\u{180E}', // Mongolian vowel separator
    '\u{200B}', // zero width space
    '\u{200C}', // zero width non-joiner
    '\u{200D}', // zero width joiner
    '\u{2060}', // word joiner
    '\u{2061}', // function application
    '\u{2062}', // invisible times
    '\u{2063}', // invisible separator
    '\u{2064}', // invisible plus
    '\u{FEFF}', // byte order mark
];

/// The stream a window is read from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ValueForm {
    /// Lower-case hex digits.
    Hex,
    /// BIP-39 English words, lower case, one space apart.
    Words,
    /// Bytes written as decimal numbers.
    Bytes,
}

impl ValueForm {
    /// The domain-separation label hashed before the window.
    fn label(self) -> &'static [u8] {
        match self {
            ValueForm::Hex => b"hex\0",
            ValueForm::Words => b"words\0",
            ValueForm::Bytes => b"bytes\0",
        }
    }
}

/// Where the secret search found a value: never the value itself.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ValueOrigin {
    /// The kind of key material, as a client reads it ("wallet recovery phrase").
    pub kind: String,
    /// The file and line it was found at, as the report names them (`repo: path, line N`).
    pub source: String,
}

/// One place a text holds a recorded value. Never the value.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct KeyValueHit {
    /// The 1-based line of the text the matched window starts on.
    pub line: usize,
    /// The stream the value was read from.
    pub form: ValueForm,
    /// Where the secret search found the value.
    pub origin: ValueOrigin,
}

/// Why a saved set could not be read back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyValueSetError(pub String);

impl fmt::Display for KeyValueSetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for KeyValueSetError {}

/// The keyed digests of every key value the secret search found in one run. See the module
/// documentation.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "SavedSet", into = "SavedSet")]
pub struct KeyValueSet {
    key: [u8; 32],
    digests: BTreeMap<[u8; 32], (ValueForm, ValueOrigin)>,
}

impl fmt::Debug for KeyValueSet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KeyValueSet")
            .field("windows", &self.digests.len())
            .finish_non_exhaustive()
    }
}

/// One saved window.
#[derive(Serialize, Deserialize)]
struct SavedWindow {
    digest: String,
    form: ValueForm,
    kind: String,
    source: String,
}

/// The saved shape of a [`KeyValueSet`]: the digest key and every window, hex encoded.
#[derive(Serialize, Deserialize)]
struct SavedSet {
    key: String,
    windows: Vec<SavedWindow>,
}

fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn from_hex32(text: &str) -> Option<[u8; 32]> {
    if text.len() != 64 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(text.get(2 * i..2 * i + 2)?, 16).ok()?;
    }
    Some(out)
}

impl From<KeyValueSet> for SavedSet {
    fn from(set: KeyValueSet) -> Self {
        SavedSet {
            key: to_hex(&set.key),
            windows: set
                .digests
                .into_iter()
                .map(|(digest, (form, origin))| SavedWindow {
                    digest: to_hex(&digest),
                    form,
                    kind: origin.kind,
                    source: origin.source,
                })
                .collect(),
        }
    }
}

impl TryFrom<SavedSet> for KeyValueSet {
    type Error = KeyValueSetError;

    fn try_from(saved: SavedSet) -> Result<Self, Self::Error> {
        let key = from_hex32(&saved.key)
            .ok_or_else(|| KeyValueSetError("the digest key is not 32 bytes of hex".to_string()))?;
        let mut digests = BTreeMap::new();
        for (i, w) in saved.windows.into_iter().enumerate() {
            let digest = from_hex32(&w.digest).ok_or_else(|| {
                KeyValueSetError(format!("digest {} is not 32 bytes of hex", i + 1))
            })?;
            digests.insert(
                digest,
                (
                    w.form,
                    ValueOrigin {
                        kind: w.kind,
                        source: w.source,
                    },
                ),
            );
        }
        Ok(KeyValueSet { key, digests })
    }
}

impl KeyValueSet {
    /// An empty set under a new random digest key. Fails only when the system has no source of
    /// randomness; the caller records that the set could not be made, so no export can pass.
    pub fn new() -> Result<Self, KeyValueSetError> {
        use ring::rand::SecureRandom;
        let mut key = [0u8; 32];
        ring::rand::SystemRandom::new()
            .fill(&mut key)
            .map_err(|_| KeyValueSetError("the system gave no random digest key".to_string()))?;
        Ok(Self::from_key(key))
    }

    /// An empty set under `key`. The pipeline gives each blocking task a set under the run's key
    /// ([`Self::empty_like`]); tests use a fixed key.
    pub fn from_key(key: [u8; 32]) -> Self {
        Self {
            key,
            digests: BTreeMap::new(),
        }
    }

    /// An empty set under this set's key, to record into elsewhere and [`Self::merge`] back.
    pub fn empty_like(&self) -> Self {
        Self::from_key(self.key)
    }

    /// Add every window of `other`. Both must be under the same key: a window digested under
    /// another key could never match, so a mismatch is an error rather than a silent gap.
    pub fn merge(&mut self, other: KeyValueSet) -> Result<(), KeyValueSetError> {
        if other.key != self.key {
            return Err(KeyValueSetError(
                "two key value sets with different digest keys cannot be joined".to_string(),
            ));
        }
        self.digests.extend(other.digests);
        Ok(())
    }

    /// No window recorded.
    pub fn is_empty(&self) -> bool {
        self.digests.is_empty()
    }

    /// How many windows are recorded.
    pub fn window_count(&self) -> usize {
        self.digests.len()
    }

    /// Every distinct place a recorded value was found (kind and source), in order.
    pub fn origins(&self) -> Vec<ValueOrigin> {
        let mut seen: Vec<ValueOrigin> = self
            .digests
            .values()
            .map(|(_, origin)| origin.clone())
            .collect();
        seen.sort();
        seen.dedup();
        seen
    }

    fn digest(&self, key: &hmac::Key, form: ValueForm, window: &[u8]) -> [u8; 32] {
        let mut ctx = hmac::Context::with_key(key);
        ctx.update(form.label());
        ctx.update(window);
        let tag = ctx.sign();
        let mut out = [0u8; 32];
        out.copy_from_slice(tag.as_ref());
        out
    }

    fn hmac_key(&self) -> hmac::Key {
        hmac::Key::new(hmac::HMAC_SHA256, &self.key)
    }

    /// Record every `window`-long run of `units` (one byte each for hex and bytes) under `form`.
    fn insert_byte_windows(
        &mut self,
        key: &hmac::Key,
        form: ValueForm,
        units: &[u8],
        window: usize,
        origin: &ValueOrigin,
    ) -> usize {
        let mut added = 0;
        for piece in units.windows(window) {
            let digest = self.digest(key, form, piece);
            if self
                .digests
                .insert(digest, (form, origin.clone()))
                .is_none()
            {
                added += 1;
            }
        }
        added
    }

    /// Record every [`WORD_WINDOW`]-long run of `words`.
    fn insert_word_windows(
        &mut self,
        key: &hmac::Key,
        words: &[String],
        origin: &ValueOrigin,
    ) -> usize {
        let mut added = 0;
        for piece in words.windows(WORD_WINDOW) {
            let digest = self.digest(key, ValueForm::Words, piece.join(" ").as_bytes());
            if self
                .digests
                .insert(digest, (ValueForm::Words, origin.clone()))
                .is_none()
            {
                added += 1;
            }
        }
        added
    }

    /// Record one value the secret search found: `shape` is its kind and `value` the text of its
    /// value span. Only the key material shapes are recorded; any other shape adds nothing.
    /// Returns how many new windows were recorded. `source` names where it was found.
    pub fn record(&mut self, shape: SecretShape, value: &str, source: &str) -> usize {
        let origin = ValueOrigin {
            kind: shape.display_name().to_string(),
            source: source.to_string(),
        };
        let key = self.hmac_key();
        match shape {
            SecretShape::WalletPrivateKeyHex | SecretShape::EncryptedKeystore => {
                let hex = hex_of_value(value);
                self.insert_byte_windows(&key, ValueForm::Hex, &hex, HEX_WINDOW, &origin)
            }
            SecretShape::Bip39RecoveryPhrase => {
                let words: Vec<String> = list_words(value).into_iter().map(|(w, _)| w).collect();
                self.insert_word_windows(&key, &words, &origin)
            }
            SecretShape::SolanaKeypairBytes => {
                let numbers: Vec<u8> = value
                    .split(|c: char| !c.is_ascii_digit())
                    .filter(|s| !s.is_empty())
                    .filter_map(|s| s.parse::<u8>().ok())
                    .collect();
                // The secret is the first half; the second half is the public key.
                let secret = &numbers[..numbers.len().min(32)];
                let hex = to_hex(secret).into_bytes();
                self.insert_byte_windows(&key, ValueForm::Bytes, secret, BYTE_WINDOW, &origin)
                    + self.insert_byte_windows(&key, ValueForm::Hex, &hex, HEX_WINDOW, &origin)
            }
            _ => 0,
        }
    }

    /// Run the secret search's key material shapes over one file's `content` (as the floor does,
    /// `SEC-NO-HARDCODED-SECRETS-1` at `path`) and record every value it reports as a finding.
    /// `source` names the file as the report does (`repo: path`); the line is added. Returns how
    /// many new windows were recorded.
    pub fn record_file(&mut self, path: &str, content: &str, source: &str) -> usize {
        let mut added = 0;
        for m in detect_for_rule_in_file(content, KEY_RULE, path) {
            if m.shape.is_key_material() && m.counts_as_finding_in(content) {
                let line = content[..m.start].bytes().filter(|&b| b == b'\n').count() + 1;
                added += self.record(
                    m.shape,
                    &content[m.value.clone()],
                    &format!("{source}, line {line}"),
                );
            }
        }
        added
    }

    /// Every place `text` holds a recorded value, one hit per value and line, in line order.
    /// Empty when nothing is recorded, at no cost.
    pub fn find_in(&self, text: &str) -> Vec<KeyValueHit> {
        if self.digests.is_empty() {
            return Vec::new();
        }
        let forms: HashSet<ValueForm> = self.digests.values().map(|(f, _)| *f).collect();
        let visible: String = text.chars().filter(|c| !INVISIBLE.contains(c)).collect();
        let key = self.hmac_key();
        let mut hits: Vec<KeyValueHit> = Vec::new();
        let mut hit = |digest: [u8; 32], form: ValueForm, line: usize| {
            if let Some((_, origin)) = self.digests.get(&digest) {
                hits.push(KeyValueHit {
                    line,
                    form,
                    origin: origin.clone(),
                });
            }
        };
        for (form, runs, window) in [
            (ValueForm::Hex, hex_runs(&visible), HEX_WINDOW),
            (ValueForm::Bytes, byte_runs(&visible), BYTE_WINDOW),
        ] {
            if !forms.contains(&form) {
                continue;
            }
            for run in runs {
                for (start, piece) in run.units.windows(window).enumerate() {
                    hit(self.digest(&key, form, piece), form, run.lines[start]);
                }
            }
        }
        if forms.contains(&ValueForm::Words) {
            let (words, lines): (Vec<String>, Vec<usize>) =
                list_words(&visible).into_iter().unzip();
            for (start, &line) in lines.iter().enumerate() {
                for window in word_windows(&words, start) {
                    let digest = self.digest(&key, ValueForm::Words, window.join(" ").as_bytes());
                    hit(digest, ValueForm::Words, line);
                }
            }
        }
        hits.sort();
        hits.dedup_by(|a, b| a.line == b.line && a.origin == b.origin);
        hits
    }
}

/// The [`WORD_WINDOW`]-word windows `find_in` tests from `start` in the list words of a text
/// (recording keeps only the plain run). Many everyday words are on the BIP-39 list (`word`,
/// `seed`, `first`, `then`, `key`), so a filler that is itself a list word can sit between the
/// words of a phrase. Besides the plain run of 8, two more shapes:
/// - 8 of the next 9 words with one inner word left out (one stray word inside the window: a
///   `seed:` prefix on a wrapped line, a `then`); leaving out the first or last word would repeat
///   a plain window;
/// - every other word over 15 (a label word before every phrase word: `word 1: ...`,
///   `first ..., then ...`).
///
/// About 9 keyed digests per list word, and only when the set holds a phrase window. A window is
/// still 8 words of the phrase in order, so 7 phrase words and a stray never make one.
fn word_windows(words: &[String], start: usize) -> Vec<Vec<&str>> {
    let mut out = Vec::new();
    let take = |range: &mut dyn Iterator<Item = usize>| -> Vec<&str> {
        range.map(|i| words[i].as_str()).collect()
    };
    if start + WORD_WINDOW <= words.len() {
        out.push(take(&mut (start..start + WORD_WINDOW)));
    }
    if start + WORD_WINDOW < words.len() {
        for skip in 1..WORD_WINDOW {
            out.push(take(
                &mut (start..=start + WORD_WINDOW).filter(|&i| i != start + skip),
            ));
        }
    }
    let span = 2 * (WORD_WINDOW - 1);
    if start + span < words.len() {
        out.push(take(&mut (start..=start + span).step_by(2)));
    }
    out
}

/// The hex digits of a recorded value, lower case, with a leading `0x` and anything that is not
/// a hex digit left out.
fn hex_of_value(value: &str) -> Vec<u8> {
    let trimmed = value.trim();
    let body = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
        .unwrap_or(trimmed);
    body.bytes()
        .filter(u8::is_ascii_hexdigit)
        .map(|b| b.to_ascii_lowercase())
        .collect()
}

/// A run of one-byte units read from a text (hex digits or bytes), each with its 1-based line.
#[derive(Default)]
struct Run {
    units: Vec<u8>,
    lines: Vec<usize>,
}

impl Run {
    fn push(&mut self, unit: u8, line: usize) {
        self.units.push(unit);
        self.lines.push(line);
    }
}

/// End the current run: kept when it can hold a window.
fn end_run(current: &mut Run, runs: &mut Vec<Run>, window: usize) {
    let run = std::mem::take(current);
    if run.units.len() >= window {
        runs.push(run);
    }
}

/// The runs of hex digits in `text`, lower case, each with its line. A run goes on across up to
/// [`MAX_GAP`] characters that are neither a letter nor a digit, and across a `0x` or `\x` that
/// opens the next piece; any other letter or digit ends it.
fn hex_runs(text: &str) -> Vec<Run> {
    let chars: Vec<char> = text.chars().collect();
    let hex_at = |j: usize| chars.get(j).is_some_and(char::is_ascii_hexdigit);
    // `0x` at the start of a token, or `\x`, before a hex digit.
    let opens_hex = |j: usize| {
        matches!(chars.get(j + 1), Some('x' | 'X'))
            && hex_at(j + 2)
            && (chars[j] == '\\'
                || (chars[j] == '0' && (j == 0 || !chars[j - 1].is_alphanumeric())))
    };
    let mut runs = Vec::new();
    let mut current = Run::default();
    let mut gap = 0usize;
    let mut line = 1usize;
    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i];
        if (c == '0' || c == '\\') && opens_hex(i) {
            gap += 2;
            if gap > MAX_GAP {
                end_run(&mut current, &mut runs, HEX_WINDOW);
            }
            i += 2;
            continue;
        }
        if c.is_ascii_hexdigit() {
            current.push(c.to_ascii_lowercase() as u8, line);
            gap = 0;
        } else if c.is_alphanumeric() {
            end_run(&mut current, &mut runs, HEX_WINDOW);
            gap = 0;
        } else {
            if c == '\n' {
                line += 1;
            }
            gap += 1;
            if gap > MAX_GAP {
                end_run(&mut current, &mut runs, HEX_WINDOW);
            }
        }
        i += 1;
    }
    end_run(&mut current, &mut runs, HEX_WINDOW);
    runs
}

/// The runs of decimal numbers from 0 to 255 in `text`, each byte with its line. A run goes on
/// across up to [`MAX_GAP`] characters that are neither a letter nor a digit; a letter, a number
/// over 255 or a longer gap ends it.
fn byte_runs(text: &str) -> Vec<Run> {
    let mut runs = Vec::new();
    let mut current = Run::default();
    let mut gap = 0usize;
    let mut line = 1usize;
    let mut digits = String::new();
    let end_number = |digits: &mut String, current: &mut Run, runs: &mut Vec<Run>, line: usize| {
        if digits.is_empty() {
            return;
        }
        match digits.parse::<u8>() {
            Ok(b) if digits.len() <= 3 => current.push(b, line),
            _ => end_run(current, runs, BYTE_WINDOW),
        }
        digits.clear();
    };
    for c in text.chars() {
        if c.is_ascii_digit() {
            digits.push(c);
            gap = 0;
            continue;
        }
        end_number(&mut digits, &mut current, &mut runs, line);
        if c.is_alphanumeric() {
            end_run(&mut current, &mut runs, BYTE_WINDOW);
            gap = 0;
        } else {
            if c == '\n' {
                line += 1;
            }
            gap += 1;
            if gap > MAX_GAP {
                end_run(&mut current, &mut runs, BYTE_WINDOW);
            }
        }
    }
    end_number(&mut digits, &mut current, &mut runs, line);
    end_run(&mut current, &mut runs, BYTE_WINDOW);
    runs
}

/// The BIP-39 English list words of `text` in order, lower case, each with its line. A word is a
/// run of ASCII letters, split where a lower-case letter is followed by a capital (`abandonAbility`
/// is two); a run that is not a list word is left out, so whatever sits between the words of a
/// phrase does not hide it.
fn list_words(text: &str) -> Vec<(String, usize)> {
    let list = crate::key_material::bip39_set();
    let mut out = Vec::new();
    let mut word = String::new();
    let mut line = 1usize;
    let mut word_line = 1usize;
    let flush = |word: &mut String, word_line: usize, out: &mut Vec<(String, usize)>| {
        if !word.is_empty() {
            let lower = word.to_ascii_lowercase();
            if list.contains(lower.as_str()) {
                out.push((lower, word_line));
            }
            word.clear();
        }
    };
    for c in text.chars() {
        if c.is_ascii_alphabetic() {
            if c.is_ascii_uppercase() && word.chars().last().is_some_and(|p| p.is_ascii_lowercase())
            {
                flush(&mut word, word_line, &mut out);
            }
            if word.is_empty() {
                word_line = line;
            }
            word.push(c);
        } else {
            flush(&mut word, word_line, &mut out);
            if c == '\n' {
                line += 1;
            }
        }
    }
    flush(&mut word, word_line, &mut out);
    out
}

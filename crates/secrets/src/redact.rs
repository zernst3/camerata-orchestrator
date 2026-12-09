//! The redactor (spec section 2.1): replace every non-twin match's value with
//! `prefix…tail (N chars)`; keep the surrounding syntax and the line count.

use std::borrow::Cow;
use std::ops::Range;

use crate::detect::{detect_client_secrets, detect_secrets, is_decor, SecretMatch};
use crate::shapes::{self, prefix_of, SecretShape};
use crate::twins::{Twin, ELLIPSIS};

/// A body longer than this many chars shows its last four chars; a body of this length or less
/// shows only the total length (a four-char tail on a twenty-char body would reveal 20% of it).
/// The body is what follows the vendor prefix, or the whole value for a prefix-less shape.
const TAIL_MIN_BODY_CHARS: usize = 20;
const TAIL_CHARS: usize = 4;

/// Result of [`redact`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Redacted {
    pub text: String,
    /// One entry per replaced match, in order. Never the value.
    pub redactions: Vec<Redaction>,
}

/// One replaced match: the shape, the redacted form that went into the output, and the original
/// byte span of the value in the INPUT.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Redaction {
    pub shape: SecretShape,
    pub form: String,
    pub span: Range<usize>,
}

fn last_chars(value: &str, count: usize) -> String {
    let total = value.chars().count();
    value.chars().skip(total.saturating_sub(count)).collect()
}

fn generic_form(shape: SecretShape, value: &str) -> String {
    let prefix = prefix_of(shape, value);
    let total = value.chars().count();
    let body = total - prefix.chars().count();
    let tail = if body > TAIL_MIN_BODY_CHARS {
        last_chars(value, TAIL_CHARS)
    } else {
        String::new()
    };
    format!("{prefix}{ELLIPSIS}{tail} ({total} chars)")
}

/// The mask of a key a vendor publishes in its documentation: the prefix, the length and the
/// words `published example`, never any of the body, so a reader sees it is a public example and
/// not a leaked key.
fn published_form(shape: SecretShape, value: &str) -> String {
    let prefix = prefix_of(shape, value);
    let total = value.chars().count();
    format!("{prefix}{ELLIPSIS} ({total} chars, published example)")
}

/// Whether `after_ellipsis` (the text right after a redaction ellipsis) is the rest of a
/// published-example mask: ` (N chars, published example)`.
fn is_published_mask_tail(after_ellipsis: &str) -> bool {
    let Some(rest) = after_ellipsis.strip_prefix(" (") else {
        return false;
    };
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    digits > 0 && rest[digits..].starts_with(" chars, published example)")
}

/// Whether `text` holds the mask of a published documentation key (see [`redact_for_client`]).
pub fn is_published_example_mask(text: &str) -> bool {
    text.match_indices(ELLIPSIS)
        .any(|(at, _)| is_published_mask_tail(&text[at + ELLIPSIS.len_utf8()..]))
}

/// Whether `text` holds a redaction ellipsis that marks a REAL value taken out: any ellipsis that
/// is not the mask of a published documentation key (that one marks a public example, so a row
/// holding only it cites no real secret).
pub fn has_real_redaction_marker(text: &str) -> bool {
    text.match_indices(ELLIPSIS)
        .any(|(at, _)| !is_published_mask_tail(&text[at + ELLIPSIS.len_utf8()..]))
}

fn jwt_form(value: &str, role: Option<&str>) -> String {
    let total = value.chars().count();
    let tail = last_chars(value, TAIL_CHARS);
    let role = role.unwrap_or("unknown");
    format!("eyJ{ELLIPSIS}{tail} ({total} chars, role {role})")
}

/// The header qualifier (`RSA`, `EC`, ...) of the PEM block starting at `start`, or `PEM`.
fn pem_kind(text: &str, start: usize) -> String {
    let header = shapes::re_pem_header()
        .find(&text[start..])
        .map_or("", |m| m.as_str());
    let qualifier = header
        .trim_start_matches("-----BEGIN ")
        .split("PRIVATE KEY")
        .next()
        .unwrap_or("")
        .trim();
    if qualifier.is_empty() {
        "PEM".to_string()
    } else {
        qualifier.to_string()
    }
}

/// The content of one line of a key body: the span between its leading and trailing list
/// decoration (indentation, `- `, quotes, a trailing comma). `None` for a decoration-only line.
fn content_span(line: &str) -> Option<Range<usize>> {
    let start = line.find(|c: char| !is_decor(c))?;
    let end = line.rfind(|c: char| !is_decor(c))?;
    let last_len = line[end..].chars().next().map_or(1, char::len_utf8);
    Some(start..end + last_len)
}

/// The replacement for a PEM key body: ONE marker in place of the first content line, every other
/// content line emptied, and each line's own decoration (indentation, `- `, quotes, commas) kept.
/// The number of `\n` is unchanged, so every line number downstream stays valid, and a JSON or
/// YAML list keeps its shape.
fn pem_form(text: &str, m: &SecretMatch) -> String {
    let inner = &text[m.value.clone()];
    if inner.trim().is_empty() {
        return String::new();
    }
    let lines: Vec<&str> = inner.split('\n').collect();
    let content = lines
        .iter()
        .filter(|line| content_span(line).is_some())
        .count();
    let noun = if content == 1 { "line" } else { "lines" };
    let mut marker = Some(format!(
        "[{} private key material: {content} {noun} redacted]",
        pem_kind(text, m.start)
    ));
    let rewritten: Vec<String> = lines
        .iter()
        .map(|line| match content_span(line) {
            None => (*line).to_string(),
            Some(span) => format!(
                "{}{}{}",
                &line[..span.start],
                marker.take().unwrap_or_default(),
                &line[span.end..]
            ),
        })
        .collect();
    rewritten.join("\n")
}

impl SecretMatch {
    /// The redacted replacement for this match's `value`. Never contains the value.
    pub fn redacted_form(&self, text: &str) -> String {
        let value = &text[self.value.clone()];
        match self.shape {
            SecretShape::PemPrivateKey => pem_form(text, self),
            SecretShape::SupabaseServiceRoleJwt | SecretShape::OpaqueJwt => {
                jwt_form(value, self.jwt_role.as_deref())
            }
            shape if self.twin == Some(Twin::PublishedExampleKey) => published_form(shape, value),
            shape if shape.is_key_material() => crate::key_material::redacted_form(shape, value),
            shape => generic_form(shape, value),
        }
    }
}

fn apply(text: &str, matches: &[SecretMatch]) -> Redacted {
    let mut out = String::with_capacity(text.len());
    let mut redactions = Vec::with_capacity(matches.len());
    let mut cursor = 0;
    for m in matches {
        out.push_str(&text[cursor..m.value.start]);
        let form = m.redacted_form(text);
        out.push_str(&form);
        redactions.push(Redaction {
            shape: m.shape,
            form,
            span: m.value.clone(),
        });
        cursor = m.value.end;
    }
    out.push_str(&text[cursor..]);
    Redacted {
        text: out,
        redactions,
    }
}

/// Replace every non-twin match with its redacted form. Preserves the number of `\n` in `text`
/// (a PEM block pads). Idempotent: a redacted form matches no shape.
pub fn redact(text: &str) -> Redacted {
    apply(text, &detect_secrets(text))
}

/// `redact(text).text`, borrowing when nothing matched.
pub fn redact_str(text: &str) -> Cow<'_, str> {
    let matches = detect_secrets(text);
    if matches.is_empty() {
        Cow::Borrowed(text)
    } else {
        Cow::Owned(apply(text, &matches).text)
    }
}

/// [`redact`] for text a CLIENT receives: also masks a key a vendor publishes in its
/// documentation (labelled `published example`), which [`redact`] leaves readable because it is
/// not a secret. Same idempotence and line-count guarantees.
pub fn redact_for_client(text: &str) -> Redacted {
    apply(text, &detect_client_secrets(text))
}

/// `redact_for_client(text).text`, borrowing when nothing matched.
pub fn redact_str_for_client(text: &str) -> Cow<'_, str> {
    let matches = detect_client_secrets(text);
    if matches.is_empty() {
        Cow::Borrowed(text)
    } else {
        Cow::Owned(apply(text, &matches).text)
    }
}

/// Mask, in already redacted `text`, every 64-hex run a fragment could hold as a key
/// ([`crate::key_material::fragment_hex_runs`]) and every run of twelve or more recovery phrase
/// words ([`crate::key_material::fragment_phrase_runs`]).
fn mask_fragment_hex(text: Cow<'_, str>) -> Cow<'_, str> {
    let mut runs: Vec<(std::ops::Range<usize>, SecretShape)> =
        crate::key_material::fragment_hex_runs(&text)
            .into_iter()
            .map(|r| (r, SecretShape::WalletPrivateKeyHex))
            .collect();
    runs.extend(
        crate::key_material::fragment_phrase_runs(&text)
            .into_iter()
            .map(|r| (r, SecretShape::Bip39RecoveryPhrase)),
    );
    if runs.is_empty() {
        return text;
    }
    runs.sort_by_key(|(r, _)| r.start);
    let mut out = String::with_capacity(text.len());
    let mut cursor = 0;
    for (run, shape) in runs {
        if run.start < cursor {
            continue;
        }
        out.push_str(&text[cursor..run.start]);
        out.push_str(&crate::key_material::redacted_form(
            shape,
            &text[run.clone()],
        ));
        cursor = run.end;
    }
    out.push_str(&text[cursor..]);
    Cow::Owned(out)
}

/// [`redact_str`] for a FRAGMENT cut from a file whose whole text is not at hand: a grep hit, a
/// diff hunk, a single token. A wallet key whose wallet word was on a line the fragment lost is
/// not recognisable as one, so this also masks every 64-hex run that could be a key at all and
/// whose own name does not say it is public (#856 story 3, review round 2). It masks
/// some digests too: a reader loses a hash, never gains a key. Where the whole file is at hand,
/// redact it whole and then cut instead.
pub fn redact_fragment(text: &str) -> Cow<'_, str> {
    mask_fragment_hex(redact_str(text))
}

/// [`redact_fragment`] for text a CLIENT receives ([`redact_str_for_client`] first).
pub fn redact_fragment_for_client(text: &str) -> Cow<'_, str> {
    mask_fragment_hex(redact_str_for_client(text))
}

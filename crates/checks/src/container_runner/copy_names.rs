//! How the copy reads a file or folder name before its rules see it (#935).
//!
//! A name is folded to plain lower-case ASCII first, so a secret cannot slip past the rules by
//! its spelling: letter case is ignored, a known look-alike letter (Cyrillic `е`, Greek `ο`, a
//! fullwidth or mathematical letter, an accented letter) is read as the letter it imitates, and
//! characters that show nothing (a zero-width space, a soft hyphen, a combining mark) are
//! dropped. A non-ASCII dot, hyphen or low line is read as `.`, `-` or `_`.
//!
//! A letter the fold does not know cannot be read. It is kept as a placeholder, and the copy
//! fails closed on it in two ways: [`could_hide_watched_word`] asks whether it could stand for a
//! letter of a watched word (a swapped letter), and [`readings`] gives the name with each
//! run of placeholders kept, removed (an inserted mark) or read as `.` or `-` (a separator), each
//! run in a role of its own, which the rules then read again (EM ruling round 1 on PR 949;
//! #1004). A letter of a script with no Latin look-alikes (Chinese, Japanese, Korean, Arabic,
//! Hebrew, the Indic scripts, Thai) only counts beside a letter the rules can read (`t口ken`), so
//! a name written wholly in one of those scripts is copied when it has up to six runs of
//! unreadable characters (characters side by side) and fits [`MAX_READINGS`]. Above that the
//! name cannot be read every way and is left out (fail closed, accepted on review round 1 of PR
//! 1015): a long Russian or Greek name, or a name in one of those scripts with seven or more
//! separated words, is left out as unsure and named in the run record, and a job can opt it in.

/// A placeholder for a letter of a script with no Latin look-alikes.
pub(super) const OTHER_SCRIPT: char = '\u{FFFC}';
/// A placeholder for any other letter the fold does not know: it may imitate a Latin letter.
pub(super) const UNREAD: char = '\u{FFFD}';

/// The words an unreadable letter must not be able to complete: the secret words, the key and
/// token words, and the names of the files the rules know (`.env`, SSH keys, key files, logins
/// and registry configs).
pub const WATCHED_WORDS: &[&str] = &[
    "secret",
    "credential",
    "key",
    "token",
    "env",
    "ssh",
    "id_",
    "pem",
    "p12",
    "pfx",
    "netrc",
    "pypirc",
    "npmrc",
    "yarnrc",
    "gnupg",
    "aws",
];

/// The words a name part must be for the secret rules (`prod-secrets.js`, `secrets/`).
pub(super) const SECRET_WORDS: &[&str] = &["secret", "secrets", "credential", "credentials"];

/// Words a copy or backup adds after a name (`prod-secrets copy.js`, `secrets_backup/`). With
/// words of digits only (`(1)`, `2024`) they are not read as the name's last word.
pub(super) const COPY_MARKER_WORDS: &[&str] =
    &["copy", "bak", "backup", "old", "orig", "tmp", "swp"];

/// The words a name part must be for the key and token rules (`api_key.sh`, `prod.token.js`).
pub(super) const KEY_OR_TOKEN_WORDS: &[&str] =
    &["key", "keys", "token", "tokens", "apikey", "apikeys"];

/// The words that name a kind of key or token when they come right before `key`, `keys`, `token`
/// or `tokens`, or are joined to it (`api_key`, `access_token`, `privatekey`; #1004). The last
/// six of the first group are the product owner's ruling on #1026 (`secret_key.py`, `ssh_key.py`,
/// `jwt_key.ts`, `client_token.js`, `session_token.py`, `oauth_token.py`). `encryption` and `id`
/// are the unlisted kinds from the PR 1033 review (`encryption_key.py`, `id_token.py`), and a
/// plural qualifier reads as its singular (`sessions_token.py`). Each word adds false refusals,
/// `client` and `session` most of all; the run names every file left out, says a failed phase
/// likely broke because of a left-out source file and names the opt-in that lets it back in.
pub const KEY_QUALIFIERS: &[&str] = &[
    "api",
    "access",
    "auth",
    "private",
    "deploy",
    "signing",
    "master",
    "refresh",
    "bearer",
    "service",
    "account",
    "secret",
    "ssh",
    "jwt",
    "client",
    "session",
    "oauth",
    "encryption",
    "id",
];

/// The key and token words a qualifier names a kind of (see [`KEY_QUALIFIERS`]).
pub(super) const QUALIFIED_WORDS: &[&str] = &["key", "keys", "token", "tokens"];

/// Environment names: a secret, key or token word beside one of these names per-environment
/// config (`secrets-prod.js`, `prod-token.js`), not code about secrets. `test` is not one: it
/// is a code role.
pub(super) const ENVIRONMENT_WORDS: &[&str] = &[
    "prod",
    "production",
    "dev",
    "development",
    "staging",
    "stage",
    "local",
    "live",
    "qa",
    "uat",
    "preprod",
    "sandbox",
];

/// `name` folded to lower-case ASCII as described in the module documentation. A character the
/// fold cannot read becomes [`OTHER_SCRIPT`] or [`UNREAD`].
pub(super) fn fold(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        if c.is_ascii() {
            out.push(c.to_ascii_lowercase());
        } else if shows_nothing(c) {
            continue;
        } else if let Some(folded) = fold_char(c) {
            out.push(folded);
        } else if other_script(c) {
            out.push(OTHER_SCRIPT);
        } else {
            out.push(UNREAD);
        }
    }
    out
}

/// `name` with a `-` put in at every camelCase word boundary, before any folding, or `None` when
/// it has none (#1004): `prodSecrets` gives `prod-Secrets`, `privateKey` gives `private-Key`
/// and an acronym before a word is split before the word's first letter (`AWSSecrets` gives
/// `AWS-Secrets`). A boundary is a lower-case letter or a digit followed by an upper-case
/// letter, or an upper-case letter followed by one that starts a lower-case word. Characters
/// that show nothing are skipped when the neighbours are read, so a zero-width space cannot hide
/// a boundary. The rules read both the name and this split name, because a split can also break
/// up a name the rules know in any case (`.NetRc`).
pub(super) fn split_camel(name: &str) -> Option<String> {
    let chars: Vec<char> = name.chars().collect();
    // The index of the next character that shows something, after `i`.
    let next_shown = |i: usize| (i + 1..chars.len()).find(|j| !shows_nothing(chars[*j]));
    let mut out = String::with_capacity(name.len() + 4);
    let mut split = false;
    let mut prev: Option<char> = None;
    for (i, &c) in chars.iter().enumerate() {
        if shows_nothing(c) {
            out.push(c);
            continue;
        }
        if c.is_uppercase() {
            let after_lower = prev.is_some_and(|p| p.is_lowercase() || p.is_numeric());
            let acronym_end = prev.is_some_and(char::is_uppercase)
                && next_shown(i).is_some_and(|j| chars[j].is_lowercase());
            if after_lower || acronym_end {
                out.push('-');
                split = true;
            }
        }
        out.push(c);
        prev = Some(c);
    }
    split.then_some(out)
}

/// Whether `folded` (from [`fold`]) has a letter the fold could not read in a place where it
/// could complete a watched word. A window of the name's length matches a word when each
/// character is the word's letter or a placeholder ([`window_fits`]).
pub(super) fn could_hide_watched_word(folded: &str) -> bool {
    let chars: Vec<char> = folded.chars().collect();
    if !chars.iter().any(|c| is_placeholder(*c)) {
        return false;
    }
    WATCHED_WORDS.iter().any(|word| {
        chars
            .windows(word.len())
            .any(|window| window_fits(window, word.as_bytes()))
    })
}

/// Whether the folded name holds one of [`WATCHED_WORDS`] as it is. Every rule of the copy needs
/// one (a rule reads a secret, key or token word, an `env` part or the name of a file the rules
/// know), which is also what makes [`could_hide_watched_word`] enough for a swapped letter; so a
/// reading that holds none can meet no rule, and the look-alike check skips the rules for it
/// (#1064). `every_rule_needs_a_watched_word` in the tests holds the rules to it.
pub(super) fn holds_watched_word(folded: &str) -> bool {
    WATCHED_WORDS.iter().any(|word| folded.contains(word))
}

/// Whether the characters `window` may spell `word`: each is the word's character or a
/// placeholder, at least one is a placeholder and a window that holds a placeholder for a
/// script with no Latin look-alikes ([`OTHER_SCRIPT`]) also holds a letter or digit the rules can
/// read. A separator does not count as read, so two CJK characters before `_` cannot spell `id_`
/// (`说明_文档.md` is copied; the PR 1015 follow-up list, #1064), while `i口_rsa` still counts.
/// Every word is plain ASCII, so `word` is its bytes.
fn window_fits(window: &[char], word: &[u8]) -> bool {
    let mut placeholder = false;
    let mut other_script = false;
    let mut read = false;
    for (have, want) in window.iter().zip(word) {
        match *have {
            UNREAD => placeholder = true,
            OTHER_SCRIPT => {
                placeholder = true;
                other_script = true;
            }
            c if c == char::from(*want) => read |= c.is_ascii_alphanumeric(),
            _ => return false,
        }
    }
    placeholder && (read || !other_script)
}

/// Whether a placeholder in `folded` can complete one of `words` in a way the rules then meet: a
/// window of the name the word's length that may spell it ([`window_fits`]) is read as the word,
/// and `meets_rule` is asked about the name so read (review round 2 on PR 1015, #1026, #1063).
/// It watches the qualifier and environment words where they count: `secrets-pr?d.js` may be
/// `secrets-prod.js`, while a short Cyrillic name whose `?a` could spell `qa` is copied, because
/// no rule meets it as `qa`.
///
/// The placeholders left beside the window in its run (side by side with it) are read kept,
/// removed, as `.` and as `-` (#1063): a separator look-alike right before a swapped letter is
/// one run with it, and no role of a whole run reads it as a separator and a letter, so
/// `key\u{2219}\u{13C2}rod.js` is read as `key-prod.js` and `my\u{2219}\u{13C2}pikey.py` as
/// `my-apikey.py`.
pub(super) fn completes_a_word(
    folded: &str,
    words: &[&str],
    meets_rule: impl Fn(&str) -> bool,
) -> bool {
    let chars: Vec<char> = folded.chars().collect();
    if !chars.iter().any(|c| is_placeholder(*c)) {
        return false;
    }
    words.iter().any(|word| {
        if word.len() > chars.len() {
            return false;
        }
        (0..=chars.len() - word.len()).any(|start| {
            window_fits(&chars[start..start + word.len()], word.as_bytes())
                && completion_meets_rule(&chars, start, word, &meets_rule)
        })
    })
}

/// Whether `meets_rule` meets `chars` with `word` written over the window that starts at
/// `start`, and the placeholders side by side with the window (`chars[left..start]` and
/// `chars[end..right]`) each read kept, removed, as `.` or as `-` (see [`completes_a_word`]).
fn completion_meets_rule(
    chars: &[char],
    start: usize,
    word: &str,
    meets_rule: &impl Fn(&str) -> bool,
) -> bool {
    let end = start + word.len();
    let left = start
        - chars[..start]
            .iter()
            .rev()
            .take_while(|c| is_placeholder(**c))
            .count();
    let right = end
        + chars[end..]
            .iter()
            .take_while(|c| is_placeholder(**c))
            .count();
    let before: String = chars[..left].iter().collect();
    let after: String = chars[right..].iter().collect();
    let left_roles = leftover_roles(&chars[left..start]);
    let right_roles = leftover_roles(&chars[end..right]);
    left_roles.iter().any(|left_role| {
        right_roles
            .iter()
            .any(|right_role| meets_rule(&format!("{before}{left_role}{word}{right_role}{after}")))
    })
}

/// The ways [`completion_meets_rule`] reads the placeholders left beside a completed word: kept,
/// removed, as `.` and as `-`; none left is read only as nothing.
fn leftover_roles(left_over: &[char]) -> Vec<String> {
    if left_over.is_empty() {
        return vec![String::new()];
    }
    vec![
        left_over.iter().collect(),
        String::new(),
        ".".to_string(),
        "-".to_string(),
    ]
}

/// The words of a folded name: its parts between ASCII characters that are not letters or
/// digits (`.`, `-`, `_`, a space, `~`, `+`, brackets), empty parts dropped. A placeholder is
/// not ASCII, so it stays inside its word.
pub(super) fn words(folded: &str) -> Vec<&str> {
    folded
        .split(|c: char| c.is_ascii() && !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect()
}

/// `words` without the copy markers and numbers at the end (`prod-secrets (1)` gives `prod`,
/// `secrets`), so a copy of a file is read as the file.
pub(super) fn meaningful_words<'a>(words: &[&'a str]) -> Vec<&'a str> {
    let mut words = words.to_vec();
    while words
        .last()
        .is_some_and(|w| is_one_of(COPY_MARKER_WORDS, w) || w.chars().all(|c| c.is_ascii_digit()))
    {
        words.pop();
    }
    words
}

/// `word` without the digits joined to its end, so a numbered word is read as the word
/// (`key2`, `token2`, `secrets2`, `oauth2`; #1026). A word of digits only is kept as it is.
pub(super) fn base_word(word: &str) -> &str {
    let base = word.trim_end_matches(|c: char| c.is_ascii_digit());
    if base.is_empty() {
        word
    } else {
        base
    }
}

/// Whether `word`, read without the digits joined to its end ([`base_word`]), is one of `list`.
pub(super) fn is_one_of(list: &[&str], word: &str) -> bool {
    list.contains(&base_word(word))
}

/// Whether the folded name holds a character the fold could not read.
pub(super) fn has_placeholder(folded: &str) -> bool {
    folded.contains([UNREAD, OTHER_SCRIPT])
}

/// The most runs of placeholders [`readings`] reads every way. A name with more fails closed.
pub(super) const MAX_PLACEHOLDER_RUNS: usize = 6;

/// The most readings one name may need, counted with every shortened length of every run as
/// read before #1064 (six runs of up to two characters each always fit: 5 to the power of 6 is
/// 15,625). A name that would need more fails closed. The count leaves out no pruned length
/// ([`MAX_SHORTENED_RUN`]), so which names fail closed here did not change when the pruning
/// came in.
pub(super) const MAX_READINGS: usize = 16_384;

/// The word lists a placeholder may complete: the watched words (for
/// [`could_hide_watched_word`] and [`completes_a_word`]), the key or token qualifiers and the
/// environment names (for [`completes_a_word`]).
pub(super) const COMPLETING_LISTS: [&[&str]; 3] =
    [WATCHED_WORDS, KEY_QUALIFIERS, ENVIRONMENT_WORDS];

/// The length of the longest word of [`COMPLETING_LISTS`] (`development`, 11 letters).
pub(super) const LONGEST_COMPLETING_WORD: usize = longest_word(&COMPLETING_LISTS);

/// The longest shortened run [`readings`] reads (#1064). A run kept at a length past this one
/// reads the same as at this one. Every check is a window no longer than
/// [`LONGEST_COMPLETING_WORD`] or a rule that sees a run of placeholders only as there or not
/// there, and a shortened run keeps its [`UNREAD`] placeholders before its [`OTHER_SCRIPT`] ones
/// (an [`UNREAD`] one fits every window an [`OTHER_SCRIPT`] one fits). Two cases:
///
/// - Files and the last folder step (`hides_a_rule` in `copy.rs`) ask
///   [`could_hide_watched_word`] of every reading, and three [`UNREAD`] side by side always
///   spell `key`, so a run with three or more leaves the name out at its first reading. Only
///   runs with at most two matter there, and once such a run is longer than the longest word no
///   window reaches across it and the windows at its ends see the same characters at every
///   longer length.
/// - The strong folder check (`hides_a_strong_folder_rule`) never asks
///   [`could_hide_watched_word`], so there a shortened run may hold any number of [`UNREAD`] and
///   [`completes_a_word`] may place a word in the middle of it. What is left of the run on each
///   side of that word is read as a whole side (kept, removed, `.` or `-`). At this length even
///   the longest word has room for a placeholder on both sides, so the choices are the same as
///   at every longer length: none left, left only, right only or both.
///
/// At the longest word plus one, the longest word had no room for both, and the answers stayed
/// the same only because a shorter environment word does the same work for every rule (round 1
/// review on PR 1088). Plus two does not depend on that. So a run is read at shortened lengths
/// 1 to this, and kept whole as before.
pub(super) const MAX_SHORTENED_RUN: usize = LONGEST_COMPLETING_WORD + 2;

/// The length of the longest word of `lists`.
const fn longest_word(lists: &[&[&str]]) -> usize {
    let mut longest = 0;
    let mut l = 0;
    while l < lists.len() {
        let mut w = 0;
        while w < lists[l].len() {
            if lists[l][w].len() > longest {
                longest = lists[l][w].len();
            }
            w += 1;
        }
        l += 1;
    }
    longest
}

#[cfg(test)]
thread_local! {
    /// How many readings [`Readings`] made on this thread (test builds only, #1064).
    static READINGS_MADE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How many readings [`readings`] made on this thread since [`reset_readings_made`].
#[cfg(test)]
pub(super) fn readings_made() -> usize {
    READINGS_MADE.with(std::cell::Cell::get)
}

/// Sets [`readings_made`] back to zero.
#[cfg(test)]
pub(super) fn reset_readings_made() {
    READINGS_MADE.with(|n| n.set(0));
}

/// The folded name cut at its runs of placeholders: `texts[0] runs[0] texts[1] ... texts[n]`.
fn split_runs(folded: &str) -> (Vec<String>, Vec<Vec<char>>) {
    let mut texts: Vec<String> = vec![String::new()];
    let mut runs: Vec<Vec<char>> = Vec::new();
    let mut in_run = false;
    for c in folded.chars() {
        let placeholder = is_placeholder(c);
        if placeholder && !in_run {
            runs.push(Vec::new());
        } else if !placeholder && in_run {
            texts.push(String::new());
        }
        in_run = placeholder;
        match (placeholder, runs.last_mut(), texts.last_mut()) {
            (true, Some(run), _) => run.push(c),
            (false, _, Some(text)) => text.push(c),
            _ => {}
        }
    }
    if in_run {
        texts.push(String::new());
    }
    (texts, runs)
}

/// Every reading of the folded name in which each run of placeholders (characters the fold could
/// not read, side by side) plays one role of its own: kept (swapped letters, for
/// [`could_hide_watched_word`]), removed (inserted marks), read as `.` or read as `-` (a
/// separator), or, for a run of two or more, kept at shorter lengths (#1004, review round 1 on
/// PR 1015): a run of two read as one character covers a swapped letter carrying a mark, in
/// either order (`sec\u{13A1}\u{0483}ets.yml` reads `sec?ets.yml`), a run of three read as two
/// covers two letters and a mark, and so on. A shortened run keeps its characters that may
/// imitate a Latin letter first, and is read at lengths up to [`MAX_SHORTENED_RUN`] only (a
/// longer one reads the same; #1064). Two unreadable characters in different runs and roles
/// (`prod\u{2219}se\u{0483}crets.exs`, a separator and a mark) are read together this way.
///
/// The readings are made one at a time, the one with every run kept whole first, so a caller
/// that stops at the first reading a rule meets makes no more (#1064). `None` when the name has
/// more than [`MAX_PLACEHOLDER_RUNS`] runs or would need more than [`MAX_READINGS`] readings:
/// it cannot be read every way, so the caller fails closed.
pub(super) fn readings(folded: &str) -> Option<Readings> {
    let (texts, runs) = split_runs(folded);
    if runs.len() > MAX_PLACEHOLDER_RUNS {
        return None;
    }
    // The cap counts every shortened length, as before the pruning: kept whole, removed, `.`,
    // `-`, then lengths n - 1 down to 1.
    runs.iter()
        .try_fold(1usize, |total, run| total.checked_mul(run.len() + 3))
        .filter(|total| *total <= MAX_READINGS)?;
    let roles: Vec<Vec<String>> = runs
        .iter()
        .map(|run| run_roles(run, MAX_SHORTENED_RUN))
        .collect();
    let total = roles.iter().map(Vec::len).product();
    Some(Readings {
        texts,
        roles,
        next: 0,
        total,
    })
}

/// The readings of one folded name, made as they are asked for (see [`readings`]).
pub(super) struct Readings {
    texts: Vec<String>,
    roles: Vec<Vec<String>>,
    next: usize,
    total: usize,
}

impl Iterator for Readings {
    type Item = String;

    fn next(&mut self) -> Option<String> {
        if self.next >= self.total {
            return None;
        }
        // `next` counts in a mixed radix, one digit per run: the digit picks that run's role.
        let mut choice = self.next;
        self.next += 1;
        let mut reading = self.texts[0].clone();
        for (run_roles, text) in self.roles.iter().zip(&self.texts[1..]) {
            reading.push_str(&run_roles[choice % run_roles.len()]);
            choice /= run_roles.len();
            reading.push_str(text);
        }
        #[cfg(test)]
        READINGS_MADE.with(|n| n.set(n.get() + 1));
        Some(reading)
    }
}

/// The readings as they were before #1064, kept for the tests that prove [`readings`] gives the
/// same answers: every reading built before the first is checked, and every shortened length
/// read.
#[cfg(test)]
pub(super) fn mixed_readings_every_way(folded: &str) -> Option<Vec<String>> {
    let (texts, runs) = split_runs(folded);
    if runs.len() > MAX_PLACEHOLDER_RUNS {
        return None;
    }
    let roles: Vec<Vec<String>> = runs.iter().map(|run| run_roles(run, usize::MAX)).collect();
    let total = roles
        .iter()
        .try_fold(1usize, |total, r| total.checked_mul(r.len()))
        .filter(|total| *total <= MAX_READINGS)?;
    let mut readings = Vec::with_capacity(total);
    for mut choice in 0..total {
        let mut reading = texts[0].clone();
        for (run_roles, text) in roles.iter().zip(&texts[1..]) {
            reading.push_str(&run_roles[choice % run_roles.len()]);
            choice /= run_roles.len();
            reading.push_str(text);
        }
        readings.push(reading);
    }
    Some(readings)
}

/// The ways [`readings`] reads one run of placeholders: kept whole, removed, read as `.`, read
/// as `-`, then kept at every shorter length from one less down to one, but no longer than
/// `longest`, the placeholders that may imitate a Latin letter ([`UNREAD`]) kept first.
fn run_roles(run: &[char], longest: usize) -> Vec<String> {
    let mut roles = vec![
        run.iter().collect::<String>(),
        String::new(),
        ".".to_string(),
        "-".to_string(),
    ];
    let mut unread_first: Vec<char> = run.to_vec();
    unread_first.sort_by_key(|c| *c != UNREAD);
    for len in (1..run.len().min(longest.saturating_add(1))).rev() {
        roles.push(unread_first[..len].iter().collect());
    }
    roles
}

/// Whether `c` is a placeholder for a letter the fold could not read.
fn is_placeholder(c: char) -> bool {
    c == UNREAD || c == OTHER_SCRIPT
}

/// Characters that show nothing in a file name: zero-width spaces and joiners, direction marks,
/// the soft hyphen, the byte order mark, variation selectors and combining marks.
fn shows_nothing(c: char) -> bool {
    matches!(c,
        '\u{00AD}'
        | '\u{034F}'
        | '\u{061C}'
        | '\u{115F}'..='\u{1160}'
        | '\u{17B4}'..='\u{17B5}'
        | '\u{180B}'..='\u{180F}'
        | '\u{200B}'..='\u{200F}'
        | '\u{202A}'..='\u{202E}'
        | '\u{2060}'..='\u{206F}'
        | '\u{3164}'
        | '\u{FE00}'..='\u{FE0F}'
        | '\u{FEFF}'
        | '\u{FFA0}'
        | '\u{0300}'..='\u{036F}'
        | '\u{1AB0}'..='\u{1AFF}'
        | '\u{1DC0}'..='\u{1DFF}'
        | '\u{20D0}'..='\u{20FF}'
        | '\u{FE20}'..='\u{FE2F}'
        | '\u{E0000}'..='\u{E0FFF}')
}

/// Scripts whose letters do not imitate Latin letters (see the module documentation).
fn other_script(c: char) -> bool {
    matches!(c,
        '\u{0590}'..='\u{08FF}'     // Hebrew, Arabic, Syriac, Thaana, NKo and their extensions
        | '\u{0900}'..='\u{0DFF}'   // the Indic scripts and Sinhala
        | '\u{0E00}'..='\u{0EFF}'   // Thai and Lao
        | '\u{1100}'..='\u{11FF}'   // Hangul Jamo
        | '\u{2E80}'..='\u{2FDF}'   // CJK radicals
        | '\u{3040}'..='\u{30FF}'   // Hiragana and Katakana
        | '\u{3100}'..='\u{31FF}'   // Bopomofo, Hangul compatibility Jamo, Kana extensions
        | '\u{3400}'..='\u{4DBF}'   // CJK extension A
        | '\u{4E00}'..='\u{9FFF}'   // CJK unified ideographs
        | '\u{A960}'..='\u{A97F}'   // Hangul Jamo extended A
        | '\u{AC00}'..='\u{D7FF}'   // Hangul syllables and Jamo extended B
        | '\u{F900}'..='\u{FAFF}'   // CJK compatibility ideographs
        | '\u{20000}'..='\u{3FFFF}') // CJK extensions B and later
}

/// The ASCII letter, digit or separator `c` imitates, if the fold knows it.
fn fold_char(c: char) -> Option<char> {
    let cp = c as u32;
    // Unicode white space separates words as a space does.
    if matches!(
        c,
        '\u{00A0}' | '\u{2000}'..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}'
    ) {
        return Some(' ');
    }
    // Fullwidth ASCII (`ｓ`, `．`).
    if (0xFF01..=0xFF5E).contains(&cp) {
        return char::from_u32(cp - 0xFEE0).map(|a| a.to_ascii_lowercase());
    }
    // Mathematical letters: thirteen styles of A to Z then a to z.
    if (0x1D400..=0x1D6A3).contains(&cp) {
        let index = ((cp - 0x1D400) % 52) as u8;
        return Some((b'a' + index % 26) as char);
    }
    // Mathematical digits: five styles of 0 to 9.
    if (0x1D7CE..=0x1D7FF).contains(&cp) {
        return Some((b'0' + ((cp - 0x1D7CE) % 10) as u8) as char);
    }
    // Circled letters.
    if (0x24B6..=0x24CF).contains(&cp) {
        return Some((b'a' + (cp - 0x24B6) as u8) as char);
    }
    if (0x24D0..=0x24E9).contains(&cp) {
        return Some((b'a' + (cp - 0x24D0) as u8) as char);
    }
    // Lower case first, so one table serves both cases.
    let lower = c.to_lowercase().next().unwrap_or(c);
    if lower.is_ascii() {
        // The Kelvin sign lowers to `k`.
        return Some(lower);
    }
    let folded = match lower {
        // Separators.
        '\u{2010}'..='\u{2015}' | '\u{2212}' | '\u{2043}' | '\u{FE63}' | '\u{058A}' => '-',
        '\u{2024}' | '\u{FE52}' | '\u{3002}' | '\u{FF61}' | '\u{2E31}' | '\u{00B7}' => '.',
        '\u{2017}' | '\u{FE4D}'..='\u{FE4F}' => '_',
        // Latin letters with marks, and Latin look-alikes.
        'à'..='å' | 'ā' | 'ă' | 'ą' | 'ǎ' | 'ȁ' | 'ȃ' | 'ạ' | 'ả' | 'ɑ' | 'α' | 'а' => {
            'a'
        }
        'ƀ' | 'ɓ' | 'ʙ' | 'в' | 'ь' | 'β' => 'b',
        'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' | 'ƈ' | 'ᴄ' | 'с' | 'ϲ' => 'c',
        'ď' | 'đ' | 'ɗ' | 'ᴅ' | 'ԁ' => 'd',
        'è'..='ë'
        | 'ē'
        | 'ĕ'
        | 'ė'
        | 'ę'
        | 'ě'
        | 'ȅ'
        | 'ȇ'
        | 'ẹ'
        | 'ẻ'
        | 'ẽ'
        | 'ᴇ'
        | 'е'
        | 'ё'
        | 'є'
        | 'ε'
        | 'ҽ'
        | '℮'
        | 'ℯ' => 'e',
        'ƒ' | 'ꜰ' => 'f',
        'ĝ' | 'ğ' | 'ġ' | 'ģ' | 'ɠ' | 'ɡ' | 'ɢ' | 'ℊ' | 'ԍ' => 'g',
        'ĥ' | 'ħ' | 'ʜ' | 'һ' | 'н' | 'ℎ' => 'h',
        'ì'..='ï'
        | 'ĩ'
        | 'ī'
        | 'ĭ'
        | 'į'
        | 'ı'
        | 'ǐ'
        | 'ɩ'
        | 'ɪ'
        | 'і'
        | 'ї'
        | 'ι'
        | 'ί'
        | 'ϊ'
        | 'ӏ'
        | 'ⅰ' => 'i',
        'ĵ' | 'ǰ' | 'ȷ' | 'ᴊ' | 'ј' | 'ϳ' => 'j',
        'ķ' | 'ĸ' | 'ƙ' | 'ᴋ' | 'к' | 'κ' => 'k',
        'ĺ' | 'ļ' | 'ľ' | 'ŀ' | 'ł' | 'ʟ' | 'ℓ' | 'ⅼ' => 'l',
        'ᴍ' | 'м' | 'ⅿ' => 'm',
        'ñ' | 'ń' | 'ņ' | 'ň' | 'ŉ' | 'ŋ' | 'ɴ' | 'п' | 'ո' | 'η' => 'n',
        'ò'..='ö'
        | 'ø'
        | 'ō'
        | 'ŏ'
        | 'ő'
        | 'ơ'
        | 'ǒ'
        | 'ọ'
        | 'ỏ'
        | 'ᴏ'
        | 'о'
        | 'ο'
        | 'ό'
        | 'σ'
        | 'օ'
        | 'ℴ' => 'o',
        'ƥ' | 'ᴘ' | 'р' | 'ρ' => 'p',
        'ǫ' | 'ԛ' => 'q',
        'ŕ' | 'ŗ' | 'ř' | 'ȑ' | 'ȓ' | 'ʀ' | 'г' => 'r',
        'ś' | 'ŝ' | 'ş' | 'š' | 'ș' | 'ſ' | 'ꜱ' | 'ѕ' => 's',
        'ţ' | 'ť' | 'ŧ' | 'ț' | 'ᴛ' | 'т' | 'τ' => 't',
        'ù'..='ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' | 'ư' | 'ǔ' | 'ụ' | 'ủ' | 'ᴜ' | 'υ' | 'ս' => {
            'u'
        }
        'ᴠ' | 'ν' | 'ѵ' | 'ⅴ' => 'v',
        'ŵ' | 'ᴡ' | 'ԝ' | 'ω' => 'w',
        'х' | 'χ' | 'ⅹ' => 'x',
        'ý' | 'ÿ' | 'ŷ' | 'ƴ' | 'ʏ' | 'у' | 'ү' | 'γ' => 'y',
        'ź' | 'ż' | 'ž' | 'ƶ' | 'ᴢ' | 'ζ' => 'z',
        _ => return None,
    };
    Some(folded)
}

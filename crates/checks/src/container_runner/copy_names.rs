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
//! letter of a watched word (a swapped letter), and [`mixed_readings`] gives the name with each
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
/// character is the word's letter or a placeholder; a window that holds a placeholder for a
/// script with no Latin look-alikes must also hold at least one letter the rules can read.
pub(super) fn could_hide_watched_word(folded: &str) -> bool {
    let chars: Vec<char> = folded.chars().collect();
    if !chars.iter().any(|c| *c == UNREAD || *c == OTHER_SCRIPT) {
        return false;
    }
    WATCHED_WORDS.iter().any(|word| {
        let word: Vec<char> = word.chars().collect();
        chars.windows(word.len()).any(|window| {
            let mut placeholder = false;
            let mut other_script = false;
            let mut read = false;
            for (have, want) in window.iter().zip(&word) {
                match *have {
                    UNREAD => placeholder = true,
                    OTHER_SCRIPT => {
                        placeholder = true;
                        other_script = true;
                    }
                    c if c == *want => read = true,
                    _ => return false,
                }
            }
            placeholder && (read || !other_script)
        })
    })
}

/// Whether a placeholder in `folded` can complete one of `words` in a way the rules then meet: a
/// window of the name the word's length whose characters are each the word's letter or a
/// placeholder (holding at least one placeholder, and a letter the rules can read when it holds
/// an [`OTHER_SCRIPT`] placeholder) is read as the word, and `meets_rule` is asked about the
/// name so read (review round 2 on PR 1015, #1026, #1063). It watches the qualifier and environment
/// words where they count: `secrets-pr?d.js` may be `secrets-prod.js`, while a short Cyrillic
/// name whose `?a` could spell `qa` is copied, because no rule meets it as `qa`.
pub(super) fn completes_a_word(
    folded: &str,
    words: &[&str],
    meets_rule: impl Fn(&str) -> bool,
) -> bool {
    let chars: Vec<char> = folded.chars().collect();
    if !chars.iter().any(|c| *c == UNREAD || *c == OTHER_SCRIPT) {
        return false;
    }
    words.iter().any(|word| {
        let word: Vec<char> = word.chars().collect();
        if word.len() > chars.len() {
            return false;
        }
        (0..=chars.len() - word.len()).any(|start| {
            let window = &chars[start..start + word.len()];
            let mut placeholder = false;
            let mut other_script = false;
            let mut read = false;
            for (have, want) in window.iter().zip(&word) {
                match *have {
                    UNREAD => placeholder = true,
                    OTHER_SCRIPT => {
                        placeholder = true;
                        other_script = true;
                    }
                    c if c == *want => read = true,
                    _ => return false,
                }
            }
            if !placeholder || (other_script && !read) {
                return false;
            }
            let mut completed: Vec<char> = chars.clone();
            completed[start..start + word.len()].copy_from_slice(&word);
            meets_rule(&completed.iter().collect::<String>())
        })
    })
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

/// The most runs of placeholders [`mixed_readings`] reads every way. A name with more fails
/// closed.
pub(super) const MAX_PLACEHOLDER_RUNS: usize = 6;

/// The most readings [`mixed_readings`] gives one name (six runs of up to two characters each
/// always fit: 5 to the power of 6 is 15,625). A name that would need more fails closed.
pub(super) const MAX_READINGS: usize = 16_384;

/// Every reading of the folded name in which each run of placeholders (characters the fold could
/// not read, side by side) plays one role of its own: kept (swapped letters, for
/// [`could_hide_watched_word`]), removed (inserted marks), read as `.` or read as `-` (a
/// separator), or, for a run of two or more, kept at every shorter length down to one (#1004,
/// review round 1 on PR 1015): a run of two read as one character covers a swapped letter
/// carrying a mark, in either order (`sec\u{13A1}\u{0483}ets.yml` reads `sec?ets.yml`), a run of
/// three read as two covers two letters and a mark, and so on. A shortened run keeps its
/// characters that may imitate a Latin letter first. Two unreadable characters in different
/// runs and roles (`prod\u{2219}se\u{0483}crets.exs`, a separator and a mark) are read together
/// this way. `None` when the name has more than [`MAX_PLACEHOLDER_RUNS`] runs or would need more
/// than [`MAX_READINGS`] readings: it cannot be read every way, so the caller fails closed.
pub(super) fn mixed_readings(folded: &str) -> Option<Vec<String>> {
    // The name as text between runs: `texts[0] run texts[1] run ... texts[n]`.
    let mut texts: Vec<String> = vec![String::new()];
    let mut runs: Vec<Vec<char>> = Vec::new();
    let mut in_run = false;
    for c in folded.chars() {
        let placeholder = c == UNREAD || c == OTHER_SCRIPT;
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
    if runs.len() > MAX_PLACEHOLDER_RUNS {
        return None;
    }
    // Each run's roles: kept whole, removed, `.`, `-`, then kept at each shorter length.
    let roles: Vec<Vec<String>> = runs.iter().map(|run| run_roles(run)).collect();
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

/// The ways [`mixed_readings`] reads one run of placeholders: kept whole, removed, read as `.`,
/// read as `-`, then kept at every shorter length from one less down to one, the placeholders
/// that may imitate a Latin letter ([`UNREAD`]) kept first.
fn run_roles(run: &[char]) -> Vec<String> {
    let mut roles = vec![
        run.iter().collect::<String>(),
        String::new(),
        ".".to_string(),
        "-".to_string(),
    ];
    let mut unread_first: Vec<char> = run.to_vec();
    unread_first.sort_by_key(|c| *c != UNREAD);
    for len in (1..run.len()).rev() {
        roles.push(unread_first[..len].iter().collect());
    }
    roles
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

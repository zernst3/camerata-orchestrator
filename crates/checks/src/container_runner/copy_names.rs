//! How the copy reads a file or folder name before its rules see it (#935).
//!
//! A name is folded to plain lower-case ASCII first, so a secret cannot slip past the rules by
//! its spelling: letter case is ignored, a known look-alike letter (Cyrillic `е`, Greek `ο`, a
//! fullwidth or mathematical letter, an accented letter) is read as the letter it imitates, and
//! characters that show nothing (a zero-width space, a soft hyphen, a combining mark) are
//! dropped. A non-ASCII dot, hyphen or low line is read as `.`, `-` or `_`.
//!
//! A letter the fold does not know cannot be read. It is kept as a placeholder, and
//! [`could_hide_watched_word`] asks whether it could stand for a letter of a watched word, so an
//! unknown look-alike fails closed. A letter of a script with no Latin look-alikes (Chinese,
//! Japanese, Korean, Arabic, Hebrew, the Indic scripts, Thai) only counts beside a letter the
//! rules can read (`t口ken`), so a name written wholly in one of those scripts is copied.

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
];

/// The words a name part must be for the secret rules (`prod-secrets.js`, `secrets/`).
pub(super) const SECRET_WORDS: &[&str] = &["secret", "secrets", "credentials"];

/// The words a name part must be for the key and token rules (`api_key.sh`, `prod.token.js`).
pub(super) const KEY_OR_TOKEN_WORDS: &[&str] =
    &["key", "keys", "token", "tokens", "apikey", "apikeys"];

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

/// The words of a folded name: its parts between `.`, `-` and `_`, empty parts dropped.
pub(super) fn words(folded: &str) -> Vec<&str> {
    folded
        .split(['.', '-', '_'])
        .filter(|w| !w.is_empty())
        .collect()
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

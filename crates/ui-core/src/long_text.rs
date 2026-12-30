//! How a long text from data is shown: its first sentence, and the rest in paragraphs that open
//! and close (navigation plan, walls of text).
//!
//! Display only. The words, their order and their marks stay as they were written: only where a
//! new paragraph or a new item of a list begins is decided here. A text is taken apart at its own
//! markers ("The fault is", "These are correct and not a fault", the sentences on severity, those
//! that name another rule), and into plain paragraphs where it has none.

/// A text with at most this many words, characters and lines is shown whole.
const SHORT_WORDS: usize = 60;
const SHORT_CHARS: usize = 480;
const SHORT_LINES: usize = 6;

/// What a first sentence may take before it is cut at a word.
const LEAD_WORDS: usize = 50;
const LEAD_CHARS: usize = 360;

/// Less than this under a fold isn't worth a press: the text is shown whole.
const REST_WORDS: usize = 12;
const REST_CHARS: usize = 100;

/// A paragraph with this many words takes no further sentence.
const PARAGRAPH_WORDS: usize = 80;

/// A sentence with more words than this and at least [`ITEMS`] parts between semicolons is shown
/// as a list of them.
const LIST_WORDS: usize = 50;
const ITEMS: usize = 3;

/// A paragraph: its text, and the items after it when it is a list.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Paragraph {
    pub text: String,
    pub items: Vec<String>,
}

/// A long text, taken apart for a fold.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Folded {
    /// What shows while it is closed: the first sentence, or its first words.
    pub lead: String,
    pub joint: Joint,
    pub rest: Vec<Paragraph>,
    /// The words of the whole text; `None` where they are not apart by blanks, as in Japanese.
    pub words: Option<usize>,
}

/// What stands between the lead and the rest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Joint {
    /// The end of a sentence: the rest is a paragraph of its own.
    Sentence,
    /// The end of a line inside a sentence: the rest is a paragraph of its own, and the lead says
    /// that it goes on.
    Line,
    /// A space inside a sentence: the rest goes on in the same line.
    Space,
    /// Nothing, inside one long word such as an address.
    Nothing,
}

/// `text` for a fold, `None` where it is short enough to show whole.
pub fn folded(text: &str) -> Option<Folded> {
    let text = &unwrapped(text);
    let words = words_in(text);
    let short = words <= SHORT_WORDS
        && text.chars().count() <= SHORT_CHARS
        && text.lines().count() <= SHORT_LINES;
    if short {
        return None;
    }
    let (lead, rest, joint) = lead_of(text);
    if words_in(rest) < REST_WORDS && rest.chars().count() < REST_CHARS {
        return None;
    }
    Some(Folded {
        lead: lead.to_string(),
        joint,
        rest: paragraphs(rest),
        words: (text.chars().count() <= words * LONGEST_WORD).then_some(words),
    })
}

/// `text` in paragraphs, in full.
pub fn paragraphs(text: &str) -> Vec<Paragraph> {
    let mut out = Vec::new();
    for block in blocks(&unwrapped(text)) {
        // Lines the writer broke stay as they are: a list, the words of a tool, a log.
        if block.contains('\n') {
            out.push(Paragraph {
                text: block.to_string(),
                items: Vec::new(),
            });
        } else {
            out.extend(by_markers(block));
        }
    }
    out
}

/// The words of `text`.
pub fn words_in(text: &str) -> usize {
    text.split_whitespace().count()
}

/// What the button of a closed text says.
pub fn show_all_label(words: Option<usize>) -> String {
    words.map_or_else(
        || "Show all".to_string(),
        |words| format!("Show all {} words", thousands(words)),
    )
}

/// What the button of a closed list says.
pub fn show_all_items_label(items: usize) -> String {
    format!("Show all {}", thousands(items))
}

/// What the button of an open text or list says.
pub const SHOW_LESS: &str = "Show less";

fn thousands(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Fewer words than this say nothing alone ("Note.", "1."): the lead takes the next sentence along.
const LEAD_AT_LEAST: usize = 4;
/// The same for a text without blanks between its words.
const LEAD_CHARS_AT_LEAST: usize = 24;

/// What takes the sentence before it back: "This is safe. Unless the table is public."
const TAKES_BACK: [&str; 5] = ["Unless", "Except", "But", "However", "Only"];

/// The first sentence or line of `text`, what comes after it, and what stands between them.
fn lead_of(text: &str) -> (&str, &str, Joint) {
    let end = lead_ends(text);
    let first = text[..end].trim_end();
    if words_in(first) <= LEAD_WORDS && first.chars().count() <= LEAD_CHARS {
        let joint = if is_ended(first) {
            Joint::Sentence
        } else {
            Joint::Line
        };
        return (first, after_gap(&text[end..]), joint);
    }
    let (mut at, mut words, mut inside) = (0, 0, false);
    for (n, (i, c)) in first.char_indices().enumerate() {
        if c.is_whitespace() {
            if inside {
                words += 1;
                at = i;
            }
            inside = false;
        } else {
            inside = true;
        }
        if words == LEAD_WORDS || n == LEAD_CHARS {
            if at == 0 {
                // One long word, such as an address: cut inside it.
                at = i;
            }
            break;
        }
    }
    let rest = &text[at..];
    let gap = &rest[..rest.len() - rest.trim_start().len()];
    let joint = if gap.contains('\n') {
        Joint::Line
    } else if gap.is_empty() {
        Joint::Nothing
    } else {
        Joint::Space
    };
    (text[..at].trim_end(), after_gap(rest), joint)
}

/// The first end of a sentence or a line that can stand alone.
fn lead_ends(text: &str) -> usize {
    // A block of code at the beginning belongs together.
    let code_ends = text
        .strip_prefix("```")
        .and_then(|code| code.find("```"))
        .map_or(0, |at| at + 2 * "```".len());
    let lines = text.match_indices('\n').map(|(at, _)| at);
    let mut ends: Vec<usize> = sentence_ends(text).chain(lines).collect();
    ends.sort_unstable();
    ends.into_iter()
        .filter(|end| *end >= code_ends)
        .find(|end| {
            let lead = &text[..*end];
            let says_something =
                words_in(lead) >= LEAD_AT_LEAST || lead.chars().count() >= LEAD_CHARS_AT_LEAST;
            says_something && !takes_back(&text[*end..])
        })
        .unwrap_or(text.len())
}

fn takes_back(next: &str) -> bool {
    let next = next.trim_start();
    TAKES_BACK.iter().any(|word| {
        next.strip_prefix(word)
            .is_some_and(|after| !after.starts_with(char::is_alphanumeric))
    })
}

/// Whether `text` ends like a sentence, also inside quotes, brackets or a mark of emphasis.
fn is_ended(text: &str) -> bool {
    text.trim_end_matches(['"', '\'', ')', ']', '*', '_', '\u{201d}', '\u{2019}'])
        .ends_with(['.', '!', '?', '\u{3002}', '\u{ff01}', '\u{ff1f}'])
}

/// `rest` without the blanks or line breaks it begins with. The indent of its first line stays.
fn after_gap(rest: &str) -> &str {
    let gap = rest.len() - rest.trim_start().len();
    let from = rest[..gap].rfind('\n').map_or(gap, |at| at + 1);
    &rest[from..]
}

/// `text` with prose that was wrapped by hand on one line again, so that the window wraps it. Other
/// lines keep their breaks.
fn unwrapped(text: &str) -> String {
    let blocks: Vec<String> = blocks(text)
        .into_iter()
        .map(|block| {
            if is_wrapped_prose(block) {
                block.lines().collect::<Vec<_>>().join(" ")
            } else {
                block.to_string()
            }
        })
        .collect();
    blocks.join("\n\n")
}

/// Whether the lines of `block` are one paragraph wrapped at a width: every line but the last is
/// about full, and none starts like a list, a heading, a table or code.
fn is_wrapped_prose(block: &str) -> bool {
    let lines: Vec<&str> = block.lines().collect();
    let Some((_, full)) = lines.split_last() else {
        return false;
    };
    let wrapped_at = full.iter().map(|l| l.chars().count()).max().unwrap_or(0);
    !full.is_empty()
        && WRAPPED_AT.contains(&wrapped_at)
        && full
            .iter()
            .all(|l| l.chars().count() + LONGEST_WORD >= wrapped_at)
        && lines.iter().all(|l| !starts_like_a_list(l))
}

/// The widths people wrap prose at, and how much shorter a line is when a long word did not fit.
const WRAPPED_AT: std::ops::RangeInclusive<usize> = 60..=125;
const LONGEST_WORD: usize = 40;

fn starts_like_a_list(line: &str) -> bool {
    let digits = line.trim_start_matches(|c: char| c.is_ascii_digit());
    let numbered =
        digits.len() < line.len() && (digits.starts_with(". ") || digits.starts_with(") "));
    numbered
        || line.starts_with([' ', '\t', '|', '#', '>'])
        || ["- ", "* ", "+ ", "```", "\u{2022} "]
            .iter()
            .any(|mark| line.starts_with(mark))
}

/// The blocks between empty lines.
fn blocks(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start: Option<usize> = None;
    let mut end = 0;
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        if line.trim().is_empty() {
            if let Some(from) = start.take() {
                out.push(&text[from..end]);
            }
        } else {
            start.get_or_insert(at);
            end = at + line.trim_end().len();
        }
        at += line.len();
    }
    if let Some(from) = start {
        out.push(&text[from..end]);
    }
    out
}

/// Short forms that are written with a full stop inside a sentence. Those of single letters
/// ("e.g.", "U.S.") are known by that.
const SHORT_FORMS: [&str; 23] = [
    "prof", "st", "no", "nr", "sec", "eq", "vs", "etc", "cf", "approx", "resp", "incl", "excl",
    "inc", "ltd", "co", "corp", "dr", "mr", "mrs", "ms", "fig", "ca",
];

/// Whether the full stop at the end of `text` belongs to a short form or to a number that counts:
/// "1." at the beginning of a line, or after the sentence that ended at `last`.
fn stops_no_sentence(text: &str, last: usize) -> bool {
    let word = text
        .rfind(|c: char| !c.is_alphanumeric())
        .map_or(text, |at| {
            &text[at + text[at..].chars().next().map_or(1, char::len_utf8)..]
        });
    let mut letters = word.chars();
    let single = letters.next().is_some_and(char::is_alphabetic) && letters.next().is_none();
    if single || SHORT_FORMS.contains(&word.to_lowercase().as_str()) {
        return true;
    }
    let before = &text[..text.len() - word.len()];
    let begins =
        before.trim_end().len() <= last || before.trim_end_matches([' ', '\t']).ends_with('\n');
    !word.is_empty() && word.chars().all(|c| c.is_ascii_digit()) && begins
}

/// Whether `text` begins with a number that counts, such as "2. Then".
fn counts(text: &str) -> bool {
    let after = text.trim_start_matches(|c: char| c.is_ascii_digit());
    (1..=2).contains(&(text.len() - after.len())) && after.starts_with(". ")
}

/// A link is looked for within so many characters: a line full of brackets costs no time.
const LINK_CHARS: usize = 500;

/// Where the link that begins at the start of `text` ends: `[words](address)`.
fn link_ends(text: &str) -> Option<usize> {
    let near = text
        .char_indices()
        .nth(LINK_CHARS)
        .map_or(text.len(), |(at, _)| at);
    let line = text[..near].lines().next().unwrap_or_default();
    let words = line.find("](")?;
    if line[1..words].contains('[') {
        return None;
    }
    Some(words + line[words..].find(')')?)
}

/// Where each sentence of `text` ends, but for the last: behind its full stop, outside of code and
/// links.
fn sentence_ends(text: &str) -> impl Iterator<Item = usize> + '_ {
    let mut in_code = false;
    let mut link = 0;
    let mut last = 0;
    let mut chars = text.char_indices();
    std::iter::from_fn(move || {
        for (i, c) in chars.by_ref() {
            if c == '`' {
                in_code = !in_code;
                continue;
            }
            if c == '[' && !in_code && i >= link {
                link = link_ends(&text[i..]).map_or(link, |end| i + end);
            }
            if in_code || i < link || !matches!(c, '.' | '!' | '?') {
                continue;
            }
            if c == '.' && stops_no_sentence(&text[..i], last) {
                continue;
            }
            let end = i + c.len_utf8();
            let after = &text[end..];
            let next = after.trim_start();
            let spaced = next.len() < after.len();
            let starts = next
                .chars()
                .next()
                .is_some_and(|n| n.is_uppercase() || matches!(n, '`' | '"' | '\'' | '('))
                || counts(next);
            if spaced && starts {
                last = end;
                return Some(end);
            }
        }
        None
    })
}

fn sentences(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut from = 0;
    for end in sentence_ends(text) {
        out.push(text[from..end].trim());
        from = end;
    }
    let last = text[from..].trim();
    if !last.is_empty() {
        out.push(last);
    }
    out
}

/// What a sentence of a rule is about, by the words rules use for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum About {
    Fault,
    Correct,
    Severity,
    OtherRule,
    NotDetermined,
}

fn about(sentence: &str) -> Option<About> {
    let starts = |words: &[&str]| words.iter().any(|w| sentence.starts_with(w));
    if starts(&["These are correct", "It is correct", "A legitimate choice"]) {
        return Some(About::Correct);
    }
    if sentence.contains("\"not determined\"") {
        return Some(About::NotDetermined);
    }
    if starts(&[
        "The fault is",
        "The fault has",
        "The one fault",
        "It is the same fault",
    ]) {
        return Some(About::Fault);
    }
    let names_a_rule = pieces(sentence)
        .iter()
        .any(|piece| matches!(piece, Piece::Rule(_)));
    let hands_over = ["belongs to", "belong to", "reported by", "covered by"]
        .iter()
        .any(|w| sentence.contains(w));
    if names_a_rule && hands_over {
        return Some(About::OtherRule);
    }
    let rated = ["critical", "high", "medium", "low"].iter().any(|level| {
        ["It is ", "Severity is ", "Severity: ", "Report it as "]
            .iter()
            .any(|start| {
                sentence
                    .strip_prefix(start)
                    .is_some_and(|s| s.starts_with(level))
            })
    });
    (rated || sentence.starts_with("Severity")).then_some(About::Severity)
}

fn by_markers(block: &str) -> Vec<Paragraph> {
    let mut out: Vec<Paragraph> = Vec::new();
    let mut now: Option<About> = None;
    let mut open = false;
    for sentence in sentences(block) {
        let marker = about(sentence);
        if let Some(list) = as_list(sentence) {
            out.push(list);
            now = marker;
            open = false;
            continue;
        }
        let stays = open
            && (marker.is_none() || marker == now)
            && out
                .last()
                .is_some_and(|p| words_in(&p.text) < PARAGRAPH_WORDS);
        match out.last_mut() {
            Some(last) if stays => {
                last.text.push(' ');
                last.text.push_str(sentence);
            }
            _ => out.push(Paragraph {
                text: sentence.to_string(),
                items: Vec::new(),
            }),
        }
        if marker.is_some() || !stays {
            now = marker;
        }
        open = true;
    }
    out
}

/// A long sentence with parts between semicolons as a list: what stands before the first colon,
/// and the parts.
fn as_list(sentence: &str) -> Option<Paragraph> {
    if words_in(sentence) <= LIST_WORDS {
        return None;
    }
    let (head, body) = match split_outside(sentence, ':').first() {
        Some(&at) if at + 1 < sentence.len() => sentence.split_at(at + 1),
        _ => ("", sentence),
    };
    let mut items = Vec::new();
    let mut from = 0;
    for at in split_outside(body, ';') {
        items.push(body[from..=at].trim().to_string());
        from = at + 1;
    }
    items.push(body[from..].trim().to_string());
    (items.len() >= ITEMS && !head.is_empty()).then(|| Paragraph {
        text: head.trim().to_string(),
        items,
    })
}

/// Where `mark` followed by a space stands outside of code and brackets.
fn split_outside(text: &str, mark: char) -> Vec<usize> {
    let mut out = Vec::new();
    let (mut in_code, mut depth) = (false, 0usize);
    for (i, c) in text.char_indices() {
        match c {
            '`' => in_code = !in_code,
            _ if in_code => {}
            '(' | '[' => depth += 1,
            ')' | ']' => depth = depth.saturating_sub(1),
            _ if c == mark && depth == 0 && text[i + c.len_utf8()..].starts_with(' ') => {
                out.push(i)
            }
            _ => {}
        }
    }
    out
}

/// A piece of a text: words, or the id of a rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Piece {
    Text(String),
    Rule(String),
}

/// `text` with the ids of rules apart, such as `ARCH-NO-PAN-STORAGE-1`: capitals in at least two
/// parts and a number at the end. Whether there is such a rule is the caller's to say.
pub fn pieces(text: &str) -> Vec<Piece> {
    let mut out = Vec::new();
    let mut plain = 0;
    let mut at = 0;
    let is_id = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    while at < text.len() {
        let rest = &text[at..];
        let word = rest.find(|c| !is_id(c)).unwrap_or(rest.len());
        if word == 0 {
            at += rest.chars().next().map_or(1, char::len_utf8);
            continue;
        }
        if is_rule_id(&rest[..word]) {
            if plain < at {
                out.push(Piece::Text(text[plain..at].to_string()));
            }
            out.push(Piece::Rule(rest[..word].to_string()));
            plain = at + word;
        }
        at += word;
    }
    if plain < text.len() {
        out.push(Piece::Text(text[plain..].to_string()));
    }
    out
}

fn is_rule_id(word: &str) -> bool {
    let parts: Vec<&str> = word.split('-').collect();
    let Some((number, names)) = parts.split_last() else {
        return false;
    };
    names.len() >= 2
        && names[0].starts_with(|c: char| c.is_ascii_uppercase())
        && names.iter().all(|p| {
            !p.is_empty()
                && p.chars()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        })
        && !number.is_empty()
        && number.chars().all(|c| c.is_ascii_digit())
}

/// The notes of a run, which come as one line joined with a middle dot.
pub fn notes_of(line: &str) -> Vec<String> {
    line.split(" \u{b7} ").map(str::to_string).collect()
}

/// `text` for a hover: a long one ends after its first sentence and says where the rest is.
pub fn for_hover(text: &str, rest_is: &str) -> String {
    match folded(text) {
        Some(folded) => format!("{}\u{2026} {rest_is}", folded.lead),
        None => text.to_string(),
    }
}

/// How many entries of a list show before the rest is under a press.
pub const LIST_FIRST: usize = 5;

/// How many of `len` entries show while the list is closed. One or two more than the first few
/// aren't worth a press.
pub fn shown_while_closed(len: usize) -> usize {
    if len <= LIST_FIRST + 2 {
        len
    } else {
        LIST_FIRST
    }
}

#[cfg(test)]
#[path = "long_text_tests.rs"]
mod tests;

//! What a quote leaves out between two of its parts on one line.
//!
//! The words of a shortened quote are all in the file, and still it can say what the code does not
//! say: when the gap runs from one call into the next ([`ends_in_gap`]), or when it leaves out the
//! sign that turns the meaning of what follows, a negation or the start of the other branch
//! ([`hides_a_turn`]). Such a quote is held, and a person decides. This goes by the signs of the
//! usual languages, not by a parser, and does not read what stands in a string apart.

/// Whether what the quoted `part` is in ends inside the `gap` after it: at a semicolon, at a bracket
/// that closes what the part opened or stands in, at any brace when the part left nothing open, or
/// where the tag of the part is closed and another one begins.
pub(super) fn ends_in_gap(part: &str, gap: &str) -> bool {
    let quoted = part.chars().fold(0, |open, c| (open + step(c)).max(0));
    let mut open = quoted;
    let closes = gap.chars().any(|c| {
        open += step(c);
        c == ';' || open < quoted || (c == '}' && quoted == 0)
    });
    closes || ends_a_tag(part, gap)
}

/// How far `c` opens or closes a bracket.
fn step(c: char) -> i32 {
    match c {
        '(' | '[' | '{' => 1,
        ')' | ']' | '}' => -1,
        _ => 0,
    }
}

/// Whether one tag ends and another begins in the `gap`: `> <`, or, after a part that ends inside a
/// tag, any `<` behind the end of that tag.
fn ends_a_tag(part: &str, gap: &str) -> bool {
    let mut ends = gap
        .match_indices('>')
        // `=>` and `->` end no tag.
        .filter(|(at, _)| !gap[..*at].ends_with(['=', '-']))
        .map(|(at, _)| gap[at + 1..].trim_start());
    if is_inside_a_tag(part) {
        ends.any(|after| after.contains('<'))
    } else {
        ends.any(|after| after.starts_with('<'))
    }
}

/// Whether `part` ends between `<name` and its `>`. The `<` of a type (`Array<string`) is joined to a
/// word, and the one of a comparison has a blank behind it.
fn is_inside_a_tag(part: &str) -> bool {
    let Some(at) = part.rfind('<') else {
        return false;
    };
    let (before, tag) = (&part[..at], &part[at + 1..]);
    let ends = |(at, _): (usize, &str)| !tag[..at].ends_with(['=', '-']);
    tag.starts_with(char::is_alphabetic)
        && !before.ends_with(|c: char| is_of_a_word(c) || c == ':')
        && !tag.match_indices('>').any(ends)
}

fn is_of_a_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Whether the `gap` leaves out a sign that still turns the meaning of what stands behind it: a
/// negation (`a && !b`, `role !== "admin"`), or the start of the other branch (`: other` after a
/// question, `else`). `part` is the text before the gap: a question that it asks can be answered in
/// the gap. A sign whose reach ends inside the gap (`f(a, !b, c)`) changes nothing.
pub(super) fn hides_a_turn(part: &str, gap: &str) -> bool {
    let text = format!("{part}{gap}");
    let mut depth = 0;
    // How deep the questions, the negations and the other branches stand that are still going on.
    let mut questions: Vec<i32> = Vec::new();
    let mut negations: Vec<i32> = Vec::new();
    let mut branches: Vec<i32> = Vec::new();
    for (at, c) in text.char_indices() {
        let is_left_out = at >= part.len();
        let before = text[..at].chars().next_back().unwrap_or(' ');
        let after = &text[at + c.len_utf8()..];
        depth += step(c);
        for going_on in [&mut questions, &mut negations, &mut branches] {
            going_on.retain(|d| *d <= depth);
        }
        match c {
            ',' | ';' => {
                for going_on in [&mut questions, &mut negations, &mut branches] {
                    going_on.retain(|d| *d < depth);
                }
            }
            '&' | '|' if before == c => negations.retain(|d| *d < depth),
            '?' if asks(before, after) => questions.push(depth),
            ':' if questions.last() == Some(&depth) => {
                questions.pop();
                if is_left_out {
                    branches.push(depth);
                }
            }
            '!' if is_left_out && negates(before, after) => negations.push(depth),
            _ if c.is_alphabetic() && !is_of_a_word(before) => {
                let word = text[at..].split(|c| !is_of_a_word(c)).next();
                match word.unwrap_or_default().to_lowercase().as_str() {
                    "and" | "or" => negations.retain(|d| *d < depth),
                    "not" if is_left_out && !is_not_of_sql(&text[..at], after) => {
                        negations.push(depth);
                    }
                    "unless" if is_left_out => negations.push(depth),
                    "else" if is_left_out => branches.push(depth),
                    _ => {}
                }
            }
            _ => {}
        }
    }
    !negations.is_empty() || !branches.is_empty()
}

/// Whether a `?` between these asks a question with two branches. `a?.b`, `a ?? b`, the mark of a
/// field that may be missing (`name?: string`) and the one that hands an error on do not.
fn asks(before: char, after: &str) -> bool {
    before != '?' && !after.starts_with(['.', '?', ':', ')', ',', ';', '>', ']'])
}

/// Whether a `!` between these negates what follows it. Right behind a word it is the mark of a
/// value that is there (`order!.id`) or of a macro (`vec![]`), unless it is part of `!=`.
fn negates(before: char, after: &str) -> bool {
    after.starts_with('=') || !(is_of_a_word(before) || [')', ']', '<', '#'].contains(&before))
}

/// Whether the `not` between these is part of `not null` or `if not exists`, which say something
/// about the column or the table itself. `after` starts behind the `n`.
fn is_not_of_sql(before: &str, after: &str) -> bool {
    let word = |text: Option<&str>| text.unwrap_or_default().to_lowercase();
    let mut words = after.split(' ').skip(1);
    let next = word(words.next());
    next.trim_end_matches(|c| !is_of_a_word(c)) == "null"
        || (next == "exists" && word(before.trim_end().rsplit(' ').next()) == "if")
}

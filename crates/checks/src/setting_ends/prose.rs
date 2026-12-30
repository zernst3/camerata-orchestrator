//! Whether a word in a program stands in what only a person reads: a comment, a text over many lines
//! or a sentence such as `"Set MAIL_KEY first"`. Such a place uses no setting.

/// Where a comment or a sentence starts and ends, in the order of the file.
pub(super) struct Prose {
    all: Vec<(usize, usize)>,
    /// Those that no program ever gets: a comment, and a text that is a line of its own.
    for_people: Vec<(usize, usize)>,
}

impl Prose {
    /// Whether what stands at `at` is for a person.
    pub(super) fn holds(&self, at: usize) -> bool {
        is_in(&self.all, at)
    }

    /// Whether it is a comment, or a text that the program does nothing with. Another text may be a
    /// command that it runs.
    pub(super) fn is_never_run(&self, at: usize) -> bool {
        is_in(&self.for_people, at)
    }

    pub(super) fn of(text: &str, is_python: bool) -> Self {
        let bytes = text.as_bytes();
        let (mut found, mut for_people) = (Vec::new(), Vec::new());
        let mut at = 0;
        // The depth of `{` in each open `${ .. }` of a text in backticks.
        let mut inside: Vec<usize> = Vec::new();
        while at < bytes.len() {
            let start = at;
            let rest = &bytes[at..];
            let line_end = || {
                let end = rest.iter().position(|b| *b == b'\n');
                end.map_or(bytes.len(), |i| start + i)
            };
            match rest[0] {
                b'#' if is_python => {
                    at = line_end();
                    found.push((start, at));
                    for_people.push((start, at));
                }
                // An address in a text without quotes has the same two signs.
                b'/' if !is_python && rest.starts_with(b"//") && !text[..start].ends_with(':') => {
                    at = line_end();
                    found.push((start, at));
                    for_people.push((start, at));
                }
                b'/' if !is_python && rest.starts_with(b"/*") => {
                    let end = text[start + 2..].find("*/");
                    at = end.map_or(bytes.len(), |i| start + i + 4);
                    found.push((start, at));
                    for_people.push((start, at));
                }
                sign @ (b'"' | b'\'') => {
                    let three = [sign; 3];
                    let is_long = is_python && rest.starts_with(&three);
                    let end = match is_long {
                        true => end_of(bytes, start + 3, &three, true),
                        false => end_of(bytes, start + 1, &[sign], false),
                    };
                    let (from, to) = (start + if is_long { 3 } else { 1 }, end);
                    if bytes[from..to].iter().any(u8::is_ascii_whitespace) {
                        found.push((from, to));
                        if is_long && is_a_line(&text[..start]) {
                            for_people.push((from, to));
                        }
                    }
                    at = (to + if is_long { 3 } else { 1 }).min(bytes.len());
                }
                b'`' if !is_python => at = template(bytes, start + 1, &mut inside, &mut found),
                b'{' if !inside.is_empty() => {
                    *inside.last_mut().expect("one is open") += 1;
                    at += 1;
                }
                b'}' if !inside.is_empty() => {
                    let depth = inside.last_mut().expect("one is open");
                    if *depth == 0 {
                        inside.pop();
                        at = template(bytes, start + 1, &mut inside, &mut found);
                    } else {
                        *depth -= 1;
                        at += 1;
                    }
                }
                _ => at += 1,
            }
        }
        Prose {
            all: found,
            for_people,
        }
    }
}

fn is_in(places: &[(usize, usize)], at: usize) -> bool {
    let next = places.partition_point(|(_, end)| *end <= at);
    places.get(next).is_some_and(|(start, _)| *start <= at)
}

/// Whether a text of many lines behind `before` is a line of its own, as the words about a function
/// are, and no value and no argument.
fn is_a_line(before: &str) -> bool {
    let (above, own) = before.rsplit_once('\n').unwrap_or(("", before));
    let above = above.trim_end();
    let is_for_something = above.ends_with(['(', ',', '=', '[', '{', '\\', '+']);
    own.trim_matches(['r', 'f', 'u', ' ', '\t']).is_empty() && !is_for_something
}

/// Where the text that starts at `from` ends: before `sign`, or at the end of the line when it may
/// not go on in the next one.
fn end_of(bytes: &[u8], from: usize, sign: &[u8], many_lines: bool) -> usize {
    let mut at = from;
    while at < bytes.len() {
        match bytes[at] {
            b'\\' => at += 1,
            b'\n' if !many_lines => return at,
            _ if bytes[at..].starts_with(sign) => return at,
            _ => {}
        }
        at += 1;
    }
    bytes.len()
}

/// The part of a text in backticks from `from` to its end, or to the next `${`.
fn template(
    bytes: &[u8],
    from: usize,
    inside: &mut Vec<usize>,
    found: &mut Vec<(usize, usize)>,
) -> usize {
    let mut at = from;
    while at < bytes.len() {
        let is_open = bytes[at..].starts_with(b"${");
        if is_open || bytes[at] == b'`' {
            break;
        }
        at += if bytes[at] == b'\\' { 2 } else { 1 };
    }
    let end = at.min(bytes.len());
    if bytes[from..end].iter().any(u8::is_ascii_whitespace) {
        found.push((from, end));
    }
    match bytes.get(end) {
        Some(b'$') => {
            inside.push(0);
            end + 2
        }
        Some(_) => end + 1,
        None => end,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The words `A_1`, `A_2`, .. that are for a person.
    fn said(text: &str, is_python: bool) -> Vec<&str> {
        let prose = Prose::of(text, is_python);
        let all = text.match_indices("A_");
        all.filter(|(at, _)| prose.holds(*at))
            .map(|(at, _)| &text[at..at + 3])
            .collect()
    }

    #[test]
    fn comments_and_sentences_of_python() {
        let text = "\"\"\"Set A_1.\n\nor 'A_2'\"\"\"\nx = 'A_3'  # not A_4\ny = f\"no A_5 for {x}\"\nz = \"it's A_6\", A_7, 'A_8,A_9'\nw = 'an \\' A_0' + A_x\n";
        assert_eq!(said(text, true), ["A_1", "A_2", "A_4", "A_5", "A_6", "A_0"]);
    }

    #[test]
    fn comments_and_sentences_of_javascript() {
        let text = "// A_1\n/* A_2\n A_3 */ x = A_4;\ny = `no A_5 for ${z(A_6, { a: `b A_7` })} and A_8`;\nw = 'http://a/A_9' + A_0;\n// don't\nv = A_x;";
        assert_eq!(
            said(text, false),
            ["A_1", "A_2", "A_3", "A_5", "A_7", "A_8"]
        );
    }

    #[test]
    fn text_that_never_ends_stops_somewhere() {
        for text in [
            "'",
            "\"\"\"a",
            "`a ${",
            "`a ${ {",
            "/* a",
            "a 'b\\",
            "`\\",
            "é'é` ${é",
        ] {
            for is_python in [true, false] {
                Prose::of(text, is_python);
            }
        }
    }
}

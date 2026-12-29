//! Lines of the shell: which commands stand in one, and which words each of them has.

/// Endings of files that a step runs.
pub(super) const CODE: [&str; 11] = [
    ".py", ".js", ".mjs", ".cjs", ".ts", ".mts", ".tsx", ".sh", ".rb", ".php", ".pl",
];
/// Words in front of a command that only say how it runs.
const HOW: [&str; 9] = [
    "sudo", "time", "exec", "env", "command", "nohup", "then", "do", "!",
];

/// The line without what stands in `$(..)`, and what stood there. `$((1 + 2))` is a sum.
pub(super) fn inside(line: &str) -> (String, Vec<&str>) {
    let (mut outer, mut found, mut rest) = (String::new(), Vec::new(), line);
    while let Some(start) = rest.find("$(") {
        let behind = &rest[start + 2..];
        let mut open = 1_usize;
        let end = behind.char_indices().find(|(_, sign)| {
            match sign {
                '(' => open += 1,
                ')' => open -= 1,
                _ => {}
            }
            open == 0
        });
        let Some((end, _)) = end else {
            break;
        };
        outer.push_str(&rest[..start]);
        outer.push_str("$VALUE");
        if !behind.starts_with('(') {
            found.push(&behind[..end]);
        }
        rest = &behind[end + 1..];
    }
    outer.push_str(rest);
    (outer, found)
}

/// The commands of one line, each as its words without quotes.
pub(super) fn commands(line: &str) -> Vec<Vec<&str>> {
    let mut found: Vec<Vec<&str>> = vec![Vec::new()];
    let (mut start, mut quote, mut braces) = (0, None, 0_usize);
    // The end of the line ends the last word.
    for (i, sign) in line.char_indices().chain([(line.len(), ' ')]) {
        let is_end = i == line.len();
        match (sign, quote) {
            ('"' | '\'', None) => quote = Some(sign),
            (sign, Some(open)) if sign == open => quote = None,
            ('{', _) => braces += 1,
            ('}', _) => braces = braces.saturating_sub(1),
            (' ' | '\t' | '&' | ';' | '|', _) if is_end || (quote.is_none() && braces == 0) => {
                let word = line[start..i].trim_matches(['"', '\'', '(', ')', ' ']);
                if let (false, Some(last)) = (word.is_empty(), found.last_mut()) {
                    last.push(word);
                }
                start = i + 1;
                if !matches!(sign, ' ' | '\t') {
                    found.push(Vec::new());
                }
            }
            _ => {}
        }
    }
    found.retain(|words| !words.is_empty());
    found
}

/// The words of a command behind settings, `sudo`, and tools that only run another program.
pub(super) fn without_how<'w>(words: &'w [&'w str]) -> &'w [&'w str] {
    let mut words = words;
    loop {
        words = match words {
            [first, rest @ ..]
                if HOW.contains(first) || (first.contains('=') && !first.starts_with('-')) =>
            {
                rest
            }
            ["if", rest @ ..] => rest,
            ["uv" | "poetry" | "pipenv" | "pdm" | "hatch" | "rye", "run", rest @ ..] => {
                // `uv run --with x python a.py`: flags may take a value, so go to the program.
                let program =
                    |w: &&str| w.starts_with("python") || CODE.iter().any(|e| w.ends_with(e));
                let i = rest.iter().position(program).unwrap_or(rest.len());
                return &rest[i..];
            }
            ["npx" | "bunx" | "pnpx" | "vx", rest @ ..] => rest,
            ["doppler" | "op" | "infisical" | "mise", "run" | "exec" | "x", rest @ ..]
                if rest.contains(&"--") =>
            {
                let i = rest.iter().position(|w| *w == "--").unwrap_or(0);
                &rest[i + 1..]
            }
            _ => return words,
        };
    }
}

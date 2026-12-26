//! Whether a bare word on a line is a variable.
//!
//! In a programming language it is, because a text must be quoted there. In YAML, a shell script,
//! an env or ini file, and wherever nobody knows the kind of the file, the word is the value
//! itself. So it is in a text of several lines inside code: a compose file in a template literal,
//! a start script in a Terraform heredoc.

/// Extensions of files in which a bare word on the right side is a variable (in Terraform a
/// reference), and what a text of several lines opens with there.
const LANGUAGES: &[(&[&str], &[&str])] = &[
    (
        &["js", "jsx", "mjs", "cjs", "ts", "tsx", "mts", "cts", "go"],
        &["`"],
    ),
    (&["vue", "svelte", "astro"], &["`", "<!--"]),
    (
        &[
            "py", "pyi", "java", "kt", "kts", "scala", "groovy", "gradle", "swift", "dart", "cs",
            "fs", "ex", "exs",
        ],
        &["\"\"\"", "'''"],
    ),
    (&["rb", "php", "tf", "hcl"], &["<<"]),
    (&["rs"], &["r#\""]),
    (
        &["c", "h", "cc", "cpp", "cxx", "hpp", "m", "mm", "lua"],
        &[],
    ),
];

/// Reads a file from its top, line by line, for the places asked about in order.
pub(crate) struct Language<'a> {
    text: &'a str,
    /// What opens a text of several lines; `None` when the file has no variables or nobody knows.
    openers: Option<&'static [&'static str]>,
    /// The start of the first line not read yet.
    read_to: usize,
    /// What closes the text or the comment that is open at `read_to`.
    closer: Option<String>,
}

impl<'a> Language<'a> {
    pub(crate) fn of(text: &'a str, path: Option<&str>) -> Self {
        let extension = path
            .and_then(|p| p.rsplit(['/', '\\']).next())
            .and_then(|name| name.rsplit_once('.'))
            .map(|(_, extension)| extension.to_ascii_lowercase());
        let openers = extension.and_then(|extension| {
            LANGUAGES
                .iter()
                .find(|(extensions, _)| extensions.contains(&extension.as_str()))
                .map(|(_, openers)| *openers)
        });
        Self {
            text,
            openers,
            read_to: 0,
            closer: None,
        }
    }

    /// Whether a bare word on the line that starts at `line_start` is a variable. The places asked
    /// about must come in order.
    pub(crate) fn bare_word_is_variable(&mut self, line_start: usize) -> bool {
        let Some(openers) = self.openers else {
            return false;
        };
        while self.read_to < line_start {
            let rest = &self.text[self.read_to..];
            let len = rest.find('\n').map_or(rest.len(), |i| i + 1);
            self.read_line(&rest[..len], openers);
            self.read_to += len;
        }
        self.closer.is_none()
    }

    fn read_line(&mut self, line: &str, openers: &[&str]) {
        let trimmed = line.trim();
        let mut rest = trimmed;
        loop {
            if let Some(closer) = &self.closer {
                let Some(at) = rest.find(closer.as_str()) else {
                    return;
                };
                rest = &rest[at + closer.len()..];
                self.closer = None;
                continue;
            }
            if trimmed.starts_with("//") {
                return;
            }
            if rest.starts_with("/*") {
                self.closer = Some("*/".to_string());
                rest = &rest[2..];
                continue;
            }
            let first = openers
                .iter()
                .filter_map(|opener| rest.find(opener).map(|at| (at, *opener)))
                .min();
            let Some((at, opener)) = first else {
                return;
            };
            rest = &rest[at + opener.len()..];
            self.closer = match opener {
                // The word it ends with stands on a line of its own further down.
                "<<" => {
                    self.closer = heredoc_word(rest);
                    if self.closer.is_some() {
                        return;
                    }
                    None
                }
                "r#\"" => Some("\"#".to_string()),
                "<!--" => Some("-->".to_string()),
                quote => Some(quote.to_string()),
            };
        }
    }
}

/// `EOT` in `<<EOT`, `<<-EOT`, `<<~EOT`, `<<<'EOT'`.
fn heredoc_word(after: &str) -> Option<String> {
    let word: String = after
        .trim_start_matches(['<', '-', '~', '"', '\''])
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect();
    word.starts_with(|c: char| c.is_ascii_uppercase())
        .then_some(word)
}

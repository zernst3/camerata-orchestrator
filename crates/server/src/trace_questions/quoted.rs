//! The code of a file without its comments. A comment says what somebody thinks the code does, and
//! may be written to talk a reader round: it proves nothing.

/// The lines of `text`, each without what is a comment on it.
///
/// A sign inside a string (`"http://"`, `'src/**/*.ts'`) opens no comment: `//` and `#` count at the
/// start of a line and behind a space, `/*` too. Where this errs, code reads as a comment and a
/// question stays open.
pub(super) fn without_comments(text: &str) -> Vec<&str> {
    let mut is_open = false;
    text.lines()
        .map(|line| {
            let mut line = line;
            if is_open {
                let Some((_, rest)) = line.split_once("*/") else {
                    return "";
                };
                is_open = false;
                line = rest;
            }
            // Comments that end on their own line at its start: `/* a */ code`.
            while let Some((_, rest)) = line
                .trim_start()
                .strip_prefix("/*")
                .and_then(|rest| rest.split_once("*/"))
            {
                line = rest;
            }
            if crate::name_links::is_comment(line) {
                is_open = line.trim_start().starts_with("/*");
                return "";
            }
            let start = [
                " //", "\t//", " # ", "\t# ", " /*", ";//", "{//", ";/*", "{/*",
            ]
            .iter()
            .filter_map(|sign| line.find(sign))
            .min();
            let Some(start) = start else {
                return line;
            };
            let comment = line[start + 1..].trim_start();
            is_open = comment.starts_with("/*") && !comment.contains("*/");
            &line[..=start]
        })
        .collect()
}

/// Code with every run of spaces and line ends as one space, so that a quote may be laid out in
/// its own way.
pub(super) fn squeezed(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::without_comments;

    #[test]
    fn comments_go_and_code_stays() {
        let text = "// all\na(); // tail\n/* one\nchecked(x)\n*/ b();\nfetch(\"http://x/y\");\n\
                    glob('src/**/*.ts');\n/** doc */ c();\nd(); /* two\nstill */\ne();\n# py\n";
        let left: Vec<&str> = without_comments(text).iter().map(|l| l.trim()).collect();
        assert_eq!(
            left,
            [
                "",
                "a();",
                "",
                "",
                "b();",
                "fetch(\"http://x/y\");",
                "glob('src/**/*.ts');",
                "c();",
                "d();",
                "",
                "e();",
                ""
            ]
        );
    }
}

//! Orders of `psql` between the statements of a file. Each ends with its line, and the statement
//! below it is one like any other.

/// A file without its orders. Every line stays where it was.
#[derive(Debug, Default)]
pub(super) struct Plain {
    pub(super) text: String,
    /// The lines that run only when a condition of `\if` holds, counted from 0.
    pub(super) sometimes: Vec<usize>,
    /// Other files that it reads, with the line.
    pub(super) files: Vec<(usize, String)>,
    /// Queries whose answer is run as statements (`\gexec`), with the line.
    pub(super) built: Vec<(usize, String)>,
}

/// `None` for a file without such an order.
pub(super) fn without_orders(text: &str) -> Option<Plain> {
    if !text.contains('\\') {
        return None;
    }
    let mut found = Plain::default();
    let mut has_some = false;
    let mut depth = 0usize;
    // Where the statement began that is not at its end yet.
    let mut begins = 0;
    for (at, line) in text.split_inclusive('\n').enumerate() {
        let bare = line.trim();
        let order = bare.strip_prefix('\\').filter(|rest| is_order(rest));
        if let Some(order) = order {
            has_some = true;
            let mut words = order.split_whitespace();
            let name = words.next().unwrap_or_default();
            let rest = words.collect::<Vec<_>>().join(" ");
            match name {
                "if" => depth += 1,
                "endif" => depth = depth.saturating_sub(1),
                "i" | "ir" | "include" | "include_relative" => {
                    let file = rest.trim_matches(['\'', '"', ';']).to_string();
                    found.files.push((at, file));
                }
                _ => {}
            }
            let is_end = name.starts_with('g') || name.starts_with("crosstabview");
            if is_end {
                if name == "gexec" {
                    let query = found.text[begins..].to_string();
                    found.built.push((at, query));
                }
                found.text.push(';');
                begins = found.text.len();
            }
            found.text.push_str(ends(line));
            continue;
        }
        if depth > 0 {
            found.sometimes.push(at);
        }
        // `select ... \gexec`
        let end = line.rfind("\\g").filter(|at| {
            let word = line[at + 1..].split_whitespace().next();
            matches!(word, Some("g" | "gx" | "gset" | "gdesc" | "gexec"))
        });
        match end {
            Some(end) => {
                has_some = true;
                found.text.push_str(&line[..end]);
                if line[end..].starts_with("\\gexec") {
                    let query = found.text[begins..].to_string();
                    found.built.push((at, query));
                }
                found.text.push(';');
                found.text.push_str(ends(line));
                begins = found.text.len();
            }
            None => {
                found.text.push_str(line);
                if bare.ends_with(';') {
                    begins = found.text.len();
                }
            }
        }
    }
    has_some.then_some(found)
}

/// `\.` ends the rows of a `copy` and is none.
fn is_order(rest: &str) -> bool {
    rest.starts_with(|c: char| c.is_ascii_alphabetic() || matches!(c, '!' | '?'))
}

fn ends(line: &str) -> &str {
    if line.ends_with('\n') {
        "\n"
    } else {
        ""
    }
}

#[cfg(test)]
mod tests {
    use super::without_orders;

    #[test]
    fn an_order_goes_with_its_line_and_nothing_else() {
        let text = "\\restrict abc\ncreate table a (id int);\n\\if :x\ndrop table a;\n\\endif\n\\ir b.sql\n";
        let plain = without_orders(text).expect("orders");
        assert_eq!(
            plain.text,
            "\ncreate table a (id int);\n\ndrop table a;\n\n\n"
        );
        assert_eq!(plain.sometimes, [3]);
        assert_eq!(plain.files, [(5, "b.sql".to_string())]);
    }

    #[test]
    fn a_query_whose_answer_is_run_ends_there() {
        let plain = without_orders("select 1;\nselect 'x'\n\\gexec\nselect 2;").expect("orders");
        assert_eq!(plain.text, "select 1;\nselect 'x'\n;\nselect 2;");
        assert_eq!(plain.built, [(2, "select 'x'\n".to_string())]);
        assert!(without_orders("select 'a\\_b';\n\\.\n").is_none());
    }
}

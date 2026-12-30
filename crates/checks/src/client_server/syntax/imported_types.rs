//! `import("./x").Row["id"]` as a type, which the grammar does not know.
//!
//! It ends the type at the bracket and takes what follows for code, so half a file can be lost to
//! one of them. The parser gets a name of the same length in its place: every other byte keeps its
//! position, and nothing here reads such a type.

use std::borrow::Cow;

const IMPORT: &str = "import(";

/// The text the parser reads instead of `source`.
pub(super) fn covered(source: &str) -> Cow<'_, str> {
    let mut shown = String::new();
    let mut from = 0;
    while let Some(found) = source[from..].find(IMPORT) {
        let start = from + found;
        let after = start + IMPORT.len();
        let end = is_a_type(&source[..start]).then(|| end_of(&source[after..]));
        match end.flatten() {
            Some(length) => {
                shown.push_str(&source[from..start]);
                shown.extend(std::iter::repeat_n('_', after + length - start));
                from = after + length;
            }
            None => {
                shown.push_str(&source[from..after]);
                from = after;
            }
        }
    }
    if from == 0 {
        return Cow::Borrowed(source);
    }
    shown.push_str(&source[from..]);
    Cow::Owned(shown)
}

/// Whether a type may follow this text, and no value.
fn is_a_type(before: &str) -> bool {
    let before = before.trim_end();
    before.ends_with([':', '<', '|', '&', ','])
        || ["typeof", " as", "satisfies", "extends", "keyof", "=>"]
            .iter()
            .any(|word| before.ends_with(word))
        || is_after_type_name(before)
}

/// `type Row =`.
fn is_after_type_name(before: &str) -> bool {
    let line = before.lines().next_back().unwrap_or_default().trim_start();
    let line = line.strip_prefix("export ").unwrap_or(line);
    line.starts_with("type ") && line.ends_with('=')
}

/// Where `"./x").Row["id"]` ends, when the text begins with that much.
fn end_of(text: &str) -> Option<usize> {
    let rest = after_text(text)?.strip_prefix(')')?;
    let mut rest = rest;
    let mut has_part = false;
    loop {
        if let Some(inner) = rest.strip_prefix('.') {
            let end = inner.find(|c: char| !c.is_alphanumeric() && c != '_' && c != '$');
            let end = end.filter(|end| *end > 0)?;
            rest = &inner[end..];
        } else if let Some(inner) = rest.strip_prefix('[').and_then(after_text) {
            rest = inner.strip_prefix(']')?;
            has_part = true;
        } else {
            return has_part.then_some(text.len() - rest.len());
        }
    }
}

/// What follows a text in quotes on one line.
fn after_text(text: &str) -> Option<&str> {
    let quote = text.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    let inner = &text[1..];
    let end = inner.find([quote, '\n', '\\'])?;
    inner[end..].strip_prefix(quote)
}

#[cfg(test)]
mod tests {
    use super::covered;

    #[test]
    fn only_the_type_is_covered() {
        let source = "type D = {\n  read: import('./é').All['state'];\n  next: (a: { b:\n | X; }) => void;\n};";
        let shown = covered(source);
        assert_eq!(shown.len(), source.len());
        assert!(!shown.contains("import"));
        assert_eq!(shown.find("next"), source.find("next"));
        for kept in [
            "const all = await import('./x');",
            "const all = import('./x').rows['id'];",
            "let row: import('./x').Row;",
            "let row: import(name).Row['id'];",
            "let row: import('./x",
        ] {
            assert_eq!(covered(kept), kept);
        }
        assert!(!covered("type Row = import(\"./x\").A[\"b\"][\"c\"][];").contains("import"));
    }

    #[test]
    fn the_file_is_whole() {
        let source = "type D = A & {\n  read: import('./x').All['state'];\n  put: (o: {\n    kind:\n      | typeof ONE\n      | typeof TWO;\n  }) => void;\n};\nexport function run() { return 1; }\n";
        let module = super::super::module::Module::read("a.ts", source).unwrap();
        assert!(!module.tree.lacks_code());
    }
}

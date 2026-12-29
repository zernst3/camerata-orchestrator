//! Correct code that the parser takes for damaged, written so that it can be read.
//!
//! One such place makes the whole file count as not read, and then every name in it may be an end.
//! What is put in its place is as long, so every place stays where it is.

/// The text in a form that can be read, or `None` when nothing has to change.
pub(in crate::message_ends) fn readable(path: &str, text: &str) -> Option<String> {
    let mut found: Option<String> = None;
    let mut put = |at: usize, len: usize, with: &str| {
        let all = found.get_or_insert_with(|| text.to_string());
        all.replace_range(at..at + len, &format!("{with:<len$}"));
    };
    let is_typed = [".ts", ".tsx", ".mts", ".cts"];
    if is_typed.iter().any(|end| path.ends_with(end)) {
        // `export type * from "./a"`
        for (at, all) in text.match_indices("export type *") {
            put(at, all.len(), "export      *");
        }
        // `import("./a").Item[]`, where a type stands.
        for (at, _) in text.match_indices("import(") {
            if let Some(len) = before_the_type(&text[at..]) {
                put(at, len, "");
            }
        }
        // `accessor name = 1` in a class
        for (at, word) in text.match_indices("accessor ") {
            let line = text[..at].rsplit('\n').next().unwrap_or_default();
            let is_field = line.split_whitespace().all(is_modifier);
            let after = text[at + word.len()..].trim_start();
            if is_field && after.starts_with(|c: char| c.is_alphabetic() || c == '_' || c == '#') {
                put(at, word.len(), "");
            }
        }
    }
    // `<b>Terms & Conditions</b>`
    if [".tsx", ".jsx", ".js"]
        .iter()
        .any(|end| path.ends_with(end))
        && text.contains("</")
    {
        for (at, _) in text.match_indices(" & ") {
            if is_text_of_a_page(text, at) {
                put(at, 3, " + ");
            }
        }
    }
    found
}

/// How much of `import("./a").Item` stands before the name of the type.
fn before_the_type(text: &str) -> Option<usize> {
    let inside = &text["import(".len()..];
    let quote = inside.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    let (from, rest) = inside[1..].split_once(quote)?;
    let name = rest.strip_prefix(").")?;
    let is_type = name.starts_with(|c: char| c.is_ascii_uppercase()) && !from.contains('\n');
    is_type.then(|| text.len() - name.len())
}

fn is_modifier(word: &str) -> bool {
    let known = [
        "static",
        "public",
        "private",
        "protected",
        "override",
        "readonly",
        "declare",
    ];
    known.contains(&word) || word.starts_with('@')
}

/// Whether the place is in the text between two tags: only words stand between it and the tag
/// before it, and between it and the tag after it.
fn is_text_of_a_page(text: &str, at: usize) -> bool {
    let is_word = |c: char| c.is_alphanumeric() || c.is_whitespace() || ",.'’!?-&;/".contains(c);
    let before = text[..at].trim_end_matches(is_word);
    let after = text[at + 3..].trim_start_matches(is_word);
    let Some(tag) = before.strip_suffix('>') else {
        // `{count} & more</b>`. A type or a sum has no closing tag behind it.
        return before.ends_with('}') && after.starts_with("</");
    };
    // `Array<A> & B` is a type, and `=>` starts code.
    let is_end_of_a_tag = !tag.ends_with('=')
        && tag.rfind('<').is_some_and(|start| {
            let name = &tag[start + 1..];
            let before = tag[..start].chars().next_back();
            let is_tag = name.starts_with(|c: char| c.is_alphabetic() || c == '/' || c == '>');
            (is_tag || name.is_empty()) && !before.is_some_and(|c| c.is_alphanumeric())
        });
    is_end_of_a_tag && (after.starts_with("</") || after.starts_with('<') || after.starts_with('{'))
}

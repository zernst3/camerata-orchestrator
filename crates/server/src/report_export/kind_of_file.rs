//! The advice of a rule speaks of code. This puts it in step with a place that is no code: a page of
//! notes, a file of settings.

use super::fix_fit::sentences;

/// `text` for a place that is no code: "change the code at BILLING_NOTES.md to read it from there"
/// makes no sense for a page of notes, and a settings file is not "the code at" anything.
pub(super) fn for_the_kind_of_file(path: &str, text: &str) -> String {
    let what = match kind_of(path) {
        Kind::Code => return text.to_string(),
        Kind::Text => "a text file",
        Kind::Values => "a file of settings",
        Kind::Settings => return text.replace(&format!("the code at {path}"), path),
    };
    sentences_with_paragraphs(text, |sentence| {
        if !sentence.contains(path) {
            return sentence.to_string();
        }
        if sentence.contains("read it from there") {
            return format!(
                "Take the value out of {path}, which is {what} and no code. The code that uses the \
                 value reads it from its new place."
            );
        }
        sentence
            .replace(
                &format!("the code at {path}"),
                &format!("the text at {path}"),
            )
            .replace(
                &format!("the code in {path}"),
                &format!("the text in {path}"),
            )
    })
}

fn sentences_with_paragraphs(text: &str, each: impl Fn(&str) -> String) -> String {
    text.split("\n\n")
        .map(|p| {
            sentences(p)
                .into_iter()
                .map(&each)
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

enum Kind {
    Code,
    /// Written for people.
    Text,
    /// Names and values and nothing else (`.env`).
    Values,
    /// A settings file, which can read a value from elsewhere.
    Settings,
}

fn kind_of(path: &str) -> Kind {
    let file = path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase();
    if file == ".env" || file.starts_with(".env.") || file.ends_with(".env") {
        return Kind::Values;
    }
    match file.rsplit_once('.').map_or("", |(_, ext)| ext) {
        "md" | "mdx" | "markdown" | "txt" | "rst" | "adoc" | "log" | "csv" => Kind::Text,
        "json" | "yml" | "yaml" | "toml" | "ini" | "cfg" | "conf" | "properties" | "xml" => {
            Kind::Settings
        }
        "" if ["readme", "license", "changelog", "notes", "todo"].contains(&file.as_str()) => {
            Kind::Text
        }
        _ => Kind::Code,
    }
}

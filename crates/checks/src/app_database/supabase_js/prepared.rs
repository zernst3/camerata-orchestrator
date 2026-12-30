//! The files of a repository in a form that the parser of JavaScript and TypeScript reads.
//!
//! The script parts of a Vue, Svelte or Astro file are code like any other: they are read under a
//! name of their own (`Orders.vue.ts`), with everything else blank, so that every line keeps its
//! number. In JSX a lone `&` in a text ("Save & close") is allowed, and the grammar takes it for
//! damage. It is blanked out where the grammar trips over it, and nowhere else.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use camerata_api_types::app_database::RepoDatabase;

use super::other_places::asks_in_text;
use crate::app_database::aliases;
use crate::app_database::tag_types::without_tag_types;
use crate::app_database::WORKSPACE;
use crate::client_server::syntax::module::Module;
use crate::client_server::syntax::{in_parallel, is_ecma};
use crate::model_calls::skipped;

type Files = [(String, String)];

/// Files that hold their code in parts.
const WITH_PARTS: &[&str] = &[".vue", ".svelte", ".astro"];

pub(super) struct Prepared<'f> {
    /// What the parser gets.
    pub(super) files: Cow<'f, Files>,
    /// The file whose script stands under a name of its own.
    of: BTreeMap<String, &'f str>,
    /// What such a file holds beside its scripts.
    beside: BTreeMap<&'f str, String>,
}

impl<'f> Prepared<'f> {
    pub(super) fn new(files: &'f Files) -> Self {
        let paths: BTreeSet<&str> = files.iter().map(|(path, _)| path.as_str()).collect();
        let mut found = Prepared {
            files: Cow::Borrowed(files),
            of: BTreeMap::new(),
            beside: BTreeMap::new(),
        };
        let own = files.iter().filter(|(path, _)| !skipped(path));
        let mut more = Vec::new();
        for (path, text) in own.clone() {
            if !WITH_PARTS.iter().any(|end| path.ends_with(end)) {
                continue;
            }
            let Some(parts) = Parts::read(path, text) else {
                continue;
            };
            let name = format!("{path}{}", parts.end);
            if !paths.contains(name.as_str()) {
                found.of.insert(name.clone(), path);
                found.beside.insert(path, parts.beside);
                more.push((name, parts.code));
            }
        }
        let trips: Vec<&(String, String)> = own.filter(|(p, t)| may_trip(p, t)).collect();
        let whole = in_parallel(&trips, |(path, text)| without_signs(path, text));
        let whole: BTreeMap<&str, String> = trips
            .iter()
            .zip(whole)
            .filter_map(|((path, _), text)| Some((path.as_str(), text?)))
            .collect();
        let settings = aliases::added(files);
        if more.is_empty() && whole.is_empty() && settings.is_empty() {
            return found;
        }
        // Of the other files the parser takes the names and what the settings say.
        let is_read =
            |path: &str| is_ecma(path) || path.ends_with(".json") || path.ends_with(WORKSPACE);
        let is_new = |path: &str| settings.iter().any(|(own, _)| own == path);
        let read = files
            .iter()
            .filter(|(path, _)| is_read(path) && !is_new(path));
        more.extend(read.map(|(path, text)| {
            let text = whole.get(path.as_str()).unwrap_or(text);
            (path.clone(), text.clone())
        }));
        more.extend(settings);
        found.files = Cow::Owned(more);
        found
    }

    /// The part of a file that the parser does not get.
    pub(super) fn beside<'a>(&'a self, path: &str, text: &'a str) -> &'a str {
        self.beside.get(path).map_or(text, String::as_str)
    }

    /// The name that a file has in the repository.
    pub(super) fn name_of(&self, name: String) -> String {
        let own = self.of.iter().find(|(own, _)| **own == name);
        own.map_or(name, |(_, path)| path.to_string())
    }

    /// Give every place the name that its file has in the repository.
    pub(super) fn name_back(&self, found: &mut RepoDatabase) {
        if self.of.is_empty() {
            return;
        }
        // A reason may name a file as well.
        for reason in found.queries.iter_mut().flat_map(|q| &mut q.open) {
            for (name, path) in &self.of {
                if reason.contains(name.as_str()) {
                    *reason = reason.replace(name.as_str(), path);
                }
            }
        }
        let queries = found.queries.iter_mut().map(|q| &mut q.place);
        let not_read = found.queries_not_read.iter_mut().map(|n| &mut n.place);
        for place in queries.chain(not_read) {
            if let Some(path) = self.of.get(&place.path) {
                place.path = (*path).to_string();
            }
        }
    }
}

/// The two halves of a file with scripts, each with the lines of the whole.
struct Parts {
    code: String,
    beside: String,
    /// What the name of the script ends with.
    end: &'static str,
}

impl Parts {
    /// `None` when the file has no script of its own.
    fn read(path: &str, text: &str) -> Option<Self> {
        let mut scripts = Vec::new();
        let mut is_tsx = false;
        let mut from = 0;
        if path.ends_with(".astro") && text.trim_start().starts_with("---") {
            let start = text.find("---")? + 3;
            let end = start + text[start..].find("\n---")?;
            scripts.push(start..end);
            from = end;
        }
        let lower = text.to_ascii_lowercase();
        while let Some(at) = lower[from..].find("<script").map(|at| at + from) {
            let start = at + lower[at..].find('>')? + 1;
            let end = start + lower[start..].find("</script")?;
            let tag = &lower[at..start];
            is_tsx |= tag.contains("tsx") || tag.contains("jsx");
            // `<script type="application/ld+json">`, `<script src="..." />`
            let is_code = !(tag.contains("json") || tag.contains("template"));
            if is_code && !tag.ends_with("/>") {
                scripts.push(start..end);
            }
            from = end;
        }
        if scripts.is_empty() {
            return None;
        }
        let (mut code, mut beside) = (String::new(), String::new());
        let mut last = 0;
        for script in scripts {
            let before = &text[last..script.start];
            let inside = &text[script.clone()];
            beside.push_str(before);
            code.push_str(&only_lines(before));
            code.push_str(inside);
            beside.push_str(&only_lines(inside));
            // Two scripts on one line are still two.
            code.push(';');
            last = script.end;
        }
        beside.push_str(&text[last..]);
        Some(Parts {
            code,
            beside,
            end: if is_tsx { ".tsx" } else { ".ts" },
        })
    }
}

fn only_lines(text: &str) -> String {
    text.chars().filter(|c| *c == '\n').collect()
}

/// Whether the file asks for something and holds a lone `&` where JSX may stand, or a tag with a
/// type.
fn may_trip(path: &str, text: &str) -> bool {
    let has_jsx = [".tsx", ".jsx", ".js"].iter().any(|e| path.ends_with(e));
    let has_type = is_ecma(path) && text.contains(">`");
    (has_type || has_jsx && text.contains('&')) && asks_in_text(text)
}

/// The text with a blank for each lone `&` that the grammar takes for damage, and for the types of
/// tags. `None` when that does not make the file whole.
fn without_signs(path: &str, text: &str) -> Option<String> {
    let typed = without_tag_types(text);
    let mut whole = typed.unwrap_or_else(|| text.to_string());
    let read = whole.clone();
    let module = Module::read(path, &read)?;
    let tree = &module.tree;
    for at in tree.damage() {
        let is_in_a_text = matches!(tree.kind(tree.parent(at)), "jsx_element" | "jsx_fragment");
        if is_in_a_text && tree.text(at).starts_with('&') {
            let (start, _) = tree.span(at);
            whole.replace_range(start..=start, " ");
        }
    }
    if whole == text {
        return None;
    }
    let is_whole = !Module::read(path, &whole)?.tree.damaged();
    is_whole.then_some(whole)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parts(path: &str, text: &str) -> Parts {
        Parts::read(path, text).expect("it has a script")
    }

    #[test]
    fn each_part_keeps_the_lines_of_the_file() {
        let text = "<template>\n  <a @click=\"db.from('a')\" />\n</template>\n<script setup lang=\"ts\">\nconst a = 1;\n</script>\n<style>x</style>\n";
        let found = parts("a.vue", text);
        assert_eq!(found.code.lines().nth(4), Some("const a = 1;"));
        assert!(!found.code.contains("click") && !found.beside.contains("const a"));
        assert_eq!(found.beside.lines().nth(6), Some("<style>x</style>"));
        assert_eq!(found.beside.lines().nth(1), text.lines().nth(1));
    }

    #[test]
    fn an_astro_file_begins_with_its_code() {
        let found = parts(
            "a.astro",
            "---\nconst a = 1;\n---\n<p>text</p>\n<script>b()</script>",
        );
        assert_eq!(found.code, "\nconst a = 1;;\n\n\nb();");
        assert!(found.beside.contains("<p>text</p>"));
        assert!(Parts::read("a.svelte", "<p>no code</p>").is_none());
        let data = "<script type=\"application/ld+json\">{}</script>";
        assert!(Parts::read("a.vue", data).is_none());
    }

    #[test]
    fn only_a_sign_in_a_text_of_jsx_goes() {
        let text = "type C = A & B;\nexport const P = () => { db.from('a').select('id'); return <b>Save & close</b>; };";
        let whole = without_signs("a.tsx", text).expect("the text of JSX is damage");
        assert!(whole.contains("A & B") && whole.contains("Save   close"));
        assert_eq!(whole.len(), text.len());
        assert!(
            without_signs("a.tsx", "const a = b & c;").is_none(),
            "it is whole"
        );
        assert!(
            without_signs("a.tsx", "const a = ( & ;").is_none(),
            "it stays damaged"
        );
    }
}

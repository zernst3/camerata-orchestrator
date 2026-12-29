//! What code that isn't read may reach: a file type or a folder that isn't read, or another
//! repository that uses a package of this one. Such code must name what it uses, so a name it
//! nowhere mentions is out of its reach. What it does with a name it does mention is not known.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::client_server::syntax::module::is_function;
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{At, Program};
use crate::client_server::Place;

/// Names one thing may have. Past them it counts as reached.
const MAX_NAMES: usize = 60;
/// Functions a thing is handed out of.
const MAX_FUNCTIONS: usize = 6;
/// Languages that can't call a function of JavaScript.
const OTHER_LANGUAGES: &[&str] = &[
    ".py", ".go", ".java", ".kt", ".rs", ".cs", ".c", ".cpp", ".h", ".swift", ".dart", ".sql",
    ".sh",
];

/// The place of a name in code that isn't read.
#[derive(Debug, Clone)]
pub(super) struct Mention {
    pub(super) repo: String,
    pub(super) place: Place,
}

/// A text of code that is not read or belongs to another repository.
#[derive(Debug, Clone, Copy)]
pub(super) struct Unread<'p> {
    pub(super) repo: &'p str,
    pub(super) path: &'p str,
    pub(super) text: &'p str,
}

/// Every word and every file name in the code that isn't read, with its first place.
#[derive(Debug, Default)]
pub(super) struct Elsewhere<'p> {
    files: Vec<Unread<'p>>,
    words: HashMap<&'p str, (usize, usize)>,
    /// The same of markup that calls nothing a connection has: `v-if="socket.connected"`.
    in_pages: HashMap<&'p str, (usize, usize)>,
    /// The same of code that may use a plain web socket.
    of_sockets: HashMap<&'p str, (usize, usize)>,
    /// The files and folders in paths: `lib` and `live` in `"../lib/live.ts"`.
    paths: HashMap<&'p str, (usize, usize)>,
    /// The files that are read.
    read: Vec<&'p str>,
}

/// The names under which something can be used outside the place it is made in.
#[derive(Debug, Default)]
struct Names {
    names: BTreeSet<String>,
    /// Whoever imports the file gives it a name.
    by_file: bool,
}

impl<'p> Elsewhere<'p> {
    pub(super) fn new(unread: Vec<Unread<'p>>, read: Vec<&'p str>) -> Self {
        let mut found = Elsewhere {
            files: unread,
            read,
            ..Elsewhere::default()
        };
        found
            .files
            .retain(|f| !OTHER_LANGUAGES.iter().any(|end| f.path.ends_with(end)));
        for (file, unread) in found.files.iter().enumerate() {
            let words_in_file = match is_quiet_markup(unread) {
                true => &mut found.in_pages,
                false => &mut found.words,
            };
            let signs = [".send(", "onmessage", "\"message\"", "'message'"];
            let has_sockets = signs.iter().any(|sign| unread.text.contains(sign));
            for (at, run) in runs(unread.text) {
                if run.contains('/') {
                    for name in run.split('/').map(stem) {
                        found.paths.entry(name).or_insert((file, at));
                    }
                } else {
                    for (from, word) in words(run) {
                        words_in_file.entry(word).or_insert((file, at + from));
                        if has_sockets {
                            let known = found.of_sockets.entry(word);
                            known.or_insert((file, at + from));
                        }
                    }
                }
            }
        }
        found
    }

    /// Where code that isn't read mentions the function or the value `at`.
    pub(super) fn reaches(&self, program: &Program<'_>, at: At) -> Option<Mention> {
        self.mentions(program, at, &[&self.words, &self.in_pages])
    }

    /// Where code that isn't read may send or receive on the connection `at`.
    pub(super) fn reaches_connection(&self, program: &Program<'_>, at: At) -> Option<Mention> {
        self.mentions(program, at, &[&self.words])
    }

    /// Where code that isn't read may send or receive on the plain web socket `at`.
    pub(super) fn reaches_web_socket(&self, program: &Program<'_>, at: At) -> Option<Mention> {
        self.mentions(program, at, &[&self.of_sockets])
    }

    fn mentions(
        &self,
        program: &Program<'_>,
        at: At,
        words: &[&HashMap<&'p str, (usize, usize)>],
    ) -> Option<Mention> {
        if self.files.is_empty() {
            return None;
        }
        let names = Names::of(program, at);
        let mut open: Vec<String> = names.names.iter().cloned().collect();
        if names.by_file {
            let path = program.path(at.file);
            let file = file_name(path);
            if let Some(place) = self.paths.get(file) {
                return Some(self.mention(*place));
            }
            open.push(in_one_word(file));
            for text in &self.read {
                open.extend(imported_from(text, file).into_iter().map(str::to_string));
            }
        }
        let mut seen: BTreeSet<String> = open.iter().cloned().collect();
        while let Some(name) = open.pop() {
            crate::ends_stop::look_now();
            if let Some(found) = words.iter().find_map(|words| words.get(name.as_str())) {
                return Some(self.mention(*found));
            }
            if seen.len() > MAX_NAMES {
                return Some(self.mention((0, 0)));
            }
            for text in &self.read {
                for other in other_names(text, &name) {
                    if seen.insert(other.to_string()) {
                        open.push(other.to_string());
                    }
                }
            }
        }
        None
    }

    /// Where code that isn't read uses the constant `name`: the first place for each key that
    /// follows (`EVENTS.late`), and under `None` the first one that may use all of it. An import
    /// alone is no use.
    pub(super) fn uses_of_constant(&self, name: &str) -> BTreeMap<Option<&'p str>, (usize, usize)> {
        let mut found = BTreeMap::new();
        if !self.words.contains_key(name) && !self.in_pages.contains_key(name) {
            return found;
        }
        for (file, unread) in self.files.iter().enumerate() {
            let text = unread.text;
            for (at, _) in text.match_indices(name) {
                let (before, after) = (&text[..at], &text[at + name.len()..]);
                let is_whole = !before.chars().next_back().is_some_and(is_word)
                    && !after.chars().next().is_some_and(is_word);
                if is_whole && !is_imported(before, after) {
                    found.entry(key_after(after)).or_insert((file, at));
                }
            }
        }
        found
    }

    /// Where code that isn't read imports a file.
    pub(super) fn uses_file(&self, path: &str) -> Option<(usize, usize)> {
        self.paths.get(file_name(path)).copied()
    }

    pub(super) fn file(&self, file: usize) -> Unread<'p> {
        self.files[file]
    }

    fn mention(&self, (file, at): (usize, usize)) -> Mention {
        let unread = &self.files[file];
        let before = unread.text.get(..at).unwrap_or_default();
        let line = u32::try_from(before.matches('\n').count() + 1).unwrap_or(u32::MAX);
        Mention {
            repo: unread.repo.to_string(),
            place: Place {
                file: unread.path.to_string(),
                line,
                end_line: line,
            },
        }
    }
}

/// Whether a file holds the code of markup, and calls nothing in it that a connection has.
fn is_quiet_markup(unread: &Unread<'_>) -> bool {
    const CALLS: &[&str] = &[
        "emit(",
        "emitWithAck(",
        "send(",
        ".on(",
        ".once(",
        ".add(",
        "track(",
    ];
    super::readers::apart::is_markup(unread.path)
        && !CALLS.iter().any(|call| unread.text.contains(call))
}

impl Names {
    /// A name inside a function is out of reach, unless the function gives back what it stands
    /// for.
    fn of(program: &Program<'_>, at: At) -> Names {
        let mut found = Names::default();
        found.collect(program, at, MAX_FUNCTIONS);
        found
    }

    fn collect(&mut self, program: &Program<'_>, at: At, functions: usize) {
        let Some(module) = program.module(at.file) else {
            return;
        };
        let tree = &module.tree;
        let all = |node: Option<NodeId>| {
            let text = node.map(|n| tree.text(n)).unwrap_or_default();
            words(text).map(|(_, word)| word.to_string())
        };
        // Names that only the function around them sees.
        let mut local: BTreeSet<String> = BTreeSet::new();
        let mut is_named = false;
        if matches!(
            tree.kind(at.node),
            "function_declaration" | "generator_function_declaration" | "method_definition"
        ) {
            is_named = true;
            local.extend(all(tree.child(at.node, "name")));
        }
        let mut node = at.node;
        loop {
            // `io.to(room).emit(name)`: something else is made from it, and this has no name.
            if matches!(tree.field(node), "object" | "function") {
                return;
            }
            let up = tree.parent(node);
            if up == node {
                break;
            }
            node = up;
            let kind = tree.kind(node);
            if is_function(kind) {
                let here = At {
                    file: at.file,
                    node,
                };
                let (by_name, itself) = given_back(program, here, &local, at);
                if by_name {
                    self.names.append(&mut local);
                }
                if itself && functions > 0 {
                    // The caller names it, so what counts is who can call the function.
                    self.collect(program, here, functions - 1);
                }
                return;
            }
            if is_named {
                continue;
            }
            is_named = true;
            match kind {
                "variable_declarator" => local.extend(all(tree.child(node, "name"))),
                "public_field_definition" | "field_definition" => {
                    let name = tree.child(node, "name");
                    local.extend(all(name.or_else(|| tree.child(node, "property"))));
                }
                "pair" => local.extend(all(tree.child(node, "key"))),
                "assignment_expression" => {
                    // `this.live`, `live.value`, `exports.live`: seen outside the function too.
                    const HOLDERS: &[&str] =
                        &["this", "exports", "module", "window", "globalThis", "self"];
                    let name = all(tree.child(node, "left"));
                    let mut name = name.filter(|word| !HOLDERS.contains(&word.as_str()));
                    self.names.extend(name.next());
                }
                _ => is_named = false,
            }
        }
        self.by_file |= is_default(program, at, &local) || is_default(program, at, &self.names);
        self.names.append(&mut local);
    }
}

/// Whether the file gives it, or what has one of the names, without a name of its own.
fn is_default(program: &Program<'_>, at: At, names: &BTreeSet<String>) -> bool {
    let Some(module) = program.module(at.file) else {
        return false;
    };
    let tree = &module.tree;
    let (from, to) = tree.span(at.node);
    tree.children(tree.root()).any(|node| {
        let text = tree.text(node);
        let given = ["export default", "module.exports ="];
        let given = given.iter().find_map(|start| text.strip_prefix(start));
        let is_renamed = text.starts_with("export") && text.contains("as default");
        // What an object holds has a name: `export default { listen }`.
        let given = given.filter(|rest| !rest.trim_start().starts_with('{'));
        let Some(rest) = given.or(is_renamed.then_some(text)) else {
            return false;
        };
        let (start, end) = tree.span(node);
        (start <= from && to <= end) || words(rest).any(|(_, word)| names.contains(word))
    })
}

/// Whether a function gives something back in an object, under a name, and whether it gives it
/// back so that the caller names it: as it is, or in a list. `names` are its names in there.
fn given_back(
    program: &Program<'_>,
    function: At,
    names: &BTreeSet<String>,
    value: At,
) -> (bool, bool) {
    let mut found = (false, false);
    let Some(module) = program.module(function.file) else {
        return found;
    };
    let tree = &module.tree;
    let (from, to) = tree.span(value.node);
    for back in program.returns(function) {
        if back.file != function.file {
            found.1 = true;
            continue;
        }
        let stands_for_it = |node: &NodeId| {
            *node == value.node
                || matches!(
                    tree.kind(*node),
                    "identifier" | "shorthand_property_identifier"
                ) && names.contains(tree.text(*node))
        };
        let (start, end) = tree.span(back.node);
        let holds = start <= from && to <= end;
        for mut node in tree.subtree(back.node).filter(stands_for_it) {
            let mut is_named = tree.is(back.node, "object");
            let is_whole = loop {
                if node == back.node {
                    break true;
                }
                let is_part = matches!(tree.field(node), "object" | "function");
                node = tree.parent(node);
                is_named |= tree.is(node, "object");
                // Another function in there only uses it, unless the value stands in it.
                if is_part || (is_function(tree.kind(node)) && !holds) {
                    break false;
                }
            };
            found.0 |= is_whole && is_named;
            found.1 |= is_whole && !is_named;
        }
    }
    found
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '$')
}

/// Whether a name only stands in an import, without another name for it.
fn is_imported(before: &str, after: &str) -> bool {
    let start = before.rfind("import");
    let is_inside = start.is_some_and(|at| !before[at..].contains([';', '"', '\'', '(', '=']));
    is_inside && !after.trim_start().starts_with("as ")
}

/// `paid` in `EVENTS.paid`.
fn key_after(after: &str) -> Option<&str> {
    let after = after
        .trim_start()
        .trim_start_matches('?')
        .strip_prefix('.')?;
    let len = after.find(|c| !is_word(c)).unwrap_or(after.len());
    (len > 0).then(|| &after[..len])
}

/// The runs of letters and signs that may be a path, with their places.
fn runs(text: &str) -> impl Iterator<Item = (usize, &str)> {
    pieces(text, |c| {
        is_word(c) || matches!(c, '.' | '/' | '@' | '-' | ':' | '~')
    })
}

fn words(text: &str) -> impl DoubleEndedIterator<Item = (usize, &str)> {
    let found: Vec<(usize, &str)> = pieces(text, is_word).collect();
    found.into_iter()
}

fn pieces(text: &str, is_in: impl Fn(char) -> bool) -> impl Iterator<Item = (usize, &str)> {
    let mut at = 0;
    std::iter::from_fn(move || {
        let start = at + text[at..].find(&is_in)?;
        let len = text[start..]
            .find(|c| !is_in(c))
            .unwrap_or(text.len() - start);
        at = start + len;
        Some((start, &text[start..at]))
    })
}

fn stem(segment: &str) -> &str {
    segment.split('.').next().unwrap_or(segment)
}

/// What an import calls a file: its name, or that of its folder.
fn file_name(path: &str) -> &str {
    let mut segments = path.rsplit('/');
    let file = stem(segments.next().unwrap_or(path));
    match file {
        "index" => segments.next().unwrap_or(file),
        _ => file,
    }
}

/// `useEvent` for the file `use-event`: some frameworks name what they load by themselves so.
fn in_one_word(file: &str) -> String {
    let mut parts = file.split('-');
    let mut name = parts.next().unwrap_or_default().to_string();
    for part in parts {
        let mut letters = part.chars();
        name.extend(letters.next().map(|c| c.to_ascii_uppercase()));
        name.push_str(letters.as_str());
    }
    name
}

/// The names that a file gives to what it imports from `file`.
fn imported_from<'t>(text: &'t str, file: &str) -> Vec<&'t str> {
    let mut found = Vec::new();
    for (at, run) in runs(text) {
        if !run.contains('/') || stem(run.rsplit('/').next().unwrap_or(run)) != file {
            continue;
        }
        let before = &text[..at];
        let start = ["import", "export", "const", "let", "var"]
            .iter()
            .filter_map(|word| before.rfind(word))
            .max();
        if let Some(start) = start {
            found.extend(words(&before[start..]).map(|(_, word)| word));
        }
    }
    const NO_NAMES: &[&str] = &[
        "import", "export", "const", "let", "var", "from", "default", "as", "require", "type",
        "await",
    ];
    found.retain(|word| !NO_NAMES.contains(word));
    found
}

/// The other names the text gives to `name`: `name as other`, `other: name`, `other = name`.
fn other_names<'t>(text: &'t str, name: &str) -> Vec<&'t str> {
    let mut found = Vec::new();
    for (at, _) in text.match_indices(name) {
        let (before, after) = (&text[..at], &text[at + name.len()..]);
        if before.chars().next_back().is_some_and(is_word)
            || after.chars().next().is_some_and(is_word)
        {
            continue;
        }
        if let Some(rest) = after.trim_start().strip_prefix("as ") {
            found.extend(words(rest).next().map(|(_, word)| word));
        }
        let before = before.trim_end();
        if let Some(left) = before.strip_suffix([':', '=']) {
            let left = left.trim_end();
            if left.chars().next_back().is_some_and(is_word) {
                let start = left.rfind(|c| !is_word(c)).map_or(0, |i| {
                    i + left[i..].chars().next().map_or(1, char::len_utf8)
                });
                found.push(&left[start..]);
            }
        }
    }
    found.retain(|other| *other != name && !matches!(*other, "exports" | "default"));
    found
}

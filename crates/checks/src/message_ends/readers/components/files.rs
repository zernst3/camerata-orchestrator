//! Which file a tag stands for. A file of the right name may be another component, so only an
//! import that leads to it counts, or a sign that the app gives its components to all pages.

use std::collections::{HashMap, HashSet};

use super::text::{after_braces, first_text, name_at, parts, places_of};
use super::File;

/// The files of a repository, as far as an import can lead to them.
pub(super) struct Files<'t> {
    /// Every file that may hold code.
    paths: HashSet<&'t str>,
    texts: HashMap<&'t str, &'t str>,
    /// The components by their names.
    by_name: HashMap<String, Vec<&'t str>>,
    /// Whether a tool registers each component under the name of its file.
    are_all_known: bool,
    /// Names that the app registers by hand.
    registered: HashSet<String>,
    /// The packages of the repository itself.
    own: HashSet<String>,
    /// Scripts with a function that finds the component it runs in by itself.
    finding: HashSet<&'t str>,
}

/// Scripts that one component leads to. Past them any value may be there.
const MAX_SCRIPTS: usize = 200;

/// Which file a tag stands for.
pub(super) enum Found<'t> {
    One(&'t str),
    /// It is no file of the repository.
    Elsewhere,
    Unclear,
}

/// Functions that find the component they run in by themselves.
const FINDS_ITSELF: &[&str] = &[
    "getCurrentInstance",
    "createEventDispatcher",
    "createBubbler",
    "get_current_component",
];
const SCRIPTS: &[&str] = &["ts", "tsx", "js", "jsx", "mjs"];
const MAX_STEPS: usize = 4;

impl<'t> Files<'t> {
    pub(super) fn new(all: impl Iterator<Item = (&'t str, &'t str)>) -> Self {
        let mut files = Files {
            paths: HashSet::new(),
            texts: HashMap::new(),
            by_name: HashMap::new(),
            are_all_known: false,
            registered: HashSet::new(),
            own: HashSet::new(),
            finding: HashSet::new(),
        };
        for (path, text) in all {
            let kind = path.rsplit_once('.').map_or("", |(_, kind)| kind);
            if matches!(kind, "vue" | "svelte") {
                let of = files.by_name.entry(words(stem(path))).or_default();
                of.push(path);
                files.paths.insert(path);
            } else if SCRIPTS.contains(&kind) {
                files.paths.insert(path);
                files.texts.insert(path, text);
                if FINDS_ITSELF.iter().any(|sign| text.contains(sign)) {
                    files.finding.insert(path);
                }
                files.are_all_known |= [
                    "import.meta.glob",
                    "require.context",
                    "unplugin-vue-components",
                ]
                .iter()
                .any(|sign| text.contains(sign));
                for (_, rest) in places_of(text, "component") {
                    let name = rest
                        .strip_prefix('(')
                        .and_then(|r| first_text(r.trim_start()));
                    files.registered.extend(name.map(|(name, _)| words(name)));
                }
            } else if path.ends_with("package.json") {
                files.are_all_known |= text.contains("\"nuxt\"");
                let json: Option<serde_json::Value> = serde_json::from_str(text).ok();
                let name = json.and_then(|j| Some(j.get("name")?.as_str()?.to_string()));
                files.own.extend(name);
            }
        }
        files
    }

    pub(super) fn of_tag(&self, file: &File<'t>, tag: &str) -> Found<'t> {
        let wanted = words(tag);
        // `components: { Dialog: OwnDialog }`
        let another = file.code.find("components:").and_then(|at| {
            let from = at + file.code[at..].find('{')?;
            let block = &file.code[from + 1..after_braces(&file.code, from)];
            let part = parts(block).into_iter().find_map(|part| {
                let (name, value) = part.split_once(':')?;
                let name = name.trim().trim_matches(['"', '\'']);
                (words(name) == wanted).then_some(value.trim())
            })?;
            Some(words(name_at(part)))
        });
        // `import { tags as _tags }` is none of the names of `<Tags>`.
        let mut all = file.imports.iter();
        let import = all.clone().find(|(name, _)| name == tag).or_else(|| {
            all.find(|(name, _)| {
                let name = words(name);
                name == wanted || Some(&name) == another.as_ref()
            })
        });
        let Some((name, from)) = import else {
            let known = self.by_name.get(&wanted).map_or(&[][..], Vec::as_slice);
            return match known {
                [] => Found::Elsewhere,
                [one] if self.are_all_known || self.registered.contains(&wanted) => Found::One(one),
                _ => Found::Unclear,
            };
        };
        self.of_import(file.path, name, from, MAX_STEPS)
    }

    /// The file that `import name from "from"` in the file at `path` leads to.
    fn of_import(&self, path: &str, name: &str, from: &str, steps: usize) -> Found<'t> {
        let targets = match self.targets(path, from) {
            Some(targets) => targets,
            None => return Found::Elsewhere,
        };
        let [target] = targets.as_slice() else {
            return Found::Unclear;
        };
        let Some(text) = self.texts.get(target) else {
            return Found::One(target);
        };
        // A file that only hands components on.
        let next = steps.checked_sub(1).and_then(|steps| {
            let line = text.split([';', '\n']).find(|line| {
                let is_from = line.contains("from") && line.contains(['"', '\'']);
                is_from && !places_of(line, name).is_empty()
            })?;
            let (_, from) = line.rsplit_once("from")?;
            let (from, _) = first_text(from.trim_start())?;
            Some(self.of_import(target, name, from, steps))
        });
        match next {
            Some(Found::One(one)) => Found::One(one),
            _ => Found::Unclear,
        }
    }

    /// The files an address may lead to. `None` when it is a package.
    fn targets(&self, path: &str, from: &str) -> Option<Vec<&'t str>> {
        if let Some(exact) = beside(path, from) {
            return Some(self.at(&exact).into_iter().collect());
        }
        let is_folder = |start: &str| matches!(start, "@" | "~" | "~~" | "@@" | "src" | "");
        let (start, rest) = from.split_once('/')?;
        let is_alias = is_folder(start) || start.starts_with(['$', '#']);
        if !is_alias {
            let mut own = self.own.iter();
            // A package of the repository itself may be any of its files.
            let is_own = own.any(|own| from == own || from.starts_with(&format!("{own}/")));
            let has_end = from.ends_with(".vue") || from.ends_with(".svelte");
            return (is_own || has_end).then(Vec::new);
        }
        // `@/ui/Dialog.vue` is a file whose path ends like this.
        let mut found: Vec<&str> = Vec::new();
        let mut folder = path;
        while let Some((outer, _)) = folder.rsplit_once('/') {
            folder = outer;
            found.extend(self.at(&format!("{folder}/{rest}")));
        }
        found.extend(self.at(rest));
        for inner in ["src", "app", "lib", "src/lib"] {
            let mut folder = path;
            while let Some((outer, _)) = folder.rsplit_once('/') {
                folder = outer;
                found.extend(self.at(&format!("{folder}/{inner}/{rest}")));
            }
            found.extend(self.at(&format!("{inner}/{rest}")));
        }
        found.sort_unstable();
        found.dedup();
        Some(found)
    }

    fn at(&self, path: &str) -> Option<&'t str> {
        if let Some(found) = self.paths.get(path) {
            return Some(found);
        }
        let ends = SCRIPTS.iter().chain(&["vue", "svelte"]);
        let mut all = ends.flat_map(|end| [format!("{path}.{end}"), format!("{path}/index.{end}")]);
        all.find_map(|path| self.paths.get(path.as_str()).copied())
    }

    /// Whether a file imports a script whose functions find the component they run in.
    pub(super) fn finds_itself(&self, file: &File<'_>) -> bool {
        file.imports.iter().any(|(_, from)| {
            let targets = self.targets(file.path, from).unwrap_or_default();
            targets.iter().any(|target| self.finding.contains(target))
        })
    }

    /// Whether a script that a component takes something out of has a value of this name:
    /// `onSaved` of `defineProps(values)`. In another component it says nothing.
    pub(super) fn has_handler(&self, file: &File<'_>, name: &str) -> bool {
        let is_script = |path: &&str| !path.ends_with(".vue") && !path.ends_with(".svelte");
        let of = |path: &str, imports: &[(String, String)]| -> Vec<&'t str> {
            let all = imports.iter();
            let all = all.filter_map(|(_, from)| self.targets(path, from));
            all.flatten().filter(is_script).collect()
        };
        let mut open = of(file.path, &file.imports);
        let mut seen: HashSet<&str> = HashSet::new();
        while let Some(path) = open.pop() {
            if seen.len() >= MAX_SCRIPTS {
                return true;
            }
            let Some(text) = self.texts.get(path).filter(|_| seen.insert(path)) else {
                continue;
            };
            if !places_of(text, name).is_empty() {
                return true;
            }
            open.extend(of(path, &imports(text)));
        }
        false
    }
}

/// The path that `../Dialog.vue` stands for in the file at `path`.
fn beside(path: &str, from: &str) -> Option<String> {
    if !from.starts_with('.') {
        return None;
    }
    let mut parts: Vec<&str> = path.split('/').collect();
    parts.pop();
    for part in from.split('/') {
        match part {
            "." | "" => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

/// The name and the file of each import, also of one that waits: `() => import("./Dialog.vue")`.
pub(super) fn imports(code: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    for (at, rest) in places_of(code, "import") {
        if let Some(rest) = rest.strip_prefix('(') {
            let Some((from, _)) = first_text(rest.trim_start()) else {
                continue;
            };
            let line = code[..at].rsplit(['\n', ',', '{']);
            let line = line.into_iter().next().unwrap_or_default();
            let name = line.split(['=', ':']).next().unwrap_or_default();
            let name = name.split_whitespace().last().unwrap_or_default();
            found.push((name.to_string(), from.to_string()));
            continue;
        }
        let Some((names, from)) = rest.split_once("from") else {
            continue;
        };
        let Some((from, _)) = first_text(from.trim_start()) else {
            continue;
        };
        for name in names.split(['{', '}', ',']) {
            if let Some(name) = name.split_whitespace().last() {
                found.push((name.to_string(), from.to_string()));
            }
        }
    }
    found
}

fn stem(path: &str) -> &str {
    let name = path.rsplit('/').next().unwrap_or(path);
    let name = name.split_once('.').map_or(name, |(name, _)| name);
    if name != "index" && name != "Index" {
        return name;
    }
    // `Dialog/index.vue`
    match path.rsplit('/').nth(1).unwrap_or(name) {
        "." | ".." => name,
        folder => folder,
    }
}

/// `ownDialog`, `OwnDialog` and `own-dialog` are one name for the frameworks.
pub(super) fn words(name: &str) -> String {
    let mut found = String::with_capacity(name.len());
    let mut is_start = false;
    for c in name.chars() {
        match c {
            '-' | '_' => is_start = !found.is_empty(),
            c if is_start => {
                found.extend(c.to_uppercase());
                is_start = false;
            }
            c if found.is_empty() => found.extend(c.to_lowercase()),
            c => found.push(c),
        }
    }
    found
}

//! Frameworks whose addresses follow from the places of their files: SvelteKit, Nuxt, Astro and the
//! functions of Vercel. Nothing is followed into the code. Where the settings of the framework
//! change the addresses, the whole app is open for that one reason; where other code may add
//! addresses, only a missing one is.

mod astro;
mod functions;
mod nuxt;
mod svelte;

use std::collections::BTreeSet;

use super::form::{App, Ending, Front, Gate, Open, Route, Why};
use super::{pages, unread_servers};
use crate::client_server::server::packages::{below, within, Packages};
use crate::client_server::server::pattern::{Part, Pattern};
use crate::client_server::server::{BasePath, Methods};
use crate::client_server::syntax::module::{is_function, Module};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{is_ecma, FileId, Program, Value};
use crate::client_server::Place;
use crate::model_calls::skipped;

const METHODS: [&str; 7] = ["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"];

/// A framework that is read here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Known {
    Svelte,
    Nuxt,
    Astro,
    Functions,
}

impl Known {
    /// The name that [`crate::client_server::server::others`] gives it.
    pub(super) fn name(self) -> &'static str {
        match self {
            Known::Svelte => "SvelteKit",
            Known::Nuxt => "Nuxt",
            Known::Astro => "Astro",
            Known::Functions => "Vercel functions",
        }
    }
}

/// The app in `folder`, or `None` when it uses none of the frameworks. `apps` are the folders of
/// the servers that are read.
pub(super) fn read(files: &[(String, String)], folder: &str, apps: &[&str]) -> Option<App> {
    let packages = Packages::read(files);
    let own = packages.all().iter().find(|p| p.folder == folder);
    let uses = |name: &str| own.is_some_and(|p| p.uses.contains(name));
    let kinds: Vec<Known> = [
        (uses("@sveltejs/kit"), Known::Svelte),
        (uses("nuxt"), Known::Nuxt),
        (uses("astro"), Known::Astro),
    ]
    .into_iter()
    .filter_map(|(is_used, known)| is_used.then_some(known))
    .collect();
    let known = match kinds.as_slice() {
        [only] => *only,
        [] if functions::are_in(files, folder) => Known::Functions,
        _ => return None,
    };
    let project = Project::new(files, folder, &packages, known);
    let mut found = match known {
        Known::Svelte => svelte::read(&project),
        Known::Nuxt => nuxt::read(&project),
        Known::Astro => astro::read(&project),
        Known::Functions => functions::read(&project),
    };
    found
        .opens
        .extend(unread_servers::read(files, folder, apps, Some(known)));
    found.opens.extend(pages::opens(files, folder, false));
    Some(App {
        folder: folder.to_string(),
        routes: found.routes,
        rules: Vec::new(),
        opens: found.opens,
        fronts: found.fronts,
        prefix: BasePath::None,
        ending: found.ending,
        any_case: false,
    })
}

/// A file of the app.
struct File<'f> {
    /// As seen from the folder of the app.
    inner: &'f str,
    path: &'f str,
    text: &'f str,
}

struct Project<'f> {
    files: Vec<File<'f>>,
    program: Program<'f>,
    /// Code beside the routes looks at the method of a request.
    helpers_ask: bool,
}

/// What the files of an app show.
struct Found {
    routes: Vec<Route>,
    opens: Vec<Open>,
    fronts: Vec<Front>,
    ending: Ending,
}

impl Default for Found {
    fn default() -> Self {
        Found {
            routes: Vec::new(),
            opens: Vec::new(),
            fronts: Vec::new(),
            ending: Ending::WithSlashNotShown,
        }
    }
}

impl<'f> Project<'f> {
    fn new(files: &'f [(String, String)], folder: &str, packages: &Packages, known: Known) -> Self {
        let is_own = |path: &str| {
            !skipped(path) && within(path, folder) && packages.folder_of(path).len() <= folder.len()
        };
        let own = files.iter().filter(|(path, _)| is_own(path));
        // Only the function of a file may come from anywhere else.
        let routes = match known {
            Known::Svelte => "src/routes/",
            Known::Astro => "src/pages/",
            Known::Nuxt => "server/",
            Known::Functions => "",
        };
        let is_route = |path: &str| below(path, folder).is_some_and(|i| i.starts_with(routes));
        let (program, _) = Program::read(files, |path| is_own(path) && is_route(path));
        let files: Vec<File<'f>> = own
            .filter_map(|(path, text)| {
                Some(File {
                    inner: below(path, folder)?,
                    path,
                    text,
                })
            })
            .collect();
        let is_helper = |f: &&File<'_>| is_ecma(f.inner) && !is_apart(known, f);
        Project {
            helpers_ask: files.iter().filter(is_helper).any(|f| asks(f.text)),
            files,
            program,
        }
    }

    /// The first file whose place fits.
    fn find(&self, fits: impl Fn(&str) -> bool) -> Option<&File<'f>> {
        self.files.iter().find(|f| fits(f.inner))
    }

    fn file(&self, file: &File<'_>) -> Option<FileId> {
        self.program.file_at(file.path)
    }

    /// The methods that a file exports by name. `any` is the export that takes the rest.
    fn exported(&self, file: &File<'_>, any: &'static str) -> Methods {
        let module = self.file(file).and_then(|id| self.program.module(id));
        let Some(module) = module.filter(|m| !m.tree.damaged() && m.star_exports.is_empty()) else {
            return Methods::NotShown;
        };
        if module.exports.contains_key(any) {
            let id = self.file(file);
            return id.map_or(Methods::NotShown, |id| {
                self.of_every(self.program.exported(id, any))
            });
        }
        let names: BTreeSet<String> = METHODS
            .iter()
            .filter(|m| module.exports.contains_key(*m))
            .map(|m| (*m).to_string())
            .collect();
        if names.is_empty() {
            return Methods::NotShown;
        }
        Methods::Of(names)
    }

    /// The methods of `handler`, which gets every request: all of them, when it is a function that
    /// neither asks for the method nor hands the request to code of the app that may do so.
    fn of_every(&self, handler: Value<'f>) -> Methods {
        let Value::Code(at) = handler else {
            return Methods::NotShown;
        };
        let module = self.program.module(at.file);
        let Some(module) = module.filter(|_| is_function(self.program.kind(at))) else {
            return Methods::NotShown;
        };
        let tree = &module.tree;
        if asks(tree.text(tree.root())) {
            return Methods::NotShown;
        }
        if self.helpers_ask && self.hands_on(module, at.node) {
            return Methods::NotShown;
        }
        Methods::Any
    }

    /// Whether `function` gives what it gets to code that no known package holds.
    fn hands_on(&self, module: &Module<'_>, function: NodeId) -> bool {
        let tree = &module.tree;
        let gets = ["parameters", "parameter"];
        let Some(gets) = gets.iter().find_map(|field| tree.child(function, field)) else {
            return false;
        };
        let is_name = |node: &NodeId| {
            matches!(
                tree.kind(*node),
                "identifier"
                    | "shorthand_property_identifier"
                    | "shorthand_property_identifier_pattern"
            )
        };
        let names: BTreeSet<&str> = tree
            .subtree(gets)
            .filter(is_name)
            .map(|node| tree.text(node))
            .collect();
        let declared: BTreeSet<NodeId> = tree.subtree(gets).collect();
        tree.subtree(function)
            .filter(|node| is_name(node) && !declared.contains(node))
            .filter(|node| names.contains(tree.text(*node)))
            .any(|node| {
                let mut node = node;
                // `event.node.req` is still the request, and `event.context.user` isn't.
                while tree.child(tree.parent(node), "object") == Some(node) {
                    let up = tree.parent(node);
                    let key = tree.child(up, "property").map_or("", |p| tree.text(p));
                    if !matches!(key, "node" | "raw" | "req" | "request" | "web") {
                        return false;
                    }
                    node = up;
                }
                let up = tree.parent(node);
                let callee = tree
                    .is(up, "arguments")
                    .then(|| tree.child(tree.parent(up), "function"))
                    .flatten()
                    .map_or("", |f| tree.text(f));
                !nuxt::READS.contains(&callee) || self.is_own(callee)
            })
    }

    /// Whether the app itself gives something out under `name`.
    fn is_own(&self, name: &str) -> bool {
        let mut files = self.program.files();
        files.any(|(_, module)| module.exports.contains_key(name))
    }
}

/// Whether no handler hands a request to the code of `file`: it is a route itself, or code of the
/// pages.
fn is_apart(known: Known, file: &File<'_>) -> bool {
    let name = file.inner.rsplit('/').next().unwrap_or(file.inner);
    let gives_more = [
        "export async function",
        "export const",
        "export function",
        "export {",
    ]
    .iter()
    .any(|form| file.text.contains(form));
    let is_in = |folders: &[&str]| folders.iter().any(|f| file.inner.starts_with(f));
    match known {
        Known::Svelte => name.starts_with('+'),
        Known::Astro => is_in(&["src/pages/"]) && !file.inner.contains("/_"),
        Known::Nuxt => is_in(&nuxt::NO_HELPERS) || (is_in(&nuxt::HANDLERS) && !gives_more),
        Known::Functions => false,
    }
}

/// Whether the code may look at the method of a request, in whatever form: `event.method`,
/// `const { method } = event`, `assertMethod(event)`. Only `method: "POST"`, which an own request
/// is given, and a line that is a comment are known to be something else.
fn asks(text: &str) -> bool {
    text.lines()
        .map(str::trim)
        .filter(|line| {
            !["//", "*", "/*"]
                .iter()
                .any(|start| line.starts_with(start))
        })
        .any(|line| {
            line.match_indices("ethod").any(|(at, word)| {
                let (before, after) = (&line[..at], &line[at + word.len()..]);
                let goes_on = |c: char| c.is_alphanumeric() || c == '_';
                if after.starts_with(goes_on) || !before.ends_with(['m', 'M']) {
                    return false;
                }
                let before = &before[..before.len() - 1];
                let after = after.trim_start_matches(['"', '\'']).trim_start();
                let value = after.strip_prefix(':').map(str::trim_start);
                let is_given = value.is_some_and(|v| v.starts_with(['"', '\'']));
                before.ends_with(goes_on) || !is_given
            })
        })
}

impl Found {
    /// The settings of the framework in `file` change its addresses.
    fn not_read(file: &File<'_>) -> Self {
        let mut found = Found::default();
        found.open(Pattern::default(), Why::FrameworkNotRead, file);
        found
    }

    fn open(&mut self, below: Pattern, why: Why, file: &File<'_>) {
        self.opens.push(Open {
            below,
            except: Vec::new(),
            why,
            place: Some(Place::top(file.path)),
        });
    }

    fn route(&mut self, pattern: Pattern, methods: Methods, file: &File<'_>) {
        self.routes.push(Route {
            methods,
            pattern,
            place: Place::top(file.path),
            only_html: false,
        });
    }

    /// A page or a file. What it does with another method than `GET` is not shown.
    fn page(&mut self, pattern: Pattern, file: &File<'_>) {
        self.route(pattern.clone(), Methods::of(["GET"]), file);
        self.route(pattern, Methods::NotShown, file);
    }

    /// Code that sees every request first. It may also answer an address that no file has.
    fn front(&mut self, file: &File<'_>) {
        self.fronts.push(Front {
            gates: vec![Gate {
                from: Pattern(vec![Part::ManyOrNone]),
                except: Vec::new(),
            }],
            place: Place::top(file.path),
        });
        self.open(Pattern::default(), Why::PartNotRead, file);
    }

    /// The files of `folder`, which are served as they are.
    fn files_of(&mut self, project: &Project<'_>, folder: &str) {
        for file in &project.files {
            if let Some(path) = file.inner.strip_prefix(folder) {
                self.page(text(path), file);
            }
        }
    }
}

/// The address of a file that is served as it is.
fn text(path: &str) -> Pattern {
    Pattern(path.split('/').map(|s| Part::Text(s.to_string())).collect())
}

/// Whether `inner` is `place` with an ending of JavaScript or TypeScript, or a folder with an
/// `index` of that name.
fn is_code(inner: &str, place: &str) -> bool {
    is_ecma(inner)
        && inner
            .strip_prefix(place)
            .is_some_and(|rest| rest.starts_with('.') || rest.starts_with("/index."))
}

/// The folders of an address. `Err` holds the known start when a part has a form that is not read,
/// such as `a-[id]` or `[id=int]`. A folder in round brackets is no part of the address.
fn folders(path: &str, optional: bool) -> Result<Pattern, Pattern> {
    let mut parts = Vec::new();
    for segment in path.split('/').filter(|s| !s.is_empty()) {
        if segment.starts_with('(') && segment.ends_with(')') {
            continue;
        }
        let name = |start, end| {
            let inner = segment.strip_prefix(start)?.strip_suffix(end);
            inner.filter(|n: &&str| {
                n.chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-'))
            })
        };
        parts.push(if name("[...", "]").is_some() {
            Part::ManyOrNone
        } else if optional && name("[[", "]]").is_some_and(|n| !n.is_empty()) {
            Part::Optional
        } else if name("[", "]").is_some_and(|n| !n.is_empty()) {
            Part::One
        } else if segment.starts_with(['_', '.']) || segment.contains(['[', ']', '(', ')', '+']) {
            return Err(Pattern(parts));
        } else {
            Part::Text(segment.to_string())
        });
    }
    Ok(Pattern(parts))
}

/// Whether the settings name something under `key`, and more than an empty list.
fn lists(text: &str, key: &str) -> bool {
    text.split(key).skip(1).any(|rest| {
        let rest = rest.trim_start();
        let is_empty = rest
            .strip_prefix('[')
            .is_some_and(|inner| inner.trim_start().starts_with(']'));
        !is_empty
    })
}

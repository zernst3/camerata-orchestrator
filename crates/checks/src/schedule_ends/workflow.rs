//! Workflows of GitHub that run by the clock: the times, the files, scripts and commands that their
//! steps run, and the addresses they ask.

use std::collections::BTreeSet;

use super::form::{Address, Call, Ends, NotRead, Target, Why};
use super::shell::{commands, inside, without_how, CODE};
use super::starts::{at, is_near, shown, End, Start, Thing};
use super::times::{self, Form};
use crate::client_server::Place;

/// Folders that a build makes.
const BUILT: [&str; 6] = ["dist", "build", "out", "target", ".next", "node_modules"];
/// Commands of `manage.py` that come with Django and its own apps.
const OF_DJANGO: [&str; 31] = [
    "changepassword",
    "check",
    "clearsessions",
    "collectstatic",
    "compilemessages",
    "createcachetable",
    "createsuperuser",
    "dbshell",
    "diffsettings",
    "dumpdata",
    "findstatic",
    "flush",
    "inspectdb",
    "loaddata",
    "makemessages",
    "makemigrations",
    "migrate",
    "optimizemigration",
    "remove_stale_contenttypes",
    "runserver",
    "sendtestemail",
    "shell",
    "showmigrations",
    "sqlflush",
    "sqlmigrate",
    "sqlsequencereset",
    "squashmigrations",
    "startapp",
    "startproject",
    "test",
    "testserver",
];

/// The files of a repository, looked up by path.
struct Tree<'f> {
    files: &'f [(String, String)],
    paths: BTreeSet<&'f str>,
}

impl<'f> Tree<'f> {
    fn text(&self, path: &str) -> Option<&'f str> {
        let mut all = self.files.iter();
        all.find(|(p, _)| p == path).map(|(_, text)| text.as_str())
    }

    fn holds_folder(&self, folder: &str) -> bool {
        let start = format!("{folder}/");
        let mut from = self.paths.range(start.as_str()..);
        from.next().is_some_and(|p| p.starts_with(&start))
    }

    /// The file in the same folder that `path` was most likely called.
    fn nearest(&self, path: &str) -> Option<Place> {
        let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
        let name_of = |p: &str| p.rsplit('/').next().unwrap_or(p).to_string();
        let folder_of = |p: &str| {
            p.rsplit_once('/')
                .map_or(String::new(), |(f, _)| f.to_string())
        };
        let same_name = self.paths.iter().find(|p| name_of(p) == name);
        let near = || {
            let mut all = self.paths.iter();
            all.find(|p| folder_of(p) == folder && is_near(&name_of(p), name))
        };
        same_name.or_else(near).map(|p| at(p, 1))
    }
}

pub(super) fn read(files: &[(String, String)], ends: &mut Ends) {
    let is_workflow = |path: &str| {
        path.starts_with(".github/workflows/")
            && (path.ends_with(".yml") || path.ends_with(".yaml"))
    };
    let tree = Tree {
        files,
        paths: files.iter().map(|(p, _)| p.as_str()).collect(),
    };
    for (path, text) in files.iter().filter(|(path, _)| is_workflow(path)) {
        let times = clock(text);
        if times.is_empty() {
            // `on: { schedule: [{ cron: .. }] }` in one line.
            let mut lines = text.lines().filter(|l| !l.trim_start().starts_with('#'));
            if text.contains("schedule") && lines.any(|l| l.contains("cron:")) {
                ends.not_read.push(NotRead {
                    place: Place::top(path),
                    why: Why::FormNotRead,
                });
            }
            continue;
        }
        let judged = times.iter();
        let judged = judged.filter_map(|(line, time)| times::time(time, Form::Five, path, *line));
        ends.times.extend(judged);
        for job in jobs(text) {
            let mut reader = Reader {
                tree: &tree,
                path,
                text,
                job: &job,
                ends,
            };
            for step in &job.steps {
                reader.step(step);
            }
        }
    }
}

/// The times under `schedule:`, with their lines.
fn clock(text: &str) -> Vec<(usize, &str)> {
    let mut found = Vec::new();
    let mut around: Option<usize> = None;
    for (line, i) in text.lines().zip(1..) {
        let inner = line.trim_start();
        if inner.is_empty() || inner.starts_with('#') {
            continue;
        }
        let depth = line.len() - inner.len();
        if let Some(outer) = around {
            // The list may stand as deep as its key.
            if depth > outer || (depth == outer && inner.starts_with('-')) {
                let item = inner.trim_start_matches('-').trim_start();
                found.extend(item.strip_prefix("cron:").map(|time| (i, value(time))));
                continue;
            }
        }
        if inner.starts_with("jobs:") {
            break;
        }
        around = (inner.trim_end() == "schedule:").then_some(depth);
    }
    found
}

/// The value behind a key, without its quotes and a comment.
fn value(text: &str) -> &str {
    let text = text.trim();
    if let Some(inner) = times::quoted(text) {
        return inner;
    }
    text.split(" #").next().unwrap_or(text).trim_end()
}

#[derive(Default)]
struct Job<'t> {
    /// The folder that every step starts in, when the job says one.
    folder: Option<&'t str>,
    steps: Vec<Step<'t>>,
}

/// One item under `steps:`.
#[derive(Default)]
struct Step<'t> {
    folder: Option<&'t str>,
    uses: Option<(usize, &'t str)>,
    /// `with:` names another repository, another state of it, or another folder for it.
    is_other_checkout: bool,
    /// The lines of `run:`.
    script: Vec<(usize, &'t str)>,
}

/// Read by how deep the lines stand. What this doesn't know, it leaves out.
fn jobs(text: &str) -> Vec<Job<'_>> {
    let mut jobs: Vec<Job<'_>> = Vec::new();
    let mut for_all: Option<&str> = None;
    // How deep `jobs:`' own keys, the list of steps, and an open script stand.
    let (mut in_jobs, mut of_job, mut of_list) = (false, None, None);
    let mut script: Option<usize> = None;
    for (line, i) in text.lines().zip(1..) {
        let inner = line.trim_start();
        let depth = line.len() - inner.len();
        if inner.is_empty() {
            continue;
        }
        if script.is_some_and(|key| depth > key) {
            let step = jobs.last_mut().and_then(|j| j.steps.last_mut());
            if let Some(step) = step {
                step.script.push((i, inner));
            }
            continue;
        }
        script = None;
        if inner.starts_with('#') {
            continue;
        }
        if depth == 0 {
            in_jobs = inner.starts_with("jobs:");
            continue;
        }
        if in_jobs && depth <= *of_job.get_or_insert(depth) {
            jobs.push(Job {
                folder: for_all,
                ..Job::default()
            });
            of_list = None;
            continue;
        }
        if inner.trim_end() == "steps:" {
            of_list = Some(None);
            continue;
        }
        let is_item = inner.starts_with("- ");
        if let (Some(list), true) = (of_list.as_mut(), is_item) {
            if depth <= *list.get_or_insert(depth) {
                if let Some(job) = jobs.last_mut() {
                    job.steps.push(Step::default());
                }
            }
        }
        let item = inner.strip_prefix("- ").unwrap_or(inner);
        let key_depth = depth + inner.len() - item.len();
        let Some((key, rest)) = item.trim_start().split_once(':') else {
            continue;
        };
        let written = value(rest);
        let job = jobs.last_mut();
        let step = job
            .and_then(|j| j.steps.last_mut())
            .filter(|_| of_list.is_some());
        match (key, step) {
            ("working-directory", Some(step)) => step.folder = Some(written),
            ("working-directory", None) => match jobs.last_mut() {
                Some(job) => job.folder = Some(written),
                None => for_all = Some(written),
            },
            ("uses", Some(step)) => step.uses = Some((i, written)),
            ("repository" | "ref" | "path", Some(step)) => step.is_other_checkout = true,
            ("run", Some(step)) => {
                if rest.trim_start().starts_with(['|', '>']) {
                    script = Some(key_depth);
                } else {
                    step.script.push((i, written));
                }
            }
            _ => {}
        }
    }
    jobs
}

struct Reader<'a, 'f> {
    tree: &'a Tree<'f>,
    path: &'a str,
    text: &'a str,
    job: &'a Job<'a>,
    ends: &'a mut Ends,
}

impl Reader<'_, '_> {
    /// Whether the job works on the files of this repository as they are.
    fn has_the_files(&self) -> bool {
        let is_checkout = |s: &&Step<'_>| {
            s.uses
                .is_some_and(|(_, u)| u.starts_with("actions/checkout"))
        };
        let mut all = self.job.steps.iter().filter(is_checkout).peekable();
        all.peek().is_some() && all.all(|s| !s.is_other_checkout)
    }

    fn step(&mut self, step: &Step<'_>) {
        if let Some((line, used)) = step.uses {
            if let Some(folder) = used.strip_prefix("./") {
                let folder = folder.trim_end_matches('/');
                let mut own = ["action.yml", "action.yaml"].iter();
                let is_there =
                    own.any(|f| self.tree.paths.contains(format!("{folder}/{f}").as_str()));
                let end = match is_there {
                    true => End::Found,
                    false => self.missing_action(folder),
                };
                self.start(Thing::File, used, line, end);
            }
        }
        let mut folder = join("", step.folder.or(self.job.folder).unwrap_or("."));
        let mut lines = step.script.iter().peekable();
        while let Some((i, line)) = lines.next() {
            let mut whole = line.trim_end().to_string();
            // `python a.py \` goes on in the next line.
            while whole.ends_with('\\') {
                whole.pop();
                match lines.next() {
                    Some((_, more)) => whole.push_str(more.trim_end()),
                    None => break,
                }
            }
            if whole.starts_with('#') {
                continue;
            }
            // What stands between two marks is the text of a file.
            if whole.contains("<<") {
                return;
            }
            let is_tolerated = whole.contains("||") || whole.contains("[ ");
            let (outer, inner) = inside(&whole);
            let inner = inner.into_iter().flat_map(commands);
            for command in commands(&outer).into_iter().chain(inner) {
                if let ["cd" | "pushd", to] = command.as_slice() {
                    folder = folder.and_then(|f| join(&f, to));
                    continue;
                }
                self.command(&command, folder.as_deref(), is_tolerated, *i);
            }
        }
    }

    fn start(&mut self, thing: Thing, name: &str, line: usize, end: End) {
        let place = at(self.path, line);
        let (name, end) = match shown(name) {
            Some(name) => (name, end),
            None => ("(not shown)".to_string(), End::NotShown(Why::NameNotShown)),
        };
        self.ends.starts.push(Start {
            thing,
            name,
            end,
            place,
        });
    }

    fn command(&mut self, words: &[&str], folder: Option<&str>, is_tolerated: bool, line: usize) {
        let words = without_how(words);
        let Some((&program, rest)) = words.split_first() else {
            return;
        };
        let Some(folder) = folder else {
            return;
        };
        if program == "curl" {
            self.asks(rest, line);
            return;
        }
        let Some((thing, name, end)) = self.started(program, rest, folder) else {
            return;
        };
        let end = match end {
            // The right file stands beside it, whatever else was not read.
            End::Missing(Some(near)) if self.has_the_files() && is_slip(&name, &near.file) => {
                End::NotThere(Some(near))
            }
            End::Missing(_) | End::NotThere(_) if is_tolerated || !self.has_the_files() => {
                End::NotShown(Why::MadeWhileItRuns)
            }
            end => end,
        };
        self.start(thing, &name, line, end);
    }

    /// What a command starts, when that is something of the repository.
    fn started(&self, program: &str, rest: &[&str], folder: &str) -> Option<(Thing, String, End)> {
        let plain: Vec<&str> = rest
            .iter()
            .copied()
            .filter(|w| !w.starts_with('-'))
            .collect();
        let name = program.rsplit('/').next().unwrap_or(program);
        match name {
            "npm" | "pnpm" | "yarn" | "bun" => return self.script(name, rest, &plain, folder),
            "make" => return self.target(rest, folder),
            _ => {}
        }
        let is_interpreter = matches!(
            name,
            "python"
                | "python3"
                | "py"
                | "node"
                | "bash"
                | "sh"
                | "zsh"
                | "tsx"
                | "ts-node"
                | "bun"
                | "deno"
                | "ruby"
                | "php"
                | "perl"
                | "source"
                | "."
        );
        if name.starts_with("python") && rest.first() == Some(&"-m") {
            return self.module(rest.get(1)?, folder);
        }
        let is_code = |w: &&&str| CODE.iter().any(|end| w.ends_with(end));
        let file = if is_interpreter {
            // The first word that is no flag, or stands behind one that takes a value.
            rest.iter().find(is_code).copied()?
        } else if is_code(&&program) && (program.contains('/') || program.ends_with(".py")) {
            program
        } else {
            return None;
        };
        if rest.contains(&"-c") || rest.contains(&"-e") {
            return None;
        }
        let Some(path) = join(folder, file) else {
            let is_absolute = file.starts_with(['/', '~']);
            let end = End::NotShown(Why::NameNotShown);
            return (!is_absolute).then(|| (Thing::File, file.to_string(), end));
        };
        if !self.tree.paths.contains(path.as_str()) {
            return Some((Thing::File, file.to_string(), self.missing_file(&path)));
        }
        if file.ends_with("manage.py") {
            let after = rest.iter().position(|w| *w == file).map_or(0, |i| i + 1);
            let command = rest.get(after).filter(|w| !w.starts_with('-'))?;
            return Some((
                Thing::Command,
                (*command).to_string(),
                self.of_django(command),
            ));
        }
        Some((Thing::File, file.to_string(), End::Found))
    }

    /// The folder of an own action that isn't there.
    fn missing_action(&self, folder: &str) -> End {
        let (around, name) = folder.rsplit_once('/').unwrap_or(("", folder));
        let mut actions = self.tree.paths.iter().filter(|p| {
            let own = p.strip_suffix("/action.yml");
            own.or(p.strip_suffix("/action.yaml")).is_some_and(|own| {
                own.rsplit_once('/').unwrap_or(("", own)).0 == around && is_slip(name, own)
            })
        });
        match actions.next().filter(|_| self.has_the_files()) {
            Some(near) => End::NotThere(Some(at(near, 1))),
            None => self.missing_file(folder),
        }
    }

    /// Why a file that isn't there may still be there when the step runs.
    fn missing_file(&self, path: &str) -> End {
        if crate::model_calls::skipped(path) {
            return End::NotShown(Why::NotLookedAt);
        }
        let name = path.rsplit('/').next().unwrap_or(path);
        let parts: Vec<&str> = path.split('/').collect();
        let is_built = parts.iter().any(|p| BUILT.contains(p));
        let folder = path.rsplit_once('/').map(|(f, _)| f);
        // A build may make the whole folder.
        let is_made = !name.ends_with(".py")
            && !name.ends_with(".sh")
            && folder.is_some_and(|f| !self.tree.holds_folder(f));
        let is_written = self.text.lines().any(|line| writes(line, name));
        let ignored = self
            .tree
            .files
            .iter()
            .filter(|(p, _)| p.ends_with(".gitignore"));
        let is_ignored = ignored.flat_map(|(_, text)| text.lines()).any(|line| {
            let line = line.trim().trim_matches('/');
            !line.is_empty() && (line == name || parts.contains(&line) || line == path)
        });
        if is_built
            || is_made
            || is_written
            || is_ignored
            || self.text.contains("download-artifact")
        {
            return End::NotShown(Why::MadeWhileItRuns);
        }
        End::Missing(self.tree.nearest(path))
    }

    /// `python -m app.jobs.clean`.
    fn module(&self, module: &str, folder: &str) -> Option<(Thing, String, End)> {
        let path = module.replace('.', "/");
        let first = module.split('.').next()?;
        let roots = [folder.to_string(), join(folder, "src")?];
        let mut has_first = false;
        for root in roots {
            let within = |p: &str| {
                if root.is_empty() {
                    p.to_string()
                } else {
                    format!("{root}/{p}")
                }
            };
            let ends = [
                format!("{path}.py"),
                format!("{path}/__main__.py"),
                format!("{path}/__init__.py"),
            ];
            if ends
                .iter()
                .any(|e| self.tree.paths.contains(within(e).as_str()))
            {
                return Some((Thing::File, module.to_string(), End::Found));
            }
            has_first |= self
                .tree
                .paths
                .contains(within(&format!("{first}/__init__.py")).as_str());
        }
        if crate::model_calls::skipped(&format!("{path}.py")) {
            let end = End::NotShown(Why::NotLookedAt);
            return has_first.then(|| (Thing::File, module.to_string(), end));
        }
        // `python -m pytest` runs a package.
        has_first.then(|| (Thing::File, module.to_string(), End::Missing(None)))
    }

    fn script(
        &self,
        program: &str,
        rest: &[&str],
        plain: &[&str],
        folder: &str,
    ) -> Option<(Thing, String, End)> {
        let takes_folder = |w: &&str| {
            matches!(
                *w,
                "-w" | "-C"
                    | "-r"
                    | "-F"
                    | "--prefix"
                    | "--workspace"
                    | "--filter"
                    | "--cwd"
                    | "--dir"
            ) || w.starts_with("--workspace")
                || w.starts_with("--filter")
                || w.contains("prefix=")
        };
        let name = match plain {
            ["run" | "run-script", name, ..] => *name,
            [name @ ("test" | "start"), ..] if program != "bun" => *name,
            _ => return None,
        };
        if rest.contains(&"--if-present") || (program == "bun" && name.contains(['.', '/'])) {
            return None;
        }
        let end = if rest.iter().any(takes_folder) {
            End::NotShown(Why::NameNotShown)
        } else {
            let manifest = join(folder, "package.json")?;
            let text = self.tree.text(&manifest)?;
            let json: serde_json::Value = serde_json::from_str(text).ok()?;
            let scripts = json.get("scripts").and_then(|s| s.as_object());
            let names = || scripts.into_iter().flatten().map(|(name, _)| name.as_str());
            let line = |name: &str| {
                let written = format!("\"{name}\"");
                1 + text.lines().position(|l| l.contains(&written)).unwrap_or(0)
            };
            if names().any(|n| n == name)
                || (name == "start" && self.tree.paths.contains("server.js"))
            {
                End::Found
            } else if program != "npm" && self.is_program(&json, name) {
                End::Elsewhere
            } else {
                End::NotThere(
                    names()
                        .find(|n| is_near(n, name))
                        .map(|n| at(&manifest, line(n))),
                )
            }
        };
        Some((Thing::Script, name.to_string(), end))
    }

    /// `yarn run tsc` and `pnpm run tsc` start the program of a package too.
    fn is_program(&self, manifest: &serde_json::Value, name: &str) -> bool {
        ["dependencies", "devDependencies"].iter().any(|list| {
            let list = manifest.get(list).and_then(|l| l.as_object());
            list.is_some_and(|l| l.keys().any(|k| k.contains(name) || name == "tsc"))
        })
    }

    fn target(&self, rest: &[&str], folder: &str) -> Option<(Thing, String, End)> {
        let name = rest
            .first()
            .filter(|w| !w.starts_with('-') && !w.contains('='))?;
        let mut all = ["Makefile", "makefile", "GNUmakefile"].iter();
        let file = all.find_map(|f| {
            let path = join(folder, f)?;
            self.tree.text(&path).map(|text| (path, text))
        });
        let (path, text) = file?;
        let targets = || {
            text.lines().zip(1..).flat_map(|(line, i)| {
                let (names, _) = line.split_once(':').unwrap_or_default();
                let names = if line.starts_with('\t') { "" } else { names };
                names.split_whitespace().map(move |n| (n, i))
            })
        };
        let hides = |line: &str| line.starts_with("include") || line.starts_with("-include");
        let end = if targets().any(|(n, _)| n == *name) {
            End::Found
        } else if text.lines().any(hides) || targets().any(|(n, _)| n.contains(['%', '$'])) {
            End::NotShown(Why::NameNotShown)
        } else {
            End::NotThere(
                targets()
                    .find(|(n, _)| is_near(n, name))
                    .map(|(_, i)| at(&path, i)),
            )
        };
        Some((Thing::Target, (*name).to_string(), end))
    }

    fn of_django(&self, command: &str) -> End {
        let own = self.tree.paths.iter().filter_map(|path| {
            let (folder, name) = path.rsplit_once('/')?;
            let is_one = folder.ends_with("management/commands") && !name.starts_with('_');
            Some((name.strip_suffix(".py").filter(|_| is_one)?, *path))
        });
        let own: Vec<(&str, &str)> = own.collect();
        if own.iter().any(|(name, _)| *name == command) {
            return End::Found;
        }
        if OF_DJANGO.contains(&command) {
            return End::Elsewhere;
        }
        match own.iter().find(|(name, _)| is_near(name, command)) {
            Some((_, path)) => End::Missing(Some(at(path, 1))),
            None => End::NotShown(Why::MayBeOfAPackage),
        }
    }

    /// `curl -X POST "$APP_URL/api/cron/daily"`.
    fn asks(&mut self, words: &[&str], line: usize) {
        let Some(url) = words
            .iter()
            .find(|w| w.contains("://") || w.starts_with(['$', '{']))
        else {
            return;
        };
        let (host, path) = match url.split_once("://") {
            Some((_, rest)) => rest.split_at(rest.find('/').unwrap_or(rest.len())),
            // `${{ secrets.APP_URL }}` lost its spaces in `commands`.
            None => url.split_at(url.find('/').unwrap_or(url.len())),
        };
        let is_written = !host.contains('$');
        let is_part_shown = !path.contains('$') && path.len() > 1;
        let behind = |flags: &[&str]| {
            let i = words.iter().position(|w| flags.contains(w))?;
            words.get(i + 1).map(|m| m.to_ascii_uppercase())
        };
        let sends = words
            .iter()
            .any(|w| w.starts_with("--data") || w.starts_with("--json") || *w == "-d");
        let named = behind(&["-X", "--request"]);
        let glued = words
            .iter()
            .find_map(|w| w.strip_prefix("-X").filter(|m| !m.is_empty()));
        let implied = if sends { "POST" } else { "GET" };
        let method = named.or(glued.map(str::to_ascii_uppercase));
        let is_short = |w: &&str| w.starts_with('-') && !w.starts_with("--");
        let follows = words.contains(&"--location")
            || words
                .iter()
                .filter(|w| is_short(w))
                .any(|w| w.contains('L') && !w.starts_with("-X"));
        self.ends.calls.push(Call {
            method: Some(method.unwrap_or_else(|| implied.to_string())),
            address: Some(path).filter(|_| is_part_shown).and_then(Address::read),
            target: Target::Perhaps { is_written },
            when: None,
            follows_redirects: Some(follows),
            place: at(self.path, line),
        });
    }
}

/// `folder` and what a command names from there. `None` when that leaves the repository or holds a
/// part that only the run knows.
fn join(folder: &str, more: &str) -> Option<String> {
    if more.starts_with(['/', '~']) || more.contains(['$', '*', '`', '{']) {
        return None;
    }
    let mut parts: Vec<&str> = folder.split('/').filter(|p| !p.is_empty()).collect();
    for part in more.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

/// Whether the last part of `name` is that of `near` with a letter wrong, and no other number of a
/// row: `step1.py` and `step2.py`.
fn is_slip(name: &str, near: &str) -> bool {
    let file = |path: &str| path.rsplit('/').next().unwrap_or(path).to_string();
    let digits = |name: &str| -> String { name.chars().filter(char::is_ascii_digit).collect() };
    let (name, near) = (file(name), file(near));
    digits(&name) == digits(&near) && crate::setting_ends::names::is_slip(&name, &near)
}

/// Whether a command of the line makes a file called `name`.
fn writes(line: &str, name: &str) -> bool {
    let Some((before, _)) = line.split_once(name) else {
        return false;
    };
    let moves = ["cp ", "mv ", "wget ", "curl ", "unzip "];
    let word = before.rsplit([' ', '\t']).next().unwrap_or_default();
    let ahead = before[..before.len() - word.len()].trim_end();
    let signs = [">", "-o", "-O", "--output", "tee", "touch"];
    moves.iter().any(|w| line.contains(w))
        || word.starts_with('>')
        || signs.iter().any(|sign| ahead.ends_with(sign))
}

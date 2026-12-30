//! Workflows of GitHub that run by the clock: the times, the files, scripts and commands that their
//! steps run, and the addresses they ask.

use std::collections::BTreeSet;

use super::form::{Address, Call, Ends, NotRead, Target, Why};
use super::image::in_image;
use super::shell::{commands, inside, without_how, CODE};
use super::starts::{at, is_near, shown, End, Start, Thing};
use super::steps::{clock, jobs, join, Job, Step};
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
pub(super) struct Tree<'f> {
    files: &'f [(String, String)],
    pub(super) paths: BTreeSet<&'f str>,
}

impl<'f> Tree<'f> {
    pub(super) fn of(files: &'f [(String, String)]) -> Self {
        Tree {
            files,
            paths: files.iter().map(|(p, _)| p.as_str()).collect(),
        }
    }

    fn text(&self, path: &str) -> Option<&'f str> {
        let mut all = self.files.iter();
        all.find(|(p, _)| p == path).map(|(_, text)| text.as_str())
    }

    pub(super) fn holds_folder(&self, folder: &str) -> bool {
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
            let beside = || self.paths.iter().filter(|p| folder_of(p) == folder);
            let slip = beside().find(|p| is_slip(name, p));
            slip.or_else(|| beside().find(|p| is_near(&name_of(p), name)))
        };
        same_name.or_else(near).map(|p| at(p, 1))
    }
}

pub(super) fn read(files: &[(String, String)], ends: &mut Ends) {
    let is_workflow = |path: &str| {
        path.starts_with(".github/workflows/")
            && (path.ends_with(".yml") || path.ends_with(".yaml"))
    };
    let tree = Tree::of(files);
    let mut run: Vec<(&str, &str)> = Vec::new();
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
        run.push((path, text));
    }
    // The last one is taken first.
    run.reverse();
    // A workflow that a scheduled one calls runs with the clock as well.
    let mut done: BTreeSet<&str> = BTreeSet::new();
    while let Some((path, text)) = run.pop() {
        crate::ends_stop::look();
        if !done.insert(path) {
            continue;
        }
        for job in jobs(text) {
            let mut reader = Reader {
                tree: &tree,
                path,
                text,
                job: &job,
                is_on_server: false,
                ends,
            };
            if let Some((line, called)) = job.calls {
                let called = called.strip_prefix("./").filter(|c| is_workflow(c));
                run.extend(called.and_then(|called| reader.calls(called, line)));
            }
            for step in &job.steps {
                reader.step(step);
            }
        }
    }
}

pub(super) struct Reader<'a, 'f> {
    pub(super) tree: &'a Tree<'f>,
    pub(super) path: &'a str,
    pub(super) text: &'a str,
    pub(super) job: &'a Job<'a>,
    /// The files lie on a server, which may hold more than the repository.
    pub(super) is_on_server: bool,
    pub(super) ends: &'a mut Ends,
}

impl<'f> Reader<'_, 'f> {
    /// The workflow of this repository that a job is. It comes from the same state as the one that
    /// calls it, so it has to be there.
    fn calls(&mut self, called: &str, line: usize) -> Option<(&'f str, &'f str)> {
        let mut files = self.tree.files.iter();
        let found = files.find(|(path, _)| path == called);
        let end = match found {
            Some(_) => End::Found,
            None => self.missing_file(called),
        };
        self.start(Thing::File, &format!("./{called}"), line, end);
        found.map(|(path, text)| (path.as_str(), text.as_str()))
    }

    pub(super) fn step(&mut self, step: &Step<'_>) {
        if let Some((line, used)) = step.uses {
            if let Some(folder) = used.strip_prefix("./") {
                let (folder, is_known) = self.job.here(folder.trim_end_matches('/'));
                let mut own = ["action.yml", "action.yaml"].iter();
                let is_there =
                    own.any(|f| self.tree.paths.contains(format!("{folder}/{f}").as_str()));
                let end = match is_there {
                    true => End::Found,
                    false if is_known => self.missing_action(&folder),
                    false => End::NotShown(Why::MadeWhileItRuns),
                };
                self.start(Thing::File, used, line, end);
            }
        }
        for (line, file) in &step.files {
            let Some(path) = join("", file) else {
                continue;
            };
            let (path, is_known) = self.job.here(&path);
            let end = match self.tree.paths.contains(path.as_str()) {
                true => End::Found,
                false => sure(self.missing_file(&path), file, is_known, false),
            };
            self.start(Thing::File, file, *line, end);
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
            if let Some(mark) = mark_of_text(&whole) {
                let is_end = |(_, line): &&(usize, &str)| line.trim() == mark;
                if lines.clone().any(|line| is_end(&line)) {
                    lines.by_ref().find(is_end);
                    continue;
                }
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
        if let Some((words, inside)) = in_image(words) {
            let words: Vec<&str> = words.iter().map(String::as_str).collect();
            let folder = folder.and_then(|f| join(f, &inside));
            return self.command(&words, folder.as_deref(), is_tolerated, line);
        }
        let Some((&program, rest)) = words.split_first() else {
            return;
        };
        let Some(folder) = folder else {
            return;
        };
        // `wget` without one of these loads a file.
        let is_asked = |w: &&str| {
            matches!(*w, "-" | "-O-" | "-qO-" | "/dev/null" | "--spider")
                || w.starts_with("--post-")
        };
        if program == "curl" || (program == "wget" && rest.iter().any(is_asked)) {
            self.asks(program, rest, line);
            return;
        }
        let Some((thing, name, end, is_known)) = self.started(program, rest, folder) else {
            return;
        };
        let is_unsure = self.is_on_server && thing == Thing::File;
        let end = sure(end, &name, is_known, is_tolerated || is_unsure);
        self.start(thing, &name, line, end);
    }

    /// What a command starts, when that is something of the repository, and whether the job shows
    /// that its files are there.
    fn started(
        &self,
        program: &str,
        rest: &[&str],
        folder: &str,
    ) -> Option<(Thing, String, End, bool)> {
        let (inside, is_known) = self.job.here(folder);
        let known = |(thing, name, end)| (thing, name, end, is_known);
        let plain: Vec<&str> = rest
            .iter()
            .copied()
            .filter(|w| !w.starts_with('-'))
            .collect();
        let name = program.rsplit('/').next().unwrap_or(program);
        match name {
            "npm" | "pnpm" | "yarn" | "bun" => {
                return self.script(name, rest, &plain, &inside).map(known)
            }
            "make" => return self.target(rest, &inside).map(known),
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
            return self.module(rest.get(1)?, &inside).map(known);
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
        // The program stands on the line itself. Behind the file such a flag is one of the file.
        let mut flags = rest.iter().take_while(|w| **w != file);
        if is_interpreter && flags.any(|w| matches!(*w, "-c" | "-e")) {
            return None;
        }
        let Some(path) = join(folder, file) else {
            let is_absolute = file.starts_with(['/', '~']);
            let end = End::NotShown(Why::NameNotShown);
            return (!is_absolute).then(|| (Thing::File, file.to_string(), end, is_known));
        };
        let (path, is_known) = self.job.here(&path);
        if !self.tree.paths.contains(path.as_str()) {
            let end = self.missing_file(&path);
            return Some((Thing::File, file.to_string(), end, is_known));
        }
        if file.ends_with("manage.py") {
            let after = rest.iter().position(|w| *w == file).map_or(0, |i| i + 1);
            let command = rest.get(after).filter(|w| !w.starts_with('-'))?;
            return Some((
                Thing::Command,
                (*command).to_string(),
                self.of_django(command),
                is_known,
            ));
        }
        Some((Thing::File, file.to_string(), End::Found, is_known))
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
        match actions.next() {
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
        let near = self.tree.nearest(path);
        // What is loaded may have any name, but hardly that of a file here with a letter wrong.
        let is_loaded = self.text.contains("download-artifact")
            && !near.as_ref().is_some_and(|n| is_slip(name, &n.file));
        if is_built || is_made || is_written || is_ignored || is_loaded {
            return End::NotShown(Why::MadeWhileItRuns);
        }
        End::Missing(near)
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

    /// `curl -X POST "$APP_URL/api/cron/daily"`, and `wget`, which follows redirects by itself.
    fn asks(&mut self, program: &str, words: &[&str], line: usize) {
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
        // `127.0.0.1:$PORT` is a written host.
        let is_written = !host.split(':').next().unwrap_or(host).contains('$');
        let is_part_shown = !path.contains('$') && path.len() > 1;
        let behind = |flags: &[&str]| {
            let i = words.iter().position(|w| flags.contains(w))?;
            words.get(i + 1).map(|m| m.to_ascii_uppercase())
        };
        let sends = words.iter().any(|w| match program {
            "wget" => w.starts_with("--post-"),
            _ => w.starts_with("--data") || w.starts_with("--json") || *w == "-d",
        });
        let named = behind(&["-X", "--request"]);
        let glued = words
            .iter()
            .find_map(|w| w.strip_prefix("-X").filter(|m| !m.is_empty()));
        let implied = if sends { "POST" } else { "GET" };
        let method = named.or(glued.map(str::to_ascii_uppercase));
        let is_short = |w: &&str| w.starts_with('-') && !w.starts_with("--");
        let follows = program == "wget"
            || words.contains(&"--location")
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

/// The mark that ends the text which starts on `line`: `EOF` of `cat > a.txt <<'EOF'`.
fn mark_of_text(line: &str) -> Option<&str> {
    let mut starts = line.match_indices("<<").map(|(i, _)| i);
    let start = starts.next()?;
    // `echo 'text<<END'` writes an output with more than one line.
    let is_in = |quote: char| line[..start].matches(quote).count() % 2 == 1;
    if is_in('"') || is_in('\'') {
        return None;
    }
    // `<<< "$A"` is one word on the same line.
    let rest = &line[start + 2..];
    if rest.starts_with('<') {
        return None;
    }
    let rest = rest.trim_start_matches(['-', ' ']);
    let end = rest.find([' ', ')', ';', '|', '>']).unwrap_or(rest.len());
    Some(rest[..end].trim_matches(['"', '\'', '\\']))
}

/// What is sure of a start without its other end. A step that may fail is no fault, unless the right
/// file stands beside it.
fn sure(end: End, name: &str, is_known: bool, is_tolerated: bool) -> End {
    match end {
        // Whatever else was not read.
        End::Missing(Some(near)) if is_known && is_slip(name, &near.file) => {
            End::NotThere(Some(near))
        }
        End::Missing(_) | End::NotThere(_) if is_tolerated || !is_known => {
            End::NotShown(Why::MadeWhileItRuns)
        }
        end => end,
    }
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

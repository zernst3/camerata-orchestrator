//! Cron files: `crontab`, `*.cron`, the files in `cron.d`, and the lines that a Dockerfile or a script
//! of the shell puts there (`echo "0 3 * * * python /app/a.py" | crontab -`).
//!
//! A path in such a line is one of the server. Which folder of the server holds the repository is not
//! shown, so the end of the path is looked up: `/app/scripts/a.py` is `scripts/a.py`. A file that has
//! no such end here is a fault only when the right one with a wrong letter stands beside it.

use super::form::Ends;
use super::steps::{join, Job, Step};
use super::times::{self, Form};
use super::workflow::{Reader, Tree};
use crate::model_calls::skipped;

/// Users in front of the command in the table of the system.
const USERS: [&str; 9] = [
    "root", "www-data", "nobody", "app", "appuser", "django", "node", "ubuntu", "deploy",
];
/// Endings of files that are no table, whatever they are called.
const NO_TABLE: [&str; 10] = [
    ".py", ".js", ".ts", ".tsx", ".html", ".md", ".json", ".yml", ".yaml", ".sh",
];

pub(super) fn read(files: &[(String, String)], ends: &mut Ends) {
    let tree = Tree::of(files);
    for (path, text) in files.iter().filter(|(path, _)| !skipped(path)) {
        let file = path.rsplit('/').next().unwrap_or(path);
        let is_script = file.starts_with("Dockerfile") || file.ends_with(".sh");
        let is_table = is_table(path, file);
        let may_fill_one = is_script && text.contains("cron");
        if !(is_table || may_fill_one) {
            continue;
        }
        for (line, i) in text.lines().zip(1..) {
            let line = line.trim();
            let entry = match is_table {
                _ if line.starts_with('#') => None,
                true => entry(line),
                false => quoted(line).find_map(entry),
            };
            let Some((time, command)) = entry else {
                continue;
            };
            ends.times.extend(times::time(&time, Form::Five, path, i));
            let server = Server {
                tree: &tree,
                path,
                text,
            };
            server.run(without_user(command, path), None, i, ends);
        }
    }
}

/// A file with commands that run on a server.
pub(super) struct Server<'a, 'f> {
    pub(super) tree: &'a Tree<'f>,
    pub(super) path: &'a str,
    pub(super) text: &'a str,
}

impl Server<'_, '_> {
    /// Read one command, which starts in `folder` of the repository when the file says so.
    pub(super) fn run(&self, command: &str, folder: Option<&str>, line: usize, ends: &mut Ends) {
        let command = self.tree.on_server(command, folder.is_some());
        let job = Job {
            folder,
            calls: None,
            steps: vec![Step {
                uses: Some((line, "actions/checkout")),
                ..Step::default()
            }],
        };
        let step = Step {
            script: vec![(line, command.as_str())],
            ..Step::default()
        };
        let mut reader = Reader {
            tree: self.tree,
            path: self.path,
            text: self.text,
            job: &job,
            is_on_server: true,
            ends,
        };
        reader.step(&step);
    }
}

fn is_table(path: &str, file: &str) -> bool {
    let is_named = file.starts_with("crontab") || file.ends_with(".cron");
    let is_in = |folder: &str| format!("/{path}").contains(&format!("/{folder}/"));
    (is_named || file.ends_with(".crontab") || is_in("cron.d") || is_in("crontabs"))
        && !NO_TABLE.iter().any(|end| file.ends_with(end))
}

/// The time and the command of one line. A time that nobody can judge is none.
fn entry(line: &str) -> Option<(String, &str)> {
    let mut rest = line;
    let mut time = Vec::new();
    for _ in 0..5 {
        let (field, behind) = rest.split_once([' ', '\t'])?;
        time.push(field);
        rest = behind.trim_start();
    }
    let time = time.join(" ");
    let is_time = times::of_text(&time, Form::Five).is_some() && !rest.is_empty();
    is_time.then_some((time, rest))
}

/// What stands between quotes on a line.
fn quoted(line: &str) -> impl Iterator<Item = &str> {
    ['"', '\''].into_iter().filter_map(move |quote| {
        let (_, rest) = line.split_once(quote)?;
        Some(rest.rsplit_once(quote)?.0)
    })
}

fn without_user<'l>(command: &'l str, path: &str) -> &'l str {
    let (first, rest) = command.split_once([' ', '\t']).unwrap_or((command, ""));
    let is_of_system = format!("/{path}").contains("/cron.d/");
    let is_user = USERS.contains(&first) || (is_of_system && !first.contains(['/', '.', '=']));
    match is_user && !rest.is_empty() {
        true => rest.trim_start(),
        false => command,
    }
}

impl Tree<'_> {
    /// The command with the paths of the server written as those of the repository.
    fn on_server(&self, command: &str, has_folder: bool) -> String {
        let mut into = false;
        let is_moved = has_folder || command.contains("cd ");
        let words = command.split(' ').map(|word| {
            let is_folder = std::mem::replace(&mut into, word == "cd");
            let bare = word.trim_matches(['"', '\'', ';']);
            let is_path = bare.starts_with(['/', '~', '$', '_']) && bare.contains('/');
            if !is_path || word.contains("://") {
                let own = self.only(bare).filter(|_| !is_moved);
                return own.map_or(word.to_string(), |own| word.replace(bare, own));
            }
            let own = match is_folder {
                true => Some(self.own_folder(bare, command)),
                false => self.own(bare),
            };
            own.map_or(word.to_string(), |own| word.replace(bare, &own))
        });
        words.collect::<Vec<_>>().join(" ")
    }

    /// The one file that `path` can be when the command starts in a folder that is not shown.
    fn only(&self, path: &str) -> Option<&str> {
        let is_code = super::shell::CODE.iter().any(|end| path.ends_with(end));
        if !is_code || self.paths.contains(path) {
            return None;
        }
        let end = format!("/{}", path.trim_start_matches("./"));
        let mut all = self.paths.iter().filter(|p| p.ends_with(&end));
        all.next().copied().filter(|_| all.next().is_none())
    }

    /// The folder that a command goes to. `/app` may be the repository or its folder `app`: the one
    /// that holds a file the command names.
    fn own_folder(&self, path: &str, command: &str) -> String {
        let mut own: Vec<String> = ends(path).filter(|end| self.holds_folder(end)).collect();
        own.push(".".to_string());
        let holds = |folder: &String| {
            command.split([' ', ';', '&']).any(|word| {
                let file = join("", folder).and_then(|folder| join(&folder, word));
                file.is_some_and(|file| self.paths.contains(file.as_str()))
            })
        };
        let best = own.iter().position(holds).unwrap_or(0);
        own.swap_remove(best)
    }

    /// The path of the repository that `path` of the server most likely is.
    fn own(&self, path: &str) -> Option<String> {
        let beside = |end: &String| {
            let folder = end.rsplit_once('/').map(|(folder, _)| folder);
            folder.is_some_and(|folder| self.holds_folder(folder))
        };
        let there = ends(path).find(|end| self.paths.contains(end.as_str()));
        there.or_else(|| ends(path).find(beside))
    }
}

/// `/srv/shop/a.py`, `srv/shop/a.py`, `shop/a.py` and `a.py`, without the first slash.
fn ends(path: &str) -> impl Iterator<Item = String> + '_ {
    let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
    (0..parts.len()).map(move |i| parts[i..].join("/"))
}

//! Who opens the file behind `MAIL_KEY_FILE`. Handing over a secret as a file is usual with images: a
//! start script, code or a package takes `_FILE` off the end and puts what stands in the file into
//! `MAIL_KEY`. Some take every setting so, some only those they are called with.

use super::mentions::{is_page, is_remark};
use super::prose::Prose;
use crate::model_calls::skipped;

/// What stands behind the name of the setting.
pub(super) const OF_FILE: &str = "_FILE";

/// What asks for the end of a name.
const ASKS: [&str; 15] = [
    "== ",
    "%_FILE",
    "%%_FILE",
    "*_FILE",
    "HasSuffix",
    "_FILE$",
    "_FILE=",
    "compgen",
    "end_with",
    "endsWith",
    "endswith",
    "grep",
    "removesuffix",
    "ends_with",
    "sed ",
];

/// What makes small letters of a name, or capitals.
const CASES: [&str; 5] = ["lower", "upper", "casefold", "toLowerCase", "toUpperCase"];

/// Whether the file behind the longer name is opened.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Opens {
    No,
    /// Something does it for settings, and nothing shows that it does for this one.
    Maybe,
    Surely,
}

/// Which names a line of code takes the end off.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Takes {
    /// Those that it is called with.
    Named,
    Every,
}

/// The files that open such files.
pub(super) struct Readers<'f> {
    files: &'f [(String, String)],
    /// What each takes, and whether that is for the app.
    found: Vec<(Takes, bool)>,
}

impl<'f> Readers<'f> {
    /// `stores` are the folders of the images of other programs, such as a database.
    pub(super) fn read(files: &'f [(String, String)], stores: &[String]) -> Self {
        let mut found = Vec::new();
        for (path, text) in files.iter().filter(|(p, _)| !is_page(p) && !skipped(p)) {
            let is_near = [OF_FILE, "_file", "FILE\"", "FILE'", "FileAwareEnv"];
            if !is_near.iter().any(|word| text.contains(word)) {
                continue;
            }
            crate::ends_stop::look_now();
            let is_of_the_app = !stores.iter().any(|s| super::images::lies_in(path, s));
            let takes = for_code(path, text).filter_map(takes).max();
            found.extend(takes.map(|takes| (takes, is_of_the_app)));
        }
        Readers { files, found }
    }

    pub(super) fn opens(&self, setting: &str) -> Opens {
        let all = self.found.iter().map(|(takes, is_of_the_app)| match takes {
            _ if !is_of_the_app => Opens::Maybe,
            Takes::Every => Opens::Surely,
            Takes::Named if self.is_handed_over(setting) => Opens::Surely,
            Takes::Named => Opens::Maybe,
        });
        all.max().unwrap_or(Opens::No)
    }

    /// Whether some code or script calls something with the name of the setting.
    fn is_handed_over(&self, setting: &str) -> bool {
        let own = self.files.iter();
        let mut own = own.filter(|(p, t)| t.contains(setting) && !is_page(p) && !skipped(p));
        own.any(|(path, text)| {
            let is_script = !is_code(path);
            for_code(path, text).any(|line| {
                line.match_indices(setting).any(|(at, _)| {
                    let (before, after) = (&line[..at], &line[at + setting.len()..]);
                    is_argument(before, after, is_script && is_shell(path, text))
                })
            })
        })
    }
}

fn is_code(path: &str) -> bool {
    let ends = [".py", ".js", ".mjs", ".cjs", ".ts", ".tsx", ".jsx"];
    ends.iter().any(|end| path.ends_with(end))
}

fn is_shell(path: &str, text: &str) -> bool {
    path.ends_with(".sh") || path.ends_with(".bash") || text.starts_with("#!")
}

/// The lines of a file that are no remark.
fn for_code<'t>(path: &str, text: &'t str) -> impl Iterator<Item = &'t str> {
    let prose = is_code(path).then(|| Prose::of(text, path.ends_with(".py")));
    text.lines().filter_map(move |line| {
        let start = line.as_ptr() as usize - text.as_ptr() as usize;
        let own = line.len() - line.trim_start().len();
        match &prose {
            Some(prose) => {
                // What stands behind the code of the line is for a person too.
                let end = line.char_indices().map(|(i, _)| i);
                let end = end.skip_while(|i| *i < own);
                let end = end.into_iter().find(|i| prose.holds(start + i));
                match end {
                    Some(end) if end <= own => None,
                    Some(end) if line[end..].starts_with(['#', '/']) => Some(&line[..end]),
                    _ => Some(line),
                }
            }
            None if is_remark(line) => None,
            None => Some(line.split(" #").next().unwrap_or(line)),
        }
    })
}

/// Whether what stands around a name hands it to a function or a loop: `file_env MAIL_KEY`,
/// `secret("MAIL_KEY")`. `os.environ["MAIL_KEY"]` only reads it.
fn is_argument(before: &str, after: &str, is_shell: bool) -> bool {
    let is_part = |c: char| c.is_ascii_alphanumeric() || c == '_';
    if before.ends_with(is_part) || after.starts_with(is_part) {
        return false;
    }
    let is_quoted = before.ends_with(['"', '\'']) && after.starts_with(['"', '\'']);
    let owner = before.trim_end_matches(['"', '\'', ' ']);
    let reads = ["environ[", "environ.get(", "getenv(", "env[", "env.get("];
    let is_read = reads.iter().any(|read| owner.ends_with(read));
    let is_bare = is_shell
        && !before.trim().is_empty()
        && !before.ends_with(['$', '{', '%', '#'])
        && !before.trim_end().ends_with("export")
        && !after.starts_with('=');
    (is_quoted && !is_read) || is_bare
}

/// Whether a line takes the end off the names of settings.
fn takes(line: &str) -> Option<Takes> {
    if line.contains("FileAwareEnv") {
        return Some(Takes::Every);
    }
    let asks = ASKS.iter().any(|word| line.contains(word));
    let ends_so = |word: &str| {
        let quotes = ['"', '\''];
        quotes
            .iter()
            .any(|q| line.contains(&format!("{q}{word}{q}")))
    };
    let is_case = CASES.iter().any(|word| line.contains(word));
    if asks && (ends_so("FILE") || (is_case && ends_so("_file"))) {
        return Some(Takes::Every);
    }
    let is_part = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let all = line.match_indices(OF_FILE).filter_map(|(at, _)| {
        let (before, after) = (&line[..at], &line[at + OF_FILE.len()..]);
        if after.starts_with(is_part) {
            return None;
        }
        let name = before.trim_end_matches(is_part);
        let word = &before[name.len()..];
        // `$1_FILE`, `${name}_FILE`, `%s_FILE` and `name + "_FILE"`.
        let is_counted = !word.is_empty() && word.bytes().all(|b| b.is_ascii_digit());
        let is_filled = (name.ends_with('$') && is_counted) || (name.ends_with('%') && word == "s");
        if !word.is_empty() && !is_filled {
            return None;
        }
        let owner = before.trim_end_matches(['"', '\'', '`', ' ']);
        let is_joined = before.ends_with('}') || owner.ends_with('+');
        match asks && !is_filled && !is_joined {
            true => Some(Takes::Every),
            false => Some(Takes::Named),
        }
    });
    all.max()
}

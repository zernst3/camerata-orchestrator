//! Names that differ only in their spelling (#1776). Many apps and servers change the names on the
//! way (`dueDate` in one, `due_date` in the other) in a setting, an alias, a serializer or a helper
//! around every request, and then nothing is wrong. So such a difference is a problem only when the
//! reviewer names the places where a change would stand, has read them, and has read every line
//! that looks like one.

mod signs;
mod way;

use std::collections::BTreeSet;

use super::answers::{ReadAt, SpellingRead};
use super::RepoCode;
use way::Lines;

/// The most lines the reviewer is asked to read. Code with more of them changes names as a rule.
const MOST_SIGNS: usize = 40;

/// What a question about the spelling of names needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spelling {
    /// The lines that may change it, with their path in the room.
    pub signs: Vec<(String, usize)>,
    /// There are more of them than anybody is asked to read.
    pub too_many: bool,
    /// The folders of the two sides in the room.
    app: String,
    server: String,
}

impl Spelling {
    pub fn of(app: &RepoCode, server: &RepoCode) -> Self {
        let mut signs: Vec<(String, usize)> = Vec::new();
        let sides = match app.repo == server.repo {
            true => vec![app],
            false => vec![app, server],
        };
        for side in sides {
            for (path, text) in &side.files {
                let lines = signs::certain(path, text).into_iter();
                signs.extend(lines.map(|n| (side.in_room(path), n)));
            }
        }
        let too_many = signs.len() > MOST_SIGNS;
        signs.truncate(MOST_SIGNS);
        Spelling {
            signs,
            too_many,
            app: app.folder.clone(),
            server: server.folder.clone(),
        }
    }

    /// Whether the reviewer showed that the names arrive as they are written. The error is what it
    /// still has to do, empty when nothing helps.
    pub fn is_ruled_out(
        &self,
        said: Option<&SpellingRead>,
        call: &Lines,
        route: Option<&Lines>,
        code: &[RepoCode],
        read: impl Fn(&str, usize) -> bool,
    ) -> Result<(), String> {
        if self.too_many {
            return Err(String::new());
        }
        let Some(said) = said else {
            return Err(
                "write down `spelling`: whether the names stay as they are written, and the lines \
                 of the app and of the server where they would be changed."
                    .to_string(),
            );
        };
        if !said.stays {
            return Err(String::new());
        }
        for (side, folder, at) in [
            ("app", &self.app, &said.app),
            ("server", &self.server, &said.server),
        ] {
            let Some(at) = at.as_ref().filter(|at| holds_code(at, folder, code)) else {
                return Err(format!(
                    "`{side}` of `spelling` names no line of code in {folder}/: write down where \
                     the {side} would change the names."
                ));
            };
            if !read(&at.path, at.line) {
                return Err(open(&at.path, at.line));
            }
        }
        // A converter may be called anything, so every line on the way that works with names
        // counts, not only the ones a pattern knows.
        let mut on_the_way = BTreeSet::new();
        for (folder, at, start, is_app) in [
            (&self.app, &said.app, Some(call), true),
            (&self.server, &said.server, route, false),
        ] {
            let side = code.iter().find(|c| c.folder == *folder);
            let (Some(side), Some(at)) = (side, at) else {
                continue;
            };
            let mut places = start.map_or_else(Vec::new, |start| way::way(side, start));
            let is_on_it = places
                .iter()
                .any(|(path, lines)| *path == at.path && lines.contains(&at.line));
            if is_app && !is_on_it {
                return Err(format!(
                    "{} line {} of `app` is neither the call in {} nor a function it goes \
                     through: write down the line where the names of this request would change.",
                    at.path, at.line, call.0
                ));
            }
            // What the named file itself imports counts as a whole, unless it is the page.
            if start.is_none_or(|(page, _)| *page != at.path) {
                let near = way::files_from(side, &at.path, 1);
                places.extend(near.into_iter().map(|path| (path, 1..=usize::MAX)));
            }
            for (path, lines) in places {
                let text = way::file(side, &path).unwrap_or_default();
                let own = signs::on_the_way(text).into_iter();
                let own = own.filter(|n| lines.contains(n));
                on_the_way.extend(own.map(|n| (path.clone(), n)));
            }
        }
        if on_the_way.len() > MOST_SIGNS {
            return Err(String::new());
        }
        let mut all = self.signs.iter().chain(&on_the_way);
        match all.find(|(path, line)| !read(path, *line)) {
            Some((path, line)) => Err(format!(
                "{} It may change the spelling of the names.",
                open(path, *line)
            )),
            None => Ok(()),
        }
    }
}

fn open(path: &str, line: usize) -> String {
    format!("open {path} at line {line} and read the code there.")
}

/// Whether a line stands in a folder of the room and does something.
fn holds_code(at: &ReadAt, folder: &str, code: &[RepoCode]) -> bool {
    let side = code.iter().find(|c| c.folder == folder);
    side.is_some_and(|side| way::does_something(side, &at.path, at.line))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_full_of_conversions_is_never_a_certain_problem() {
        let side = |folder: &str, text: String| RepoCode {
            repo: folder.to_string(),
            files: vec![("a.ts".to_string(), text)],
            folder: folder.to_string(),
        };
        let app = side("1-web", "toCamel(x)\n".repeat(MOST_SIGNS + 1));
        let server = side("2-api", "send(x)\n".to_string());
        let spelling = Spelling::of(&app, &server);
        assert_eq!(
            (spelling.signs.len(), spelling.too_many),
            (MOST_SIGNS, true)
        );
        let at = |folder: &str| {
            Some(ReadAt {
                path: format!("{folder}/a.ts"),
                line: 1,
            })
        };
        let said = SpellingRead {
            stays: true,
            app: at("1-web"),
            server: at("2-api"),
        };
        let ruled_out = {
            let call = ("1-web/a.ts".to_string(), 1..=1);
            spelling.is_ruled_out(Some(&said), &call, None, &[app, server], |_, _| true)
        };
        assert_eq!(ruled_out, Err(String::new()));
    }
}

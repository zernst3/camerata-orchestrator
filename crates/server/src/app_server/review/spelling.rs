//! Names that differ only in their spelling (#1776). Many apps and servers change the names on the
//! way (`dueDate` in one, `due_date` in the other) in a setting, an alias, a serializer or a helper
//! around every request, and then nothing is wrong. So such a difference is a problem only when the
//! reviewer names the places where a change would stand, has read them, and has read every line
//! that looks like one.

use std::sync::LazyLock;

use regex::Regex;

use super::answers::{ReadAt, SpellingRead};
use super::RepoCode;

/// The most lines the reviewer is asked to read. Code with more of them changes names as a rule.
const MOST_SIGNS: usize = 40;

/// What a line holds that may change how names are written, in JavaScript, Python and the settings
/// of their frameworks.
static SIGN: LazyLock<Regex> = LazyLock::new(|| {
    let words = [
        r"alias_?generator",
        r"by_?alias",
        r"(serialization|validation)_alias",
        r"\balias\s*=",
        r"populate_by_name",
        r"data_key\s*=",
        r"humps",
        r"(de|un)?camelize",
        r"underscoreize",
        r"(camel|snake|pascal|kebab)[-_ ]?case",
        r"to[-_]?(camel|snake|pascal|kebab)",
        r"case[-_]?(converter|transform)",
        r"naming[-_]?(strategy|policy|convention)",
        r"property[-_]?naming",
        r"map[-_]?keys",
        r"interceptors?\b",
        r"transform[-_]?(request|response)",
        r"\btoJSON\b",
        r"res\.json\s*=",
    ];
    // The pattern is a constant, held by the tests.
    #[allow(clippy::expect_used)]
    Regex::new(&format!("(?i){}", words.join("|"))).expect("a pattern of this file")
});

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
            for (path, text) in side.files.iter().filter(|(path, _)| !is_a_lock_file(path)) {
                let lines = (1usize..).zip(text.lines());
                signs.extend(
                    lines
                        .filter(|(_, line)| SIGN.is_match(line))
                        .map(|(n, _)| (side.in_room(path), n)),
                );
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
        match self.signs.iter().find(|(path, line)| !read(path, *line)) {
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

/// Whether a line stands in a folder of the room and is not empty.
fn holds_code(at: &ReadAt, folder: &str, code: &[RepoCode]) -> bool {
    let Some(side) = code.iter().find(|c| c.folder == folder) else {
        return false;
    };
    let mut files = side.files.iter();
    let file = files.find(|(path, _)| side.in_room(path) == at.path);
    let line = file.and_then(|(_, text)| text.lines().nth(at.line.checked_sub(1)?));
    line.is_some_and(|line| line.chars().any(char::is_alphanumeric))
}

/// Whether a file only lists the packages that were installed.
fn is_a_lock_file(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.contains("-lock.") || name.ends_with(".lock") || name == "go.sum"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_that_may_change_names_is_seen_and_plain_code_is_not() {
        for line in [
            "    model_config = ConfigDict(alias_generator=to_camel)",
            "    due: str = Field(alias='dueDate')",
            "return order.model_dump(by_alias=True)",
            "import humps",
            "const data = camelcaseKeys(r.data, { deep: true });",
            "http.interceptors.response.use(convert);",
            "  property_naming: SNAKE_CASE",
            "'DEFAULT_RENDERER_CLASSES': ['djangorestframework_camel_case.render.CamelCaseJSONRenderer']",
            "applyCaseMiddleware from 'axios-case-converter'",
            "  toJSON() { return { due_date: this.dueDate }; }",
        ] {
            assert!(SIGN.is_match(line), "{line}");
        }
        for line in [
            "app.get('/orders/:id', (req, res) => {",
            "  res.json({ id: 1, dueDate: 2 });",
            "import axios from 'axios';",
            "class Order(BaseModel):",
            "@app.get('/orders/{id}', response_model=Order)",
        ] {
            assert!(!SIGN.is_match(line), "{line}");
        }
    }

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
        let ruled_out = spelling.is_ruled_out(Some(&said), &[app, server], |_, _| true);
        assert_eq!(ruled_out, Err(String::new()));
    }
}
